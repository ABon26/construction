//! The calendar file Proton Calendar reads (RFC 5545, whole-day events).
use chrono::Duration;

use crate::plan::Entry;

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\r', "").replace('\n', "\\n")
}

/// Lines longer than 75 bytes are folded: the next part starts with a space.
fn fold(line: &str, out: &mut String) {
    let mut length = 0;
    for c in line.chars() {
        if length + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            length = 1;
        }
        out.push(c);
        length += c.len_utf8();
    }
    out.push_str("\r\n");
}

pub fn ics(entries: &[Entry], stamp: &str) -> String {
    let mut out = String::new();
    let mut line = |text: String| fold(&text, &mut out);
    line("BEGIN:VCALENDAR".into());
    line("VERSION:2.0".into());
    line("PRODID:-//bonhage//construction//EN".into());
    line("X-WR-CALNAME:Construction".into());
    for e in entries {
        line("BEGIN:VEVENT".into());
        line(format!("UID:{}@construction.bonhage.nl", e.uid));
        line(format!("DTSTAMP:{stamp}"));
        line(format!("DTSTART;VALUE=DATE:{}", e.from.format("%Y%m%d")));
        line(format!("DTEND;VALUE=DATE:{}", (e.to + Duration::days(1)).format("%Y%m%d")));
        line(format!("SUMMARY:{}", escape(&e.title)));
        if !e.details.is_empty() {
            line(format!("DESCRIPTION:{}", escape(&e.details)));
        }
        line("TRANSP:TRANSPARENT".into());
        line("END:VEVENT".into());
    }
    line("END:VCALENDAR".into());
    out
}
