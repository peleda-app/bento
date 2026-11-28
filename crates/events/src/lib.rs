//! Event proposals from mail (id `events`).
//!
//! A [`Planner`] turns one verified [`MessageInput`] and its [`Analysis`] into at most
//! [`MAX_PROPOSALS`] [`EventProposal`]s: from the first event of a calendar part
//! ([`Invitation`](bento_input::Invitation), iTIP read by `rinse-mail`), from typed reservations
//! ([`ReservationFact`](bento_input::ReservationFact), schema.org read by `rinse-mail`) and from
//! the plain text of travel, event, appointment and personal mail. A proposal is only ever a
//! suggestion: the host shows it and the person accepts, edits or dismisses it; nothing here
//! writes to a calendar, and no proposal is ever marked accepted.
//!
//! The trust gate comes first ([`Withheld`]): a message that fails `verify`, an analysis that was
//! refused, a sender that is not DMARC-aligned, a `Suspicious` spam bucket or any impersonation
//! the brands table finds gives no proposal at all. Times keep their zone as written; a zone name
//! is never resolved here (no zone database, no clock), so the host resolves [`Zone::Named`]
//! with its own database at display time.
//!
//! Library crate: no I/O, no clock, no randomness, no global mutable state, no unsafe code.
//! Equal input, analysis, context and tables give equal proposals in equal order.

mod data;
mod plan;
mod text;
mod time;

use std::sync::Arc;

use bento_brands::Brands;
use bento_input::{CalendarDate, MessageInput};
use bento_run::Analysis;
use serde::{Deserialize, Serialize};

pub use bento_extract::Confidence;
pub use text::{ClockTime, parse_clock, parse_zone};

/// The planner's stable id.
pub const ID: &str = "events";
/// The algorithm number, the first part of [`Planner::version`]; raised whenever a rule changes
/// the output for some input.
pub const ALGORITHM: u32 = 1;
/// Most proposals per message.
pub const MAX_PROPOSALS: usize = 8;
/// Most characters of a title.
pub const MAX_TITLE_CHARS: usize = 200;
/// Most characters of a place.
pub const MAX_PLACE_CHARS: usize = 200;
/// Most bytes of the host's message id in [`Context::message`].
pub const MAX_MESSAGE_ID_BYTES: usize = 128;
/// Longest timed event, in seconds, before it is flagged [`Warning::LongDuration`]: two days.
pub const MAX_TIMED_SECS: i64 = 2 * 86_400;
/// Longest stay, in nights, before a lodging proposal is flagged [`Warning::LongDuration`].
pub const MAX_STAY_NIGHTS: i64 = 60;
/// Longest all-day event, in days, before it is flagged [`Warning::LongDuration`].
pub const MAX_ALL_DAY_DAYS: i64 = 31;
/// Most characters of one line the plain-text reader looks at.
pub const MAX_LINE_CHARS: usize = 400;
/// Most lines the plain-text reader looks at per message.
pub const MAX_LINES: usize = 400;

/// Why a [`Planner`] could not be built. Names the broken rule, never content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EventsError {
    /// The phrase table broke a rule.
    #[error("events table: {0}")]
    Data(&'static str),
}

/// What the host knows about the message beyond its content.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    /// The host's id of the message, copied into every proposal as its source; 1 to
    /// [`MAX_MESSAGE_ID_BYTES`] bytes of printable ASCII, otherwise every proposal is withheld.
    pub message: String,
    /// When the message arrived, Unix seconds; used only to flag proposals in the past.
    pub received: Option<i64>,
}

/// What [`Planner::propose`] returns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposals {
    /// The [`Planner::version`] that produced it.
    pub planner: String,
    /// Proposals, best source first ([`Source`] order), then start, at most [`MAX_PROPOSALS`];
    /// always empty when [`Proposals::withheld`] is set.
    pub proposals: Vec<EventProposal>,
    /// Set when the trust gate refused the message: no proposal at all.
    pub withheld: Option<Withheld>,
}

/// Why the trust gate gave no proposals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Withheld {
    /// [`Context::message`] is empty, too long or not printable ASCII.
    Context,
    /// The input failed [`bento_input::verify`].
    Input,
    /// The analysis was refused, or was made for another input.
    Analysis,
    /// The sender is not aligned: `Relayed`, `Unverified` or `Unknown`, or the aligned domain is
    /// not the `From` domain's.
    Untrusted,
    /// Pellet's verdict is `Suspicious`.
    Spam,
    /// The brands table found impersonation: a brand claimed by a sender outside its domains, or a
    /// lookalike sender or reply-to domain.
    Impersonation,
}

impl Withheld {
    /// The stable snake-case name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Context => "context",
            Self::Input => "input",
            Self::Analysis => "analysis",
            Self::Untrusted => "untrusted",
            Self::Spam => "spam",
            Self::Impersonation => "impersonation",
        }
    }
}

/// One proposed calendar change. Every text field is display text from the message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventProposal {
    /// What kind of event.
    pub kind: EventKind,
    /// What the proposal would do to the person's calendar.
    pub change: Change,
    /// One line, at most [`MAX_TITLE_CHARS`] characters, never empty: the invitation's summary,
    /// the reservation's name or provider, a labelled title line or the subject without reply
    /// and invitation prefixes, in that order.
    pub title: String,
    /// The start (departure, check-in, pickup).
    pub start: EventTime,
    /// The end (arrival, check-out, drop-off), when known and not before the start.
    pub end: Option<EventTime>,
    /// Where: the location, venue, hotel or departure place; one line, at most
    /// [`MAX_PLACE_CHARS`] characters.
    pub place: Option<String>,
    /// The arrival place of a trip.
    pub destination: Option<String>,
    /// The confirmation code: the reservation number, else a booking reference the analysis
    /// found in the message's own text.
    pub confirmation: Option<String>,
    /// The company: airline, hotel, operator.
    pub provider: Option<String>,
    /// The invitation's `UID`, which ties updates and cancellations to the same event.
    pub uid: Option<String>,
    /// The invitation's `SEQUENCE`.
    pub sequence: Option<u32>,
    /// The invitation's organizer address, as written; never evidence of who sent it.
    pub organizer: Option<String>,
    /// Where the proposal came from.
    pub source: Source,
    /// The host's message id from [`Context::message`].
    pub message: String,
    /// How sure the planner is: `Certain` only for an invitation or reservation from the sender's
    /// own aligned domain with nothing flagged; `Possible` whenever a [`Warning`] lowers it;
    /// plain text never above `Likely`.
    pub confidence: Confidence,
    /// Names of the rules that fired, in a fixed order, each at most once.
    pub evidence: Vec<String>,
    /// What the host should show next to the proposal, in [`Warning`] order, each at most once.
    pub warnings: Vec<Warning>,
    /// 16 lowercase hex characters identifying the event across messages: from the `UID` for an
    /// invitation, else from the kind, confirmation code and start. Updates and cancellations of
    /// one invitation share it.
    pub key: String,
}

/// The kind of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    /// A meeting or other invitation.
    Meeting,
    /// A flight.
    Flight,
    /// A hotel or other stay.
    Lodging,
    /// A train trip.
    Train,
    /// A bus trip.
    Bus,
    /// A rental car.
    RentalCar,
    /// A taxi or ride.
    Taxi,
    /// A ticketed event.
    Event,
    /// A table at a restaurant.
    Restaurant,
    /// An appointment (doctor, service).
    Appointment,
}

/// What a proposal would do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// Add a new event.
    Add,
    /// Update the event with the same [`EventProposal::key`] (an invitation with `SEQUENCE` above
    /// 0).
    Update,
    /// Remove the event with the same [`EventProposal::key`].
    Cancel,
}

/// Where a proposal came from, best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// The calendar part's event.
    Invitation,
    /// A typed reservation.
    Reservation,
    /// The message's own plain text.
    Text,
}

/// A start or end as the message wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventTime {
    /// The local day.
    pub date: CalendarDate,
    /// The local hour and minute; `None` for a whole day.
    pub time: Option<ClockTime>,
    /// The zone of `date` and `time`.
    pub zone: Zone,
    /// Unix seconds, when the zone fixes them (`Utc`, `Offset`); `None` otherwise.
    pub utc: Option<i64>,
}

/// The zone of an [`EventTime`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum Zone {
    /// UTC.
    Utc,
    /// A fixed offset from UTC, at most ±14:00.
    Offset {
        /// Minutes east of UTC.
        minutes: i16,
    },
    /// A zone identifier from the calendar data (`Europe/Berlin`, or a Windows name). The host
    /// resolves it, including daylight-saving gaps and overlaps, with its own zone database.
    Named {
        /// The identifier as given.
        id: String,
    },
    /// An abbreviation written in text (`CET`, `MSK`, `IST`): ambiguous, shown as written.
    Abbreviation {
        /// The abbreviation.
        abbr: String,
    },
    /// No zone: the person's own wall-clock time.
    Floating,
    /// A whole day.
    AllDay,
}

/// What the host should show next to a proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Warning {
    /// The invitation's organizer is outside the sender's aligned domain.
    OrganizerNotSender,
    /// The calendar part or reservation was forwarded.
    Forwarded,
    /// The message is bulk mail (marketing, newsletter, list).
    Bulk,
    /// A time without a zone.
    FloatingTime,
    /// A zone written as an abbreviation.
    ZoneAbbreviation,
    /// A named zone that is not an IANA identifier (`Area/Location`, `UTC`).
    ZoneNotIana,
    /// Start and end are in zones that cannot be compared here.
    MixedZones,
    /// The end was before the start and was dropped.
    EndBeforeStart,
    /// Longer than [`MAX_TIMED_SECS`], [`MAX_STAY_NIGHTS`] or [`MAX_ALL_DAY_DAYS`].
    LongDuration,
    /// The start lies more than a day before [`Context::received`].
    InPast,
    /// The invitation or reservation is tentative, pending or on hold.
    Tentative,
}

impl Warning {
    /// The stable snake-case name.
    pub fn name(self) -> &'static str {
        match self {
            Self::OrganizerNotSender => "organizer_not_sender",
            Self::Forwarded => "forwarded",
            Self::Bulk => "bulk",
            Self::FloatingTime => "floating_time",
            Self::ZoneAbbreviation => "zone_abbreviation",
            Self::ZoneNotIana => "zone_not_iana",
            Self::MixedZones => "mixed_zones",
            Self::EndBeforeStart => "end_before_start",
            Self::LongDuration => "long_duration",
            Self::InPast => "in_past",
            Self::Tentative => "tentative",
        }
    }
}

/// Turns messages into event proposals.
#[derive(Debug, Clone)]
pub struct Planner {
    data: Arc<data::Data>,
    brands: Arc<Brands>,
    version: String,
}

impl Planner {
    /// The planner with the embedded phrase table and the empty brands table. Fails only if the
    /// embedded table broke a rule.
    pub fn new() -> Result<Self, EventsError> {
        let data = data::embedded()?;
        Ok(Self::build(data, Arc::new(Brands::empty())))
    }

    /// The same planner with a brands table, so impersonation withholds proposals and a
    /// lookalike organizer drops an invitation. Hosts pass the brands table their analyzer
    /// uses.
    #[must_use]
    pub fn with_brands(self, brands: Arc<Brands>) -> Self {
        Self::build(self.data, brands)
    }

    fn build(data: Arc<data::Data>, brands: Arc<Brands>) -> Self {
        let version = format!("{ALGORITHM}+{}+{}", data.hash, brands.version());
        Self {
            data,
            brands,
            version,
        }
    }

    /// `<ALGORITHM>+<first 12 hex characters of BLAKE3(events.toml)>+<brands version>`; changes
    /// whenever the output may change for some input.
    pub fn version(&self) -> String {
        self.version.clone()
    }

    /// The proposals for one message. `analysis` must be the host's
    /// [`Analyzer::analyze`](bento_run::Analyzer::analyze) of the same `input`; a refused
    /// analysis withholds everything. Never panics; linear in the input size.
    pub fn propose(
        &self,
        context: &Context,
        input: &MessageInput,
        analysis: &Analysis,
    ) -> Proposals {
        let (proposals, withheld) = match plan::run(self, context, input, analysis) {
            Ok(p) => (p, None),
            Err(w) => (Vec::new(), Some(w)),
        };
        Proposals {
            planner: self.version(),
            proposals,
            withheld,
        }
    }
}

#[cfg(test)]
mod tests;
