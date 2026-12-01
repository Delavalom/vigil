//! Small formatters for plain-language sentences.

/// "1.2 GB", "340 MB", "12 KB".
pub fn bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b:.0} bytes")
    }
}

/// "45 seconds", "1 minute", "14 minutes", "2 hours 5 minutes".
pub fn duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s < 60 {
        return plural(s, "second");
    }
    let m = (s + 30) / 60;
    if m < 60 {
        return plural(m, "minute");
    }
    let h = m / 60;
    let rem = m % 60;
    if rem == 0 { plural(h, "hour") } else { format!("{} {}", plural(h, "hour"), plural(rem, "minute")) }
}

fn plural(n: u64, unit: &str) -> String {
    if n == 1 { format!("1 {unit}") } else { format!("{n} {unit}s") }
}

/// Local wall-clock time like "3:05 PM", with the weekday if not today ("Tue 3:05 PM").
pub fn clock(at: f64, now: f64) -> String {
    let t = local(at);
    let n = local(now);
    let hour12 = match t.tm_hour % 12 {
        0 => 12,
        h => h,
    };
    let ampm = if t.tm_hour < 12 { "AM" } else { "PM" };
    let time = format!("{hour12}:{:02} {ampm}", t.tm_min);
    if t.tm_yday == n.tm_yday && t.tm_year == n.tm_year {
        time
    } else if (n.tm_yday - t.tm_yday == 1 && t.tm_year == n.tm_year) || (n.tm_yday == 0 && t.tm_year + 1 == n.tm_year && t.tm_mon == 11 && t.tm_mday == 31) {
        format!("yesterday {time}")
    } else {
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        format!("{} {time}", DAYS[t.tm_wday.clamp(0, 6) as usize])
    }
}

fn local(at: f64) -> libc::tm {
    let secs = at as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: localtime_r writes into tm.
    unsafe { libc::localtime_r(&secs, &mut tm) };
    tm
}

pub fn percent(p: f64) -> String {
    format!("{:.0}%", p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(bytes(2_400_000_000), "2.4 GB");
        assert_eq!(bytes(300_000_000), "300 MB");
        assert_eq!(duration(45.0), "45 seconds");
        assert_eq!(duration(60.0), "1 minute");
        assert_eq!(duration(14.0 * 60.0), "14 minutes");
        assert_eq!(duration(125.0 * 60.0), "2 hours 5 minutes");
        assert_eq!(duration(3600.0), "1 hour");
        let now = 1_764_000_000.0;
        assert!(clock(now, now).ends_with("M"));
        assert!(clock(now - 86400.0, now).starts_with("yesterday"));
    }
}
