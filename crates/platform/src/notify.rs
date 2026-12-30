//! Notifications that other apps show, plus native Windows COM toast activation.
#![allow(non_snake_case)] // for `INotificationActivationCallback`
use crate::sqlite::Db;
use crate::util::{reg_text, take};
use crate::Post;
use smooth_core::notes::NoteItem;
use smooth_core::toast::{self, is_native_toast_window, ActivationType};
use std::collections::{BTreeMap, HashMap};
use std::ffi::CStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

pub type Note = NoteItem;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Full live snapshot from Windows Action Center (`initial` is true on first scan after startup).
    Snapshot { live: Vec<Note>, initial: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    Remove(u32),
    RemoveMany(Vec<u32>),
    Clear(Vec<u32>),
    Wake,
}

#[derive(Clone, Debug)]
pub struct ActivateReq {
    pub aumid: String,
    pub arguments: String,
    pub activation: ActivationType,
    pub inputs: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivateResult {
    Done,
    /// Native foreground COM/UWP activation succeeded; shell should still ensure the window came forward.
    ActivatedForeground,
    FallbackShowApp,
}

#[repr(C)]
struct NotificationUserInputData {
    key: PCWSTR,
    value: PCWSTR,
}

#[interface("53E31837-6600-4A81-9395-75CFFE746F94")]
unsafe trait INotificationActivationCallback: IUnknown {
    fn Activate(&self, app_user_model_id: PCWSTR, invoked_args: PCWSTR, data: *const NotificationUserInputData, count: u32) -> HRESULT;
}

const fn app_prop(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid }
}
const PKEY_AUMID: PROPERTYKEY = app_prop(5);
const PKEY_PACKAGE_PLACE: PROPERTYKEY = app_prop(15);
const PKEY_TOAST_CLSID: PROPERTYKEY = app_prop(26);

static SUPPRESS_BANNERS: AtomicBool = AtomicBool::new(false);
static WAKE: Mutex<Option<(Sender<Cmd>, Option<Instant>)>> = Mutex::new(None);
static CLSID_CACHE: OnceLock<Mutex<HashMap<String, Option<GUID>>>> = OnceLock::new();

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

static HID_TOASTS: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Hide or restore Windows' native bottom-right toast banner window without affecting Action Center or `UserNotificationListener`.
/// Only restores windows that were actually visible when Smoove hid them, preventing empty toast flashes on exit.
pub fn set_suppress_banners(on: bool) {
    SUPPRESS_BANNERS.store(on, SeqCst);
    if on {
        let mut hid = HID_TOASTS.lock().unwrap_or_else(|e| e.into_inner());
        for h in toast_windows() {
            unsafe {
                if IsWindowVisible(h).as_bool() {
                    let _ = ShowWindow(h, SW_HIDE);
                    let id = crate::util::id(h);
                    if !hid.contains(&id) {
                        hid.push(id);
                    }
                }
            }
        }
    } else {
        let prev = std::mem::take(&mut *HID_TOASTS.lock().unwrap_or_else(|e| e.into_inner()));
        for id in prev {
            let h = crate::util::hwnd(id);
            unsafe {
                if IsWindow(Some(h)).as_bool() {
                    let _ = ShowWindow(h, SW_SHOWNA);
                }
            }
        }
    }
}

/// Bring Windows' native toast banner window back on exit, crash recovery, or `--restore`.
pub fn restore_banners() {
    crate::captures::restore();
    set_suppress_banners(false);
}

/// Nudge the notification listener to read a newly arrived toast immediately (debounced).
pub fn wake() {
    if let Ok(mut guard) = WAKE.try_lock() {
        if let Some((tx, last)) = guard.as_mut() {
            let now = Instant::now();
            if last.is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(80)) {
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
            if let Ok(mut list) = HID_TOASTS.try_lock() {
                let id = crate::util::id(h);
                if !list.contains(&id) {
                    list.push(id);
                }
            }
        }
    }
    wake();
    true
}

/// Parse a Windows GUID string with or without braces (`{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`).
pub fn parse_guid(s: &str) -> Option<GUID> {
    let s = s.trim().trim_matches(|c| c == '{' || c == '}');
    let mut parts = s.split('-');
    let d1 = u32::from_str_radix(parts.next()?, 16).ok()?;
    let d2 = u16::from_str_radix(parts.next()?, 16).ok()?;
    let d3 = u16::from_str_radix(parts.next()?, 16).ok()?;
    let p4 = parts.next()?;
    let p5 = parts.next()?;
    if parts.next().is_some() || p4.len() != 4 || p5.len() != 12 || !p4.is_ascii() || !p5.is_ascii() {
        return None;
    }
    let mut d4 = [0u8; 8];
    d4[0] = u8::from_str_radix(&p4[0..2], 16).ok()?;
    d4[1] = u8::from_str_radix(&p4[2..4], 16).ok()?;
    for i in 0..6 {
        d4[2 + i] = u8::from_str_radix(&p5[i * 2..i * 2 + 2], 16).ok()?;
    }
    let g = GUID::from_values(d1, d2, d3, d4);
    (g != GUID::zeroed()).then_some(g)
}

/// Resolve an application's registered `ToastActivatorCLSID` via official Windows registration points.
pub fn resolve_toast_clsid(aumid: &str) -> Option<GUID> {
    let aumid = aumid.trim();
    if aumid.is_empty() {
        return None;
    }
    let key = aumid.to_ascii_lowercase();
    let cache = CLSID_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(&cached) = map.get(&key) {
            return cached;
        }
    }

    let found = lookup_toast_clsid(aumid);
    if let Ok(mut map) = cache.lock() {
        map.insert(key, found);
    }
    found
}

fn lookup_toast_clsid(aumid: &str) -> Option<GUID> {
    // 1. Desktop AUMID registry key (`HKCU` then `HKLM`).
    let sub = format!(r"Software\Classes\AppUserModelId\{aumid}");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(val) = reg_text(root, &sub, "CustomActivator") {
            if let Some(g) = parse_guid(&val) {
                return Some(g);
            }
        }
    }

    // 2. `shell:AppsFolder\{aumid}` property store (`PKEY_AppUserModel_ToastActivatorCLSID` + `AppxManifest.xml`).
    unsafe {
        if let Ok(item) = SHCreateItemInKnownFolder::<_, IShellItem2>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, &HSTRING::from(aumid)) {
            if let Ok(g) = item.GetCLSID(&PKEY_TOAST_CLSID) {
                if g != GUID::zeroed() {
                    return Some(g);
                }
            }
            if let Some((_, app_id)) = aumid.split_once('!') {
                if let Ok(place) = item.GetString(&PKEY_PACKAGE_PLACE) {
                    let place = take(place);
                    if !place.is_empty() {
                        let manifest_path = Path::new(&place).join("AppxManifest.xml");
                        if let Ok(xml) = std::fs::read_to_string(&manifest_path) {
                            if let Some(clsid_str) = toast::parse_manifest_toast_clsid(&xml, app_id) {
                                if let Some(g) = parse_guid(&clsid_str) {
                                    return Some(g);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Start Menu `.lnk` shortcuts matching `PKEY_AppUserModel_ID`.
    let mut roots = vec![];
    if let Some(p) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = std::env::var_os("PROGRAMDATA") {
        roots.push(PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut stack = roots;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                continue;
            }
            if let Some(g) = shortcut_toast_clsid(&path, aumid) {
                return Some(g);
            }
        }
    }
    None
}

fn shortcut_toast_clsid(path: &Path, aumid: &str) -> Option<GUID> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreFromParsingName(&HSTRING::from(path.as_os_str()), None, GPS_DEFAULT).ok()?;
        let id = store.GetValue(&PKEY_AUMID).ok()?.to_string();
        if !id.eq_ignore_ascii_case(aumid) {
            return None;
        }
        let v = store.GetValue(&PKEY_TOAST_CLSID).ok()?;
        parse_guid(&v.to_string())
    }
}

/// Invoke a notification body, button, or inline text reply via Windows' native COM/Shell activation pipeline.
/// Run this on a background thread so slow COM servers never stall the UI loop.
pub fn activate(req: ActivateReq) -> ActivateResult {
    match req.activation {
        ActivationType::System => ActivateResult::Done,
        ActivationType::Protocol => {
            if toast::is_safe_link(&req.arguments) && crate::util::open(&req.arguments) {
                ActivateResult::Done
            } else {
                ActivateResult::FallbackShowApp
            }
        }
        ActivationType::Background | ActivationType::Foreground => {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            if req.activation == ActivationType::Foreground {
                crate::util::earn_foreground();
                crate::wins::let_forward();
            }
            let res = (|| {
                if let Some(clsid) = resolve_toast_clsid(&req.aumid) {
                    if invoke_com_activator(&clsid, &req.aumid, &req.arguments, &req.inputs).is_ok() {
                        return if req.activation == ActivationType::Foreground { ActivateResult::ActivatedForeground } else { ActivateResult::Done };
                    }
                }
                // Fallback for packaged UWP/MSIX apps with launch arguments but no desktop COM activator.
                if req.activation == ActivationType::Foreground && req.aumid.contains('!') && !req.arguments.is_empty() {
                    unsafe {
                        if let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL) {
                            if mgr.ActivateApplication(&HSTRING::from(&req.aumid), &HSTRING::from(&req.arguments), AO_NONE).is_ok() {
                                return ActivateResult::ActivatedForeground;
                            }
                        }
                    }
                }
                if req.activation == ActivationType::Background {
                    ActivateResult::Done
                } else {
                    ActivateResult::FallbackShowApp
                }
            })();
            if com_ok {
                unsafe {
                    CoUninitialize();
                }
            }
            res
        }
    }
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn invoke_com_activator(clsid: &GUID, aumid: &str, args: &str, inputs: &[(String, String)]) -> Result<()> {
    unsafe {
        let cb: INotificationActivationCallback = CoCreateInstance(clsid, None, CLSCTX_LOCAL_SERVER).or_else(|_| CoCreateInstance(clsid, None, CLSCTX_ALL))?;
        let aumid_w = wide_z(aumid);
        let args_w = wide_z(args);
        let pairs: Vec<(Vec<u16>, Vec<u16>)> = inputs.iter().map(|(k, v)| (wide_z(k), wide_z(v))).collect();
        let raw: Vec<NotificationUserInputData> = pairs.iter().map(|(k, v)| NotificationUserInputData { key: PCWSTR(k.as_ptr()), value: PCWSTR(v.as_ptr()) }).collect();
        let ptr = if raw.is_empty() { std::ptr::null() } else { raw.as_ptr() };
        let hr = cb.Activate(PCWSTR(aumid_w.as_ptr()), PCWSTR(args_w.as_ptr()), ptr, raw.len() as u32);
        hr.ok()
    }
}

/// The list that Windows itself keeps.
fn list_file() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DbStamp {
    db_len: u64,
    db_mod: SystemTime,
    db_hdr: [u8; 32],
    wal_len: u64,
    wal_mod: SystemTime,
    wal_hdr: [u8; 32],
    shm_hdr: [u8; 48],
}

/// Length, time and beginning of a file, opened once.
fn front_of<const N: usize>(p: &Path) -> Option<(u64, SystemTime, [u8; N])> {
    let mut f = std::fs::File::open(p).ok()?;
    let m = f.metadata().ok()?;
    let mut buf = [0u8; N];
    let _ = f.read(&mut buf);
    Some((m.len(), m.modified().ok()?, buf))
}
fn beside(list: &Path, end: &str) -> PathBuf {
    let mut p = list.as_os_str().to_os_string();
    p.push(end);
    p.into()
}
/// The head of the index of the log. Every commit changes it, so while it stays the same there is no need to look at the rest.
fn index(list: &Path) -> Option<[u8; 48]> {
    front_of(&beside(list, "-shm")).map(|f| f.2).filter(|h| h.iter().any(|b| *b != 0))
}

/// Changes whenever `wpndatabase.db` commits a transaction — including when SQLite reuses
/// pre-allocated WAL space (detected via the `-shm` WAL-index `iChange`/`mxFrame` header).
/// Treats a missing `-wal` file (e.g. after checkpoint) as a valid empty sentinel so the listener
/// never falls into a tight fallback scan loop.
fn stamp(list: &Path) -> Option<DbStamp> {
    let (db_len, db_mod, db_hdr) = front_of(list)?;
    let (wal_len, wal_mod, wal_hdr) = front_of(&beside(list, "-wal")).unwrap_or((0, std::time::UNIX_EPOCH, [0; 32]));
    let shm_hdr = front_of(&beside(list, "-shm")).map_or([0; 48], |f| f.2);
    Some(DbStamp { db_len, db_mod, db_hdr, wal_len, wal_mod, wal_hdr, shm_hdr })
}

/// Read rich toast XML + tag/group + NotificationData bindings from `wpndatabase.db` for the given IDs.
/// Returns a map keyed by notification ID so any missing row falls back per-item to WinRT `ask(&n)`.
fn read_db(ids: &[u32], known: &[Note]) -> HashMap<u32, Note> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime, COALESCE(n.Tag, ''), COALESCE(n.\"Group\", '') FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    const DATA: &CStr = c"SELECT Key, Value FROM NotificationData WHERE NotificationId = ?1";

    let mut out = HashMap::new();
    let Some(path) = list_file() else { return out };
    let Some(db) = Db::open(&path) else { return out };
    for &id in ids {
        let Some([xml, sender, at, tag, group]) = db.rows(ONE, id as i64).and_then(|mut r| r.pop()).and_then(|r| <[String; 5]>::try_from(r).ok()) else { continue };
        let data_map: Option<BTreeMap<String, String>> =
            db.rows(DATA, id as i64).filter(|rows| !rows.is_empty()).map(|rows| rows.into_iter().filter_map(|r| <[String; 2]>::try_from(r).ok().map(|[k, v]| (k, v))).collect());
        let parsed = toast::parse(&xml, data_map.as_ref());
        let app = known.iter().find(|n| n.aumid == sender && !n.app.is_empty()).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone());
        let at_sec = at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600;
        out.insert(
            id,
            Note {
                id,
                uid: 0,
                app,
                aumid: sender,
                tag,
                group,
                title: parsed.title,
                body: parsed.body,
                attribution: parsed.attribution,
                at: at_sec,
                face: parsed.face,
                hero: parsed.hero,
                link: parsed.link,
                launch: parsed.launch,
                launch_type: parsed.launch_type,
                progress: parsed.progress,
                inputs: parsed.inputs,
                actions: parsed.actions,
                active: true,
            },
        );
    }
    out
}

/// Official WinRT fallback, used per-item whenever `wpndatabase.db` doesn't have the row yet.
fn ask(n: &UserNotification) -> Result<Note> {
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
    let aumid = info.as_ref().and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let app = info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| crate::apps::sender_name(&aumid));
    Ok(Note {
        id: n.Id()?,
        uid: 0,
        app,
        aumid,
        tag: String::new(),
        group: String::new(),
        title,
        body: lines.join("\n"),
        attribution: String::new(),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        hero: None,
        link: None,
        launch: String::new(),
        launch_type: ActivationType::Foreground,
        progress: None,
        inputs: vec![],
        actions: vec![],
        active: true,
    })
}

/// Lightweight WAL/SHM header check interval as safety net alongside event-driven `NotificationChanged` + WinEvent `wake()`.
const LOOK: Duration = Duration::from_secs(2);
const ANYWAY: Duration = Duration::from_secs(60);
/// How often everything about the list is looked at, and not only the index.
const WHOLE: Duration = Duration::from_secs(10);

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    if let Ok(mut guard) = WAKE.lock() {
        *guard = Some((tx.clone(), None));
    }
    let wake_tx = tx.clone();
    let file = list_file();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }

        // Subscribe to Windows' own notification-changed event for instant, zero-polling wakeups.
        let _event_token = l
            .NotificationChanged(&TypedEventHandler::<UserNotificationListener, UserNotificationChangedEventArgs>::new(move |_, _| {
                let _ = wake_tx.send(Cmd::Wake);
                Ok(())
            }))
            .ok();

        let mut last: Vec<Note> = vec![];
        let mut initial = true;
        let mut late = 0u32;
        let (mut stamped, mut asked) = (None::<DbStamp>, Instant::now());
        let mut whole = Instant::now();
        let (mut check, mut retries) = (true, 0u32);

        let handle_cmd = |cmd: Cmd, check: &mut bool, retries: &mut u32| match cmd {
            Cmd::Remove(id) => {
                if id != 0 {
                    let _ = l.RemoveNotification(id);
                }
                *check = true;
            }
            Cmd::RemoveMany(ids) => {
                for id in ids {
                    if id != 0 {
                        let _ = l.RemoveNotification(id);
                    }
                }
                *check = true;
            }
            Cmd::Clear(ids) => {
                for id in ids {
                    if id != 0 {
                        let _ = l.RemoveNotification(id);
                    }
                }
                if let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) {
                    for n in &list {
                        if let Ok(id) = n.Id() {
                            let _ = l.RemoveNotification(id);
                        }
                    }
                }
                let _ = l.ClearNotifications();
                *check = true;
            }
            Cmd::Wake => {
                *check = true;
                *retries = (*retries).max(3);
            }
        };

        loop {
            let wait = if check {
                Duration::ZERO
            } else if late > 0 || retries > 0 {
                Duration::from_millis(120)
            } else {
                LOOK
            };
            match rx.recv_timeout(wait) {
                Ok(cmd) => handle_cmd(cmd, &mut check, &mut retries),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            while let Ok(cmd) = rx.try_recv() {
                handle_cmd(cmd, &mut check, &mut retries);
            }

            let do_check = std::mem::take(&mut check);
            let same = |f: &Path| stamped.as_ref().is_some_and(|s| index(f) == Some(s.shm_hdr));
            if !do_check && late == 0 && retries == 0 && whole.elapsed() < WHOLE && asked.elapsed() < ANYWAY && file.as_deref().is_some_and(same) {
                continue;
            }
            whole = Instant::now();
            let now_stamp = file.as_deref().and_then(stamp);
            if !do_check && late == 0 && retries == 0 && now_stamp.is_some() && now_stamp == stamped && asked.elapsed() < ANYWAY {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                retries = 0;
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { continue };
            let raw_items: Vec<(u32, UserNotification)> = (&list).into_iter().filter_map(|n| n.Id().ok().map(|id| (id, n))).collect();
            let ids: Vec<u32> = raw_items.iter().map(|(id, _)| *id).collect();
            (stamped, asked) = (now_stamp, Instant::now());

            let mut db_map = read_db(&ids, &last);
            let missing_in_db = ids.iter().any(|id| !db_map.contains_key(id));
            // Give SQLite one brief retry if a brand-new toast hasn't hit the WAL yet, but ALWAYS fall back to WinRT `ask` so nothing is ever lost.
            late = if missing_in_db && late < 4 { late + 1 } else { 0 };

            let mut live = Vec::with_capacity(raw_items.len());
            for (id, un) in raw_items {
                if let Some(note) = db_map.remove(&id) {
                    live.push(note);
                } else if let Ok(note) = ask(&un) {
                    live.push(note);
                }
            }
            live.retain(|n| !n.title.is_empty() || !n.body.is_empty() || n.face.is_some() || n.hero.is_some());
            live.sort_by_key(|n| std::cmp::Reverse(n.at));

            if live != last || initial {
                let is_init = initial;
                initial = false;
                retries = 0;
                last = live.clone();
                post(Event::Snapshot { live, initial: is_init });
            } else {
                retries = retries.saturating_sub(1);
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_installed_whatsapp_toast_clsid_if_present() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        // Only asserts when WhatsApp Desktop is installed on this PC.
        if unsafe { SHCreateItemInKnownFolder::<_, IShellItem2>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, w!("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App")) }.is_ok() {
            let g = resolve_toast_clsid("5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App");
            assert!(g.is_some(), "WhatsApp Desktop ToastActivatorCLSID should resolve from AppxManifest.xml / AppsFolder");
        }
    }

    #[test]
    fn parses_valid_and_invalid_guids() {
        let g = parse_guid("{bebd6a5e-1b14-4a57-a195-c772d28b6d15}").unwrap();
        assert_eq!(g, parse_guid("BEBD6A5E-1B14-4A57-A195-C772D28B6D15").unwrap());
        assert!(parse_guid("00000000-0000-0000-0000-000000000000").is_none());
        assert!(parse_guid("not-a-guid").is_none());
        assert!(parse_guid("").is_none());
    }

    #[test]
    fn the_stamp_detects_in_place_shm_and_wal_updates() {
        use std::io::Write;
        let list = std::env::temp_dir().join(format!("smoove-notes-{}.db", std::process::id()));
        let log = PathBuf::from(format!("{}-wal", list.display()));
        let shm = PathBuf::from(format!("{}-shm", list.display()));
        std::fs::write(&list, "list").unwrap();
        let without_wal = stamp(&list);
        assert!(without_wal.is_some(), "missing -wal must still produce a valid sentinel stamp so idle polling stays quiet");
        let mut open = std::fs::File::create(&log).unwrap();
        std::fs::write(&shm, [0u8; 48]).unwrap();
        let before = stamp(&list);
        assert!(before.is_some() && before == stamp(&list) && before != without_wal);
        // Overwrite -shm in place without changing file size: must change the stamp!
        let mut buf = [0u8; 48];
        buf[16] = 7;
        std::fs::write(&shm, buf).unwrap();
        let after_shm = stamp(&list);
        assert_eq!(index(&list), after_shm.as_ref().map(|s| s.shm_hdr), "the quick look sees the same");
        assert!(index(&list) != before.as_ref().map(|s| s.shm_hdr), "and notices what has changed");
        assert_ne!(before, after_shm);
        open.write_all(b"one more").unwrap();
        let after_wal = stamp(&list);
        drop(open);
        let _ = (std::fs::remove_file(&list), std::fs::remove_file(&log), std::fs::remove_file(&shm));
        assert_ne!(after_shm, after_wal);
    }

    #[test]
    fn native_toast_banner_hides_and_restores_cleanly() {
        // `restore_banners()` calls `captures::restore()`, which would unhide `captures::tests::STAND_IN`
        // if this test runs concurrently with `captures::tests`.
        let _captures_guard = crate::captures::test_lock();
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
            assert_eq!(unsafe { IsWindowVisible(h).as_bool() }, orig, "native toast window visibility should match original state without flashing hidden windows");
        }
    }
}
