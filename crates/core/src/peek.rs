//! Pure state machine for window Peek: resting on a preview shows that window in its real place.
use crate::config::MotionSpeed;

/// Base hover delay before Peek begins (normal speed).
pub const BASE_DELAY_MS: u64 = 600;

/// Hover delay scaled with the user's motion speed setting.
pub fn delay_ms(speed: MotionSpeed) -> u64 {
    match speed {
        MotionSpeed::Snappy => 420,
        MotionSpeed::Normal => BASE_DELAY_MS,
        MotionSpeed::Relaxed => 780,
    }
}

/// Current phase of Peek.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PeekState {
    #[default]
    Idle,
    /// Pointer is resting on this window's preview; waiting for the delay timer.
    Waiting(isize),
    /// Currently showing this window in its real place.
    Showing(isize),
}

/// Conditions that determine whether Peek is allowed right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Context {
    pub enabled: bool,
    pub in_windows_panel: bool,
    pub game: bool,
    pub covered: bool,
    pub dragging: bool,
    pub minimized: bool,
}

impl Context {
    pub fn allowed(self) -> bool {
        self.enabled && self.in_windows_panel && !self.game && !self.covered && !self.dragging && !self.minimized
    }
}

/// Action the shell should take after a Peek state transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Arm the Peek timer for this window and duration in ms.
    Wait(isize, u64),
    /// Show (or switch to) this window immediately.
    Show(isize),
    /// End Peek and cancel any pending timer.
    Hide,
}

/// Called when the hovered window preview changes (or leaves).
pub fn hover(state: &mut PeekState, hovered: Option<isize>, ctx: Context, speed: MotionSpeed) -> Step {
    let Some(hwnd) = hovered.filter(|_| ctx.allowed()) else {
        return cancel(state);
    };
    match *state {
        PeekState::Showing(cur) if cur == hwnd => Step::Nothing,
        // Moving on to the next preview changes the picture without waiting again.
        PeekState::Showing(_) => {
            *state = PeekState::Showing(hwnd);
            Step::Show(hwnd)
        }
        PeekState::Waiting(cur) if cur == hwnd => Step::Nothing,
        PeekState::Idle | PeekState::Waiting(_) => {
            *state = PeekState::Waiting(hwnd);
            Step::Wait(hwnd, delay_ms(speed))
        }
    }
}

/// Called when the Peek delay timer fires.
pub fn timer_fired(state: &mut PeekState, ctx: Context) -> Step {
    match *state {
        PeekState::Waiting(hwnd) if ctx.allowed() => {
            *state = PeekState::Showing(hwnd);
            Step::Show(hwnd)
        }
        PeekState::Waiting(_) | PeekState::Showing(_) => {
            *state = PeekState::Idle;
            Step::Hide
        }
        PeekState::Idle => Step::Nothing,
    }
}

/// Cancel Peek immediately (moving away, closing panel, dragging, game, or window closed).
pub fn cancel(state: &mut PeekState) -> Step {
    if *state == PeekState::Idle {
        Step::Nothing
    } else {
        *state = PeekState::Idle;
        Step::Hide
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> Context {
        Context { enabled: true, in_windows_panel: true, game: false, covered: false, dragging: false, minimized: false }
    }

    #[test]
    fn starts_after_delay_and_switches_without_waiting_again() {
        let mut s = PeekState::Idle;
        assert_eq!(hover(&mut s, Some(10), ok(), MotionSpeed::Normal), Step::Wait(10, 600));
        assert_eq!(s, PeekState::Waiting(10));
        assert_eq!(timer_fired(&mut s, ok()), Step::Show(10));
        assert_eq!(s, PeekState::Showing(10));

        // Moving to another preview switches immediately.
        assert_eq!(hover(&mut s, Some(20), ok(), MotionSpeed::Normal), Step::Show(20));
        assert_eq!(s, PeekState::Showing(20));

        // Moving away ends it at once.
        assert_eq!(hover(&mut s, None, ok(), MotionSpeed::Normal), Step::Hide);
        assert_eq!(s, PeekState::Idle);
    }

    #[test]
    fn speed_scales_delay() {
        assert!(delay_ms(MotionSpeed::Snappy) < delay_ms(MotionSpeed::Normal));
        assert!(delay_ms(MotionSpeed::Relaxed) > delay_ms(MotionSpeed::Normal));
    }

    #[test]
    fn blocked_for_minimized_alttab_game_fullscreen_drag_and_disabled() {
        let cases = [
            Context { enabled: false, ..ok() },
            Context { in_windows_panel: false, ..ok() },
            Context { game: true, ..ok() },
            Context { covered: true, ..ok() },
            Context { dragging: true, ..ok() },
            Context { minimized: true, ..ok() },
        ];
        for ctx in cases {
            let mut s = PeekState::Idle;
            assert_eq!(hover(&mut s, Some(10), ctx, MotionSpeed::Normal), Step::Nothing);
            assert_eq!(s, PeekState::Idle);

            let mut active = PeekState::Showing(10);
            assert_eq!(hover(&mut active, Some(10), ctx, MotionSpeed::Normal), Step::Hide);
            assert_eq!(active, PeekState::Idle);
        }
    }
}
