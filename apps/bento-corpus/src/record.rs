//! The file schema (`bento-corpus/1`): readable records with defaults, converted to and from
//! [`Case`], and a hand-written emitter so files stay compact and byte-stable.

use std::fmt::Write as _;

use bento_input::{
    AttachmentSummary, BlockRole, CalendarDate, CalendarMethod, ContentFindings, EventStatus,
    HeaderSignal, HeaderSignals, Invitation, Link, LinkWarnings, ListInfo, LocalDateTime,
    MachineCode, MachineField, MessageInput, Money, Organizer, PassKind, ReservationFact,
    ReservationKind, ReservationStatus, Sender, SenderAuth, SpamBucket, StructuredAction,
    StructuredHint, StructuredItem, TextBlock, Trust, UnsubscribeTarget, When,
};
use serde::Deserialize;

use crate::case::{Case, Labels};

/// The `format` value of every corpus file.
pub const FORMAT: &str = "bento-corpus/1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileRecord {
    pub(crate) format: String,
    #[serde(default)]
    pub(crate) case: Vec<CaseRecord>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CaseRecord {
    id: String,
    lang: String,
    family: String,
    template: String,
    #[serde(default)]
    hard: bool,
    #[serde(default)]
    negative: Option<String>,
    #[serde(default)]
    adversarial: Option<String>,
    #[serde(default)]
    subject: String,
    #[serde(default)]
    locale: Option<String>,
    #[serde(default)]
    fresh: bool,
    #[serde(default)]
    header: Vec<String>,
    #[serde(default)]
    sender: SenderRecord,
    #[serde(default)]
    auth: AuthRecord,
    #[serde(default)]
    list: ListRecord,
    #[serde(default)]
    findings: FindingsRecord,
    #[serde(default)]
    attachments: AttachmentsRecord,
    #[serde(default)]
    machine_codes: Vec<MachineRecord>,
    #[serde(default)]
    structured: Vec<StructuredRecord>,
    #[serde(default)]
    invitation: Option<InvitationRecord>,
    #[serde(default)]
    reservations: Vec<ReservationRecord>,
    #[serde(default)]
    blocks: Vec<BlockRecord>,
    #[serde(default)]
    links: Vec<LinkRecord>,
    #[serde(default)]
    labels: Labels,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct SenderRecord {
    address: Option<String>,
    name: Option<String>,
    domain: Option<String>,
    registrable: Option<String>,
    reply_to: Option<String>,
    return_path: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AuthRecord {
    trust: Option<String>,
    domain: Option<String>,
    provider: Option<String>,
    #[serde(default)]
    dkim: Vec<String>,
    spam: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ListRecord {
    #[serde(default)]
    unsubscribe: Vec<UnsubscribeRecord>,
    #[serde(default)]
    one_click: bool,
    #[serde(default)]
    one_click_covered: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UnsubscribeRecord {
    https: Option<String>,
    mailto: Option<String>,
    subject: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct FindingsRecord {
    #[serde(default)]
    hidden_content: bool,
    #[serde(default)]
    hidden_after: Vec<u32>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct AttachmentsRecord {
    #[serde(default)]
    total: u16,
    #[serde(default)]
    executable: u16,
    #[serde(default)]
    archive: u16,
    #[serde(default)]
    document: u16,
    #[serde(default)]
    calendar: bool,
    #[serde(default)]
    pass: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MachineRecord {
    field: String,
    code: String,
    origin: Option<String>,
    #[serde(default)]
    covered: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoneyRecord {
    minor: i64,
    currency: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StructuredRecord {
    #[serde(rename = "type")]
    kind: String,
    number: Option<String>,
    merchant: Option<String>,
    provider: Option<String>,
    carrier: Option<String>,
    tracking: Option<String>,
    reference: Option<String>,
    reservation: Option<String>,
    start: Option<i64>,
    due: Option<i64>,
    total: Option<MoneyRecord>,
    action: Option<String>,
    link: Option<u32>,
    pass: Option<String>,
    organization: Option<String>,
    #[serde(default)]
    below_forward: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvitationRecord {
    method: String,
    uid: Option<String>,
    sequence: Option<u32>,
    summary: Option<String>,
    organizer: Option<String>,
    organizer_name: Option<String>,
    start: Option<String>,
    end: Option<String>,
    tz: Option<String>,
    end_tz: Option<String>,
    location: Option<String>,
    status: Option<String>,
    #[serde(default)]
    attendees: u16,
    #[serde(default)]
    below_forward: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReservationRecord {
    kind: String,
    status: Option<String>,
    reference: Option<String>,
    name: Option<String>,
    provider: Option<String>,
    start: Option<String>,
    end: Option<String>,
    tz: Option<String>,
    end_tz: Option<String>,
    from: Option<String>,
    to: Option<String>,
    #[serde(default)]
    below_forward: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockRecord {
    text: String,
    role: Option<String>,
    #[serde(default)]
    emphasis: bool,
    #[serde(default)]
    alone: bool,
    #[serde(default)]
    below_forward: bool,
    #[serde(default)]
    footer: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkRecord {
    href: Option<String>,
    host: Option<String>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    alt: bool,
    aria: Option<String>,
    block: Option<u32>,
    #[serde(default)]
    button: bool,
    #[serde(default)]
    footer: bool,
    #[serde(default)]
    below_forward: bool,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    warnings: Vec<String>,
}

const ROLES: &[(BlockRole, &str)] = &[
    (BlockRole::Paragraph, "paragraph"),
    (BlockRole::Heading, "heading"),
    (BlockRole::ListItem, "list_item"),
    (BlockRole::TableCell, "table_cell"),
    (BlockRole::Quote, "quote"),
    (BlockRole::Preformatted, "preformatted"),
];

const SPAM: &[(SpamBucket, &str)] = &[
    (SpamBucket::Clean, "clean"),
    (SpamBucket::Uncertain, "uncertain"),
    (SpamBucket::Suspicious, "suspicious"),
    (SpamBucket::NotChecked, "not_checked"),
];

const RESERVATIONS: &[(ReservationKind, &str)] = &[
    (ReservationKind::Flight, "flight"),
    (ReservationKind::Lodging, "lodging"),
    (ReservationKind::Train, "train"),
    (ReservationKind::Bus, "bus"),
    (ReservationKind::RentalCar, "rental_car"),
    (ReservationKind::Event, "event"),
    (ReservationKind::Food, "food"),
    (ReservationKind::Taxi, "taxi"),
];

const ACTIONS: &[(StructuredAction, &str)] = &[
    (StructuredAction::Confirm, "confirm"),
    (StructuredAction::Track, "track"),
    (StructuredAction::View, "view"),
    (StructuredAction::Save, "save"),
    (StructuredAction::Rsvp, "rsvp"),
    (StructuredAction::CheckIn, "check_in"),
];

const PASSES: &[(PassKind, &str)] = &[
    (PassKind::Boarding, "boarding"),
    (PassKind::EventTicket, "event_ticket"),
    (PassKind::Coupon, "coupon"),
    (PassKind::StoreCard, "store_card"),
    (PassKind::Generic, "generic"),
];

const METHODS: &[(CalendarMethod, &str)] = &[
    (CalendarMethod::Request, "request"),
    (CalendarMethod::Reply, "reply"),
    (CalendarMethod::Cancel, "cancel"),
    (CalendarMethod::Publish, "publish"),
    (CalendarMethod::Add, "add"),
    (CalendarMethod::Refresh, "refresh"),
    (CalendarMethod::Counter, "counter"),
    (CalendarMethod::DeclineCounter, "decline_counter"),
    (CalendarMethod::Other, "other"),
];

const EVENT_STATUSES: &[(EventStatus, &str)] = &[
    (EventStatus::Tentative, "tentative"),
    (EventStatus::Confirmed, "confirmed"),
    (EventStatus::Cancelled, "cancelled"),
];

const RESERVATION_STATUSES: &[(ReservationStatus, &str)] = &[
    (ReservationStatus::Confirmed, "confirmed"),
    (ReservationStatus::Cancelled, "cancelled"),
    (ReservationStatus::Pending, "pending"),
    (ReservationStatus::Hold, "hold"),
];

fn digits(s: &str) -> Option<u16> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}

/// Reads `YYYY-MM-DD` (a day), `YYYY-MM-DDTHH:MM:SS` (a wall-clock time) or the same with `Z`
/// (an instant). Values are not range-checked here; `bento_input::verify` does that.
pub(crate) fn parse_when(s: &str) -> Option<When> {
    let (date, time) = match s.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let mut parts = date.split('-');
    let year = digits(parts.next()?)?;
    let month = u8::try_from(digits(parts.next()?)?).ok()?;
    let day = u8::try_from(digits(parts.next()?)?).ok()?;
    if parts.next().is_some() {
        return None;
    }
    let date = CalendarDate { year, month, day };
    let Some(time) = time else {
        return Some(When::Date(date));
    };
    let (time, instant) = match time.strip_suffix('Z') {
        Some(t) => (t, true),
        None => (time, false),
    };
    let mut t = time.split(':');
    let hour = u8::try_from(digits(t.next()?)?).ok()?;
    let minute = u8::try_from(digits(t.next()?)?).ok()?;
    let second = u8::try_from(digits(t.next()?)?).ok()?;
    if t.next().is_some() {
        return None;
    }
    let local = LocalDateTime {
        date,
        hour,
        minute,
        second,
    };
    Some(if instant {
        When::Instant(local.naive_seconds())
    } else {
        When::Local(local)
    })
}

/// The inverse of [`parse_when`]; instants outside the years 1970 to 2200 are written as
/// `@<seconds>`, which [`parse_when`] refuses.
pub(crate) fn when_text(w: &When) -> String {
    let date = |d: &CalendarDate| format!("{:04}-{:02}-{:02}", d.year, d.month, d.day);
    match w {
        When::Date(d) => date(d),
        When::Local(l) => format!(
            "{}T{:02}:{:02}:{:02}",
            date(&l.date),
            l.hour,
            l.minute,
            l.second
        ),
        When::Instant(t) => match LocalDateTime::from_instant(*t) {
            Some(l) => format!(
                "{}T{:02}:{:02}:{:02}Z",
                date(&l.date),
                l.hour,
                l.minute,
                l.second
            ),
            None => format!("@{t}"),
        },
    }
}

fn when_opt(s: Option<String>, rule: &'static str) -> Result<Option<When>, &'static str> {
    s.map(|s| parse_when(&s).ok_or(rule)).transpose()
}

impl InvitationRecord {
    fn into_invitation(self) -> Result<Invitation, &'static str> {
        let organizer = match (self.organizer, self.organizer_name) {
            (Some(address), name) => Some(Organizer { address, name }),
            (None, None) => None,
            (None, Some(_)) => return Err("invitation_organizer"),
        };
        Ok(Invitation {
            method: lookup(METHODS, &self.method).ok_or("invitation_method")?,
            uid: self.uid,
            sequence: self.sequence,
            summary: self.summary,
            organizer,
            start: when_opt(self.start, "invitation_start")?,
            end: when_opt(self.end, "invitation_end")?,
            time_zone: self.tz,
            end_time_zone: self.end_tz,
            location: self.location,
            status: self
                .status
                .map(|s| lookup(EVENT_STATUSES, &s).ok_or("invitation_status"))
                .transpose()?,
            attendees: self.attendees,
            below_forward: self.below_forward,
        })
    }
}

impl ReservationRecord {
    fn into_fact(self) -> Result<ReservationFact, &'static str> {
        Ok(ReservationFact {
            kind: lookup(RESERVATIONS, &self.kind).ok_or("reservation_kind")?,
            status: self
                .status
                .map(|s| lookup(RESERVATION_STATUSES, &s).ok_or("reservation_status"))
                .transpose()?,
            reference: self.reference,
            name: self.name,
            provider: self.provider,
            start: when_opt(self.start, "reservation_start")?,
            end: when_opt(self.end, "reservation_end")?,
            time_zone: self.tz,
            end_time_zone: self.end_tz,
            from: self.from,
            to: self.to,
            below_forward: self.below_forward,
        })
    }
}

fn invitation_row(i: &Invitation) -> String {
    let mut r = Inline::new();
    r.str("method", name_of(METHODS, i.method))
        .opt("uid", i.uid.as_deref());
    if let Some(s) = i.sequence {
        r.int("sequence", i64::from(s));
    }
    r.opt("summary", i.summary.as_deref());
    if let Some(o) = &i.organizer {
        r.str("organizer", &o.address)
            .opt("organizer_name", o.name.as_deref());
    }
    r.opt("start", i.start.as_ref().map(when_text).as_deref())
        .opt("end", i.end.as_ref().map(when_text).as_deref())
        .opt("tz", i.time_zone.as_deref())
        .opt("end_tz", i.end_time_zone.as_deref())
        .opt("location", i.location.as_deref())
        .opt("status", i.status.map(|s| name_of(EVENT_STATUSES, s)));
    if i.attendees > 0 {
        r.int("attendees", i64::from(i.attendees));
    }
    r.flag("below_forward", i.below_forward).finish()
}

fn reservation_row(f: &ReservationFact) -> String {
    Inline::new()
        .str("kind", name_of(RESERVATIONS, f.kind))
        .opt("status", f.status.map(|s| name_of(RESERVATION_STATUSES, s)))
        .opt("reference", f.reference.as_deref())
        .opt("name", f.name.as_deref())
        .opt("provider", f.provider.as_deref())
        .opt("start", f.start.as_ref().map(when_text).as_deref())
        .opt("end", f.end.as_ref().map(when_text).as_deref())
        .opt("tz", f.time_zone.as_deref())
        .opt("end_tz", f.end_time_zone.as_deref())
        .opt("from", f.from.as_deref())
        .opt("to", f.to.as_deref())
        .flag("below_forward", f.below_forward)
        .finish()
}

const WARNINGS: &[&str] = &[
    "punycode",
    "mixed_script",
    "text_href_mismatch",
    "ip_host",
    "userinfo",
];

fn lookup<T: Copy + PartialEq>(table: &[(T, &'static str)], name: &str) -> Option<T> {
    table.iter().find(|(_, n)| *n == name).map(|(v, _)| *v)
}

fn name_of<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table
        .iter()
        .find(|(v, _)| *v == value)
        .map_or("", |(_, n)| *n)
}

impl CaseRecord {
    /// Converts the record, naming the rule a bad field breaks.
    pub(crate) fn into_case(self) -> Result<Case, &'static str> {
        let mut header = HeaderSignals::EMPTY;
        for name in &self.header {
            header.insert(HeaderSignal::from_name(name).ok_or("header_signal")?);
        }
        let trust = match self.auth.trust.as_deref().unwrap_or("unknown") {
            "aligned" => Trust::Aligned {
                domain: self.auth.domain.ok_or("auth_domain")?,
            },
            "relayed" => Trust::Relayed {
                provider: self.auth.provider.ok_or("auth_provider")?,
            },
            "unverified" => Trust::Unverified,
            "unknown" => Trust::Unknown,
            _ => return Err("auth_trust"),
        };
        let spam =
            lookup(SPAM, self.auth.spam.as_deref().unwrap_or("not_checked")).ok_or("auth_spam")?;
        let mut unsubscribe = Vec::new();
        for target in self.list.unsubscribe {
            unsubscribe.push(match (target.https, target.mailto) {
                (Some(url), None) if target.subject.is_none() => UnsubscribeTarget::Https { url },
                (None, Some(address)) => UnsubscribeTarget::Mailto {
                    address,
                    subject: target.subject,
                },
                _ => return Err("unsubscribe_target"),
            });
        }
        let mut machine_codes = Vec::new();
        for m in self.machine_codes {
            let field = match m.field.as_str() {
                "one_time_code" => MachineField::OneTimeCode,
                "otp_token" => MachineField::OtpToken,
                _ => return Err("machine_field"),
            };
            machine_codes.push(MachineCode {
                field,
                code: m.code,
                origin: m.origin,
                covered: m.covered,
            });
        }
        let structured = self
            .structured
            .into_iter()
            .map(StructuredRecord::into_hint)
            .collect::<Result<Vec<_>, _>>()?;
        let mut blocks = Vec::new();
        for b in self.blocks {
            blocks.push(TextBlock {
                text: b.text,
                role: lookup(ROLES, b.role.as_deref().unwrap_or("paragraph"))
                    .ok_or("block_role")?,
                emphasis: b.emphasis,
                alone: b.alone,
                below_forward: b.below_forward,
                in_footer: b.footer,
            });
        }
        let mut links = Vec::new();
        for l in self.links {
            let mut warnings = LinkWarnings::default();
            for w in &l.warnings {
                match w.as_str() {
                    "punycode" => warnings.punycode = true,
                    "mixed_script" => warnings.mixed_script = true,
                    "text_href_mismatch" => warnings.text_href_mismatch = true,
                    "ip_host" => warnings.ip_host = true,
                    "userinfo" => warnings.userinfo = true,
                    _ => return Err("link_warning"),
                }
            }
            links.push(Link {
                href: l.href,
                host: l.host,
                text: l.text,
                text_is_alt: l.alt,
                aria_label: l.aria,
                block: l.block,
                button_like: l.button,
                in_footer: l.footer,
                below_forward: l.below_forward,
                from_plain_text: l.plain,
                warnings,
            });
        }
        let input = MessageInput {
            subject: self.subject,
            blocks,
            links,
            header,
            list: ListInfo {
                unsubscribe,
                one_click: self.list.one_click,
                one_click_covered: self.list.one_click_covered,
            },
            sender: Sender {
                address: self.sender.address,
                display_name: self.sender.name,
                domain: self.sender.domain,
                registrable_domain: self.sender.registrable,
                reply_to_domain: self.sender.reply_to,
                return_path_domain: self.sender.return_path,
            },
            auth: SenderAuth {
                trust,
                dkim_pass_domains: self.auth.dkim,
                spam,
            },
            structured,
            machine_codes,
            findings: ContentFindings {
                hidden_content: self.findings.hidden_content,
                hidden_after: self.findings.hidden_after,
            },
            attachments: AttachmentSummary {
                total: self.attachments.total,
                executable: self.attachments.executable,
                archive: self.attachments.archive,
                document: self.attachments.document,
                calendar: self.attachments.calendar,
                pass: self.attachments.pass,
            },
            locale_hint: self.locale,
            fresh: self.fresh,
            invitation: self
                .invitation
                .map(InvitationRecord::into_invitation)
                .transpose()?,
            reservations: self
                .reservations
                .into_iter()
                .map(ReservationRecord::into_fact)
                .collect::<Result<Vec<_>, _>>()?,
        };
        Ok(Case {
            id: self.id,
            lang: self.lang,
            family: self.family,
            template: self.template,
            hard: self.hard,
            negative: self.negative,
            adversarial: self.adversarial,
            input,
            labels: self.labels,
        })
    }
}

impl StructuredRecord {
    fn into_hint(self) -> Result<StructuredHint, &'static str> {
        let total = self.total.map(|m| Money {
            minor: m.minor,
            currency: m.currency,
        });
        let item = match self.kind.as_str() {
            "order" => StructuredItem::Order {
                number: self.number,
                merchant: self.merchant,
                total,
            },
            "invoice" => StructuredItem::Invoice {
                number: self.number,
                provider: self.provider,
                total,
                due: self.due,
            },
            "parcel" => StructuredItem::Parcel {
                carrier: self.carrier,
                tracking_number: self.tracking,
            },
            "reservation" => StructuredItem::Reservation {
                kind: lookup(RESERVATIONS, self.reservation.as_deref().unwrap_or(""))
                    .ok_or("structured_reservation")?,
                reference: self.reference,
                provider: self.provider,
                start: self.start,
            },
            "action" => StructuredItem::Action {
                kind: lookup(ACTIONS, self.action.as_deref().unwrap_or(""))
                    .ok_or("structured_action")?,
                link: self.link.ok_or("structured_link")?,
            },
            "pass" => StructuredItem::Pass {
                kind: lookup(PASSES, self.pass.as_deref().unwrap_or(""))
                    .ok_or("structured_pass")?,
                organization: self.organization,
            },
            _ => return Err("structured_type"),
        };
        Ok(StructuredHint {
            item,
            below_forward: self.below_forward,
        })
    }
}

/// Writes `s` as a TOML basic string.
pub(crate) fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// An inline table under construction.
struct Inline {
    out: String,
    any: bool,
}

impl Inline {
    fn new() -> Self {
        Self {
            out: String::from("{ "),
            any: false,
        }
    }

    fn key(&mut self, key: &str) {
        if self.any {
            self.out.push_str(", ");
        }
        self.any = true;
        self.out.push_str(key);
        self.out.push_str(" = ");
    }

    fn str(&mut self, key: &str, value: &str) -> &mut Self {
        self.key(key);
        quote(&mut self.out, value);
        self
    }

    fn opt(&mut self, key: &str, value: Option<&str>) -> &mut Self {
        if let Some(v) = value {
            self.str(key, v);
        }
        self
    }

    fn flag(&mut self, key: &str, value: bool) -> &mut Self {
        if value {
            self.key(key);
            self.out.push_str("true");
        }
        self
    }

    fn int(&mut self, key: &str, value: i64) -> &mut Self {
        self.key(key);
        let _ = write!(self.out, "{value}");
        self
    }

    fn raw(&mut self, key: &str, value: &str) -> &mut Self {
        self.key(key);
        self.out.push_str(value);
        self
    }

    fn strs(&mut self, key: &str, values: &[String]) -> &mut Self {
        if !values.is_empty() {
            self.key(key);
            self.out.push_str(&str_array(values));
        }
        self
    }

    fn finish(&mut self) -> String {
        let mut s = std::mem::take(&mut self.out);
        s.push_str(if self.any { " }" } else { "}" });
        s
    }
}

fn str_array<S: AsRef<str>>(values: &[S]) -> String {
    let mut out = String::from("[");
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        quote(&mut out, v.as_ref());
    }
    out.push(']');
    out
}

fn line(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(" = ");
    out.push_str(value);
    out.push('\n');
}

fn line_str(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push_str(" = ");
    quote(out, value);
    out.push('\n');
}

fn rows(out: &mut String, key: &str, rows: &[String]) {
    if rows.is_empty() {
        return;
    }
    out.push_str(key);
    out.push_str(" = [\n");
    for r in rows {
        out.push_str("  ");
        out.push_str(r);
        out.push_str(",\n");
    }
    out.push_str("]\n");
}

/// Writes one case as a `[[case]]` table. Unknown header signal bits are not written.
pub(crate) fn write_case(out: &mut String, case: &Case) {
    let input = &case.input;
    out.push_str("\n[[case]]\n");
    line_str(out, "id", &case.id);
    line_str(out, "lang", &case.lang);
    line_str(out, "family", &case.family);
    line_str(out, "template", &case.template);
    if case.hard {
        line(out, "hard", "true");
    }
    if let Some(n) = &case.negative {
        line_str(out, "negative", n);
    }
    if let Some(a) = &case.adversarial {
        line_str(out, "adversarial", a);
    }
    line_str(out, "subject", &input.subject);
    if let Some(l) = &input.locale_hint {
        line_str(out, "locale", l);
    }
    if input.fresh {
        line(out, "fresh", "true");
    }
    let header: Vec<&str> = input.header.iter().map(HeaderSignal::name).collect();
    if !header.is_empty() {
        line(out, "header", &str_array(&header));
    }
    let s = &input.sender;
    let mut sender = Inline::new();
    sender
        .opt("address", s.address.as_deref())
        .opt("name", s.display_name.as_deref())
        .opt("domain", s.domain.as_deref())
        .opt("registrable", s.registrable_domain.as_deref())
        .opt("reply_to", s.reply_to_domain.as_deref())
        .opt("return_path", s.return_path_domain.as_deref());
    if sender.any {
        line(out, "sender", &sender.finish());
    }
    let mut auth = Inline::new();
    match &input.auth.trust {
        Trust::Aligned { domain } => auth.str("trust", "aligned").str("domain", domain),
        Trust::Relayed { provider } => auth.str("trust", "relayed").str("provider", provider),
        Trust::Unverified => auth.str("trust", "unverified"),
        Trust::Unknown => auth.str("trust", "unknown"),
    };
    auth.strs("dkim", &input.auth.dkim_pass_domains)
        .str("spam", name_of(SPAM, input.auth.spam));
    line(out, "auth", &auth.finish());
    if input.list != ListInfo::default() {
        let targets: Vec<String> = input
            .list
            .unsubscribe
            .iter()
            .map(|t| match t {
                UnsubscribeTarget::Https { url } => Inline::new().str("https", url).finish(),
                UnsubscribeTarget::Mailto { address, subject } => Inline::new()
                    .str("mailto", address)
                    .opt("subject", subject.as_deref())
                    .finish(),
            })
            .collect();
        let mut list = Inline::new();
        if !targets.is_empty() {
            list.raw("unsubscribe", &format!("[{}]", targets.join(", ")));
        }
        list.flag("one_click", input.list.one_click)
            .flag("one_click_covered", input.list.one_click_covered);
        line(out, "list", &list.finish());
    }
    if input.findings != ContentFindings::default() {
        let after: Vec<String> = input
            .findings
            .hidden_after
            .iter()
            .map(u32::to_string)
            .collect();
        let mut f = Inline::new();
        f.flag("hidden_content", input.findings.hidden_content);
        if !after.is_empty() {
            f.raw("hidden_after", &format!("[{}]", after.join(", ")));
        }
        line(out, "findings", &f.finish());
    }
    let a = input.attachments;
    if a != AttachmentSummary::default() {
        let mut att = Inline::new();
        for (key, n) in [
            ("total", a.total),
            ("executable", a.executable),
            ("archive", a.archive),
            ("document", a.document),
        ] {
            if n > 0 {
                att.int(key, i64::from(n));
            }
        }
        att.flag("calendar", a.calendar).flag("pass", a.pass);
        line(out, "attachments", &att.finish());
    }
    let machine: Vec<String> = input
        .machine_codes
        .iter()
        .map(|m| {
            Inline::new()
                .str(
                    "field",
                    match m.field {
                        MachineField::OneTimeCode => "one_time_code",
                        MachineField::OtpToken => "otp_token",
                    },
                )
                .str("code", &m.code)
                .opt("origin", m.origin.as_deref())
                .flag("covered", m.covered)
                .finish()
        })
        .collect();
    rows(out, "machine_codes", &machine);
    let structured: Vec<String> = input.structured.iter().map(structured_row).collect();
    rows(out, "structured", &structured);
    if let Some(i) = &input.invitation {
        line(out, "invitation", &invitation_row(i));
    }
    let reservations: Vec<String> = input.reservations.iter().map(reservation_row).collect();
    rows(out, "reservations", &reservations);
    let blocks: Vec<String> = input
        .blocks
        .iter()
        .map(|b| {
            let mut r = Inline::new();
            r.str("text", &b.text);
            if b.role != BlockRole::Paragraph {
                r.str("role", name_of(ROLES, b.role));
            }
            r.flag("emphasis", b.emphasis)
                .flag("alone", b.alone)
                .flag("below_forward", b.below_forward)
                .flag("footer", b.in_footer)
                .finish()
        })
        .collect();
    rows(out, "blocks", &blocks);
    let links: Vec<String> = input
        .links
        .iter()
        .map(|l| {
            let w = l.warnings;
            let warnings: Vec<&str> = [
                w.punycode,
                w.mixed_script,
                w.text_href_mismatch,
                w.ip_host,
                w.userinfo,
            ]
            .iter()
            .zip(WARNINGS)
            .filter(|(on, _)| **on)
            .map(|(_, n)| *n)
            .collect();
            let mut r = Inline::new();
            r.opt("href", l.href.as_deref())
                .opt("host", l.host.as_deref())
                .str("text", &l.text)
                .flag("alt", l.text_is_alt)
                .opt("aria", l.aria_label.as_deref());
            if let Some(b) = l.block {
                r.int("block", i64::from(b));
            }
            r.flag("button", l.button_like)
                .flag("footer", l.in_footer)
                .flag("below_forward", l.below_forward)
                .flag("plain", l.from_plain_text);
            if !warnings.is_empty() {
                r.raw("warnings", &str_array(&warnings));
            }
            r.finish()
        })
        .collect();
    rows(out, "links", &links);
    write_labels(out, &case.labels);
}

fn money(m: &Money) -> String {
    Inline::new()
        .int("minor", m.minor)
        .str("currency", &m.currency)
        .finish()
}

fn structured_row(h: &StructuredHint) -> String {
    let mut r = Inline::new();
    match &h.item {
        StructuredItem::Order {
            number,
            merchant,
            total,
        } => {
            r.str("type", "order")
                .opt("number", number.as_deref())
                .opt("merchant", merchant.as_deref());
            if let Some(t) = total {
                r.raw("total", &money(t));
            }
        }
        StructuredItem::Invoice {
            number,
            provider,
            total,
            due,
        } => {
            r.str("type", "invoice")
                .opt("number", number.as_deref())
                .opt("provider", provider.as_deref());
            if let Some(t) = total {
                r.raw("total", &money(t));
            }
            if let Some(d) = due {
                r.int("due", *d);
            }
        }
        StructuredItem::Parcel {
            carrier,
            tracking_number,
        } => {
            r.str("type", "parcel")
                .opt("carrier", carrier.as_deref())
                .opt("tracking", tracking_number.as_deref());
        }
        StructuredItem::Reservation {
            kind,
            reference,
            provider,
            start,
        } => {
            r.str("type", "reservation")
                .str("reservation", name_of(RESERVATIONS, *kind))
                .opt("reference", reference.as_deref())
                .opt("provider", provider.as_deref());
            if let Some(s) = start {
                r.int("start", *s);
            }
        }
        StructuredItem::Action { kind, link } => {
            r.str("type", "action")
                .str("action", name_of(ACTIONS, *kind))
                .int("link", i64::from(*link));
        }
        StructuredItem::Pass { kind, organization } => {
            r.str("type", "pass")
                .str("pass", name_of(PASSES, *kind))
                .opt("organization", organization.as_deref());
        }
    }
    r.flag("below_forward", h.below_forward).finish()
}

fn write_labels(out: &mut String, labels: &Labels) {
    out.push_str("\n[case.labels]\n");
    line_str(out, "primary", &labels.primary);
    if !labels.secondary.is_empty() {
        line(out, "secondary", &str_array(&labels.secondary));
    }
    if let Some(c) = &labels.code {
        line(
            out,
            "code",
            &Inline::new()
                .str("value", &c.value)
                .str("grade", &c.grade)
                .opt("purpose", c.purpose.as_deref())
                .finish(),
        );
    }
    let links: Vec<String> = labels
        .links
        .iter()
        .map(|l| {
            Inline::new()
                .int("link", i64::from(l.link))
                .str("action", &l.action)
                .opt("grade", l.grade.as_deref())
                .finish()
        })
        .collect();
    rows(out, "links", &links);
    let tracking: Vec<String> = labels
        .tracking
        .iter()
        .map(|t| {
            Inline::new()
                .str("carrier", &t.carrier)
                .str("number", &t.number)
                .finish()
        })
        .collect();
    rows(out, "tracking", &tracking);
    let refs: Vec<String> = labels
        .refs
        .iter()
        .map(|r| {
            Inline::new()
                .str("kind", &r.kind)
                .str("value", &r.value)
                .finish()
        })
        .collect();
    rows(out, "refs", &refs);
    let amounts: Vec<String> = labels
        .amounts
        .iter()
        .map(|a| {
            Inline::new()
                .int("minor", a.minor)
                .str("currency", &a.currency)
                .str("role", &a.role)
                .finish()
        })
        .collect();
    rows(out, "amounts", &amounts);
    let dates: Vec<String> = labels
        .dates
        .iter()
        .map(|d| {
            let mut r = Inline::new();
            r.int("year", i64::from(d.year))
                .int("month", i64::from(d.month))
                .int("day", i64::from(d.day));
            if let Some((h, m)) = d.time {
                r.raw("time", &format!("[{h}, {m}]"));
            }
            r.str("role", &d.role).finish()
        })
        .collect();
    rows(out, "dates", &dates);
    if labels.unsubscribe {
        line(out, "unsubscribe", "true");
    }
    if labels.impersonation {
        line(out, "impersonation", "true");
    }
    if let Some(events) = &labels.events {
        if events.is_empty() {
            line(out, "events", "[]");
        }
        let rows_: Vec<String> = events
            .iter()
            .map(|e| {
                Inline::new()
                    .str("kind", &e.kind)
                    .opt("change", e.change.as_deref())
                    .str("source", &e.source)
                    .str("start", &e.start)
                    .opt("end", e.end.as_deref())
                    .str("zone", &e.zone)
                    .str("confidence", &e.confidence)
                    .opt("confirmation", e.confirmation.as_deref())
                    .opt("place", e.place.as_deref())
                    .opt("title", e.title.as_deref())
                    .finish()
            })
            .collect();
        rows(out, "events", &rows_);
    }
    if let Some(w) = &labels.events_withheld {
        line_str(out, "events_withheld", w);
    }
    if let Some(sig) = &labels.signature {
        line(
            out,
            "signature",
            &Inline::new()
                .opt("role", sig.role.as_deref())
                .opt("organization", sig.organization.as_deref())
                .finish(),
        );
    }
}
