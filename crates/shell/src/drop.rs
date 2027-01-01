//! Files and text dragged onto the bar from other programs.
use crate::incoming;
use crate::win::{push, Ev};
use smooth_platform::util::hwnd;
use std::cell::{Cell, RefCell};
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

thread_local! {
    /// What letting go right now would do; the pointer shows it. Judged by the app after each step of the drag.
    static TAKES: Cell<bool> = const { Cell::new(false) };
    /// It would stay with us, and not go on to another program.
    static KEEPS: Cell<bool> = const { Cell::new(false) };
    /// It wants to know which files they are.
    static WANTS: Cell<bool> = const { Cell::new(false) };
    /// For tests: the targets by window, and whether the button is down.
    static TARGETS: RefCell<Vec<(isize, IDropTarget)>> = const { RefCell::new(vec![]) };
    static HELD: Cell<bool> = const { Cell::new(false) };
}
pub fn verdict(takes: bool, keeps: bool) {
    TAKES.set(takes);
    KEEPS.set(keeps);
}
pub fn want() {
    WANTS.set(true);
}

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Whether there is anything we can use in what is being dragged.
    good: Cell<bool>,
    data: RefCell<Option<IDataObject>>,
    /// Draws the dragged picture under the pointer, as Explorer does.
    helper: Option<IDropTargetHelper>,
}

impl Target {
    /// `may`: what the other program allows. Some only let their things be linked to.
    fn effect(&self, may: *mut DROPEFFECT) -> DROPEFFECT {
        let may = if may.is_null() { DROPEFFECT_COPY } else { unsafe { *may } };
        if self.good.get() && TAKES.get() {
            if may.contains(DROPEFFECT_LINK) && !may.contains(DROPEFFECT_COPY) {
                DROPEFFECT_LINK
            } else {
                DROPEFFECT_COPY
            }
        } else {
            DROPEFFECT_NONE
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let ok = crate::take::APP.load(Relaxed) || d.as_ref().is_some_and(incoming::useful);
            self.good.set(ok);
            // Until it is judged: what is ours is not kept again, anything else is.
            let new = !crate::take::OURS.load(Relaxed);
            verdict(new, new);
            WANTS.set(false);
            *self.data.borrow_mut() = d.cloned().filter(|_| ok);
            let effect = self.effect(out);
            if !out.is_null() {
                *out = effect;
            }
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        if WANTS.take() {
            let f = self.data.borrow().as_ref().map(incoming::files).unwrap_or_default();
            if !f.is_empty() {
                push(Ev::Carries(f));
            }
        }
        unsafe {
            let effect = self.effect(out);
            if !out.is_null() {
                *out = effect;
            }
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        self.data.take();
        if self.good.get() {
            push(Ev::Drag(self.win, None));
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let effect = self.effect(out);
        if !out.is_null() {
            unsafe { *out = effect };
        }
        self.data.take();
        if let Some(d) = d.as_ref().filter(|_| self.good.get()) {
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, effect);
                }
            }
            // Read before the answer: after it, the other program may forget what it had.
            push(Ev::Drop(incoming::take(d, effect != DROPEFFECT_NONE && KEEPS.get())));
        }
        Ok(())
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, good: Cell::new(false), data: RefCell::new(None), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
        if std::env::var_os("SMOOVE_DRAG").is_some() {
            TARGETS.with_borrow_mut(|v| v.push((win, t)));
        }
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

pub fn rehearsed() -> bool {
    HELD.get()
}
/// For tests, where nobody touches the real mouse: one step of a drag with the files in `SMOOVE_DRAG`. Steps: come, move, leave,
/// let go, and the end of it all. The answer is what the pointer shows.
pub fn rehearse(win: isize, step: usize, x: i32, y: i32) -> isize {
    let Some(t) = TARGETS.with_borrow(|v| v.iter().find(|t| t.0 == win).map(|t| t.1.clone())) else { return -1 };
    let mut effect = DROPEFFECT_COPY;
    let (at, keys) = (POINTL { x, y }, MODIFIERKEYS_FLAGS(1));
    HELD.set(step < 3);
    unsafe {
        let list = std::env::var("SMOOVE_DRAG").unwrap_or_default();
        let list: Vec<String> = list.split('|').map(|s| s.to_string()).collect();
        let done = match step {
            0 | 3 => match crate::take::files(&list) {
                Ok(d) if step == 0 => t.DragEnter(&d, keys, at, &mut effect),
                Ok(d) => t.Drop(&d, keys, at, &mut effect),
                Err(e) => Err(e),
            },
            1 => t.DragOver(keys, at, &mut effect),
            2 => t.DragLeave(),
            _ => Ok(()),
        };
        if done.is_err() {
            return -2;
        }
    }
    effect.0 as isize
}
