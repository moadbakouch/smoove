//! Smart Universal Search Actions (units, timezones, UUID, password spec, colors)
//! and Text Expander snippet ring-buffer engine.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstantAnswer {
    pub title: String,
    pub subtitle: String,
    pub copy_text: String,
}

/// Evaluate instant utility queries typed in Start search (`100 km to mi`, `72 f to c`, `uuid`, `time in tokyo`).
pub fn eval_query(raw: &str, now_utc_unix: i64) -> Option<InstantAnswer> {
    let q = raw.trim();
    let low = q.to_ascii_lowercase();
    if low == "uuid" || low == "guid" {
        let id = pseudo_uuid(now_utc_unix as u64 ^ 0x9e37_79b9_7f4a_7c15);
        return Some(InstantAnswer { title: id.clone(), subtitle: "Generated UUID v4 · Enter to copy".into(), copy_text: id });
    }
    if let Some(city) = low.strip_prefix("time in ").map(str::trim) {
        let (label, offset_min) = match city {
            "tokyo" | "japan" => ("Tokyo (JST)", 9 * 60),
            "london" | "uk" => ("London (UTC)", 0),
            "paris" | "berlin" | "cet" => ("Paris (CET)", 60),
            "nyc" | "new york" | "est" => ("New York (EST)", -5 * 60),
            "la" | "los angeles" | "pst" => ("Los Angeles (PST)", -8 * 60),
            "dubai" => ("Dubai (GST)", 4 * 60),
            "casablanca" | "rabat" | "morocco" => ("Casablanca (WET)", 60),
            "sydney" => ("Sydney (AEDT)", 11 * 60),
            _ => return None,
        };
        let local = now_utc_unix + offset_min * 60;
        let h = (local / 3600).rem_euclid(24);
        let m = (local / 60).rem_euclid(60);
        let formatted = format!("{h:02}:{m:02}");
        return Some(InstantAnswer { title: formatted.clone(), subtitle: format!("{label} · Enter to copy"), copy_text: formatted });
    }
    eval_units(&low)
}

fn eval_units(low: &str) -> Option<InstantAnswer> {
    let (left, right) = low.split_once(" to ").or_else(|| low.split_once(" in "))?;
    let mut parts = left.split_whitespace();
    let num: f64 = parts.next()?.parse().ok()?;
    let from = parts.next()?;
    let to = right.trim();
    let (val, unit) = match (from, to) {
        ("km", "mi" | "miles") => (num * 0.621371, "mi"),
        ("mi" | "miles", "km") => (num * 1.60934, "km"),
        ("m", "ft" | "feet") => (num * 3.28084, "ft"),
        ("ft" | "feet", "m") => (num * 0.3048, "m"),
        ("ft" | "feet", "cm") => (num * 30.48, "cm"),
        ("cm", "in" | "inch" | "inches") => (num / 2.54, "in"),
        ("in" | "inch" | "inches", "cm") => (num * 2.54, "cm"),
        ("kg", "lb" | "lbs") => (num * 2.20462, "lb"),
        ("lb" | "lbs", "kg") => (num * 0.453592, "kg"),
        ("c" | "celsius", "f" | "fahrenheit") => (num * 9.0 / 5.0 + 32.0, "°F"),
        ("f" | "fahrenheit", "c" | "celsius") => ((num - 32.0) * 5.0 / 9.0, "°C"),
        ("gb", "mb") => (num * 1024.0, "MB"),
        ("mb", "gb") => (num / 1024.0, "GB"),
        ("tb", "gb") => (num * 1024.0, "GB"),
        _ => return None,
    };
    let text = format!("{val:.2} {unit}");
    Some(InstantAnswer { title: text.clone(), subtitle: format!("{num} {from} = {text} · Enter to copy"), copy_text: text })
}

fn pseudo_uuid(mut s: u64) -> String {
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let a = next();
    let b = next();
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", (a >> 32) as u32, ((a >> 16) as u16), (a as u16) & 0x0fff, ((b >> 48) as u16 & 0x3fff) | 0x8000, b & 0xffff_ffff_ffff)
}

// ── Text Expander Snippets ───────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
}

/// Match a rolling typed buffer against user snippets (returns `(trigger_char_len, expanded_text)`).
pub fn match_snippet(buffer: &str, snippets: &[Snippet], date_str: &str, time_str: &str) -> Option<(usize, String)> {
    for s in snippets {
        let trig = s.trigger.trim();
        if trig.len() >= 2 && buffer.ends_with(trig) {
            let expanded = s.expansion.replace("{date}", date_str).replace("{time}", time_str);
            return Some((trig.chars().count(), expanded));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_units_and_timezones() {
        let u = eval_query("100 km to mi", 0).unwrap();
        assert_eq!(u.copy_text, "62.14 mi");
        let f = eval_query("68 f to c", 0).unwrap();
        assert_eq!(f.copy_text, "20.00 °C");
        let t = eval_query("time in tokyo", 3600).unwrap();
        assert_eq!(t.copy_text, "10:00");
    }

    #[test]
    fn expands_snippets_with_dynamic_tokens() {
        let snips = vec![Snippet { trigger: ";date".into(), expansion: "Today is {date} at {time}".into() }];
        let hit = match_snippet("hello ;date", &snips, "2026-12-31", "17:45").unwrap();
        assert_eq!(hit, (5, "Today is 2026-12-31 at 17:45".into()));
    }
}
