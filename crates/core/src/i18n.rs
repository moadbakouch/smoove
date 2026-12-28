//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static FRENCH: AtomicBool = AtomicBool::new(false);

pub fn set_french(on: bool) {
    FRENCH.store(on, Ordering::Relaxed);
}
pub fn french() -> bool {
    FRENCH.load(Ordering::Relaxed)
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("fr.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    if french() {
        table().get(en).copied().unwrap_or(en)
    } else {
        en
    }
}
pub fn known(en: &str) -> bool {
    table().contains_key(en)
}

/// `n` of something: `plural(5, "app", "apps", ["appli", "applis"])`. In French, nothing and one are singular.
pub fn plural(n: u64, one: &str, many: &str, fr: [&str; 2]) -> String {
    let word = if french() {
        fr[(n > 1) as usize]
    } else if n == 1 {
        one
    } else {
        many
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_FR: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_FR: [&str; 7] = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
const SHORT_FR: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];

pub fn weekday(w: usize) -> &'static str {
    if french() {
        DAYS_FR[w % 7]
    } else {
        DAYS[w % 7]
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    if french() {
        SHORT_FR[w % 7]
    } else {
        &DAYS[w % 7][..3]
    }
}
/// The name of a month as the start of a title.
pub fn month(m: u8) -> String {
    let i = (m.max(1) as usize - 1) % 12;
    if french() {
        capital(MONTHS_FR[i])
    } else {
        MONTHS[i].into()
    }
}
/// French names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `jeudi 24 décembre`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    if french() {
        let day = if d.d == 1 { "1er".to_string() } else { d.d.to_string() };
        format!("{} {day} {}", weekday(d.weekday()), MONTHS_FR[i])
    } else {
        format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plurals_and_dates() {
        let f = |n| plural(n, "file", "files", ["fichier", "fichiers"]);
        assert_eq!((f(0), f(1), f(2)), ("0 files".into(), "1 file".into(), "2 files".into()));
        set_french(true);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "LundiMardiMercrediJeudiVendrediSamediDimanche");
        assert_eq!([f(0), f(1), f(2), f(21)], ["0 fichier", "1 fichier", "2 fichiers", "21 fichiers"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "jeudi 24 décembre");
        assert_eq!(long_date(crate::date::Date::new(2026, 5, 1)), "vendredi 1er mai");
        assert_eq!(month(8), "Août");
        set_french(false);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
    /// A line that was split wrong, or a place for a name that got lost, would only show up on somebody's screen.
    #[test]
    fn the_table_is_whole() {
        let lines: Vec<_> = include_str!("fr.txt").lines().filter(|l| !l.is_empty()).collect();
        let mut seen = std::collections::HashSet::new();
        for l in lines {
            let (en, fr) = l.split_once(" = ").unwrap_or_else(|| panic!("{l}"));
            assert!(seen.insert(en), "twice: {en}");
            assert!(!fr.trim().is_empty() && fr.trim() == fr && !fr.contains(" = "), "{l}");
            assert_eq!(en.matches("{}").count(), fr.matches("{}").count(), "{l}");
        }
    }
}
