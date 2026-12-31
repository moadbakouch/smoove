//! Phase 3 productivity engines (pure logic, 100% local, zero OS code):
//! - Built-in Pomodoro (25/5/15 min cycles)
//! - Real-time per-app Focus Time tracking
//! - Goal tracking with progress bars + toggleable Deadline countdowns
//! - Automatic Work vs Personal time-of-day app grouping
use crate::date::Date;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// ── 1. Pomodoro (25/5/15) ────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PomodoroPhase {
    #[default]
    Focus,
    ShortBreak,
    LongBreak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PomodoroStep {
    pub phase: PomodoroPhase,
    pub duration_secs: i64,
    pub completed_focus_cycles: u32,
}

/// Advance the Pomodoro state machine when a phase finishes.
/// Every 4 completed focus cycles trigger a 15-minute long break; otherwise a 5-minute short break.
pub fn next_pomodoro(current: PomodoroPhase, completed_focus: u32, focus_min: i64, short_break_min: i64, long_break_min: i64) -> PomodoroStep {
    let focus_s = focus_min.clamp(5, 180) * 60;
    let short_s = short_break_min.clamp(1, 60) * 60;
    let long_s = long_break_min.clamp(5, 90) * 60;
    match current {
        PomodoroPhase::Focus => {
            let done = completed_focus.saturating_add(1);
            if done % 4 == 0 {
                PomodoroStep { phase: PomodoroPhase::LongBreak, duration_secs: long_s, completed_focus_cycles: done }
            } else {
                PomodoroStep { phase: PomodoroPhase::ShortBreak, duration_secs: short_s, completed_focus_cycles: done }
            }
        }
        PomodoroPhase::ShortBreak | PomodoroPhase::LongBreak => PomodoroStep { phase: PomodoroPhase::Focus, duration_secs: focus_s, completed_focus_cycles: completed_focus },
    }
}

// ── 2. Real-Time Per-App Focus Time ──────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusTime {
    /// Day key (`YYYY-MM-DD`) -> app id -> focused seconds.
    pub days: BTreeMap<String, BTreeMap<String, i64>>,
}

impl FocusTime {
    pub fn add(&mut self, day: Date, app: &str, secs: i64) {
        if app.is_empty() || secs <= 0 {
            return;
        }
        *self.days.entry(day.key()).or_default().entry(app.to_string()).or_default() += secs;
        let oldest = day.add(-60).key();
        self.days.retain(|k, _| *k >= oldest);
    }

    pub fn app_secs(&self, day: Date, app: &str) -> i64 {
        self.days.get(&day.key()).and_then(|d| d.get(app)).copied().unwrap_or(0)
    }

    pub fn total(&self, day: Date) -> i64 {
        self.days.get(&day.key()).map_or(0, |d| d.values().sum())
    }

    /// Top apps on `day`, adding live in-flight seconds for `live_app` with zero background polling.
    pub fn live_top(&self, day: Date, live_app: Option<(&str, i64)>) -> Vec<(String, i64)> {
        let mut map = self.days.get(&day.key()).cloned().unwrap_or_default();
        if let Some((app, extra)) = live_app {
            if !app.is_empty() && extra > 0 {
                *map.entry(app.to_string()).or_default() += extra;
            }
        }
        let mut list: Vec<(String, i64)> = map.into_iter().filter(|(_, s)| *s > 0).collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }
}

// ── 3. Goal Tracking & Deadline Countdowns ───────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GoalCadence {
    #[default]
    Daily,
    Weekly,
    Once,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum GoalKind {
    Count { current: u32, target: u32, unit: String },
    Steps { steps: Vec<(String, bool)> },
    AppTime { app_id: String, target_minutes: u32, focus_only: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Goal {
    pub id: u64,
    pub title: String,
    pub kind: GoalKind,
    pub cadence: GoalCadence,
    pub streak: u32,
    pub last_reset: String,
}

impl Default for Goal {
    fn default() -> Self {
        Self { id: 0, title: String::new(), kind: GoalKind::Count { current: 0, target: 1, unit: String::new() }, cadence: GoalCadence::Daily, streak: 0, last_reset: String::new() }
    }
}

impl Goal {
    /// Progress fraction in `0.0..=1.0`, factoring in live per-app tracked seconds for `AppTime` goals.
    pub fn progress(&self, app_secs: i64) -> f32 {
        match &self.kind {
            GoalKind::Count { current, target, .. } => (*current as f32 / (*target).max(1) as f32).clamp(0.0, 1.0),
            GoalKind::Steps { steps } => {
                if steps.is_empty() {
                    0.0
                } else {
                    steps.iter().filter(|(_, done)| *done).count() as f32 / steps.len() as f32
                }
            }
            GoalKind::AppTime { target_minutes, .. } => (app_secs.max(0) as f32 / ((*target_minutes).max(1) as f32 * 60.0)).clamp(0.0, 1.0),
        }
    }

    pub fn bump(&mut self, delta: i32) {
        if let GoalKind::Count { current, target, .. } = &mut self.kind {
            let next = (*current as i64 + delta as i64).clamp(0, (*target).max(1) as i64 * 10) as u32;
            *current = next;
        }
    }

    /// Roll daily/weekly goals cleanly when the date changes.
    pub fn rollover(&mut self, today: Date) {
        let key = today.key();
        if self.last_reset.is_empty() {
            self.last_reset = key;
            return;
        }
        let reset = match self.cadence {
            GoalCadence::Once => false,
            GoalCadence::Daily => self.last_reset != key,
            GoalCadence::Weekly => self.last_reset != key && today.weekday() == 0,
        };
        if !reset {
            return;
        }
        if self.progress(0) >= 1.0 {
            self.streak = self.streak.saturating_add(1);
        } else {
            self.streak = 0;
        }
        match &mut self.kind {
            GoalKind::Count { current, .. } => *current = 0,
            GoalKind::Steps { steps } => {
                for (_, done) in steps {
                    *done = false;
                }
            }
            GoalKind::AppTime { .. } => {}
        }
        self.last_reset = key;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deadline {
    pub id: u64,
    pub title: String,
    /// Local Unix timestamp (seconds) of the deadline.
    pub target_unix: i64,
}

impl Deadline {
    /// Human-readable countdown (`"3d 14h"`, `"4h 22m"`, `"12m"`, or `"Due"`).
    pub fn countdown(&self, now_unix: i64) -> String {
        let left = self.target_unix - now_unix;
        if left <= 0 {
            return "Due".into();
        }
        let days = left / 86_400;
        let hours = (left % 86_400) / 3_600;
        let mins = (left % 3_600) / 60;
        if days > 0 {
            format!("{days}d {hours}h")
        } else if hours > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{}m", mins.max(1))
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoalsStore {
    pub goals: Vec<Goal>,
    pub deadlines: Vec<Deadline>,
    pub pomodoro_streak: u32,
    pub pomodoro_cycles_today: u32,
    pub pomodoro_day: String,
}

impl GoalsStore {
    pub fn nearest_deadline(&self, now_unix: i64) -> Option<&Deadline> {
        self.deadlines.iter().filter(|d| d.target_unix > now_unix).min_by_key(|d| d.target_unix)
    }

    pub fn rollover_all(&mut self, today: Date) {
        let key = today.key();
        if self.pomodoro_day != key {
            self.pomodoro_day = key;
            self.pomodoro_cycles_today = 0;
        }
        for g in &mut self.goals {
            g.rollover(today);
        }
    }
}

// ── 4. Automatic Work vs Personal Time-of-Day Mode ───────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DayMode {
    #[default]
    Auto,
    Work,
    Personal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveMode {
    Work,
    Personal,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModeSchedule {
    pub enabled: bool,
    pub override_mode: DayMode,
    /// Minutes since midnight (default 09:00 = 540).
    pub work_start_min: u16,
    /// Minutes since midnight (default 17:00 = 1020).
    pub work_end_min: u16,
    /// Bitmask Mon=bit0 .. Sun=bit6 (default Mon–Fri = 0b0011111 = 31).
    pub work_days: u8,
    pub work_pins: Vec<String>,
    pub personal_pins: Vec<String>,
}

impl Default for ModeSchedule {
    fn default() -> Self {
        Self { enabled: false, override_mode: DayMode::Auto, work_start_min: 9 * 60, work_end_min: 17 * 60, work_days: 0b001_1111, work_pins: vec![], personal_pins: vec![] }
    }
}

impl ModeSchedule {
    /// Resolve Work vs Personal mode for `weekday` (`0 = Mon .. 6 = Sun`) and `minute_of_day` (`0..1440`).
    pub fn effective(&self, weekday: u8, minute_of_day: u16) -> ActiveMode {
        match self.override_mode {
            DayMode::Work => ActiveMode::Work,
            DayMode::Personal => ActiveMode::Personal,
            DayMode::Auto => {
                let is_workday = (self.work_days & (1u8 << (weekday % 7))) != 0;
                let in_hours = if self.work_start_min <= self.work_end_min {
                    minute_of_day >= self.work_start_min && minute_of_day < self.work_end_min
                } else {
                    minute_of_day >= self.work_start_min || minute_of_day < self.work_end_min
                };
                if is_workday && in_hours {
                    ActiveMode::Work
                } else {
                    ActiveMode::Personal
                }
            }
        }
    }

    /// Return the mode's pinned apps if configured, or `None` to fall back gracefully to `bar.pins`.
    pub fn active_pins(&self, weekday: u8, minute_of_day: u16) -> Option<&[String]> {
        if !self.enabled {
            return None;
        }
        let list = match self.effective(weekday, minute_of_day) {
            ActiveMode::Work => &self.work_pins,
            ActiveMode::Personal => &self.personal_pins,
        };
        (!list.is_empty()).then_some(list.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pomodoro_25_5_15_cycles() {
        let s1 = next_pomodoro(PomodoroPhase::Focus, 0, 25, 5, 15);
        assert_eq!((s1.phase, s1.duration_secs, s1.completed_focus_cycles), (PomodoroPhase::ShortBreak, 300, 1));
        let s2 = next_pomodoro(PomodoroPhase::ShortBreak, 1, 25, 5, 15);
        assert_eq!((s2.phase, s2.duration_secs, s2.completed_focus_cycles), (PomodoroPhase::Focus, 1500, 1));
        let s4 = next_pomodoro(PomodoroPhase::Focus, 3, 25, 5, 15);
        assert_eq!((s4.phase, s4.duration_secs, s4.completed_focus_cycles), (PomodoroPhase::LongBreak, 900, 4));
    }

    #[test]
    fn focus_time_live_top_adds_active_seconds_without_polling() {
        let mut ft = FocusTime::default();
        let d = Date { y: 2026, m: 12, d: 31 };
        ft.add(d, "zed.exe", 600);
        ft.add(d, "brave.exe", 120);
        let top = ft.live_top(d, Some(("zed.exe", 45)));
        assert_eq!(top[0], ("zed.exe".into(), 645));
        assert_eq!(top[1], ("brave.exe".into(), 120));
    }

    #[test]
    fn goals_and_deadlines_track_progress_and_rollover() {
        let d1 = Date { y: 2026, m: 12, d: 30 };
        let d2 = Date { y: 2026, m: 12, d: 31 };
        let mut g = Goal { id: 1, title: "Hydrate".into(), kind: GoalKind::Count { current: 8, target: 8, unit: "cups".into() }, cadence: GoalCadence::Daily, streak: 2, last_reset: d1.key() };
        assert_eq!(g.progress(0), 1.0);
        g.rollover(d2);
        assert_eq!(g.streak, 3);
        assert_eq!(g.progress(0), 0.0);

        let dl = Deadline { id: 1, title: "Release".into(), target_unix: 100_000 + 3 * 86_400 + 5 * 3_600 };
        assert_eq!(dl.countdown(100_000), "3d 5h");
        assert_eq!(dl.countdown(400_000), "Due");
    }

    #[test]
    fn work_vs_personal_schedule_and_override() {
        let mut s = ModeSchedule { enabled: true, work_pins: vec!["zed".into()], personal_pins: vec!["spotify".into()], ..Default::default() };
        // Wednesday 10:30 -> Work
        assert_eq!(s.effective(2, 10 * 60 + 30), ActiveMode::Work);
        assert_eq!(s.active_pins(2, 10 * 60 + 30), Some(&["zed".to_string()][..]));
        // Wednesday 20:00 -> Personal
        assert_eq!(s.effective(2, 20 * 60), ActiveMode::Personal);
        assert_eq!(s.active_pins(2, 20 * 60), Some(&["spotify".to_string()][..]));
        // Saturday 11:00 -> Personal
        assert_eq!(s.effective(5, 11 * 60), ActiveMode::Personal);
        // Manual override -> Work even on Saturday
        s.override_mode = DayMode::Work;
        assert_eq!(s.effective(5, 11 * 60), ActiveMode::Work);
    }
}
