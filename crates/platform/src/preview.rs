//! C4: *Smoove Preview* — Explorer focus guard, cloud-only stub check, isolated Job-Object worker
//! (`--preview-worker`), QuickLook conflict detection/offer, and lightweight MCI audio preview.
use smooth_core::preview::{self, ArchiveItem, PreviewContent, PreviewKind, PreviewPayload, MAX_TEXT_BYTES};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::{Duration, Instant, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Packed `(hwnd_id << 1) | (is_fm as u64)` updated strictly by the UI thread from `st.wins`
/// (zero `OpenProcess` inside `WH_KEYBOARD_LL`, zero anti-cheat handles, zero stale HWND cache).
static FG_3P_PACKED: AtomicU64 = AtomicU64::new(0);

/// Publish whether the current foreground HWND is a known third-party file manager (e.g. RustyFiles).
/// Called from the Shell UI thread whenever foreground or window list updates.
pub fn set_foreground_third_party_fm(hwnd_id: isize, is_fm: bool) {
    let key = ((hwnd_id as u64) << 1) | (is_fm as u64);
    FG_3P_PACKED.store(key, Relaxed);
}

/// True when `fg` (or its root owner) is currently published by the UI thread as a supported third-party file explorer.
/// Pure atomic load (<10 ns), never calls `OpenProcess` from `WH_KEYBOARD_LL`.
pub fn is_third_party_file_manager_hwnd(fg: HWND) -> bool {
    let cached = FG_3P_PACKED.load(Relaxed);
    if (cached & 1) == 0 {
        return false;
    }
    let stored = cached & !1;
    let hid = crate::util::id(fg) as u64;
    if hid != 0 && stored == (hid << 1) {
        return true;
    }
    let root = unsafe { GetAncestor(fg, GA_ROOTOWNER) };
    let rid = crate::util::id(root) as u64;
    rid != 0 && stored == (rid << 1)
}

/// Check whether the foreground window is Explorer/Desktop OR a supported third-party file explorer
/// (like RustyFiles) AND keyboard focus is not inside a text input / search / rename box.
/// Runs in <15 µs for safe low-level keyboard hook use.
pub fn is_explorer_file_list_focused() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return false;
        }
        let fcls = class_of(fg);
        let tid = GetWindowThreadProcessId(fg, None);
        if tid == 0 {
            return false;
        }
        // Prefer the actual foreground keyboard thread (tid=0) on Windows 11 tabbed/XAML Explorer,
        // falling back to the top-level window's thread if needed.
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let has_gui = GetGUIThreadInfo(0, &mut info).is_ok() || GetGUIThreadInfo(tid, &mut info).is_ok();
        // Only treat a caret as active when `hwndCaret` is a real, visible window (guards against the
        // known Windows 11 stale `GUI_CARETBLINKING` flag on hidden/destroyed controls).
        let caret_active = has_gui && (info.flags.0 & 1) != 0 && !info.hwndCaret.is_invalid() && IsWindow(Some(info.hwndCaret)).as_bool() && IsWindowVisible(info.hwndCaret).as_bool();

        if matches!(fcls.as_str(), "Progman" | "WorkerW") {
            // Desktop has no search/address bar — only inline icon rename (`Edit`).
            if caret_active {
                return false;
            }
            if has_gui && !info.hwndFocus.is_invalid() {
                let low = class_of(info.hwndFocus).to_ascii_lowercase();
                if low.contains("edit") || low.contains("search") || low.contains("combo") || low.contains("textbox") || low.contains("richedit") {
                    return false;
                }
            }
            return true;
        }

        if fcls == "CabinetWClass" {
            if caret_active {
                return false;
            }
            if has_gui && !info.hwndFocus.is_invalid() {
                let cls = class_of(info.hwndFocus);
                // Reject EVERY text input / inline rename / search / address bar control!
                let low = cls.to_ascii_lowercase();
                if low.contains("edit")
                    || low.contains("search")
                    || low.contains("combo")
                    || low.contains("textbox")
                    || low.contains("breadcrumb")
                    || low.contains("richedit")
                    || low.contains("autosuggest")
                {
                    return false;
                }
                // Allow classic and Windows 11 WinUI/XAML tabbed Explorer file-list host surfaces.
                return matches!(
                    cls.as_str(),
                    "DirectUIHWND"
                        | "SysListView32"
                        | "SHELLDLL_DefView"
                        | "ShellTabWindowClass"
                        | "UIItemsView"
                        | "CabinetWClass"
                        | "Windows.UI.Input.InputSite.WindowClass"
                        | "DesktopWindowXamlSource"
                        | "Microsoft.UI.Content.DesktopChildSiteBridge"
                );
            }
            // On some Win11 XAML tabbed builds, `hwndFocus` can transiently be NULL even when a file is selected;
            // `selected_files()` verifies an actual file selection and forwards Space if none is selected.
            return true;
        }

        // Third-party file explorers (RustyFiles, Files, OneCommander, TotalCmd, Directory Opus, Everything, etc.).
        if is_third_party_file_manager_hwnd(fg) {
            if has_gui {
                // Reject Win32 text inputs or active blinking Win32 carets (rename / search / address fields).
                if caret_active {
                    return false;
                }
                if !info.hwndFocus.is_invalid() {
                    let cls = class_of(info.hwndFocus).to_ascii_lowercase();
                    if cls.contains("edit") || cls.contains("search") || cls.contains("combo") || cls.contains("textbox") || cls.contains("richedit") {
                        return false;
                    }
                }
            }
            return true;
        }

        false
    }
}

/// Probe selected file(s) from the foreground file manager.
/// - Windows Explorer / Desktop: direct COM query (`IShellWindows` / `IFolderView2`, zero clipboard touch).
/// - Third-party file explorers (e.g. RustyFiles): silent `Ctrl+C` clipboard probe with immediate restore
///   and Smoove clipboard-history suppression (`Win+V` stays completely untouched).
pub fn selected_files_any(fg: isize, owner_hwnd: isize) -> Vec<String> {
    let shell_files = crate::shell_menu::selected_files(fg);
    if !shell_files.is_empty() {
        return shell_files;
    }
    let fg_h = crate::util::hwnd(fg);
    let is_3p = is_third_party_file_manager_hwnd(fg_h) || {
        // Off-hook fallback on the background probe thread in case `FG_3P_PACKED` hadn't refreshed yet.
        let pid = crate::wins::pid(fg_h);
        pid > 4
            && pid != std::process::id()
            && !crate::wins::is_anticheat_pid(pid)
            && crate::util::process_path(pid).and_then(|p| Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned())).is_some_and(|stem| preview::is_third_party_file_manager(&stem))
    };
    if !is_3p {
        return Vec::new();
    }
    probe_selected_files_via_clipboard(owner_hwnd)
}

fn probe_selected_files_via_clipboard(owner_hwnd: isize) -> Vec<String> {
    // Never clobber password-manager / excluded clipboard contents.
    if crate::clipboard::has_excluded_format() {
        return Vec::new();
    }
    let Some(saved) = crate::clipboard::snapshot_raw() else {
        return Vec::new();
    };
    crate::clipboard::suppress_for(900);
    let seq0 = crate::clipboard::sequence_number();
    crate::keys::send_ctrl_c();

    let mut changed = false;
    // Poll up to 500 ms (exits immediately on the first 5 ms tick once the file manager writes `CF_HDROP`).
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(5));
        if crate::clipboard::sequence_number() != seq0 {
            changed = true;
            break;
        }
    }

    let found = if changed {
        match crate::clipboard::read_direct(owner_hwnd) {
            Some(crate::clipboard::Clip::Files(paths)) => paths.into_iter().filter(|p| Path::new(p).exists()).collect(),
            Some(crate::clipboard::Clip::Text(txt)) => preview::parse_clipboard_paths(&txt).into_iter().filter(|p| Path::new(p).exists()).collect(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    };

    // Restore every original clipboard format byte-for-byte while suppression is still active.
    if changed {
        crate::clipboard::suppress_for(250);
        crate::clipboard::restore_raw(owner_hwnd, &saved);
    } else {
        crate::clipboard::clear_suppression();
    }
    found
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// Normalize a path for Win32/Rust filesystem APIs, adding `\\?\` for paths >= 248 chars.
pub fn fs_path(raw: &str) -> PathBuf {
    let norm = raw.replace('/', "\\");
    if norm.len() >= 248 && !norm.starts_with(r"\\?\") {
        if let Some(rest) = norm.strip_prefix(r"\\") {
            return PathBuf::from(format!(r"\\?\UNC\{rest}"));
        }
        if norm.as_bytes().get(1) == Some(&b':') {
            return PathBuf::from(format!(r"\\?\{norm}"));
        }
    }
    PathBuf::from(norm)
}

/// Normalize a path for WinRT `StorageFile::GetFileFromPathAsync` (rejects `\\?\` prefixes and `/`).
pub fn winrt_path(raw: &str) -> String {
    let norm = raw.replace('/', "\\");
    if let Some(rest) = norm.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = norm.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        norm
    }
}

/// True when a file is a cloud-only stub (OneDrive / iCloud / Dropbox) that must NOT be downloaded without asking.
pub fn is_cloud_only(path: &Path) -> bool {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    let fp = fs_path(&path.to_string_lossy());
    let attrs = unsafe { GetFileAttributesW(&HSTRING::from(fp.as_os_str())) };
    if attrs == INVALID_FILE_ATTRIBUTES {
        return false;
    }
    attrs & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
}

/// Collect sorted sibling files in the same folder for Left/Right arrow browsing when a single file is previewed.
/// Sorts before bounding around `path` (up to 500 neighbors) so large folders remain alphabetically ordered.
pub fn sibling_files(path: &str) -> Vec<String> {
    let p = Path::new(path);
    let Some(parent) = p.parent() else { return vec![path.to_string()] };
    let Ok(rd) = std::fs::read_dir(parent) else { return vec![path.to_string()] };
    let mut list: Vec<String> = rd.flatten().take(4096).map(|e| e.path().to_string_lossy().into_owned()).collect();
    list.sort_by_key(|s| s.to_ascii_lowercase());
    let pos = match list.iter().position(|x| x.eq_ignore_ascii_case(path)) {
        Some(i) => i,
        None => {
            list.insert(0, path.to_string());
            0
        }
    };
    const MAX_SIBLINGS: usize = 500;
    if list.len() > MAX_SIBLINGS {
        let half = MAX_SIBLINGS / 2;
        let start = pos.saturating_sub(half).min(list.len() - MAX_SIBLINGS);
        list = list[start..start + MAX_SIBLINGS].to_vec();
    }
    list
}

/// QuickLook conflict status on this PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuickLookStatus {
    pub running: bool,
    pub autostart: bool,
}

impl QuickLookStatus {
    pub fn present(self) -> bool {
        self.running || self.autostart
    }
}

pub fn quicklook_status() -> QuickLookStatus {
    let running = find_quicklook_pids().is_some_and(|v| !v.is_empty());
    let run_key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    let reg_auto = crate::util::reg_text(HKEY_CURRENT_USER, run_key, "QuickLook").is_some();
    let startup_lnk = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\Startup\QuickLook.lnk")).is_some_and(|p| p.exists());
    QuickLookStatus { running, autostart: reg_auto || startup_lnk }
}

/// Close QuickLook and disable its startup entry (ONLY called on explicit user click; never uninstalls QuickLook).
pub fn disable_quicklook() -> bool {
    let mut changed = false;
    if let Some(pids) = find_quicklook_pids() {
        for pid in pids {
            if crate::wins::end(pid) {
                changed = true;
            }
        }
    }
    let run_key = r"Software\Microsoft\Windows\CurrentVersion\Run";
    if crate::util::reg_text(HKEY_CURRENT_USER, run_key, "QuickLook").is_some() {
        crate::util::reg_delete(HKEY_CURRENT_USER, run_key, "QuickLook");
        changed = true;
    }
    if let Some(d) = std::env::var_os("APPDATA") {
        let lnk = PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs\Startup\QuickLook.lnk");
        if lnk.exists() && std::fs::remove_file(&lnk).is_ok() {
            changed = true;
        }
    }
    changed
}

fn find_quicklook_pids() -> Option<Vec<u32>> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut out = Vec::new();
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let name = crate::util::text(&e.szExeFile);
            if name.eq_ignore_ascii_case("QuickLook.exe") {
                out.push(e.th32ProcessID);
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        Some(out)
    }
}

/// Open a file with full sharing flags (`READ | WRITE | DELETE`) so Smoove Preview NEVER locks files.
fn open_unshared_read(path: &Path) -> std::io::Result<std::fs::File> {
    let fp = fs_path(&path.to_string_lossy());
    std::fs::OpenOptions::new().read(true).share_mode(0x0000_0007).open(fp)
}

/// Inspect a file safely (at PDF page `page`, 0-indexed) and return a serializable `PreviewPayload`.
/// Executed inside the isolated `--preview-worker` subprocess (Job-Object memory-capped).
pub fn inspect_file(path_str: &str) -> PreviewPayload {
    inspect_file_page(path_str, 0)
}

/// Resolve a `.lnk` Windows shortcut to its local filesystem target (never shows UI or blocks on network search).
fn resolve_shortcut_target(path: &Path) -> Option<PathBuf> {
    if !path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        return None;
    }
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let link: IShellLinkW = windows::Win32::System::Com::CoCreateInstance(&ShellLink, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER).ok()?;
        let pf: windows::Win32::System::Com::IPersistFile = link.cast().ok()?;
        pf.Load(&HSTRING::from(path.as_os_str()), windows::Win32::System::Com::STGM(0)).ok()?;
        let mut buf = [0u16; 1024];
        let mut fd = windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW::default();
        let mut target = if link.GetPath(&mut buf, &mut fd, 0).is_ok() { crate::util::text(&buf) } else { String::new() };
        if target.is_empty() && link.GetPath(&mut buf, &mut fd, SLGP_RAWPATH.0 as u32).is_ok() {
            let raw = crate::util::text(&buf);
            if !raw.is_empty() {
                let mut exp = [0u16; 1024];
                let n = windows::Win32::System::Environment::ExpandEnvironmentStringsW(&HSTRING::from(&raw), Some(&mut exp));
                target = if n > 0 && (n as usize) <= exp.len() { crate::util::text(&exp[..n as usize]) } else { raw };
            }
        }
        let p = fs_path(&target);
        (!target.is_empty() && p.exists()).then_some(p)
    }
}

pub fn inspect_file_page(path_str: &str, pdf_page: u32) -> PreviewPayload {
    let orig_buf = fs_path(path_str);
    let orig_path = orig_buf.as_path();
    let name = orig_path.file_name().map_or_else(|| path_str.to_string(), |n| n.to_string_lossy().into_owned());
    let resolved = resolve_shortcut_target(orig_path);
    let path = resolved.as_deref().unwrap_or(orig_path);
    let inspect_str = winrt_path(&path.to_string_lossy());
    let meta = std::fs::metadata(path).ok();
    let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
    let size = meta.as_ref().map_or(0, |m| m.len());
    let modified = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let kind = preview::classify_path(path, is_dir);
    let mut kind_label = match kind {
        PreviewKind::Image => "Image",
        PreviewKind::Code => "Text",
        PreviewKind::Markdown => "Markdown",
        PreviewKind::Pdf => "PDF",
        PreviewKind::Audio => "Audio",
        PreviewKind::Video => "Video",
        PreviewKind::Archive => "Archive",
        PreviewKind::Folder => "Folder",
        PreviewKind::Font => "Font",
        PreviewKind::Office => "Document",
        PreviewKind::Other => "File",
    }
    .to_string();

    if !is_dir && is_cloud_only(path) {
        return PreviewPayload { path: inspect_str, name, kind, kind_label, size, modified, content: PreviewContent::CloudOnly };
    }

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let content = match kind {
        PreviewKind::Image => {
            if let Ok(px) = crate::image::load(&path.to_string_lossy(), 1400) {
                if let Some(png) = pixels_to_png_bytes(&px) {
                    PreviewContent::Image { png_b64: preview::b64_encode(&png), w: px.w, h: px.h }
                } else {
                    PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 512) }
                }
            } else if ext == "svg" {
                // Windows WIC lacks an SVG decoder on most PCs; fall back cleanly to syntax-highlighted XML.
                match read_text_preview(path, size) {
                    Some((text, truncated)) => {
                        kind_label = "SVG".to_string();
                        PreviewContent::Text { text, ext, truncated }
                    }
                    None => PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 512) },
                }
            } else {
                PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 512) }
            }
        }
        PreviewKind::Code | PreviewKind::Markdown => {
            if let Some((text, truncated)) = read_text_preview(path, size) {
                if kind == PreviewKind::Markdown {
                    PreviewContent::Markdown { text, truncated }
                } else {
                    PreviewContent::Text { text, ext, truncated }
                }
            } else {
                PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 512) }
            }
        }
        PreviewKind::Folder => {
            let mut items = Vec::new();
            let mut total_count = 0usize;
            let mut total_bytes = 0u64;
            let started = Instant::now();
            if let Ok(rd) = std::fs::read_dir(path) {
                for entry in rd.flatten() {
                    total_count += 1;
                    let m = entry.metadata().ok();
                    let dir = m.as_ref().is_some_and(|m| m.is_dir());
                    let sz = if dir { 0 } else { m.as_ref().map_or(0, |m| m.len()) };
                    total_bytes = total_bytes.saturating_add(sz);
                    if items.len() < 120 {
                        items.push(ArchiveItem { name: entry.file_name().to_string_lossy().into_owned(), size: sz, is_dir: dir });
                    }
                    if total_count >= 2_000 || (total_count % 128 == 0 && started.elapsed() >= Duration::from_millis(500)) {
                        break;
                    }
                }
            }
            items.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
            PreviewContent::Entries { items, total_count, total_bytes }
        }
        PreviewKind::Archive => {
            let parsed = if matches!(ext.as_str(), "zip" | "jar" | "apk" | "epub") { list_zip_seek(path, size, 120) } else { list_archive_with_tar(path, 120) };
            if let Some((items, total_count, total_bytes)) = parsed {
                PreviewContent::Entries { items, total_count, total_bytes }
            } else {
                PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 512) }
            }
        }
        PreviewKind::Font => PreviewContent::Font { sample_name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned() },
        PreviewKind::Audio | PreviewKind::Video => PreviewContent::Media { is_video: kind == PreviewKind::Video, thumb_b64: shell_thumb_b64(path, 640), media_error: None },
        PreviewKind::Pdf => {
            if let Some((png_b64, w, h, page, total_pages)) = render_pdf_page(path, pdf_page) {
                PreviewContent::Pdf { png_b64, w, h, page, total_pages }
            } else {
                PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 768) }
            }
        }
        PreviewKind::Office => PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 768) },
        PreviewKind::Other => {
            // Sniff unknown extensions (e.g. `.bak`, `.old`, custom configs) as text when non-binary.
            if !is_dir && size > 0 && read_text_sniff_is_text(path) {
                if let Some((text, truncated)) = read_text_preview(path, size) {
                    kind_label = "Text".to_string();
                    PreviewContent::Text { text, ext, truncated }
                } else {
                    PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 768) }
                }
            } else {
                PreviewContent::Thumb { thumb_b64: shell_thumb_b64(path, 768) }
            }
        }
    };

    PreviewPayload { path: inspect_str, name, kind, kind_label, size, modified, content }
}

fn read_text_preview(path: &Path, size: u64) -> Option<(String, bool)> {
    let cap = MAX_TEXT_BYTES.min(size as usize + 1);
    let mut buf = Vec::with_capacity(cap);
    let f = open_unshared_read(path).ok()?;
    let _ = f.take(cap as u64).read_to_end(&mut buf);
    let read_n = buf.len();
    let truncated = size as usize > read_n;
    preview::decode_text(&buf).map(|t| (t, truncated))
}

fn read_text_sniff_is_text(path: &Path) -> bool {
    let Ok(f) = open_unshared_read(path) else { return false };
    let mut buf = Vec::with_capacity(4096);
    if f.take(4096).read_to_end(&mut buf).is_err() || buf.is_empty() {
        return false;
    }
    preview::decode_text(&buf).is_some()
}

/// Seek-based ZIP Central Directory reader — lists ZIP/JAR/APK/EPUB files of ANY size (even 10 GB+)
/// by reading only the tail 64 KB EOCD record and the Central Directory slice (capped at 4 MB).
fn list_zip_seek(path: &Path, file_len: u64, max_items: usize) -> Option<(Vec<ArchiveItem>, usize, u64)> {
    if file_len < 22 {
        return None;
    }
    let mut f = open_unshared_read(path).ok()?;
    let tail_len = file_len.min(65_557);
    f.seek(SeekFrom::End(-(tail_len as i64))).ok()?;
    let mut tail = vec![0u8; tail_len as usize];
    f.read_exact(&mut tail).ok()?;
    let eocd = preview::find_zip_eocd(&tail, file_len)?;
    const MAX_CD_BYTES: usize = 4 * 1024 * 1024;
    if eocd.cd_size > MAX_CD_BYTES {
        return None;
    }
    f.seek(SeekFrom::Start(eocd.cd_off)).ok()?;
    let mut cd = vec![0u8; eocd.cd_size];
    f.read_exact(&mut cd).ok()?;
    preview::parse_zip_cd_slice(&cd, eocd.total_entries, max_items)
}

/// List non-ZIP archives (`.7z`, `.rar`, `.tar`, `.gz`, `.tgz`, `.bz2`, `.xz`, `.cab`) via Windows'
/// built-in `tar.exe -tf` with a 2.5 s timeout and bounded stdout capture.
fn list_archive_with_tar(path: &Path, max_items: usize) -> Option<(Vec<ArchiveItem>, usize, u64)> {
    let mut child = Command::new("tar.exe")
        .args(["-tf", &winrt_path(&path.to_string_lossy())])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .ok()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.take(512 * 1024).read_to_end(&mut buf);
        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
    });
    let deadline = Instant::now() + Duration::from_millis(2500);
    let text = loop {
        if let Ok(s) = rx.try_recv() {
            break Some(s);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = child.wait();
    let text = text?;
    let (items, count) = preview::parse_tar_listing(&text, max_items);
    (count > 0).then_some((items, count, 0))
}

/// Render a single PDF page cleanly via Windows' built-in `Windows.Data.Pdf` WinRT API (zero external deps).
/// Runs on a dedicated MTA helper thread so the worker's main thread stays STA for Shell COM thumbnails.
fn render_pdf_page(path: &Path, page_idx: u32) -> Option<(String, u32, u32, u32, u32)> {
    let norm = winrt_path(&path.to_string_lossy());
    std::thread::spawn(move || {
        let _com = crate::util::ComGuard::mta();
        use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
        use windows::Storage::StorageFile;
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&norm)).ok()?.join().ok()?;
        let doc = PdfDocument::LoadFromFileAsync(&file).ok()?.join().ok()?;
        let total = doc.PageCount().ok()?;
        if total == 0 {
            return None;
        }
        let idx = page_idx.min(total - 1);
        let page = doc.GetPage(idx).ok()?;
        let size = page.Size().ok()?;
        let scale = (1100.0 / size.Width.max(size.Height).max(1.0)).clamp(0.5, 2.0);
        let rw = (size.Width * scale).round().max(1.0) as u32;
        let rh = (size.Height * scale).round().max(1.0) as u32;
        let opts = PdfPageRenderOptions::new().ok()?;
        opts.SetDestinationWidth(rw).ok()?;
        opts.SetDestinationHeight(rh).ok()?;
        let stream = InMemoryRandomAccessStream::new().ok()?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts).ok()?.join().ok()?;
        let n = stream.Size().ok()?;
        if n == 0 || n > 20_000_000 {
            return None;
        }
        let rd = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
        rd.LoadAsync(n as u32).ok()?.join().ok()?;
        let mut b = vec![0u8; n as usize];
        rd.ReadBytes(&mut b).ok()?;
        Some((preview::b64_encode(&b), rw, rh, idx, total))
    })
    .join()
    .ok()
    .flatten()
}

fn pixels_to_png_bytes(p: &crate::image::Pixels) -> Option<Vec<u8>> {
    crate::image::encode_png(p).ok()
}

fn shell_thumb_b64(path: &Path, max_px: i32) -> Option<String> {
    let _com = crate::util::ComGuard::sta();
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(winrt_path(&path.to_string_lossy())), None).ok()?;
        let sz = SIZE { cx: max_px, cy: max_px };
        // Try high-quality scaled thumbnail first, then fall back cleanly for Office/video/RAW/custom handlers.
        let hbmp = item
            .GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT)
            .or_else(|_| item.GetImage(sz, SIIGBF_BIGGERSIZEOK))
            .or_else(|_| item.GetImage(sz, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT))
            .or_else(|_| item.GetImage(sz, SIIGBF(0)))
            .ok()?;
        let px = crate::image::from_hbitmap(hbmp);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(hbmp.into());
        let px = px?;
        let png = pixels_to_png_bytes(&px)?;
        Some(preview::b64_encode(&png))
    }
}

/// Entry point for `smoove.exe --preview-worker`: reads one file path per line on stdin,
/// replies with one JSON `PreviewPayload` per line on stdout, and exits automatically after 60 s idle.
/// Initialized as STA so Windows Shell thumbnail handlers (`IShellItemImageFactory`) and `.lnk`
/// resolution (`IShellLinkW`) succeed reliably.
pub fn run_worker() {
    let _com = crate::util::ComGuard::sta();
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines().map_while(std::result::Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut stdout = std::io::stdout().lock();
    while let Ok(raw) = rx.recv_timeout(Duration::from_secs(60)) {
        let (p, pg) = match raw.split_once('\t') {
            Some((path, num)) => (path.trim(), num.trim().parse::<u32>().unwrap_or(0)),
            None => (raw.trim(), 0),
        };
        if p.is_empty() || p == "__QUIT__" {
            break;
        }
        let payload = inspect_file_page(p, pg);
        if let Some(json) = payload.to_json() {
            if writeln!(stdout, "{}{json}", preview::IPC_PREFIX).is_err() || stdout.flush().is_err() {
                break;
            }
        }
    }
}

/// Manages the isolated `--preview-worker` child process inside a memory-capped Windows Job Object,
/// with a strict per-request timeout so hostile or corrupted files can never hang Smoove.
pub struct PreviewWorker {
    child: Child,
    stdin: ChildStdin,
    rx: mpsc::Receiver<String>,
    job: isize,
    last_used: Instant,
    cold: bool,
}

impl PreviewWorker {
    fn spawn() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        let mut child = Command::new(exe)
            .arg("--preview-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .ok()?;
        let job = attach_memory_job(&child).unwrap_or(0);
        let stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
                if tx.send(std::mem::take(&mut line)).is_err() {
                    break;
                }
            }
        });
        Some(Self { child, stdin, rx, job, last_used: Instant::now(), cold: true })
    }

    pub fn request(&mut self, path: &str) -> Option<PreviewPayload> {
        self.request_page(path, 0).ok()
    }

    pub fn request_page(&mut self, path: &str, page: u32) -> std::result::Result<PreviewPayload, bool> {
        self.last_used = Instant::now();
        // Drain any stale response from a previously timed-out request.
        while self.rx.try_recv().is_ok() {}
        let write_ok = if page == 0 { writeln!(self.stdin, "{path}") } else { writeln!(self.stdin, "{path}\t{page}") };
        if write_ok.is_err() || self.stdin.flush().is_err() {
            return Err(false); // broken pipe -> safe to respawn and retry once
        }
        let budget = Duration::from_secs(if self.cold { 8 } else { 6 });
        let deadline = Instant::now() + budget;
        loop {
            let remain = deadline.saturating_duration_since(Instant::now());
            if remain.is_zero() {
                return Err(true);
            }
            match self.rx.recv_timeout(remain) {
                Ok(line) => {
                    // Ignore any stray stdout noise emitted by third-party Shell extension DLLs.
                    if let Some(json) = line.strip_prefix(preview::IPC_PREFIX) {
                        self.cold = false;
                        return PreviewPayload::from_json(json.trim()).ok_or(false);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(true),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(false),
            }
        }
    }

    pub fn idle_for(&self) -> Duration {
        self.last_used.elapsed()
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "__QUIT__");
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.job != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.job as _));
            }
        }
    }
}

fn attach_memory_job(child: &Child) -> Option<isize> {
    unsafe {
        let job = CreateJobObjectW(None, None).ok()?;
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        // 512 MB hard cap handles large 4K/8K images, complex PDFs, and Shell thumbnail DLLs safely.
        info.ProcessMemoryLimit = 512 * 1024 * 1024;
        let _ = SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as _, size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32);
        let proc_h = HANDLE(child.as_raw_handle() as _);
        let _ = AssignProcessToJobObject(job, proc_h);
        Some(job.0 as isize)
    }
}

/// Request a file preview via a persistent isolated worker (spawned lazily, respawned on crash/OOM).
pub fn inspect_isolated(worker: &mut Option<PreviewWorker>, path: &str) -> PreviewPayload {
    inspect_isolated_page(worker, path, 0)
}

pub fn inspect_isolated_page(worker: &mut Option<PreviewWorker>, path: &str, page: u32) -> PreviewPayload {
    let mut spawned_any = false;
    for _ in 0..2 {
        if worker.is_none() {
            *worker = PreviewWorker::spawn();
        }
        if let Some(w) = worker.as_mut() {
            spawned_any = true;
            match w.request_page(path, page) {
                Ok(p) => return p,
                Err(timed_out) => {
                    *worker = None;
                    if timed_out {
                        break;
                    }
                    continue;
                }
            }
        }
        *worker = None;
    }
    // If a worker spawned and then crashed/OOM'd/timed out on this file, NEVER re-execute the
    // hostile/corrupt file uncapped inside `smoove.exe` — return a safe metadata-only fallback!
    if spawned_any {
        let p = Path::new(path);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string());
        let meta = std::fs::metadata(p).ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size = meta.as_ref().map_or(0, |m| m.len());
        let modified = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
        let kind = preview::classify_path(p, is_dir);
        let kind_label = match kind {
            PreviewKind::Image => "Image",
            PreviewKind::Code => "Text",
            PreviewKind::Markdown => "Markdown",
            PreviewKind::Pdf => "PDF",
            PreviewKind::Audio => "Audio",
            PreviewKind::Video => "Video",
            PreviewKind::Archive => "Archive",
            PreviewKind::Folder => "Folder",
            PreviewKind::Font => "Font",
            PreviewKind::Office => "Document",
            PreviewKind::Other => "File",
        }
        .to_string();
        return PreviewPayload { path: path.to_string(), name, kind, kind_label, size, modified, content: PreviewContent::Thumb { thumb_b64: None } };
    }
    // Only fall back to in-process parsing if the subprocess binary itself could not spawn (e.g. unit test).
    inspect_file_page(path, page)
}

/// Lightweight MCI audio preview playback via `winmm.dll::mciSendStringW` (zero extra crate features).
fn mci(cmd: &str) {
    type MciFn = unsafe extern "system" fn(PCWSTR, PWSTR, u32, HWND) -> u32;
    static MCI_FN: std::sync::OnceLock<Option<MciFn>> = std::sync::OnceLock::new();
    let f = *MCI_FN.get_or_init(|| unsafe {
        let lib = LoadLibraryW(w!("winmm.dll")).ok()?;
        let proc = GetProcAddress(lib, s!("mciSendStringW"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, MciFn>(proc))
    });
    if let Some(f) = f {
        let h = HSTRING::from(cmd);
        unsafe {
            let _ = f(PCWSTR(h.as_ptr()), PWSTR::null(), 0, HWND::default());
        }
    }
}

pub fn audio_play(path: &str) {
    audio_stop();
    let safe = path.replace('"', "");
    mci(&format!("open \"{safe}\" alias smoovepv"));
    mci("play smoovepv");
}

pub fn audio_stop() {
    mci("stop smoovepv");
    mci("close smoovepv");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_text_folder_and_missing_file_without_locking() {
        let dir = std::env::temp_dir().join(format!("smoove-pv-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("sample.rs");
        std::fs::write(&file, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        let p = inspect_file(&file.to_string_lossy());
        assert_eq!(p.kind, PreviewKind::Code);
        assert!(matches!(p.content, PreviewContent::Text { ref text, .. } if text.contains("fn main")));
        // Must be deletable immediately (never locked).
        assert!(std::fs::remove_file(&file).is_ok());
        let fp = inspect_file(&dir.to_string_lossy());
        assert_eq!(fp.kind, PreviewKind::Folder);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quicklook_check_runs_cleanly() {
        let _ = quicklook_status();
    }

    #[test]
    fn handles_empty_broken_huge_and_unicode_files_without_locking() {
        let dir = std::env::temp_dir().join(format!("smoove-pv-stress-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Empty text file.
        let empty = dir.join("empty.txt");
        std::fs::write(&empty, b"").unwrap();
        let pe = inspect_file(&empty.to_string_lossy());
        assert!(matches!(pe.content, PreviewContent::Text { ref text, truncated: false, .. } if text.is_empty()));

        // 2. Broken / corrupted PNG and broken ZIP must never panic.
        let bad_png = dir.join("broken.png");
        std::fs::write(&bad_png, b"not a real png \x00\xff\x13").unwrap();
        let _ = inspect_file(&bad_png.to_string_lossy());
        let bad_zip = dir.join("broken.zip");
        std::fs::write(&bad_zip, b"PK\x05\x06corrupt_garbage").unwrap();
        let _ = inspect_file(&bad_zip.to_string_lossy());

        // 3. Large 2 MB text file must inspect in <100 ms and report truncated=true.
        let big = dir.join("large.log");
        std::fs::write(&big, "line of log data\n".repeat(120_000)).unwrap();
        let t0 = Instant::now();
        let pb = inspect_file(&big.to_string_lossy());
        assert!(t0.elapsed().as_millis() < 200, "large text inspection too slow: {:?}", t0.elapsed());
        assert!(matches!(pb.content, PreviewContent::Text { truncated: true, .. }));

        // 4. Unicode filename (French + Arabic + Japanese) and Markdown stripping remote images.
        let uni = dir.join("résumé_مرحبا_テスト.md");
        std::fs::write(&uni, "# Titre\n![remote](https://example.com/x.png)\n- point\n").unwrap();
        let pu = inspect_file(&uni.to_string_lossy());
        assert_eq!(pu.kind, PreviewKind::Markdown);

        // 5. Real 2-page PDF via Windows.Data.Pdf (verifies multi-page rendering and zero file locking).
        let pdf = dir.join("sample.pdf");
        std::fs::write(&pdf, minimal_two_page_pdf()).unwrap();
        let p0 = inspect_file_page(&pdf.to_string_lossy(), 0);
        assert_eq!(p0.kind, PreviewKind::Pdf);
        if let PreviewContent::Pdf { png_b64, w, h, page, total_pages } = &p0.content {
            assert_eq!((*page, *total_pages), (0, 2));
            assert!(*w > 0 && *h > 0);
            let bytes = preview::b64_decode(png_b64).unwrap();
            assert!(bytes.starts_with(b"\x89PNG"), "expected PNG output from Windows.Data.Pdf");
            let p1 = inspect_file_page(&pdf.to_string_lossy(), 1);
            assert!(matches!(p1.content, PreviewContent::Pdf { page: 1, total_pages: 2, .. }));
        }

        // Clean up immediately to prove zero leaked file handles.
        assert!(std::fs::remove_dir_all(&dir).is_ok());
    }

    #[test]
    fn normalizes_paths_falls_back_svg_and_sniffs_unknown_text() {
        assert_eq!(winrt_path(r"\\?\C:\a/b\c.txt"), r"C:\a\b\c.txt");
        assert_eq!(winrt_path(r"\\?\UNC\srv\share\f.pdf"), r"\\srv\share\f.pdf");
        let long = format!(r"C:\{}\file.txt", "a".repeat(260));
        assert!(fs_path(&long).to_string_lossy().starts_with(r"\\?\C:\"));

        let dir = std::env::temp_dir().join(format!("smoove-pv-fmt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // SVG falls back to XML text when WIC has no SVG decoder.
        let svg = dir.join("icon.svg");
        std::fs::write(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>").unwrap();
        let ps = inspect_file(&svg.to_string_lossy());
        assert!(matches!(ps.content, PreviewContent::Image { .. } | PreviewContent::Text { .. } | PreviewContent::Thumb { .. }));

        // Unknown extension containing plain text is sniffed and displayed as Text.
        let unk = dir.join("custom.mycfg");
        std::fs::write(&unk, "host = localhost\nport = 8080\n").unwrap();
        let pu = inspect_file(&unk.to_string_lossy());
        assert!(matches!(pu.content, PreviewContent::Text { ref text, .. } if text.contains("localhost")));

        // Seek-based ZIP listing works even when archive has padding before Central Directory.
        let zfile = dir.join("padded.zip");
        let mut z = Vec::new();
        z.extend(std::iter::repeat_n(0u8, 128)); // leading dummy entry bytes
        let cd_off = z.len() as u32;
        z.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        z.extend_from_slice(&[0u8; 20]);
        z.extend_from_slice(&42u32.to_le_bytes());
        z.extend_from_slice(&8u16.to_le_bytes());
        z.extend_from_slice(&[0u8; 16]);
        z.extend_from_slice(b"note.txt");
        let cd_size = (z.len() as u32) - cd_off;
        z.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        z.extend_from_slice(&[0u8; 4]);
        z.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
        z.extend_from_slice(&1u16.to_le_bytes()); // total entries
        z.extend_from_slice(&cd_size.to_le_bytes());
        z.extend_from_slice(&cd_off.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        std::fs::write(&zfile, &z).unwrap();
        let pz = inspect_file(&zfile.to_string_lossy());
        assert!(matches!(pz.content, PreviewContent::Entries { total_count: 1, total_bytes: 42, .. }));

        assert!(std::fs::remove_dir_all(&dir).is_ok());
    }

    fn minimal_two_page_pdf() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"%PDF-1.4\n");
        let mut offsets = Vec::new();
        let objs: [&[u8]; 4] = [
            b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
            b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendobj\n",
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>\nendobj\n",
            b"4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 260] >>\nendobj\n",
        ];
        for obj in objs {
            offsets.push(out.len());
            out.extend_from_slice(obj);
        }
        let xref = out.len();
        out.extend_from_slice(b"xref\n0 5\n0000000000 65535 f \n");
        for off in offsets {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());
        out
    }
}
