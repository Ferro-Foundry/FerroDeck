//! Pure-Rust RFC 5545 `.ics` Calendar Parser & Shared Household Notes persistence.
//! Replaces `NotesCalendarWidgets.java` (17 KB).

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NoteItem {
    pub text: String,
    pub done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalEvent {
    pub id: String,
    pub title: String,
    pub location: String,
    pub dt_start: String, // ISO-ish display string
    pub all_day: bool,
    pub source: String, // "local" | "ical"
}

/// Parse an RFC 5545 `.ics` feed in pure Rust (handles line folding, escaping, VEVENT blocks).
pub fn parse_ics(raw: &str, max_events: usize) -> Vec<CalEvent> {
    // Unfold lines starting with space or tab per RFC 5545 §3.1
    let mut unfolded = String::with_capacity(raw.len());
    for line in raw.lines() {
        let trimmed_cr = line.trim_end_matches('\r');
        if (trimmed_cr.starts_with(' ') || trimmed_cr.starts_with('\t')) && !unfolded.is_empty() {
            unfolded.push_str(&trimmed_cr[1..]);
        } else {
            if !unfolded.is_empty() {
                unfolded.push('\n');
            }
            unfolded.push_str(trimmed_cr);
        }
    }

    let mut events = Vec::new();
    let mut in_event = false;
    let mut summary = String::new();
    let mut dt_start = String::new();
    let mut location = String::new();
    let mut uid = String::new();

    for line in unfolded.lines() {
        let l = line.trim();
        if l.eq_ignore_ascii_case("BEGIN:VEVENT") {
            in_event = true;
            summary.clear();
            dt_start.clear();
            location.clear();
            uid.clear();
        } else if l.eq_ignore_ascii_case("END:VEVENT") {
            if in_event && !summary.is_empty() && !dt_start.is_empty() {
                let (pretty_dt, all_day) = format_ical_dt(&dt_start);
                events.push(CalEvent {
                    id: if uid.is_empty() {
                        format!("ics_{}_{}", events.len(), pretty_dt)
                    } else {
                        uid.clone()
                    },
                    title: unescape_ical(&summary),
                    location: unescape_ical(&location),
                    dt_start: pretty_dt,
                    all_day,
                    source: "ical".into(),
                });
                if events.len() >= max_events {
                    break;
                }
            }
            in_event = false;
        } else if in_event {
            if let Some((k, v)) = l.split_once(':') {
                let ku = k.to_ascii_uppercase();
                if ku == "SUMMARY" || ku.starts_with("SUMMARY;") {
                    summary = v.trim().to_string();
                } else if ku == "DTSTART" || ku.starts_with("DTSTART;") {
                    dt_start = v.trim().to_string();
                } else if ku == "LOCATION" || ku.starts_with("LOCATION;") {
                    location = v.trim().to_string();
                } else if ku == "UID" {
                    uid = v.trim().to_string();
                }
            }
        }
    }
    events
}

fn unescape_ical(s: &str) -> String {
    s.replace("\\n", " ")
        .replace("\\N", " ")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
        .trim()
        .to_string()
}

fn format_ical_dt(val: &str) -> (String, bool) {
    let clean = val.trim_end_matches('Z');
    if clean.len() == 8 && !clean.contains('T') {
        return (
            format!("{}-{}-{}", &clean[0..4], &clean[4..6], &clean[6..8]),
            true,
        );
    }
    if clean.len() >= 13 && clean.contains('T') {
        let date = format!("{}-{}-{}", &clean[0..4], &clean[4..6], &clean[6..8]);
        let time = format!("{}:{}", &clean[9..11], &clean[11..13]);
        return (format!("{date} {time}"), false);
    }
    (val.to_string(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_folded_vevent() {
        let sample = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:abc1\r\nSUMMARY:Movie\r\n  Night\\, Home\r\nDTSTART:20261230T200000Z\r\nLOCATION:Living Room\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let evs = parse_ics(sample, 10);
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].title, "Movie Night, Home");
        assert_eq!(evs[0].dt_start, "2026-12-30 20:00");
        assert!(!evs[0].all_day);
    }
}
