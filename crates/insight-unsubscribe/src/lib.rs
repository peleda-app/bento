//! The `unsubscribe` extractor: the unsubscribe options of a list message, read from the
//! `List-Unsubscribe` facts `rinse-mail` checked inside its worker. Never parses a header.

use bento_insight::{
    Confidence, Explanation, Extractor, Insight, InsightKind, MailtoUnsubscribe, MessageView,
    Provenance, fits_identifier, truncate_display,
};
use bento_insight_view::{SpamSummary, registrable_domain};
use rinse_mail::facts::{MessageFacts, UnsubscribeTarget};

/// The extractor's id.
pub const ID: &str = "unsubscribe";
/// The version of the rules.
pub const VERSION: &str = "2";

/// Reads `List-Unsubscribe` and `List-Unsubscribe-Post` facts.
///
/// Gives at most one item: the first `https` and the first `mailto` target. `one_click` only
/// when the facts declare it and the header has exactly one `List-Unsubscribe` and one
/// `List-Unsubscribe-Post` field; `one_click_signed` (with `signed_by`) only when the single
/// `From` address has a registrable domain, the spam filter itself verified a DKIM signature of
/// that domain on the raw message (`SpamSummary::dkim_pass_domains`), at least one
/// `DKIM-Signature` fact has a `d=` within it, every such signature has no `l=` and lists both
/// fields at least as often as they occur (so a field added later breaks it), and every
/// `DKIM-Signature` field was readable. The tags come from the content worker unverified, and
/// neither they nor the filter's summary say which signature verified: the tags can only take
/// one-click away, never grant it, so a DMARC pass by SPF alone with a forged signature of the
/// sender's domain is not signed. A forged signature of another domain grants nothing. The host proposes one-click
/// only after the person confirms and when `signed_by` equals the trust's aligned domain; this
/// extractor never follows anything.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsubscribeExtractor;

impl UnsubscribeExtractor {
    /// The extractor.
    pub fn new() -> Self {
        Self
    }
}

fn sender_domain(view: &MessageView<'_>) -> Option<String> {
    view.sender()
        .and_then(|s| s.address.split_once('@').map(|(_, d)| d.to_owned()))
        .and_then(|d| registrable_domain(&d))
}

/// Whether one-click is declared, and the registrable domain whose signatures cover it.
fn one_click(
    facts: &MessageFacts,
    spam: &SpamSummary,
    from_domain: Option<&str>,
) -> (bool, Option<String>) {
    let counts = &facts.auth.field_counts;
    let declared = facts.list.one_click
        && counts.list_unsubscribe == 1
        && counts.list_unsubscribe_post == 1
        && facts
            .list
            .unsubscribe
            .iter()
            .any(|t| matches!(t, UnsubscribeTarget::Https(_)));
    let Some(from_domain) = from_domain.filter(|_| declared) else {
        return (declared, None);
    };
    let auth = &facts.auth;
    let readable = !auth.cap_hit && auth.signatures.len() == usize::from(counts.dkim_signature);
    let mut own = auth
        .signatures
        .iter()
        .filter(|s| {
            s.d.as_deref()
                .and_then(registrable_domain)
                .is_some_and(|d| d == from_domain)
        })
        .peekable();
    let signed = readable
        && spam.dkim_pass_domains.iter().any(|d| d == from_domain)
        && own.peek().is_some()
        && own.all(|s| {
            !s.body_length
                && s.signed.list_unsubscribe >= counts.list_unsubscribe
                && s.signed.list_unsubscribe_post >= counts.list_unsubscribe_post
        });
    (declared, signed.then(|| from_domain.to_owned()))
}

impl Extractor for UnsubscribeExtractor {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> String {
        VERSION.to_owned()
    }

    fn extract(&self, view: &MessageView<'_>) -> Vec<Insight> {
        let facts = view.facts;
        let https = facts.list.unsubscribe.iter().find_map(|t| match t {
            UnsubscribeTarget::Https(u) if u.scheme() == "https" => Some(u.clone()),
            _ => None,
        });
        let mailto = facts.list.unsubscribe.iter().find_map(|t| match t {
            UnsubscribeTarget::Mailto(m) => {
                let address = m.address.clone();
                let ok = fits_identifier(&address)
                    && address.matches('@').count() == 1
                    && !address.chars().any(|c| "<>()[],;:\"\\?&=%#/".contains(c));
                ok.then(|| MailtoUnsubscribe {
                    address,
                    subject: m.subject.as_deref().and_then(truncate_display),
                    body: m.body.as_deref().and_then(truncate_display),
                })
            }
            _ => None,
        });
        if https.is_none() && mailto.is_none() {
            return Vec::new();
        }
        let (one_click, signed_by) = one_click(facts, view.spam, sender_domain(view).as_deref());
        let one_click = one_click && https.is_some();
        let signed_by = signed_by.filter(|_| one_click);
        vec![Insight {
            kind: InsightKind::Unsubscribe {
                https,
                mailto,
                one_click,
                one_click_signed: signed_by.is_some(),
                signed_by,
                list_id: facts
                    .header
                    .list_id
                    .clone()
                    .filter(|id| fits_identifier(id)),
            },
            provenance: Provenance::Header,
            confidence: Confidence::Certain,
            score: 1000,
            forwarded: false,
        }]
    }

    fn explain(&self, view: &MessageView<'_>) -> Vec<Explanation> {
        let facts = view.facts;
        let (declared, signed_by) = one_click(facts, view.spam, sender_domain(view).as_deref());
        let signed = signed_by.is_some();
        let mut out = vec![Explanation::rule(ID, "targets").counted(facts.list.unsubscribe.len())];
        if facts.list.one_click && !declared {
            out.push(Explanation::rule(ID, "one_click_refused_field_counts"));
        }
        if declared {
            out.push(Explanation::rule(
                ID,
                if signed {
                    "one_click_signed"
                } else {
                    "one_click_unsigned"
                },
            ));
        }
        out
    }
}
