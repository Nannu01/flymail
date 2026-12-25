//! Dates and time zones as iCalendar writes them.

use chrono::{
    DateTime, Datelike, Days, Duration, LocalResult, NaiveDate, NaiveDateTime, Offset, TimeZone,
    Utc,
};
use chrono_tz::Tz;
use flymail_core::vobject::{Component, Property};

pub const DAY_MS: i64 = 86_400_000;

/// Time zones by Windows name (Outlook, Exchange), the most common ones.
const WINDOWS: &[(&str, &str)] = &[
    ("W. Europe Standard Time", "Europe/Berlin"),
    ("Central Europe Standard Time", "Europe/Budapest"),
    ("Central European Standard Time", "Europe/Warsaw"),
    ("Romance Standard Time", "Europe/Paris"),
    ("GMT Standard Time", "Europe/London"),
    ("Greenwich Standard Time", "Atlantic/Reykjavik"),
    ("E. Europe Standard Time", "Europe/Chisinau"),
    ("GTB Standard Time", "Europe/Bucharest"),
    ("FLE Standard Time", "Europe/Kiev"),
    ("Turkey Standard Time", "Europe/Istanbul"),
    ("Russian Standard Time", "Europe/Moscow"),
    ("Israel Standard Time", "Asia/Jerusalem"),
    ("Egypt Standard Time", "Africa/Cairo"),
    ("South Africa Standard Time", "Africa/Johannesburg"),
    ("Arabian Standard Time", "Asia/Dubai"),
    ("Arab Standard Time", "Asia/Riyadh"),
    ("India Standard Time", "Asia/Kolkata"),
    ("SE Asia Standard Time", "Asia/Bangkok"),
    ("China Standard Time", "Asia/Shanghai"),
    ("Singapore Standard Time", "Asia/Singapore"),
    ("Tokyo Standard Time", "Asia/Tokyo"),
    ("Korea Standard Time", "Asia/Seoul"),
    ("AUS Eastern Standard Time", "Australia/Sydney"),
    ("New Zealand Standard Time", "Pacific/Auckland"),
    ("E. South America Standard Time", "America/Sao_Paulo"),
    ("Argentina Standard Time", "America/Buenos_Aires"),
    ("Atlantic Standard Time", "America/Halifax"),
    ("Eastern Standard Time", "America/New_York"),
    ("Central Standard Time", "America/Chicago"),
    ("Mountain Standard Time", "America/Denver"),
    ("US Mountain Standard Time", "America/Phoenix"),
    ("Pacific Standard Time", "America/Los_Angeles"),
    ("Alaskan Standard Time", "America/Anchorage"),
    ("Hawaiian Standard Time", "Pacific/Honolulu"),
    ("Coordinated Universal Time", "UTC"),
    ("UTC", "UTC"),
];

/// Zones to try, in order, for a `VTIMEZONE` known only by its offsets.
const BY_OFFSET: &[&str] = &[
    "Europe/Rome",
    "Europe/London",
    "Europe/Athens",
    "Europe/Moscow",
    "America/New_York",
    "America/Chicago",
    "America/Denver",
    "America/Los_Angeles",
    "America/Sao_Paulo",
    "Asia/Kolkata",
    "Asia/Shanghai",
    "Asia/Tokyo",
    "Australia/Sydney",
    "UTC",
];

/// The time zone of this computer: that of times written without one.
#[must_use]
pub fn local_zone() -> Tz {
    iana_time_zone::get_timezone()
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(Tz::UTC)
}

/// A time zone by any name programs use for it.
#[must_use]
pub fn zone(name: &str) -> Option<Tz> {
    let name = name.trim().trim_matches('"');
    if let Ok(tz) = name.parse::<Tz>() {
        return Some(tz);
    }
    if let Some((_, iana)) = WINDOWS.iter().find(|(w, _)| w.eq_ignore_ascii_case(name)) {
        return iana.parse().ok();
    }
    // "/mozilla.org/20050126_1/Europe/Rome", "/citadel.org/…/America/Indiana/Knox".
    let parts: Vec<&str> = name.split('/').collect();
    [3, 2]
        .iter()
        .filter(|n| parts.len() > **n)
        .find_map(|n| parts[parts.len() - n..].join("/").parse().ok())
}

/// The zone a `TZID` stands for in a file that may describe it in a `VTIMEZONE`.
#[must_use]
pub fn zone_in(file: &Component, tzid: &str) -> Option<Tz> {
    zone(tzid).or_else(|| {
        let described = file.children.iter().find(|c| {
            c.name == "VTIMEZONE" && c.get("TZID").is_some_and(|p| p.value.trim() == tzid)
        })?;
        described
            .text("X-LIC-LOCATION")
            .and_then(|n| zone(&n))
            .or_else(|| by_offsets(described))
    })
}

fn by_offsets(vtimezone: &Component) -> Option<Tz> {
    let offset = |kind: &str| {
        let part = vtimezone.children.iter().rfind(|c| c.name == kind)?;
        parse_offset(&part.get("TZOFFSETTO")?.value)
    };
    let standard = offset("STANDARD").or_else(|| offset("DAYLIGHT"))?;
    let daylight = offset("DAYLIGHT").unwrap_or(standard);
    let year = Utc::now().year();
    BY_OFFSET
        .iter()
        .filter_map(|n| n.parse::<Tz>().ok())
        .find(|tz| {
            let at = |month| {
                let noon = NaiveDate::from_ymd_opt(year, month, 1)
                    .and_then(|d| d.and_hms_opt(12, 0, 0))
                    .unwrap_or_default();
                tz.offset_from_utc_datetime(&noon).fix().local_minus_utc()
            };
            let (winter, summer) = (at(1), at(7));
            winter.min(summer) == standard.min(daylight)
                && winter.max(summer) == standard.max(daylight)
        })
}

/// `+0130` in seconds.
fn parse_offset(s: &str) -> Option<i32> {
    let s = s.trim();
    let (sign, digits) = match s.split_at_checked(1)? {
        ("-", d) => (-1, d),
        ("+", d) => (1, d),
        _ => return None,
    };
    let two = |at: usize| digits.get(at..at + 2)?.parse::<i32>().ok();
    Some(sign * (two(0)? * 3600 + two(2)? * 60 + two(4).unwrap_or(0)))
}

/// A wall-clock time in a zone. In the hour skipped by the summer time, the clock moves on; in
/// the repeated one, the first.
#[must_use]
pub fn from_local(tz: Tz, local: NaiveDateTime) -> DateTime<Tz> {
    match tz.from_local_datetime(&local) {
        LocalResult::Single(t) | LocalResult::Ambiguous(t, _) => t,
        LocalResult::None => {
            let before = tz
                .from_local_datetime(&(local - Duration::hours(3)))
                .earliest();
            before.map_or_else(|| tz.from_utc_datetime(&local), |b| b + Duration::hours(3))
        }
    }
}

#[must_use]
pub fn in_zone(ms: i64, tz: Tz) -> DateTime<Tz> {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .unwrap_or_default()
        .with_timezone(&tz)
}

/// Midnight UTC of a date: how all-day events are stored.
#[must_use]
pub fn date_ms(d: NaiveDate) -> i64 {
    d.and_time(chrono::NaiveTime::MIN)
        .and_utc()
        .timestamp_millis()
}

/// A moment read from a file: milliseconds, if it is only a date, and its zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub ms: i64,
    pub date: bool,
    pub zone: Option<Tz>,
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..8)?, "%Y%m%d").ok()
}

/// Reads `20260131`, `20260131T180000Z` or `20260131T180000` (in `tz`).
#[must_use]
pub fn parse_value(value: &str, tz: Option<Tz>) -> Option<Moment> {
    let value = value.trim();
    let date = parse_date(value)?;
    let Some(clock) = value.get(8..).and_then(|v| v.strip_prefix('T')) else {
        return Some(Moment {
            ms: date_ms(date),
            date: true,
            zone: None,
        });
    };
    let two = |at: usize| clock.get(at..at + 2)?.parse::<u32>().ok();
    // Second 60 exists only in theory.
    let local = date.and_hms_opt(two(0)?, two(2)?, two(4).unwrap_or(0).min(59))?;
    let (zone, at) = if clock.ends_with('Z') {
        (None, local.and_utc())
    } else {
        let tz = tz.unwrap_or_else(local_zone);
        (Some(tz), from_local(tz, local).with_timezone(&Utc))
    };
    Some(Moment {
        ms: at.timestamp_millis(),
        date: false,
        zone,
    })
}

/// Every moment of a property (`DTSTART`, `EXDATE`… may have more than one).
#[must_use]
pub fn moments(p: &Property, file: &Component) -> Vec<Moment> {
    let tz = p.param("TZID").and_then(|t| zone_in(file, t));
    p.value
        .split(',')
        // A period: only its start.
        .filter_map(|v| parse_value(v.split('/').next()?, tz))
        .collect()
}

/// `20260131T170000Z`
#[must_use]
pub fn utc_stamp(ms: i64) -> String {
    in_zone(ms, Tz::UTC).format("%Y%m%dT%H%M%SZ").to_string()
}

/// `20260131`
#[must_use]
pub fn date_stamp(ms: i64) -> String {
    in_zone(ms, Tz::UTC).format("%Y%m%d").to_string()
}

/// A date property written the way the event it belongs to writes its own.
#[must_use]
pub fn property(name: &str, ms: i64, all_day: bool, tz: Option<Tz>) -> Property {
    if all_day {
        return Property::new(name, date_stamp(ms)).with("VALUE", "DATE");
    }
    match tz.filter(|t| *t != Tz::UTC) {
        Some(tz) => Property::new(name, in_zone(ms, tz).format("%Y%m%dT%H%M%S").to_string())
            .with("TZID", tz.name()),
        None => Property::new(name, utc_stamp(ms)),
    }
}

/// `PT15M`, `-P1DT2H`, `P2W` in milliseconds.
#[must_use]
pub fn parse_duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let mut total = 0_i64;
    let mut number = String::new();
    for c in rest.strip_prefix('P')?.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        if c == 'T' {
            continue;
        }
        let n: i64 = number.parse().ok()?;
        number.clear();
        let unit = match c {
            'W' => 7 * DAY_MS,
            'D' => DAY_MS,
            'H' => 3_600_000,
            'M' => 60_000,
            'S' => 1000,
            _ => return None,
        };
        total = total.checked_add(n.checked_mul(unit)?)?;
    }
    Some(sign * total)
}

/// The rules of a zone in the year of an event, for the programs that do not know its name.
#[must_use]
pub fn vtimezone(tz: Tz, year: i32) -> Component {
    let mut out = Component::new("VTIMEZONE");
    out.props.push(Property::new("TZID", tz.name()));
    let offset = |t: DateTime<Utc>| {
        tz.offset_from_utc_datetime(&t.naive_utc())
            .fix()
            .local_minus_utc()
    };
    let write = |s: i32| {
        let (sign, s) = if s < 0 { ('-', -s) } else { ('+', s) };
        format!("{sign}{:02}{:02}", s / 3600, s % 3600 / 60)
    };
    let start = date_ms(NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or_default());
    let mut at = DateTime::<Utc>::from_timestamp_millis(start).unwrap_or_default();
    let first = offset(at);
    let mut changes = Vec::new();
    for _ in 0..(366 * 24) {
        let next = at + Duration::hours(1);
        if offset(next) != offset(at) {
            changes.push((next, offset(at), offset(next)));
        }
        at = next;
    }
    // A zone that changed its rules once, or never: what holds is the offset at the end.
    if changes.len() != 2 {
        let mut part = Component::new("STANDARD");
        let now = changes.last().map_or(first, |c| c.2);
        part.props = vec![
            Property::new("DTSTART", "19700101T000000"),
            Property::new("TZOFFSETFROM", write(now)),
            Property::new("TZOFFSETTO", write(now)),
        ];
        out.children.push(part);
        return out;
    }
    for (when, from, to) in changes {
        let mut part = Component::new(if to > from { "DAYLIGHT" } else { "STANDARD" });
        // The clock just before it moves.
        let local = when.naive_utc() + Duration::seconds(i64::from(from));
        let date = local.date();
        let last = (date + Days::new(7)).month() != date.month();
        let nth = if last {
            -1
        } else {
            i64::from((date.day() - 1) / 7 + 1)
        };
        let day = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]
            [date.weekday().num_days_from_monday() as usize];
        part.props = vec![
            Property::new("DTSTART", local.format("%Y%m%dT%H%M%S").to_string()),
            Property::new("TZOFFSETFROM", write(from)),
            Property::new("TZOFFSETTO", write(to)),
            Property::new(
                "RRULE",
                format!("FREQ=YEARLY;BYMONTH={};BYDAY={nth}{day}", date.month()),
            ),
        ];
        out.children.push(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_zones_by_many_names() {
        assert_eq!(zone("Europe/Rome"), Some(Tz::Europe__Rome));
        assert_eq!(zone("W. Europe Standard Time"), Some(Tz::Europe__Berlin));
        assert_eq!(
            zone("/mozilla.org/20050126_1/Europe/Rome"),
            Some(Tz::Europe__Rome)
        );
        assert_eq!(
            zone("/citadel.org/1/America/Indiana/Knox"),
            Some(Tz::America__Indiana__Knox)
        );
        assert_eq!(zone("La mia zona"), None);
        let file = &Component::parse(
            "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:Personale\nBEGIN:STANDARD\n\
             TZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nEND:STANDARD\nBEGIN:DAYLIGHT\n\
             TZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nEND:DAYLIGHT\nEND:VTIMEZONE\nEND:VCALENDAR",
        )[0];
        assert_eq!(zone_in(file, "Personale"), Some(Tz::Europe__Rome));
    }

    #[test]
    fn new_york_and_rome_agree() {
        let six = parse_value("20260115T180000", Some(Tz::America__New_York)).unwrap();
        assert_eq!(
            in_zone(six.ms, Tz::Europe__Rome)
                .format("%d %H:%M")
                .to_string(),
            "16 00:00"
        );
        // The hour that does not exist on the last Sunday of March.
        let gap = parse_value("20260329T023000", Some(Tz::Europe__Rome)).unwrap();
        assert_eq!(utc_stamp(gap.ms), "20260329T013000Z");
    }

    #[test]
    fn reads_durations() {
        assert_eq!(parse_duration("-PT15M"), Some(-900_000));
        assert_eq!(parse_duration("P1DT2H"), Some(DAY_MS + 7_200_000));
        assert_eq!(parse_duration("P2W"), Some(14 * DAY_MS));
        assert_eq!(parse_duration("15M"), None);
    }

    #[test]
    fn describes_its_zones() {
        let text = vtimezone(Tz::Europe__Rome, 2026).to_string();
        assert!(text.contains("DTSTART:20260329T020000"), "{text}");
        assert!(text.contains("RRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU"));
        let ny = vtimezone(Tz::America__New_York, 2026).to_string();
        assert!(ny.contains("BYMONTH=3;BYDAY=2SU"), "{ny}");
        assert_eq!(vtimezone(Tz::Asia__Tokyo, 2026).children.len(), 1);
    }
}
