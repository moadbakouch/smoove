//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use smooth_core::toast::{face, is_native_toast_window, lines, link, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Remove(u32),
    Clear,
    Wake,
}

static SUPPRESS_BANNERS: AtomicBool = AtomicBool::new(false);
static WAKE: Mutex<Option<(Sender<Cmd>, Option<Instant>)>> = Mutex::new(None);

pub fn suppress_banners() -> bool {
    SUPPRESS_BANNERS.load(SeqCst)
}

fn is_toast_window(h: HWND) -> bool {
    unsafe {
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, &mut cls) as usize;
        if n == 0 || String::from_utf16_lossy(&cls[..n]) != "Windows.UI.Core.CoreWindow" {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        let (w, ht) = (r.right - r.left, r.bottom - r.top);
        if w <= 100 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let Some(exe) = crate::util::process_path(pid) else { return false };
        let mut title = [0u16; 128];
        let tn = GetWindowTextW(h, &mut title) as usize;
        let title = String::from_utf16_lossy(&title[..tn]);
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let screen_h = if GetMonitorInfoW(mon, &mut mi).as_bool() { mi.rcMonitor.bottom - mi.rcMonitor.top } else { 0 };
        is_native_toast_window("Windows.UI.Core.CoreWindow", &exe, &title, w, ht, screen_h)
    }
}

/// Windows' native toast banner host windows (found via `FindWindowExW` because `EnumWindows` omits immersive Z-bands).
pub fn toast_windows() -> Vec<HWND> {
    let mut out = vec![];
    unsafe {
        let mut after = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), None) {
            if is_toast_window(h) {
                out.push(h);
            }
            after = Some(h);
        }
    }
    out
}

/// Hide or restore Windows' native bottom-right toast banner window without affecting Action Center or `UserNotificationListener`.
pub fn set_suppress_banners(on: bool) {
    SUPPRESS_BANNERS.store(on, SeqCst);
    for h in toast_windows() {
        unsafe {
            let _ = ShowWindow(h, if on { SW_HIDE } else { SW_SHOWNA });
        }
    }
}

/// Bring Windows' native toast banner window back on exit, crash recovery, or `--restore`.
pub fn restore_banners() {
    set_suppress_banners(false);
}

/// Nudge the notification listener to read a newly arrived toast immediately (debounced).
pub fn wake() {
    if let Ok(mut guard) = WAKE.try_lock() {
        if let Some((tx, last)) = guard.as_mut() {
            let now = Instant::now();
            if last.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(100)) {
                *last = Some(now);
                let _ = tx.send(Cmd::Wake);
            }
        }
    }
}

/// Called from the high-priority WinEvent hook thread. Returns `true` if `h` is Windows' native toast banner window,
/// hides it immediately when banner suppression is active, and wakes the notification listener.
pub fn suppress_toast_now(h: HWND) -> bool {
    if !is_toast_window(h) {
        return false;
    }
    unsafe {
        if suppress_banners() && IsWindowVisible(h).as_bool() {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    wake();
    true
}

/// The list that Windows itself keeps.
fn list_file() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
/// Changes whenever that list does. What is new goes into a file next to it first. They are opened for this: the folder only
/// hears about the size and the time once a file is closed. `None` when there is nothing to go by.
fn stamp(list: &Path) -> Option<[(u64, SystemTime); 2]> {
    let of = |p: &Path| std::fs::File::open(p).and_then(|f| f.metadata()).and_then(|m| Ok((m.len(), m.modified()?))).ok();
    let mut log = list.as_os_str().to_os_string();
    log.push("-wal");
    Some([of(list)?, of(Path::new(&log))?])
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&list_file()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
    })
}

/// How often to check the WAL file's size/mtime (cheap metadata only; WinRT/SQLite are skipped when unchanged),
/// and how often to ask Windows anyway as a safety net.
const LOOK: Duration = Duration::from_millis(250);
const ANYWAY: Duration = Duration::from_secs(60);

/// Removing or clearing a notification through the listener does not always take: Windows keeps handing
/// the same ones back, so they would reappear. We remember the ids the user got rid of and leave them out
/// until Windows drops them for good. `present` are the ids it lists now; `cleared` means the user just
/// cleared everything.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32], cleared: bool) {
    if cleared {
        gone.extend(present.iter().copied());
    }
    // Once Windows forgets one, so do we, so a later notification may reuse its id.
    gone.retain(|id| present.contains(id));
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    if let Ok(mut guard) = WAKE.lock() {
        *guard = Some((tx.clone(), None));
    }
    let file = list_file();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        // The ones the user removed or cleared, kept out until Windows stops listing them.
        let mut gone: HashSet<u32> = HashSet::new();
        let (mut stamped, mut asked) = (None, Instant::now());
        // `refresh`: re-apply local removals even if Windows returns the same IDs.
        // `check`: query Windows right away without waiting on the stamp cache.
        let (mut cleared, mut refresh, mut check, mut retries) = (false, false, true, 0u32);
        loop {
            let wait = if check {
                Duration::ZERO
            } else if late > 0 || retries > 0 {
                Duration::from_millis(120)
            } else {
                LOOK
            };
            match rx.recv_timeout(wait) {
                Ok(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    gone.insert(id);
                    refresh = true;
                    check = true;
                }
                Ok(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    cleared = true;
                    refresh = true;
                    check = true;
                }
                Ok(Cmd::Wake) => {
                    check = true;
                    retries = 3;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            // Drain any queued bursts so we run one clean query.
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    Cmd::Remove(id) => {
                        let _ = l.RemoveNotification(id);
                        gone.insert(id);
                        refresh = true;
                        check = true;
                    }
                    Cmd::Clear => {
                        let _ = l.ClearNotifications();
                        cleared = true;
                        refresh = true;
                        check = true;
                    }
                    Cmd::Wake => {
                        check = true;
                        retries = 3;
                    }
                }
            }
            // Asking Windows takes some 30 ms of work each time, and most of the time there is nothing new.
            let now = file.as_deref().and_then(stamp);
            let do_check = std::mem::take(&mut check);
            if !do_check && !refresh && late == 0 && retries == 0 && now.is_some() && now == stamped && asked.elapsed() < ANYWAY {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                retries = 0;
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            (stamped, asked) = (now, Instant::now());
            still_gone(&mut gone, &ids, std::mem::take(&mut cleared));
            let do_refresh = std::mem::take(&mut refresh);
            if !do_refresh && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                retries = retries.saturating_sub(1);
                continue;
            }
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 { ids } else { vec![] };
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty() || n.face.is_some());
            // Leave out the ones the user got rid of, so a closed panel stays cleared.
            now.retain(|n| !gone.contains(&n.id));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            if !new.is_empty() {
                retries = 0;
            } else {
                retries = retries.saturating_sub(1);
            }
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_notifications_stay_gone_until_windows_drops_them() {
        let mut gone = HashSet::new();
        // The user clears while 1, 2 and 3 are listed: all are remembered.
        still_gone(&mut gone, &[1, 2, 3], true);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows keeps handing the same ones back: still left out, so the reopened panel is empty.
        still_gone(&mut gone, &[3, 2, 1], false);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows finally drops 2: forgotten, the other two stay out.
        still_gone(&mut gone, &[1, 3], false);
        assert_eq!(gone, HashSet::from([1, 3]));
        // A genuinely new notification is not held back.
        still_gone(&mut gone, &[1, 3, 4], false);
        assert!(!gone.contains(&4));
        // Once they all leave, nothing is remembered and an id may be reused.
        still_gone(&mut gone, &[], false);
        assert!(gone.is_empty());
    }

    #[test]
    fn the_stamp_follows_a_file_that_stays_open() {
        use std::io::Write;
        let list = std::env::temp_dir().join(format!("smoove-notes-{}.db", std::process::id()));
        let log = PathBuf::from(format!("{}-wal", list.display()));
        std::fs::write(&list, "list").unwrap();
        assert_eq!(stamp(&list), None, "without the second file there is nothing to go by");
        let mut open = std::fs::File::create(&log).unwrap();
        let before = stamp(&list);
        assert!(before.is_some() && before == stamp(&list));
        open.write_all(b"one more").unwrap();
        let after = stamp(&list);
        drop(open);
        let _ = (std::fs::remove_file(&list), std::fs::remove_file(&log));
        assert_ne!(before, after);
    }

    #[test]
    fn one_removed_notification_does_not_come_back() {
        // The user dismissed 7 while 7 and 8 were listed.
        let mut gone = HashSet::from([7]);
        still_gone(&mut gone, &[7, 8], false);
        assert!(gone.contains(&7), "held back while Windows still lists it");
        still_gone(&mut gone, &[8], false);
        assert!(gone.is_empty(), "forgotten once Windows drops it");
    }

    #[test]
    fn native_toast_banner_hides_and_restores_cleanly() {
        let windows = toast_windows();
        let was_visible: Vec<(HWND, bool)> = windows.iter().map(|&h| (h, unsafe { IsWindowVisible(h).as_bool() })).collect();
        set_suppress_banners(true);
        assert!(suppress_banners());
        for &(h, _) in &was_visible {
            assert!(!unsafe { IsWindowVisible(h).as_bool() }, "native toast window should be hidden while suppressed");
        }
        restore_banners();
        assert!(!suppress_banners());
        for &(h, orig) in &was_visible {
            assert!(unsafe { IsWindowVisible(h).as_bool() }, "native toast window should be restored");
            if !orig {
                unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
    }
}
