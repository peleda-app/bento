use bento_input::{CalendarDate, LocalDateTime, When};

use crate::{ClockTime, EventTime, Zone};

const UTC_IDS: [&str; 9] = [
    "UTC",
    "Etc/UTC",
    "GMT",
    "Etc/GMT",
    "Z",
    "Zulu",
    "Etc/Zulu",
    "Universal",
    "Etc/Universal",
];

pub(crate) fn named(id: &str) -> Zone {
    if UTC_IDS.iter().any(|u| u.eq_ignore_ascii_case(id)) {
        Zone::Utc
    } else {
        Zone::Named { id: id.to_string() }
    }
}

pub(crate) fn is_iana_shaped(id: &str) -> bool {
    id.contains('/') && !id.contains(' ') && !id.starts_with('/') && !id.ends_with('/')
}

pub(crate) fn clock(l: &LocalDateTime) -> ClockTime {
    ClockTime {
        hour: l.hour,
        minute: l.minute,
    }
}

pub(crate) fn from_when(when: When, zone: Option<&str>) -> EventTime {
    match when {
        When::Instant(t) => {
            let l = LocalDateTime::from_instant(t).unwrap_or(LocalDateTime {
                date: CalendarDate {
                    year: 1970,
                    month: 1,
                    day: 1,
                },
                hour: 0,
                minute: 0,
                second: 0,
            });
            EventTime {
                date: l.date,
                time: Some(clock(&l)),
                zone: Zone::Utc,
                utc: Some(t),
            }
        }
        When::Local(l) => {
            let zone = zone.map_or(Zone::Floating, named);
            let utc = (zone == Zone::Utc).then(|| l.naive_seconds());
            EventTime {
                date: l.date,
                time: Some(clock(&l)),
                zone,
                utc,
            }
        }
        When::Date(d) => EventTime {
            date: d,
            time: None,
            zone: Zone::AllDay,
            utc: None,
        },
    }
}

pub(crate) fn local(date: CalendarDate, time: Option<ClockTime>, zone: Zone) -> EventTime {
    let naive = naive(date, time);
    let utc = match (&zone, time) {
        (Zone::Utc, Some(_)) => Some(naive),
        (Zone::Offset { minutes }, Some(_)) => Some(naive - i64::from(*minutes) * 60),
        _ => None,
    };
    let zone = if time.is_none() { Zone::AllDay } else { zone };
    EventTime {
        date,
        time,
        zone,
        utc,
    }
}

pub(crate) fn naive(date: CalendarDate, time: Option<ClockTime>) -> i64 {
    let t = time.map_or(0, |c| i64::from(c.hour) * 3_600 + i64::from(c.minute) * 60);
    date.unix_days() * 86_400 + t
}

/// Seconds from `a` to `b` when both are in zones that can be compared without a zone database.
pub(crate) fn between(a: &EventTime, b: &EventTime) -> Option<i64> {
    if let (Some(x), Some(y)) = (a.utc, b.utc) {
        return Some(y - x);
    }
    let same = match (&a.zone, &b.zone) {
        (Zone::AllDay, Zone::AllDay) | (Zone::Floating, Zone::Floating) => true,
        (Zone::Named { id: x }, Zone::Named { id: y }) => x == y,
        (Zone::Abbreviation { abbr: x }, Zone::Abbreviation { abbr: y }) => x == y,
        _ => false,
    };
    same.then(|| naive(b.date, b.time) - naive(a.date, a.time))
}

/// The latest Unix second the event can start at, whatever its zone resolves to.
pub(crate) fn latest_start(t: &EventTime) -> i64 {
    t.utc.unwrap_or_else(|| {
        let day = if t.time.is_none() { 86_400 } else { 0 };
        naive(t.date, t.time) + day + 14 * 3_600
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: u16, month: u8, day: u8) -> CalendarDate {
        CalendarDate { year, month, day }
    }

    #[test]
    fn utc_ids_become_utc_and_others_stay_named() {
        assert_eq!(named("Etc/UTC"), Zone::Utc);
        assert_eq!(named("gmt"), Zone::Utc);
        assert_eq!(
            named("Europe/Berlin"),
            Zone::Named {
                id: "Europe/Berlin".into()
            }
        );
        assert!(is_iana_shaped("America/Argentina/Buenos_Aires"));
        assert!(!is_iana_shaped("W. Europe Standard Time"));
    }

    #[test]
    fn offsets_fix_the_instant() {
        let t = local(
            date(2027, 3, 14),
            Some(ClockTime {
                hour: 10,
                minute: 0,
            }),
            Zone::Offset { minutes: 180 },
        );
        assert_eq!(t.utc, Some(20_891 * 86_400 + 7 * 3_600));
        let d = local(date(2027, 3, 14), None, Zone::Offset { minutes: 180 });
        assert_eq!(d.zone, Zone::AllDay);
        assert_eq!(d.utc, None);
    }

    #[test]
    fn only_comparable_zones_compare() {
        let ten = Some(ClockTime {
            hour: 10,
            minute: 0,
        });
        let berlin = Zone::Named {
            id: "Europe/Berlin".into(),
        };
        let a = local(date(2027, 3, 14), ten, berlin.clone());
        let b = local(date(2027, 3, 15), ten, berlin);
        assert_eq!(between(&a, &b), Some(86_400));
        let c = local(date(2027, 3, 15), ten, Zone::Utc);
        assert_eq!(between(&a, &c), None);
        let d = local(date(2027, 3, 15), ten, Zone::Floating);
        assert_eq!(between(&a, &d), None);
    }
}
