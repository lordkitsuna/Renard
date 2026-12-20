//! Small pure formatters for the durations and counts shown on cards.

use time::OffsetDateTime;

/// The badge text of a duration in seconds: `M:SS` or `H:MM:SS`.
pub fn format_duration(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = secs % 3600 / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The compact text of a count: `123`, `12.3K`, or `12.3M`.
pub fn format_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// A compact count with its noun: `1 video`, `12 videos`, `1.2K videos`.
pub fn format_count_noun(count: u64, singular: &str, plural: &str) -> String {
    let noun = if count == 1 { singular } else { plural };
    format!("{} {noun}", format_count(count))
}

/// A readable upload date: an ISO date or timestamp (`2009-10-25` or
/// `2009-10-25T00:00:00Z`) becomes `Oct 25, 2009`; any other text (such as
/// `2 years ago`) is kept as it is.
pub fn format_upload_date(text: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let Some(date) = text.get(..10) else {
        return text.to_owned();
    };
    let rest = &text[10..];
    if !(rest.is_empty() || rest.starts_with('T')) {
        return text.to_owned();
    }
    let mut parts = date.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return text.to_owned();
    };
    let numeric = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || ![year, month, day].iter().all(|part| numeric(part))
    {
        return text.to_owned();
    }
    let (Ok(month), Ok(day)) = (month.parse::<usize>(), day.parse::<u32>()) else {
        return text.to_owned();
    };
    match MONTHS.get(month.wrapping_sub(1)) {
        Some(name) if (1..=31).contains(&day) => format!("{name} {day}, {year}"),
        _ => text.to_owned(),
    }
}

/// How long ago `then` was, in words: `just now`, `5 minutes ago`,
/// `3 hours ago`, `2 days ago`, or the date for anything older than a week.
pub fn time_ago(then: OffsetDateTime, now: OffsetDateTime) -> String {
    let secs = (now - then).whole_seconds().max(0);
    let plural = |n: i64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match secs {
        0..60 => "just now".to_string(),
        60..3_600 => plural(secs / 60, "minute"),
        3_600..86_400 => plural(secs / 3_600, "hour"),
        86_400..604_800 => plural(secs / 86_400, "day"),
        _ => format_upload_date(&then.date().to_string()),
    }
}
