//! Sets the taskbar of Windows to match, so that it stays out of the way when Smoove is not running. `core/quiet.rs` decides what
//! that means. All of it runs on the thread of the taskbar, since Explorer is asked for things.
//!
//! `windows.json` holds what was there before. It is written first, and never over an older one.
use crate::taskbar;
use crate::util::{self, data_dir};
use smooth_core::quiet::{Before, HIDES};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER};
use windows::Win32::UI::WindowsAndMessaging::*;

const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

fn note() -> PathBuf {
    data_dir().join("windows.json")
}
/// Whether Windows is set to match, or was about to be.
pub fn active() -> bool {
    note().exists()
}

/// Set Windows to match, once the taskbar is hidden. Does nothing if that has been done before.
pub fn apply() {
    taskbar::after_hide(|| {
        if !taskbar::enforcing() {
            return;
        }
        let Some((changed, state)) = write(&note(), HKEY_CURRENT_USER, ADVANCED, taskbar::noted()) else { return };
        // What the taskbar goes back to when Smoove ends, for whatever reason: it hides itself.
        if let Some(s) = state {
            taskbar::note_state(s);
        }
        if changed {
            tell();
        }
    });
}
/// Put it back as it was.
pub fn undo() {
    if active() {
        taskbar::after_hide(undo_now);
    }
}
/// The same, on this thread. For the way out, where nothing else is running.
pub fn undo_now() {
    let hidden = taskbar::noted();
    let Some((changed, state)) = undo_in(&note(), HKEY_CURRENT_USER, ADVANCED, || hidden.unwrap_or_else(taskbar::state)) else { return };
    match (state, hidden) {
        // While it is hidden, this is for later.
        (Some(s), Some(_)) => {
            taskbar::note_state(s);
        }
        (Some(s), None) => taskbar::set_state(s),
        _ => {}
    }
    if changed {
        tell();
    }
}

/// What is noted. One that cannot be read says nothing about how things were.
fn noted(file: &Path) -> Option<Before> {
    Before::read(&smooth_core::store::read(file)?)
}
/// Note how things are, then change them. Returns whether a value was changed, and what the taskbar should go back to. `None`: it was done
/// before, or the note could not be written, and nothing has happened.
fn write(file: &Path, root: HKEY, path: &str, taskbar: Option<u32>) -> Option<(bool, Option<u32>)> {
    let mut b = if file.exists() {
        // Not done: it was interrupted between the note and the values.
        noted(file).filter(|b| !b.done)?
    } else {
        Before::plan(|k| util::reg_u32(root, path, k), taskbar)
    };
    smooth_core::store::save(file, &b).ok()?;
    let mut changed = false;
    for (k, w) in &b.values {
        changed |= util::reg_set_u32(root, path, k, w.now).is_ok();
    }
    b.done = true;
    let _ = smooth_core::store::save(file, &b);
    Some((changed, b.taskbar.map(|s| s | HIDES)))
}
/// Returns whether a value was changed, and the state for the taskbar if that has to change too.
fn undo_in(file: &Path, root: HKEY, path: &str, taskbar: impl Fn() -> u32) -> Option<(bool, Option<u32>)> {
    if !file.exists() {
        return None;
    }
    let mut out = (false, None);
    if let Some(b) = noted(file) {
        for (k, v) in b.undo(|k| util::reg_u32(root, path, k)) {
            match v {
                Some(v) => drop(util::reg_set_u32(root, path, &k, v)),
                None => util::reg_delete(root, path, &k),
            }
            out.0 = true;
        }
        out.1 = b.undo_taskbar(taskbar());
    }
    let _ = std::fs::remove_file(file);
    Some(out)
}

/// The message *Settings* sends, so that Explorer looks again.
fn tell() {
    let what = w!("TraySettings");
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 1000, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Under a key and in a file of its own: a test never touches the settings of whoever runs it.
    #[test]
    fn there_and_back_in_the_registry() {
        let file = std::env::temp_dir().join(format!("smoove-quiet-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let path = format!(r"Software\SmooveTest\quiet-{}", std::process::id());
        let root = HKEY_CURRENT_USER;
        let get = |k: &str| util::reg_u32(root, &path, k);
        let set = |k: &str, v| util::reg_set_u32(root, &path, k, v).unwrap();
        set("TaskbarAl", 0);
        set("MMTaskbarEnabled", 1);
        assert_eq!(write(&file, root, &path, Some(0)), Some((true, Some(1))));
        assert_eq!((get("TaskbarAl"), get("MMTaskbarEnabled"), get("TaskbarSd"), get("TaskbarBadges")), (Some(1), Some(0), Some(1), Some(0)));
        // Once more changes nothing, whatever somebody has chosen since.
        set("TaskbarBadges", 1);
        let text = std::fs::read(&file).unwrap();
        assert_eq!(write(&file, root, &path, Some(1)), None);
        assert!(get("TaskbarBadges") == Some(1) && std::fs::read(&file).unwrap() == text);
        assert_eq!(undo_in(&file, root, &path, || 1), Some((true, Some(0))));
        assert!(!file.exists() && undo_in(&file, root, &path, || 1).is_none());
        let after = ["TaskbarAl", "MMTaskbarEnabled", "TaskbarSd", "TaskbarFlashing", "TaskbarBadges"].map(get);
        assert_eq!(after, [Some(0), Some(1), None, None, Some(1)]);
        // It ended between the note and the values: the next start goes on, with what was noted then.
        let half = Before::plan(get, Some(0));
        smooth_core::store::save(&file, &half).unwrap();
        assert_eq!(write(&file, root, &path, Some(1)), Some((true, Some(1))));
        assert_eq!(undo_in(&file, root, &path, || 1), Some((true, Some(0))));
        assert_eq!((get("TaskbarAl"), get("TaskbarSd")), (Some(0), None));
        // A broken file: nothing is known, so nothing is touched.
        std::fs::write(&file, "{").unwrap();
        assert_eq!(write(&file, root, &path, None), None);
        assert_eq!(undo_in(&file, root, &path, || 1), Some((false, None)));
        assert_eq!(get("TaskbarAl"), Some(0));
        // No room for the note: nothing is changed.
        assert_eq!(write(&std::env::temp_dir().join("no\0such"), root, &path, None), None);
        assert_eq!((get("TaskbarAl"), get("TaskbarSd")), (Some(0), None));
        util::reg_delete_tree(root, &path);
    }
}
