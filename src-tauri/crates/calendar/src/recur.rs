//! Repeating events: when they take place, and how their rules change when they are edited.

use std::collections::BTreeSet;

use chrono::{Datelike, Duration};
use chrono_tz::Tz;
use flymail_core::pim::When;
use flymail_core::vobject::{Component, Property};
use rrule::{RRule, RRuleSet, Unvalidated};

use crate::time::{self, DAY_MS, date_stamp, in_zone, utc_stamp};

/// More occurrences than any view shows.
const LIMIT: u16 = 2000;
const WEEKDAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

fn zone_of(when: &When) -> Tz {
    if when.all_day {
        return Tz::UTC;
    }
    when.time_zone
        .as_deref()
        .and_then(time::zone)
        .unwrap_or(Tz::UTC)
}

/// The properties written in recurrence lines.
fn properties(lines: &[String]) -> Vec<Property> {
    let text = format!("BEGIN:X\n{}\nEND:X", lines.join("\n"));
    Component::parse(&text)
        .into_iter()
        .next()
        .map(|c| c.props)
        .unwrap_or_default()
}

/// The parts of a rule, in order, names in upper case.
fn parts(rule: &str) -> Vec<(String, String)> {
    rule.split(';')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim().to_uppercase(), v.trim().to_owned()))
        .collect()
}

fn part<'a>(rule: &'a [(String, String)], name: &str) -> Option<&'a str> {
    rule.iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

fn join(rule: &[(String, String)]) -> String {
    rule.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// `UNTIL` as a moment in UTC, the only form the rules of RFC 5545 allow for timed events; many
/// programs write a date, or a local time.
fn until_ms(value: &str, when: &When) -> Option<i64> {
    let m = time::parse_value(value, Some(zone_of(when)))?;
    if when.all_day {
        return Some(m.ms - m.ms.rem_euclid(DAY_MS));
    }
    if !m.date {
        return Some(m.ms);
    }
    // The whole of that day, on the event's own clock.
    let end = in_zone(m.ms, Tz::UTC).naive_utc() + Duration::seconds(86_399);
    Some(time::from_local(zone_of(when), end).timestamp_millis())
}

/// The starts of the occurrences that touch `[from, to)`, without those moved or cancelled one
/// by one, which are events of their own.
#[must_use]
pub fn occurrences(when: &When, lines: &[String], from: i64, to: i64) -> Vec<i64> {
    let length = (when.end - when.start).max(0);
    // One that began before the window may still be going on.
    let low = from.saturating_sub(length);
    let touches = |s: i64| s < to && (s + length > from || (length == 0 && s >= from));
    let mut found = BTreeSet::new();
    let mut without = BTreeSet::new();
    // Even when it does not match its own rule, the first is there.
    found.insert(when.start);
    let tz = zone_of(when);
    let file = Component::new("X");
    for p in properties(lines) {
        match p.name.as_str() {
            "RRULE" => found.extend(expand(when, &p.value, low, to)),
            "RDATE" | "EXDATE" => {
                let mut p = p;
                if p.param("TZID").is_none() && !when.all_day {
                    p.set_param("TZID", Some(tz.name()));
                }
                for m in time::moments(&p, &file) {
                    // A date takes away that day's occurrence, whatever its time.
                    let ms = if m.date && !when.all_day {
                        let clock = in_zone(when.start, tz).time();
                        let day = in_zone(m.ms, Tz::UTC).date_naive();
                        time::from_local(tz, day.and_time(clock)).timestamp_millis()
                    } else {
                        m.ms
                    };
                    if p.name == "RDATE" {
                        found.insert(ms);
                    } else {
                        without.insert(ms);
                    }
                }
            }
            _ => {}
        }
    }
    found
        .into_iter()
        .filter(|s| touches(*s) && !without.contains(s))
        .collect()
}

fn expand(when: &When, rule: &str, low: i64, to: i64) -> Vec<i64> {
    let mut rule = parts(rule);
    if let Some(u) = rule.iter_mut().find(|(k, _)| k == "UNTIL") {
        let Some(ms) = until_ms(&u.1, when) else {
            return Vec::new();
        };
        if ms < low {
            return Vec::new();
        }
        u.1 = utc_stamp(ms);
    }
    let tz = zone_of(when);
    let start = skip_ahead(when, &rule, low, tz);
    let Ok(parsed) = join(&rule).parse::<RRule<Unvalidated>>() else {
        return Vec::new();
    };
    let Ok(valid) = parsed.validate(start.with_timezone(&rrule::Tz::from(tz))) else {
        return Vec::new();
    };
    let at = |ms: i64| in_zone(ms, Tz::UTC).with_timezone(&rrule::Tz::UTC);
    RRuleSet::new(start.with_timezone(&rrule::Tz::from(tz)))
        .rrule(valid)
        .after(at(low))
        .before(at(to))
        .all(LIMIT)
        .dates
        .into_iter()
        .map(|d| d.timestamp_millis())
        .collect()
}

/// A daily or weekly event years old does not need counting from its first day.
fn skip_ahead(when: &When, rule: &[(String, String)], low: i64, tz: Tz) -> chrono::DateTime<Tz> {
    let start = in_zone(when.start, tz);
    let period = match part(rule, "FREQ").map(str::to_uppercase).as_deref() {
        Some("DAILY") => 1,
        Some("WEEKLY") => 7,
        _ => return start,
    };
    let interval: i64 = part(rule, "INTERVAL")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .max(1);
    let step = period * interval;
    let steps = (low - when.start) / DAY_MS / step - 1;
    if steps <= 0 || part(rule, "COUNT").is_some() {
        return start;
    }
    time::from_local(tz, start.naive_local() + Duration::days(steps * step))
}

/// True if the lines make an event repeat.
#[must_use]
pub fn repeats(lines: &[String]) -> bool {
    !lines.is_empty()
}

/// The lines of a series that stops just before the occurrence at `at`.
#[must_use]
pub fn stop_before(when: &When, lines: &[String], at: i64) -> Vec<String> {
    let last = if when.all_day {
        date_stamp(at - DAY_MS)
    } else {
        utc_stamp(at - 1000)
    };
    rewrite(lines, |p| match p.name.as_str() {
        "RRULE" => {
            let mut rule = parts(&p.value);
            rule.retain(|(k, _)| k != "UNTIL" && k != "COUNT");
            rule.push(("UNTIL".into(), last.clone()));
            p.value = join(&rule);
            true
        }
        _ => keep_dates(p, when, |ms| ms < at),
    })
}

/// The lines of the series that goes on from the occurrence at `at`.
#[must_use]
pub fn go_on_from(when: &When, lines: &[String], at: i64) -> Vec<String> {
    let before = occurrences(when, &rules_only(lines), i64::MIN / 4, at)
        .into_iter()
        .filter(|s| *s < at)
        .count();
    rewrite(lines, |p| match p.name.as_str() {
        "RRULE" => {
            let mut rule = parts(&p.value);
            if let Some(c) = rule.iter_mut().find(|(k, _)| k == "COUNT") {
                let total: usize = c.1.parse().unwrap_or(1);
                c.1 = total.saturating_sub(before).max(1).to_string();
            }
            p.value = join(&rule);
            true
        }
        _ => keep_dates(p, when, |ms| ms >= at),
    })
}

fn rules_only(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| l.to_uppercase().starts_with("RRULE"))
        .cloned()
        .collect()
}

/// Lines with one more occurrence taken away.
#[must_use]
pub fn without(when: &When, lines: &[String], at: i64) -> Vec<String> {
    let mut out = lines.to_vec();
    let tz = when.time_zone.as_deref().and_then(time::zone);
    out.push(line(&time::property("EXDATE", at, when.all_day, tz)));
    out
}

/// Moves the rules along with the event: a Monday lesson dragged to Tuesday repeats on
/// Tuesdays, and the days taken away stay taken away.
#[must_use]
pub fn shift(old: &When, new: &When, lines: &[String]) -> Vec<String> {
    let (a, b) = (
        in_zone(old.start, zone_of(old)),
        in_zone(new.start, zone_of(new)),
    );
    let days = (b.date_naive() - a.date_naive()).num_days();
    let tz = new.time_zone.as_deref().and_then(time::zone);
    let turn = |day: &str| {
        let (n, name) = day.split_at(day.len().saturating_sub(2));
        let at = WEEKDAYS
            .iter()
            .position(|w| w.eq_ignore_ascii_case(name))
            .unwrap_or(0);
        let at =
            usize::try_from((i64::try_from(at).unwrap_or(0) + days).rem_euclid(7)).unwrap_or(0);
        format!("{n}{}", WEEKDAYS[at])
    };
    rewrite(lines, |p| {
        if p.name == "RRULE" {
            let mut rule = parts(&p.value);
            let weekly = part(&rule, "FREQ").is_some_and(|f| f.eq_ignore_ascii_case("WEEKLY"));
            for (k, v) in &mut rule {
                match k.as_str() {
                    "BYDAY" if weekly => {
                        *v = v.split(',').map(turn).collect::<Vec<_>>().join(",");
                    }
                    "BYMONTHDAY" if *v == a.day().to_string() => *v = b.day().to_string(),
                    "BYMONTH" if *v == a.month().to_string() => *v = b.month().to_string(),
                    _ => {}
                }
            }
            p.value = join(&rule);
            return true;
        }
        let moved: Vec<String> = dates(p, old)
            .into_iter()
            .map(|ms| ms + new.start - old.start)
            .map(|ms| time::property(&p.name, ms, new.all_day, tz).value)
            .collect();
        let form = time::property(&p.name, 0, new.all_day, tz);
        *p = Property {
            value: moved.join(","),
            ..form
        };
        true
    })
}

fn dates(p: &Property, when: &When) -> Vec<i64> {
    let mut p = p.clone();
    if p.param("TZID").is_none() && !when.all_day {
        p.set_param("TZID", Some(zone_of(when).name()));
    }
    time::moments(&p, &Component::new("X"))
        .into_iter()
        .map(|m| m.ms)
        .collect()
}

/// Keeps the dates of an `EXDATE` or `RDATE` that pass; false if none is left.
fn keep_dates(p: &mut Property, when: &When, keep: impl Fn(i64) -> bool) -> bool {
    let all = dates(p, when);
    let left: Vec<&str> = p
        .value
        .split(',')
        .zip(all)
        .filter(|(_, ms)| keep(*ms))
        .map(|(v, _)| v)
        .collect();
    if left.is_empty() {
        return false;
    }
    p.value = left.join(",");
    true
}

fn rewrite(lines: &[String], mut change: impl FnMut(&mut Property) -> bool) -> Vec<String> {
    properties(lines)
        .into_iter()
        .filter_map(|mut p| change(&mut p).then(|| line(&p)))
        .collect()
}

/// A property on a single line, as events keep their rules.
#[must_use]
pub fn line(p: &Property) -> String {
    let mut c = Component::new("X");
    c.props.push(p.clone());
    let text = c.to_string().replace("\r\n ", "");
    text.lines().nth(1).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        time::parse_value(s, Some(Tz::Europe__Rome)).unwrap().ms
    }

    fn rome(start: &str, minutes: i64) -> When {
        When {
            start: at(start),
            end: at(start) + minutes * 60_000,
            all_day: false,
            time_zone: Some("Europe/Rome".into()),
        }
    }

    fn day(start: &str) -> When {
        When {
            start: at(start),
            end: at(start) + DAY_MS,
            all_day: true,
            time_zone: None,
        }
    }

    fn lines(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| (*s).to_owned()).collect()
    }

    fn show(all: &[i64]) -> Vec<String> {
        all.iter()
            .map(|ms| {
                in_zone(*ms, Tz::Europe__Rome)
                    .format("%m-%d %H:%M")
                    .to_string()
            })
            .collect()
    }

    #[test]
    fn a_weekly_lesson_keeps_its_hour_across_summer_time() {
        let when = rome("20260316T103000", 90);
        let rule = lines(&[
            "RRULE:FREQ=WEEKLY;BYDAY=MO",
            "EXDATE;TZID=Europe/Rome:20260406T103000",
        ]);
        let all = occurrences(&when, &rule, at("20260301T000000"), at("20260421T000000"));
        assert_eq!(
            show(&all),
            [
                "03-16 10:30",
                "03-23 10:30",
                "03-30 10:30",
                "04-13 10:30",
                "04-20 10:30"
            ]
        );
    }

    #[test]
    fn old_series_are_not_counted_from_the_first_day() {
        let when = rome("19990104T080000", 30);
        let started = std::time::Instant::now();
        for rule in [
            "RRULE:FREQ=DAILY",
            "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE",
        ] {
            let all = occurrences(
                &when,
                &lines(&[rule]),
                at("20260601T000000"),
                at("20260701T000000"),
            );
            assert!(!all.is_empty());
        }
        // Every other week, counted from 4 January 1999 (a Monday).
        let all = occurrences(
            &when,
            &lines(&["RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO"]),
            at("20260601T000000"),
            at("20260701T000000"),
        );
        for s in &all {
            let weeks = (in_zone(*s, Tz::Europe__Rome).date_naive()
                - in_zone(when.start, Tz::Europe__Rome).date_naive())
            .num_days();
            assert_eq!(weeks % 14, 0);
        }
        assert!(started.elapsed().as_millis() < 400);
    }

    #[test]
    fn understands_the_ends_programs_write() {
        let when = rome("20260105T180000", 60);
        let count = |r: &str| occurrences(&when, &lines(&[r]), 0, at("20270101T000000")).len();
        assert_eq!(
            count("RRULE:FREQ=DAILY;UNTIL=20260107"),
            3,
            "the whole last day"
        );
        assert_eq!(count("RRULE:FREQ=DAILY;UNTIL=20260107T170000Z"), 3);
        assert_eq!(count("RRULE:FREQ=DAILY;UNTIL=20260107T180000"), 3);
        assert_eq!(count("RRULE:FREQ=DAILY;COUNT=4"), 4);
        assert_eq!(count("RRULE:NONSENSE"), 1, "at least the event itself");
        let birthday = day("20200229");
        let all = occurrences(
            &birthday,
            &lines(&["RRULE:FREQ=YEARLY;UNTIL=20281231"]),
            0,
            at("20300101"),
        );
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn long_events_show_while_they_last() {
        let when = When {
            end: at("20260103T100000"),
            ..rome("20260101T100000", 0)
        };
        let all = occurrences(&when, &[], at("20260102T000000"), at("20260102T010000"));
        assert_eq!(all, [when.start]);
        assert!(occurrences(&when, &[], at("20260103T100000"), at("20260104T000000")).is_empty());
    }

    #[test]
    fn a_series_splits_in_two() {
        let when = rome("20260105T090000", 60);
        let rule = lines(&[
            "RRULE:FREQ=WEEKLY;COUNT=10",
            "EXDATE;TZID=Europe/Rome:20260112T090000,20260302T090000",
        ]);
        let cut = at("20260202T090000");
        let first = stop_before(&when, &rule, cut);
        let whole = occurrences(&when, &rule, 0, at("20270101T000000"));
        let end = at("20270101T000000");
        let a = occurrences(&when, &first, 0, end);
        assert!(a.iter().all(|s| *s < cut));
        assert_eq!(first[1], "EXDATE;TZID=Europe/Rome:20260112T090000");
        let next = rome("20260202T090000", 60);
        let b = occurrences(&next, &go_on_from(&when, &rule, cut), 0, end);
        assert_eq!([a, b].concat(), whole);
    }

    #[test]
    fn rules_follow_an_event_that_moves() {
        let old = rome("20260105T090000", 60);
        let new = rome("20260106T110000", 60);
        let rule = lines(&[
            "RRULE:FREQ=WEEKLY;BYDAY=MO,SU",
            "EXDATE;TZID=Europe/Rome:20260112T090000",
        ]);
        assert_eq!(
            shift(&old, &new, &rule),
            [
                "RRULE:FREQ=WEEKLY;BYDAY=TU,MO",
                "EXDATE;TZID=Europe/Rome:20260113T110000"
            ]
        );
        let taken = without(&old, &rule[..1], at("20260112T090000"));
        assert_eq!(taken[1], rule[1]);
        assert_eq!(
            without(&day("20260105"), &[], at("20260112"))[0],
            "EXDATE;VALUE=DATE:20260112"
        );
    }

    #[test]
    fn the_missing_hour_does_not_break_anything() {
        let when = rome("20260327T023000", 15);
        let all = occurrences(
            &when,
            &lines(&["RRULE:FREQ=DAILY;COUNT=5"]),
            0,
            at("20260501T000000"),
        );
        assert!(all.len() >= 4, "{:?}", show(&all));
    }
}
