//! The `structured` extractor: maps the typed schema.org and Wallet pass facts that
//! `rinse-mail` read and checked inside its worker to insight items. It parses nothing.
//! Structured data is forged as easily as any header; consumers weigh items by trust.

use bento_insight::{
    Confidence, Explanation, Extractor, Insight, InsightKind, LinkAction, MessageView, Provenance,
    ReservationItem, fits_identifier,
    limits::{MAX_ITEMS_PER_EXTRACTOR, MAX_URL_BYTES},
    truncate_display, validate_insight, web_destination,
};
use bento_insight_view::registrable_domain;
use rinse_doc_model::SafeUrl;
use rinse_mail::LinkWarnings;
use rinse_mail::facts::{ActionKind, StructuredItem, When};

/// The extractor's id.
pub const ID: &str = "structured";
/// The version of the mapping.
pub const VERSION: &str = "2";

/// Maps structured facts to items, in fact order, at most [`MAX_ITEMS_PER_EXTRACTOR`].
/// Identifiers that do not fit the contract are left out (never cut); display text is cut to
/// the contract's limit; URLs other than `https` and `http` are left out; an item equal to an
/// earlier one, or one that would still break the contract, is dropped. Items are `Certain`:
/// the structure is certain, the truth is not.
///
/// Actions are the exception, because anyone can write `ConfirmAction` markup: their display
/// host and warnings are derived from the target URL itself
/// ([`bento_insight::web_destination`]); a target with an IP host or user info is dropped; and
/// an action is `Certain` only when its target has no punycode or mixed-script warning and lies
/// in the single `From` address's registrable domain, `Likely` (score 900) otherwise. Trust
/// still decides what any item unlocks.
#[derive(Debug, Clone, Copy, Default)]
pub struct StructuredExtractor;

impl StructuredExtractor {
    /// The extractor.
    pub fn new() -> Self {
        Self
    }
}

fn id(value: &Option<String>) -> Option<String> {
    value.clone().filter(|v| fits_identifier(v))
}

fn text(value: &Option<String>) -> Option<String> {
    value.as_deref().and_then(truncate_display)
}

fn when(value: &Option<When>) -> Option<When> {
    value.filter(When::is_valid)
}

fn web(url: &SafeUrl) -> Option<SafeUrl> {
    let s = url.scheme();
    ((s == "https" || s == "http") && url.as_str().len() <= MAX_URL_BYTES).then(|| url.clone())
}

fn opt_web(url: &Option<SafeUrl>) -> Option<SafeUrl> {
    url.as_ref().and_then(web)
}

fn map(item: &StructuredItem) -> Option<InsightKind> {
    Some(match item {
        StructuredItem::Reservation(r) => InsightKind::Reservation(ReservationItem {
            kind: r.kind,
            number: id(&r.number),
            status: r.status,
            name: text(&r.name),
            provider: text(&r.provider),
            start: when(&r.start),
            end: when(&r.end),
            from: text(&r.from),
            to: text(&r.to),
            url: opt_web(&r.url),
        }),
        StructuredItem::Order(o) => InsightKind::Order {
            number: id(&o.number),
            merchant: text(&o.merchant),
            status: o.status,
            total: o.total.clone(),
            date: when(&o.date),
            url: opt_web(&o.url),
        },
        StructuredItem::Invoice(i) => InsightKind::Invoice {
            number: id(&i.number),
            payee: text(&i.provider),
            total: i.total.clone(),
            due: when(&i.due),
            status: i.status,
            url: opt_web(&i.url),
        },
        StructuredItem::Parcel(p) => {
            let number = id(&p.tracking_number)?
                .to_ascii_uppercase()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>();
            if number.is_empty() {
                return None;
            }
            InsightKind::Parcel {
                carrier: None,
                carrier_name: text(&p.carrier),
                number,
                check_digit: false,
                track_url: opt_web(&p.tracking_url),
                order_number: id(&p.order_number),
            }
        }
        StructuredItem::Action(a) => {
            let url = web(&a.url)?;
            let (host, warnings) = web_destination(&url, None, LinkWarnings::default())?;
            if warnings.ip_host || warnings.userinfo {
                return None;
            }
            InsightKind::Action {
                action: match a.kind {
                    ActionKind::View => LinkAction::View,
                    ActionKind::Confirm => LinkAction::Confirm,
                    ActionKind::Save => LinkAction::Save,
                    ActionKind::Track => LinkAction::Track,
                    ActionKind::Rsvp => LinkAction::Rsvp,
                },
                url,
                link: None,
                host,
                label: text(&a.name),
                warnings,
            }
        }
        StructuredItem::Pass(p) => InsightKind::Pass {
            style: p.style,
            organization: truncate_display(&p.organization)?,
            description: text(&p.description),
            relevant: when(&p.relevant),
        },
    })
}

/// The score of a structured action that is not `Certain`.
const FOREIGN_ACTION_SCORE: u16 = 900;

fn sender_domain(view: &MessageView<'_>) -> Option<String> {
    view.sender()
        .and_then(|s| s.address.split_once('@').map(|(_, d)| d.to_owned()))
        .and_then(|d| registrable_domain(&d))
}

fn certain(kind: &InsightKind, sender: Option<&str>) -> bool {
    let InsightKind::Action { url, warnings, .. } = kind else {
        return true;
    };
    if warnings.punycode || warnings.mixed_script {
        return false;
    }
    let target = rinse_mail::link_destination(url.as_str())
        .and_then(|d| d.host)
        .and_then(|h| registrable_domain(&h));
    sender.is_some() && target.as_deref() == sender
}

impl Extractor for StructuredExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        VERSION.to_owned()
    }

    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight> {
        let sender = sender_domain(view);
        let mut out: Vec<Insight> = Vec::new();
        for kind in view.facts.structured.iter().filter_map(map) {
            if out.len() == MAX_ITEMS_PER_EXTRACTOR {
                break;
            }
            let (confidence, score) = if certain(&kind, sender.as_deref()) {
                (Confidence::Certain, 1000)
            } else {
                (Confidence::Likely, FOREIGN_ACTION_SCORE)
            };
            let item = Insight {
                kind,
                provenance: Provenance::Structured,
                confidence,
                score,
                forwarded: false,
            };
            if validate_insight(&item).is_ok() && !out.contains(&item) {
                out.push(item);
            }
        }
        out
    }

    fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> {
        let facts = view.facts.structured.len();
        let kept = self.extract(view).len();
        vec![
            Explanation::rule(ID, "facts").counted(facts),
            Explanation::rule(ID, "items").counted(kept),
        ]
    }
}

#[cfg(test)]
mod tests {
    use bento_insight::testing::corpus;
    use bento_insight::{Extractor, InsightKind, KindTag};

    use super::StructuredExtractor;

    fn kinds(name: &str) -> Vec<KindTag> {
        let case = corpus().into_iter().find(|c| c.name == name).unwrap();
        StructuredExtractor
            .extract(&case.message.view())
            .iter()
            .map(|i| i.kind.tag())
            .collect()
    }

    #[test]
    fn maps_every_kind() {
        assert_eq!(
            kinds("order-confirmation-structured"),
            [KindTag::Order, KindTag::Link]
        );
        assert_eq!(
            kinds("flight-reservation"),
            [KindTag::Reservation, KindTag::Pass]
        );
        assert_eq!(
            kinds("invoice-and-parcel-structured"),
            [KindTag::Invoice, KindTag::Parcel]
        );
    }

    #[test]
    fn attack_oversized_fields_drop_identifiers_and_cut_text() {
        let case = corpus()
            .into_iter()
            .find(|c| c.name == "oversized-structured-fields")
            .unwrap();
        let items = StructuredExtractor.extract(&case.message.view());
        assert_eq!(items.len(), 1, "sixteen equal orders collapse to one");
        let InsightKind::Order {
            number, merchant, ..
        } = &items[0].kind
        else {
            panic!()
        };
        assert!(number.is_none());
        assert_eq!(
            merchant.as_ref().unwrap().chars().count(),
            bento_insight::limits::MAX_DISPLAY_CHARS
        );
    }
}
