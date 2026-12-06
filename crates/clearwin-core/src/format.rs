//! Human-readable formatting helpers shared by the UI and reports.

/// Format a byte count using binary units (1 KB = 1024 bytes).
///
/// Values below 1 KB are shown as whole bytes, since fractional bytes are
/// meaningless for storage reporting.
pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];

    if value < 1024 {
        return format!("{value} B");
    }

    let mut size = value as f64;
    let mut unit = 0usize;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }

    let precision = if size >= 100.0 {
        0
    } else if size >= 10.0 {
        1
    } else {
        2
    };
    format!("{size:.precision$} {}", UNITS[unit])
}

/// Percentage of `part` in `total`, clamped to `0.0..=100.0`.
pub fn percent(part: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    ((part as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

/// Group an integer with thin thousands separators (`12345` → `12,345`).
pub fn count(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Local timestamp rendered as `2026-11-21 10:42`, or `—` when out of range.
pub fn local_datetime(timestamp_unix: i64) -> String {
    match chrono::DateTime::from_timestamp(timestamp_unix, 0) {
        Some(utc) => utc
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "—".to_string(),
    }
}

/// Compact uptime text such as `3d 4h`, `2h 15m` or `less than a minute`.
pub fn uptime(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;

    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        "less than a minute".to_string()
    }
}

/// Coarse relative time used in activity lists.
pub fn relative_time(timestamp_unix: i64, now_unix: i64) -> String {
    let delta = now_unix.saturating_sub(timestamp_unix).max(0);
    match delta {
        0..=59 => "Just now".to_string(),
        60..=3_599 => format!("{}m ago", delta / 60),
        3_600..=86_399 => format!("{}h ago", delta / 3_600),
        86_400..=2_592_000 => format!("{}d ago", delta / 86_400),
        _ => format!("{}mo ago", delta / 2_592_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_with_binary_units() {
        assert_eq!(bytes(0), "0 B");
        assert_eq!(bytes(1023), "1023 B");
        assert_eq!(bytes(1024), "1.00 KB");
        assert_eq!(bytes(1536), "1.50 KB");
        assert_eq!(bytes(10 * 1024), "10.0 KB");
        assert_eq!(bytes(150 * 1024), "150 KB");
        assert_eq!(bytes(1024 * 1024 * 1024), "1.00 GB");
    }

    #[test]
    fn computes_percentages_safely() {
        assert_eq!(percent(0, 0), 0.0);
        assert_eq!(percent(50, 100), 50.0);
        assert_eq!(percent(200, 100), 100.0);
    }

    #[test]
    fn formats_uptime() {
        assert_eq!(uptime(20), "less than a minute");
        assert_eq!(uptime(60), "1m");
        assert_eq!(uptime(3_600), "1h 0m");
        assert_eq!(uptime(86_400 + 3_600 * 4), "1d 4h");
    }

    #[test]
    fn formats_relative_time() {
        assert_eq!(relative_time(100, 130), "Just now");
        assert_eq!(relative_time(0, 300), "5m ago");
        assert_eq!(relative_time(0, 7_200), "2h ago");
        assert_eq!(relative_time(0, 172_800), "2d ago");
    }

    #[test]
    fn groups_counts() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1_000), "1,000");
        assert_eq!(count(12_345_678), "12,345,678");
    }

    #[test]
    fn formats_datetimes() {
        assert_eq!(local_datetime(i64::MAX), "—");
        let text = local_datetime(1_700_000_000);
        assert_eq!(text.len(), 16, "unexpected datetime: {text}");
        assert!(text.contains('-') && text.contains(':'));
    }
}
