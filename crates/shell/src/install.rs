//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{call, Call};
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Windows Explorer's artificial ~10-15s startup delay for Run entries.
const SERIALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Smoove";

/// Remove Windows Explorer's artificial logon delay so Smoove appears immediately at boot.
fn disable_startup_delay() {
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, SERIALIZE, "StartupDelayInMSec", 0);
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, SERIALIZE, "WaitForIdleState", 0);
}

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        disable_startup_delay();
        let path = if target_exe().is_file() && !is_dev_build(&exe()) && !test_env() { target_exe() } else { exe() };
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", path.display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Smoove")
}
/// Where Smoove installs itself for the current user (`%LOCALAPPDATA%\Programs\Smoove\smoove.exe`).
pub fn target_exe() -> PathBuf {
    home().join("smoove.exe")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Smoove.lnk")
}
fn phone_mirror_shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Phone Mirroring.lnk")
}
fn phone_mirror_icon() -> PathBuf {
    home().join("phone-mirror.ico")
}
fn test_env() -> bool {
    ["SMOOVE_TEST", "SMOOTH_TEST", "SMOOVE_HOME", "SMOOTH_HOME"].iter().any(|k| std::env::var_os(k).is_some())
}
fn norm_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    s.strip_prefix(r"\\?\").unwrap_or(&s).trim_end_matches('\\').to_ascii_lowercase()
}
fn same_path(a: &Path, b: &Path) -> bool {
    !a.as_os_str().is_empty() && norm_path(a) == norm_path(b)
}
/// True when running straight out of a Cargo build directory (`target\debug`, `target\fast`, `target\release`, etc.).
fn is_dev_build(path: &Path) -> bool {
    let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    parts.windows(2).any(|w| (w[0] == "target" || w[0].starts_with("target-")) && matches!(w[1].as_str(), "debug" | "release" | "fast" | "deps"))
}
/// True when this process is running directly from a local Cargo build directory.
pub fn is_dev_build_current() -> bool {
    is_dev_build(&exe())
}
/// Whether the current binary is already running from `%LOCALAPPDATA%\Programs\Smoove\smoove.exe`.
pub fn is_installed() -> bool {
    same_path(&exe(), &target_exe())
}
fn auto_install_ready(current: &Path, target: &Path, trial: bool, is_test: bool) -> bool {
    !trial && !is_test && !same_path(current, target) && !is_dev_build(current)
}
/// Whether first-run welcome should offer to install Smoove into the user's Programs folder.
pub fn should_offer_install() -> bool {
    auto_install_ready(&exe(), &target_exe(), false, test_env())
}
/// Whether an already-welcomed launch should automatically move over to the installed copy.
pub fn should_auto_install(trial: bool) -> bool {
    auto_install_ready(&exe(), &target_exe(), trial, test_env())
}

/// Ask the running copy to leave, and wait until its file is free. Its guard needs the file a little longer, but a file
/// in use can be given another name; `update::clean` takes that away later.
fn stop(file: &Path) -> Done {
    if let Some(pid) = call(Call::Quit) {
        crate::guard::ended(pid, Duration::from_secs(10));
    }
    let aside = file.with_extension("old.exe");
    for _ in 0..60 {
        let _ = std::fs::remove_file(&aside);
        if !aside.exists() && std::fs::rename(file, &aside).is_ok() {
            return Ok(());
        }
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smoove is still running")))
}

fn copy_binary(from: &Path, to: &Path) -> Done {
    std::fs::create_dir_all(home()).map_err(wrong)?;
    let mut moved_aside = None;
    if to.exists() {
        let aside = to.with_extension("old.exe");
        let _ = std::fs::remove_file(&aside);
        if std::fs::rename(to, &aside).is_ok() {
            moved_aside = Some(aside);
        }
    }
    if let Err(e) = std::fs::copy(from, to) {
        if let Some(aside) = moved_aside {
            let _ = std::fs::rename(&aside, to);
        }
        return Err(wrong(e));
    }
    Ok(())
}

fn ensure_phone_mirror_shortcut(to: &Path) {
    let ico = phone_mirror_icon();
    if let Some(parent) = ico.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&ico, smooth_core::assets::phone_mirror_ico());
    let path = to.to_string_lossy();
    let ico_str = ico.to_string_lossy();
    let _ = apps::write_link_with_icon(&phone_mirror_shortcut(), &path, "--phone-mirror", tr("Mirror your Android phone screen (Smoove)"), Some(&ico_str));
}

fn register_install(to: &Path) -> Done {
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    ensure_phone_mirror_shortcut(to);
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    // From now on Windows starts the installed copy, not the downloaded one.
    if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
        disable_startup_delay();
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
    }
    Ok(())
}

/// Spawn the installed copy detached from any parent console or stdio pipes.
pub fn launch_installed(tour: bool) -> Done {
    let mut c = Command::new(target_exe());
    if tour {
        c.arg("--tour");
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn().map(drop).map_err(wrong)
}

/// Copy the currently running binary to `%LOCALAPPDATA%\Programs\Smoove\smoove.exe` without stopping ourselves.
/// Call `launch_installed` right as this process exits.
pub fn install_self() -> Done {
    let _com = util::ComGuard::sta();
    let (from, to) = (exe(), target_exe());
    if !same_path(&from, &to) {
        copy_binary(&from, &to)?;
    }
    register_install(&to)
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    let _com = util::ComGuard::sta();
    let (from, to) = (exe(), target_exe());
    let mut place = None;
    if !same_path(&from, &to) {
        // The copy that leaves may be an old one that keeps no place for the next.
        place = taskbar::hidden().then(|| smooth_platform::tray::between(Duration::from_secs(4))).flatten();
        stop(&to)?;
        copy_binary(&from, &to)?;
    }
    register_install(&to)?;
    if !same_path(&from, &to) {
        launch_installed(false)?;
        // Until the new one has taken over (bounded so CLI `--install` never stalls).
        if let Some(t) = place {
            let _ = t.join();
        }
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("smoove.exe");
    if !same_path(&exe(), &to) || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let _com = util::ComGuard::sta();
    ensure_phone_mirror_shortcut(&to);
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smoove from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("smoove.exe");
    if let Some(pid) = call(Call::Quit) {
        let _ = crate::guard::ended(pid, Duration::from_secs(10));
    } else {
        std::thread::sleep(Duration::from_millis(500));
    }
    // Nobody comes after this one.
    smooth_platform::tray::end_between();
    smooth_platform::match_win::undo_all();
    taskbar::restore();
    smooth_platform::quiet::undo_now();
    let _ = claude_undo();
    let _ = smooth_platform::admin_helper::uninstall_task();
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    let _ = std::fs::remove_file(phone_mirror_shortcut());
    let _ = std::fs::remove_file(phone_mirror_icon());
    smooth_platform::fans::forget_helper(&to, Duration::from_secs(4));
    let is_self = same_path(&exe(), &to);
    if is_self {
        crate::update::clean();
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOVE_HOME").is_none() && std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    }
    ask(tr("Smoove has been removed."), MB_OK | MB_ICONINFORMATION);
    if is_self {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        // Pass paths via environment variables with delayed expansion so special characters never inject commands.
        let cmd = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join(r"System32\cmd.exe")).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("cmd.exe"));
        Command::new(cmd)
            .args(["/V:ON", "/C", r#"ping -n 4 127.0.0.1 >nul & del /q "!SMOOVE_DEL_FILE!" & rmdir "!SMOOVE_DEL_DIR!""#])
            .env("SMOOVE_DEL_FILE", &to)
            .env("SMOOVE_DEL_DIR", home())
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOVE_TEST").is_some() || std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Smoove"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    util::env_var("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| {
        line_of(&m).is_some_and(|c| {
            let Some(before) = c.split(FLAG).next() else { return false };
            let raw = before.trim().trim_matches('"');
            if raw.is_empty() {
                return false;
            }
            let target = PathBuf::from(raw);
            if !target.is_file() {
                return false;
            }
            let cur = exe();
            match (std::fs::canonicalize(&target), std::fs::canonicalize(&cur)) {
                (Ok(a), Ok(b)) => a == b,
                _ => target.to_string_lossy().eq_ignore_ascii_case(&cur.to_string_lossy()),
            }
        })
    })
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if crate::jobs::ai_program(smooth_core::ask::Tool::Claude).is_none() {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    if let Some(dir) = p.parent() {
        if !dir.is_dir() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-smooth");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
fn claude_undo() -> Result<(), String> {
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => {
            if let Some(obj) = m.get_mut("statusLine").and_then(|v| v.as_object_mut()) {
                obj.insert("command".into(), c.into());
            }
        }
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_installed_and_dev_paths() {
        let target = Path::new(r"C:\Users\demo\AppData\Local\Programs\Smoove\smoove.exe");
        let same_case = Path::new(r"\\?\c:/users/demo/appdata/local/programs/smoove/SMOOVE.EXE");
        let downloads = Path::new(r"C:\Users\demo\Downloads\smoove.exe");
        let dev_fast = Path::new(r"C:\work\smoove\target\fast\smoove.exe");
        let dev_custom = Path::new(r"C:\work\smoove\target-dev\release\smoove.exe");

        assert!(same_path(target, same_case));
        assert!(!same_path(downloads, target));
        assert!(is_dev_build(dev_fast));
        assert!(is_dev_build(dev_custom));
        assert!(!is_dev_build(downloads));
        assert!(!is_dev_build(target));

        // Downloaded copy in normal mode should auto-install; trial, test, installed, and dev builds should not.
        assert!(auto_install_ready(downloads, target, false, false));
        assert!(!auto_install_ready(downloads, target, true, false));
        assert!(!auto_install_ready(downloads, target, false, true));
        assert!(!auto_install_ready(same_case, target, false, false));
        assert!(!auto_install_ready(dev_fast, target, false, false));
    }
}
