use serde::{Deserialize, Serialize};

/// Earliest year of a [`When`].
pub const MIN_YEAR: u16 = 1970;
/// Latest year of a [`When`].
pub const MAX_YEAR: u16 = 2200;
/// The first second of [`MIN_YEAR`] as Unix seconds.
pub const MIN_INSTANT: i64 = 0;
/// The last second of [`MAX_YEAR`] as Unix seconds.
pub const MAX_INSTANT: i64 = 7_289_654_399;
/// Most reservation facts.
pub const MAX_RESERVATIONS: usize = 8;
/// Most bytes of a time zone identifier.
pub const MAX_ZONE_BYTES: usize = 64;
/// Most bytes of a calendar `UID`.
pub const MAX_UID_BYTES: usize = 255;

/// A point or day in time, as `rinse-mail` reads it from iCalendar or schema.org.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// An instant from a time with `Z` or a UTC offset: Unix seconds within [`MIN_INSTANT`] and
    /// [`MAX_INSTANT`].
    Instant(i64),
    /// A wall-clock time; its zone, if any, is given beside it.
    Local(LocalDateTime),
    /// A whole day.
    Date(CalendarDate),
}

/// A day of the proleptic Gregorian calendar between [`MIN_YEAR`] and [`MAX_YEAR`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CalendarDate {
    /// The year.
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// 1 to the length of the month.
    pub day: u8,
}

/// A wall-clock time on a day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LocalDateTime {
    /// The day.
    pub date: CalendarDate,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 59.
    pub second: u8,
}

impl CalendarDate {
    /// Whether the date exists and lies between [`MIN_YEAR`] and [`MAX_YEAR`].
    pub fn is_valid(&self) -> bool {
        (MIN_YEAR..=MAX_YEAR).contains(&self.year)
            && (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
    }

    /// Days since 1970-01-01 in the proleptic Gregorian calendar; meaningful for a valid date.
    pub fn unix_days(&self) -> i64 {
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `days` days after 1970-01-01; inverse of [`CalendarDate::unix_days`]. `None`
    /// outside [`MIN_YEAR`] to [`MAX_YEAR`].
    pub fn from_unix_days(days: i64) -> Option<Self> {
        let z = days.checked_add(719_468)?;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        let date = Self {
            year: u16::try_from(year).ok()?,
            month: u8::try_from(month).ok()?,
            day: u8::try_from(day).ok()?,
        };
        date.is_valid().then_some(date)
    }
}

impl LocalDateTime {
    /// Whether the date is valid and the hour, minute and second are in range.
    pub fn is_valid(&self) -> bool {
        self.date.is_valid() && self.hour < 24 && self.minute < 60 && self.second < 60
    }

    /// Seconds since 1970-01-01T00:00:00 of this wall-clock time read as UTC.
    pub fn naive_seconds(&self) -> i64 {
        self.date.unix_days() * 86_400
            + i64::from(self.hour) * 3_600
            + i64::from(self.minute) * 60
            + i64::from(self.second)
    }

    /// The UTC wall-clock time of an instant within [`MIN_INSTANT`] and [`MAX_INSTANT`].
    pub fn from_instant(t: i64) -> Option<Self> {
        if !(MIN_INSTANT..=MAX_INSTANT).contains(&t) {
            return None;
        }
        let date = CalendarDate::from_unix_days(t.div_euclid(86_400))?;
        let s = t.rem_euclid(86_400);
        Some(Self {
            date,
            hour: u8::try_from(s / 3_600).ok()?,
            minute: u8::try_from(s % 3_600 / 60).ok()?,
            second: u8::try_from(s % 60).ok()?,
        })
    }
}

impl When {
    /// Whether every part is in range.
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Instant(t) => (MIN_INSTANT..=MAX_INSTANT).contains(t),
            Self::Local(l) => l.is_valid(),
            Self::Date(d) => d.is_valid(),
        }
    }
}

/// The number of days of a month; 0 for a month outside 1 to 12.
pub fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

/// The `METHOD` of an iCalendar object (RFC 5546).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarMethod {
    /// `REQUEST`: an invitation or an update.
    Request,
    /// `REPLY`: an attendee's answer.
    Reply,
    /// `CANCEL`.
    Cancel,
    /// `PUBLISH`, or no `METHOD`.
    Publish,
    /// `ADD`.
    Add,
    /// `REFRESH`.
    Refresh,
    /// `COUNTER`.
    Counter,
    /// `DECLINECOUNTER`.
    DeclineCounter,
    /// Anything else.
    Other,
}

/// The `STATUS` of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventStatus {
    /// `TENTATIVE`.
    Tentative,
    /// `CONFIRMED`.
    Confirmed,
    /// `CANCELLED`.
    Cancelled,
}

/// The organizer of an invitation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organizer {
    /// The `mailto:` address without the scheme, lowercase domain.
    pub address: String,
    /// The `CN` parameter: shown, never evidence.
    pub name: Option<String>,
}

/// The first `VEVENT` of the first `text/calendar` part, as `rinse-mail`'s `InvitationFacts`
/// carries it. Nothing here is verified: anyone can write any organizer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    /// `METHOD`.
    pub method: CalendarMethod,
    /// `UID`: printable ASCII, at most [`MAX_UID_BYTES`].
    pub uid: Option<String>,
    /// `SEQUENCE`.
    pub sequence: Option<u32>,
    /// `SUMMARY`: one line.
    pub summary: Option<String>,
    /// `ORGANIZER`.
    pub organizer: Option<Organizer>,
    /// `DTSTART`.
    pub start: Option<When>,
    /// `DTEND`.
    pub end: Option<When>,
    /// The `TZID` of `DTSTART` when it is a [`When::Local`] time.
    pub time_zone: Option<String>,
    /// The `TZID` of `DTEND` when it is a [`When::Local`] time and differs from
    /// [`Invitation::time_zone`]; `None` means the same zone as the start.
    #[serde(default)]
    pub end_time_zone: Option<String>,
    /// `LOCATION`: one line.
    pub location: Option<String>,
    /// `STATUS`.
    pub status: Option<EventStatus>,
    /// The number of `ATTENDEE` properties.
    pub attendees: u16,
    /// The calendar part sits below an inline-forward marker or in a forwarded message.
    #[serde(default)]
    pub below_forward: bool,
}

/// The status of a reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReservationStatus {
    /// `ReservationConfirmed`.
    Confirmed,
    /// `ReservationCancelled`.
    Cancelled,
    /// `ReservationPending`.
    Pending,
    /// `ReservationHold`.
    Hold,
}

/// A reservation with its times and places, as `rinse-mail`'s schema.org `Reservation` carries
/// it. Text fields are display text the sender chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReservationFact {
    /// The kind.
    pub kind: crate::ReservationKind,
    /// `reservationStatus`.
    pub status: Option<ReservationStatus>,
    /// `reservationNumber`: one line, at most
    /// [`MAX_IDENTIFIER_CHARS`](crate::MAX_IDENTIFIER_CHARS).
    pub reference: Option<String>,
    /// What is reserved: the event, hotel or restaurant name, or the flight, train or bus number.
    pub name: Option<String>,
    /// The company: airline, operator, rental brand, hotel chain.
    pub provider: Option<String>,
    /// Departure, check-in, pickup or start.
    pub start: Option<When>,
    /// Arrival, check-out, drop-off or end.
    pub end: Option<When>,
    /// The zone of a [`When::Local`] start, an IANA name or another identifier.
    pub time_zone: Option<String>,
    /// The zone of a [`When::Local`] end when it differs from the start's (a flight across
    /// zones); `None` means the same zone as the start.
    #[serde(default)]
    pub end_time_zone: Option<String>,
    /// Departure airport, station, stop, pickup place, hotel or venue.
    pub from: Option<String>,
    /// Arrival airport, station, stop or drop-off place.
    pub to: Option<String>,
    /// The item sits below an inline-forward marker.
    #[serde(default)]
    pub below_forward: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn known_days() {
        let d = CalendarDate {
            year: 2027,
            month: 3,
            day: 14,
        };
        assert_eq!(d.unix_days(), 20_891);
        assert_eq!(CalendarDate::from_unix_days(20_891), Some(d));
        assert_eq!(
            LocalDateTime::from_instant(MAX_INSTANT).map(|l| (l.date.year, l.hour, l.second)),
            Some((2200, 23, 59))
        );
        assert!(LocalDateTime::from_instant(-1).is_none());
        assert!(
            !CalendarDate {
                year: 2027,
                month: 2,
                day: 29
            }
            .is_valid()
        );
        assert!(
            CalendarDate {
                year: 2028,
                month: 2,
                day: 29
            }
            .is_valid()
        );
    }

    proptest! {
        #[test]
        fn instants_round_trip(t in MIN_INSTANT..=MAX_INSTANT) {
            let l = LocalDateTime::from_instant(t).unwrap();
            prop_assert!(l.is_valid());
            prop_assert_eq!(l.naive_seconds(), t);
        }

        #[test]
        fn from_unix_days_never_panics(d in any::<i64>()) {
            if let Some(date) = CalendarDate::from_unix_days(d) {
                prop_assert_eq!(date.unix_days(), d);
            }
        }
    }
}
