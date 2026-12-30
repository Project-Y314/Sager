//! Small formatters so dates and sizes read the same everywhere.

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};

fn local(ts: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(ts, 0).map(|dt| dt.with_timezone(&Local))
}

/// "512 B", "48 KB", "2.4 MB", "1.31 GB".
pub fn bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = n as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else if f >= KB {
        format!("{:.0} KB", f / KB)
    } else {
        format!("{n} B")
    }
}

/// "Today, 14:02", "Yesterday, 09:10" or "29 Dec 2026".
pub fn day(ts: i64) -> String {
    let Some(dt) = local(ts) else {
        return "an unknown date".to_string();
    };
    let days = (Local::now().date_naive() - dt.date_naive()).num_days();
    match days {
        0 => format!("Today, {}", dt.format("%H:%M")),
        1 => format!("Yesterday, {}", dt.format("%H:%M")),
        _ => dt.format("%-d %b %Y").to_string(),
    }
}

/// "Today, 14:02", "Yesterday, 09:10" or "29 Dec 2026, 18:20".
pub fn moment(ts: i64) -> String {
    let Some(dt) = local(ts) else {
        return "an unknown date".to_string();
    };
    let days = (Local::now().date_naive() - dt.date_naive()).num_days();
    match days {
        0 => format!("Today, {}", dt.format("%H:%M")),
        1 => format!("Yesterday, {}", dt.format("%H:%M")),
        _ => dt.format("%-d %b %Y, %H:%M").to_string(),
    }
}

/// "29 Dec 2026" from a unix timestamp.
pub fn date(ts: i64) -> String {
    local(ts).map(|dt| dt.format("%-d %b %Y").to_string()).unwrap_or_else(|| "Unknown date".to_string())
}

/// Turns the engine's "2026-12-29 18:20:11" into the same friendly form.
pub fn stored_moment(s: &str) -> String {
    match NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        Ok(naive) => match Local.from_local_datetime(&naive).earliest() {
            Some(dt) => moment(dt.timestamp()),
            None => s.to_string(),
        },
        Err(_) => s.to_string(),
    }
}

/// "45 minutes", "1 hour", "12 hours".
pub fn interval(minutes: u64) -> String {
    if minutes < 60 {
        format!("{minutes} {}", if minutes == 1 { "minute" } else { "minutes" })
    } else {
        let hours = minutes / 60;
        let rest = minutes % 60;
        let h = format!("{hours} {}", if hours == 1 { "hour" } else { "hours" });
        if rest == 0 {
            h
        } else {
            format!("{h} {rest} min")
        }
    }
}

/// "1 game", "13 games".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
