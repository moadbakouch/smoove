//! Who often does something the long way is told once that there is a shorter one. Only numbers and days are kept, no names of
//! anything, and nothing of it leaves the PC.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Habit {
    /// The volume of one app, changed in a panel.
    Volume,
    /// An app out of the box behind the dots.
    Box,
    /// The same app looked for again and again.
    Pin,
    /// A click on files or pictures in the search.
    Filters,
    /// The same handful of apps one after the other.
    Spaces,
    /// The settings, for what a pill shows.
    Turn,
    /// Many steps through Alt + Tab.
    Type,
    /// The arrow that folds the bar.
    Fold,
}
impl Habit {
    pub const ALL: [Habit; 8] = [Habit::Volume, Habit::Box, Habit::Pin, Habit::Filters, Habit::Spaces, Habit::Turn, Habit::Type, Habit::Fold];
    /// The page of the introduction that shows the short way has the same name.
    pub fn id(self) -> &'static str {
        match self {
            Habit::Volume => "volume",
            Habit::Box => "box",
            Habit::Pin => "keys",
            Habit::Filters => "filters",
            Habit::Spaces => "spaces",
            Habit::Turn => "turn",
            Habit::Type => "type",
            Habit::Fold => "floating",
        }
    }
    pub fn of(id: &str) -> Option<Habit> {
        Self::ALL.into_iter().find(|h| h.id() == id)
    }
    /// How often within how many days, and whether a whole day counts only once.
    fn often(self) -> (usize, i64, bool) {
        match self {
            Habit::Spaces => (3, 14, true),
            Habit::Turn => (2, 30, false),
            Habit::Fold => (6, 7, false),
            Habit::Pin | Habit::Type => (3, 7, false),
            _ => (4, 7, false),
        }
    }
}

/// One that was only ignored comes a second time after so many days, and then never again.
const AGAIN: i64 = 14;
/// Nobody is told anything in the first days.
const FIRST: i64 = 2;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct One {
    /// The days on which it was done the long way, the last ones.
    long: Vec<i64>,
    /// The short way is known.
    short: bool,
    never: bool,
    shown: u8,
    shown_on: i64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Habits {
    /// The first day anything was counted.
    first: Option<i64>,
    /// The last day on which something was said, or on which nothing more is to be said.
    quiet: Option<i64>,
    each: BTreeMap<String, One>,
}
impl Habits {
    fn one(&mut self, h: Habit) -> &mut One {
        self.each.entry(h.id().into()).or_default()
    }
    /// It was done the long way. Returns whether this is the moment to say something.
    pub fn long(&mut self, h: Habit, today: i64) -> bool {
        let first = *self.first.get_or_insert(today);
        // The clock was set back: what lies ahead never happened.
        if first > today {
            self.first = Some(today);
        }
        if self.quiet.is_some_and(|q| q > today) {
            self.quiet = Some(today);
        }
        let (times, days, once) = h.often();
        let one = self.one(h);
        if one.short || one.never || one.shown > 1 {
            return false;
        }
        one.long.retain(|d| *d <= today && *d > today - days);
        if !once || one.long.last() != Some(&today) {
            one.long.push(today);
        }
        let over = one.long.len().saturating_sub(times);
        one.long.drain(..over);
        self.due(h, today)
    }
    fn due(&self, h: Habit, today: i64) -> bool {
        let Some(one) = self.each.get(h.id()) else { return false };
        one.long.len() >= h.often().0
            && !one.short
            && !one.never
            && (one.shown == 0 || one.shown == 1 && today >= one.shown_on + AGAIN)
            && self.first.is_some_and(|f| today >= f + FIRST)
            && self.quiet != Some(today)
    }
    /// It was said, really.
    pub fn told(&mut self, h: Habit, today: i64) {
        self.quiet = Some(today);
        let one = self.one(h);
        one.shown += 1;
        one.shown_on = today;
        one.long.clear();
    }
    /// The short way was used. Returns whether that is new.
    pub fn short(&mut self, h: Habit) -> bool {
        let one = self.one(h);
        one.long.clear();
        !std::mem::replace(&mut one.short, true)
    }
    pub fn never(&mut self, h: Habit) {
        self.one(h).never = true;
    }
    /// Not today: there was an introduction, or a new version.
    pub fn rest(&mut self, today: i64) {
        self.quiet = Some(today);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Habit::*;

    /// Known since long ago.
    fn old() -> Habits {
        Habits { first: Some(0), ..Default::default() }
    }
    #[test]
    fn four_times_in_a_week() {
        let mut h = old();
        assert_eq!([100, 101, 101, 103].map(|d| h.long(Volume, d)), [false, false, false, true]);
        let mut h = old();
        assert!(![100, 101, 102, 107, 108, 114].into_iter().any(|d| h.long(Volume, d)), "never four within seven days");
    }
    #[test]
    fn whole_days_for_workspaces() {
        let mut h = old();
        assert!(!(0..9).any(|_| h.long(Spaces, 100)) && !h.long(Spaces, 105) && h.long(Spaces, 109));
    }
    #[test]
    fn who_knows_the_short_way_hears_nothing() {
        let mut h = old();
        assert!(h.short(Volume) && !h.short(Volume));
        assert!(!(100..200).any(|d| h.long(Volume, d)));
    }
    #[test]
    fn once_a_day_whatever_it_is() {
        let mut h = old();
        assert!((0..4).any(|_| h.long(Volume, 100)));
        h.told(Volume, 100);
        assert!(!(0..9).any(|_| h.long(Box, 100)));
        assert!(h.long(Box, 101));
    }
    #[test]
    fn not_in_the_first_days_nor_on_a_day_of_rest() {
        let mut h = Habits::default();
        assert!(!(0..9).any(|_| h.long(Box, 500)) && !h.long(Box, 501) && h.long(Box, 502));
        h.rest(502);
        assert!(!h.long(Box, 502) && h.long(Box, 503));
    }
    #[test]
    fn ignored_it_comes_once_more_and_never_again() {
        let mut h = old();
        let days: Vec<i64> = (100..400)
            .filter(|d| {
                let say = h.long(Box, *d) | h.long(Box, *d);
                if say {
                    h.told(Box, *d);
                }
                say
            })
            .collect();
        assert_eq!(days, [101, 115]);
    }
    #[test]
    fn never_is_never() {
        let mut h = old();
        h.never(Box);
        assert!(!(100..900).any(|d| h.long(Box, d)));
    }
    #[test]
    fn the_clock_goes_back() {
        let mut h = old();
        (0..4).for_each(|_| _ = h.long(Box, 9000));
        h.told(Box, 9000);
        assert!(!h.long(Volume, 100) && !h.long(Volume, 100) && !h.long(Volume, 101) && h.long(Volume, 101));
        let mut h = Habits { first: Some(9000), ..Default::default() };
        assert!(!(0..4).any(|_| h.long(Box, 100)) && h.long(Box, 102));
    }
    #[test]
    fn a_year_of_anything() {
        for seed in 1..40u64 {
            let (mut h, mut x) = (Habits::default(), seed);
            let mut roll = |n: u64| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x % n
            };
            let (mut told, mut count, mut hushed) = (None, [0; 8], [false; 8]);
            for day in 1000..1365 {
                for _ in 0..roll(12) {
                    let i = roll(8) as usize;
                    let which = Habit::ALL[i];
                    match roll(40) {
                        0 => hushed[i] |= h.short(which),
                        1 => {
                            h.never(which);
                            hushed[i] = true;
                        }
                        _ => {
                            if h.long(which, day) {
                                assert!(told != Some(day) && !hushed[i] && day >= 1002, "seed {seed}");
                                h.told(which, day);
                                (told, count[i]) = (Some(day), count[i] + 1);
                            }
                        }
                    }
                    // What is on the disk is the same.
                    h = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
                }
            }
            assert!(count.iter().all(|c| *c <= 2));
        }
    }
    #[test]
    fn only_numbers_are_kept() {
        let mut h = old();
        for x in Habit::ALL {
            (0..5).for_each(|d| _ = h.long(x, d));
            assert_eq!(Habit::of(x.id()), Some(x));
        }
        let s = serde_json::to_string(&h).unwrap();
        let words: Vec<&str> = s.split(|c: char| !c.is_alphabetic() && c != '_').filter(|w| !w.is_empty()).collect();
        let known = ["first", "quiet", "each", "long", "short", "never", "shown", "shown_on", "true", "false", "null"];
        assert!(words.iter().all(|w| known.contains(w) || Habit::of(w).is_some()), "{words:?}");
        assert_eq!(serde_json::from_str::<Habits>("{\"each\":{\"later\":{}}}").unwrap().each.len(), 1);
    }
}
