//! Shutting the PC down after a while: which times the slider offers, and what to do when the time is up.

/// Minutes. A day is the longest.
pub const MOST: i64 = 1440;
/// How long before the end there is a warning, in seconds.
pub const WARNING: i64 = 60;
/// Where the slider can stop: every five minutes up to an hour, then every quarter up to four hours.
const STOPS: i64 = 24;

/// 0–1 → minutes.
pub fn from_slider(v: f32) -> i64 {
    let n = (v.clamp(0.0, 1.0) * (STOPS - 1) as f32).round() as i64;
    if n < 12 {
        5 * (n + 1)
    } else {
        60 + 15 * (n - 11)
    }
}
/// The other way round, also for times between its stops. Whatever is longer is all the way to the right.
pub fn to_slider(minutes: i64) -> f32 {
    let m = minutes as f32;
    let n = if m <= 60.0 { m / 5.0 - 1.0 } else { 11.0 + (m - 60.0) / 15.0 };
    (n / (STOPS - 1) as f32).clamp(0.0, 1.0)
}

/// What somebody typed: `45`, `1h30`, `90s` → whole minutes, never fewer than one.
pub fn minutes(text: &str) -> Option<i64> {
    crate::quickadd::duration(text).map(|s| (s + 59) / 60)
}

/// `shut down in 30`, `shutdown 1h30`, `arrêter dans 45` → minutes.
pub fn command(text: &str) -> Option<i64> {
    let t = text.trim().to_lowercase();
    let rest = ["shut down", "shutdown", "arrêter", "arreter", "éteindre", "eteindre"].iter().find_map(|w| t.strip_prefix(w))?;
    let time = rest.strip_prefix(' ')?.trim_start();
    minutes(["in ", "dans "].iter().find_map(|w| time.strip_prefix(w)).unwrap_or(time))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    Not,
    /// Say that it is about to happen.
    Warn,
    Now,
    /// The PC was asleep. Turning it off right after somebody woke it would be the last thing they want.
    Missed,
}
/// `left`: milliseconds until the end, negative after it.
pub fn due(left: i64, warned: bool) -> Due {
    match left {
        i64::MIN..-30_000 => Due::Missed,
        -30_000..=0 => Due::Now,
        l if l <= WARNING * 1000 && !warned => Due::Warn,
        _ => Due::Not,
    }
}
/// How long until something about it changes, in milliseconds: every second near the end, every minute before.
pub fn wait(left: i64) -> u64 {
    const NEAR: i64 = CLOSE * 1000;
    if left <= NEAR {
        (left.max(1) - 1) as u64 % 1000 + 2
    } else {
        ((left - NEAR - 1) as u64 % 60_000 + 2).min((left - NEAR) as u64)
    }
}
/// From here on the seconds count, and the pill shows them whatever else there is.
pub const CLOSE: i64 = 300;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_slider_goes_both_ways() {
        let all: Vec<_> = (0..STOPS).map(|n| from_slider(n as f32 / (STOPS - 1) as f32)).collect();
        assert_eq!((all[0], all[5], all[11], all[12], all[23]), (5, 30, 60, 75, 240));
        assert!(all.windows(2).all(|w| w[0] < w[1]));
        for m in all {
            assert_eq!(from_slider(to_slider(m)), m);
            // One press of an arrow key is one stop.
            let (up, down) = (from_slider(to_slider(m) + 0.05), from_slider(to_slider(m) - 0.05));
            assert!((up > m || m == 240) && (down < m || m == 5), "{m}: {down} {up}");
        }
        assert_eq!((to_slider(1), to_slider(MOST)), (0.0, 1.0));
        assert_eq!(from_slider(f32::NAN), 5);
    }
    #[test]
    fn words() {
        for (s, m) in [("45", Some(45)), ("1h30", Some(90)), ("90s", Some(2)), ("0", None), ("2000", None), ("", None), ("soon", None)] {
            assert_eq!(minutes(s), m, "{s}");
        }
        for (s, m) in [
            ("shut down in 30", Some(30)),
            ("Shutdown 1h 30m", Some(90)),
            ("shut down 10 min", Some(10)),
            ("arrêter dans 45", Some(45)),
            ("éteindre 1h", Some(60)),
            ("shut down", None),
            ("shutdown30", None),
            ("shut down in", None),
            ("shut down now", None),
            ("in 30", None),
        ] {
            assert_eq!(command(s), m, "{s}");
        }
    }
    #[test]
    fn what_happens_when() {
        assert_eq!((due(3_600_000, false), due(60_001, false)), (Due::Not, Due::Not));
        assert_eq!((due(60_000, false), due(60_000, true), due(1, false)), (Due::Warn, Due::Not, Due::Warn));
        assert_eq!((due(0, true), due(-900, true)), (Due::Now, Due::Now));
        assert_eq!((due(-30_001, true), due(-8 * 3_600_000, false)), (Due::Missed, Due::Missed));
    }
    /// It sleeps for minutes while there is time, never past the last five minutes, and never spins.
    #[test]
    fn it_seldom_wakes_up() {
        let (mut left, mut wakes) = (2 * 3_600_000, 0);
        while left > 0 {
            let w = wait(left) as i64;
            assert!((1..=60_002).contains(&w), "{left}: {w}");
            assert!(left <= CLOSE * 1000 || left - w >= CLOSE * 1000 - 2);
            left -= w;
            wakes += 1;
        }
        assert!(wakes < 115 + 305, "{wakes}");
        assert!(wait(0) < 1100 && wait(-5) < 1100);
    }
}
