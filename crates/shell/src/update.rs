//! Updating. The new version is fetched, checked and tried before anything is replaced. The old file
//! stays next to it, and that old program watches over the first seconds of the new one: if it does not
//! start, everything goes back to how it was.
use crate::jobs::{Link, Msg};
use crate::{guard, win};
use smooth_core::i18n::tr;
use smooth_core::release::{self, Memory, Release, LARGEST, REPO};
use smooth_core::store;
use smooth_platform::util::{sha256, thread};
use smooth_platform::web;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};

/// What came of looking for a new version.
pub enum Answer {
    Newest(Release),
    /// There is no release, or none this program could use.
    Nothing,
    Silence,
}

/// What is remembered between two runs.
pub fn memory_file() -> PathBuf {
    crate::app::file("update.json")
}
fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
/// The files next to the program that updating needs: the one to come and the one before.
fn new(exe: &Path) -> PathBuf {
    exe.with_extension("new.exe")
}
fn old(exe: &Path) -> PathBuf {
    exe.with_extension("old.exe")
}
/// Once nobody needs them any more.
pub fn clean() {
    smooth_platform::fans::forget_helper(&exe(), Duration::ZERO);
    for f in [new(&exe()), old(&exe())] {
        let _ = std::fs::remove_file(f);
    }
}

/// GitHub shows a private repository only to those who have signed in, and `gh` has, if it is there.
/// Smooth itself never sees a password or a token.
fn gh(args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("gh").arg("api").args(args).stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output().ok()?;
    out.status.success().then_some(out.stdout)
}

/// `patches`: also for a soft patch of the version that is running.
pub fn look(link: &Link, patches: bool) {
    let link = link.clone();
    thread("update", move || {
        let path = format!("repos/{REPO}/releases/latest");
        let text = match web::get(&format!("https://api.github.com/{path}")) {
            Err(e) if web::missing(&e) => Ok(gh(&[&path]).map(|b| String::from_utf8_lossy(&b).into_owned())),
            Err(e) if web::rate_limited(&e) => match gh(&[&path]) {
                Some(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
                None => Err(e),
            },
            r => r.map(Some),
        };
        link.send(Msg::Release(match text {
            Ok(t) => t.and_then(|t| release::read(&t)).map_or(Answer::Nothing, Answer::Newest),
            Err(_) => Answer::Silence,
        }));
        let patch = || release::read_patch(&web::get(&release::patch_note()).ok()?, release::Version::own(), release::own_patch());
        if let Some(r) = patches.then(patch).flatten() {
            link.send(Msg::Patch(r));
        }
    });
}

/// Fetch it and put it in place. When that has worked, this program only has to end.
pub fn fetch(link: &Link, r: Release, trial: bool) {
    let link = link.clone();
    thread("update", move || {
        let done = bytes(&link, &r).and_then(|b| replace(&exe(), &b, &r, trial));
        link.send(Msg::Updated(done));
    });
}
fn bytes(link: &Link, r: &Release) -> Result<Vec<u8>, String> {
    let mut told = 0;
    let part = |n: usize| {
        let p = (n as u64 * 100 / r.size.max(1)).min(100);
        if p >= told + 2 {
            told = p;
            link.send(Msg::Fetched(p as f32 / 100.0));
        }
    };
    let b = match web::fetch(&r.url, LARGEST as usize, part) {
        Err(e) if web::missing(&e) => {
            let path = r.api.strip_prefix("https://api.github.com/").filter(|p| p.starts_with(&format!("repos/{REPO}/releases/assets/"))).ok_or_else(|| e.message())?;
            gh(&["-H", "Accept: application/octet-stream", path]).ok_or(e.message())?
        }
        b => b.map_err(|e| e.message())?,
    };
    if b.len() as u64 != r.size || sha256(&b) != r.sum {
        return Err(tr("What arrived is not what was published").into());
    }
    Ok(b)
}

fn replace(exe: &Path, bytes: &[u8], r: &Release, trial: bool) -> Result<(), String> {
    let (new, old) = (new(exe), old(exe));
    let write = || {
        use std::io::Write;
        let mut f = std::fs::File::create(&new)?;
        f.write_all(bytes)?;
        f.sync_all()
    };
    // A folder that belongs to administrators, for example.
    write().map_err(|e| format!("{} {e}", tr("Smoove cannot change its own file:")))?;
    if says(&new).as_deref() != Some(&format!("{} {}", smooth_core::APP, r.name())) {
        let _ = std::fs::remove_file(&new);
        return Err(tr("The new version does not start on this computer").into());
    }
    make_room(&old, Duration::from_secs(30));
    // Windows lets a program that is running be renamed, but not overwritten.
    let swapped = std::fs::rename(exe, &old).and_then(|_| std::fs::rename(&new, exe).inspect_err(|_| drop(std::fs::rename(&old, exe))));
    swapped.map_err(|e| format!("{} {e}", tr("Smoove cannot change its own file:")))?;
    let mut c = Command::new(&old);
    c.args(["--handover", &std::process::id().to_string(), &r.name()]).args(trial.then_some("--try"));
    c.creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn().map(drop).map_err(|e| {
        let _ = std::fs::rename(exe, &new);
        let _ = std::fs::rename(&old, exe);
        e.to_string()
    })
}
/// Right after an update the program before it still watches over this one, and Windows keeps the file of whatever is running.
fn make_room(old: &Path, time: Duration) {
    let since = Instant::now();
    while std::fs::remove_file(old).is_err() && old.exists() && since.elapsed() < time {
        std::thread::sleep(Duration::from_millis(200));
    }
}
/// What a program answers to `--version`, if it does so within a moment.
fn says(exe: &Path) -> Option<String> {
    let mut p = Command::new(exe).arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
    // Whoever looks for viruses wants to see a new program first, and may take a while.
    let end = wait(&mut p, Duration::from_secs(20));
    if end.is_none() {
        let _ = p.kill();
    }
    let out = p.wait_with_output().ok()?;
    end.filter(|ok| *ok).map(|_| String::from_utf8_lossy(&out.stdout).trim().to_string())
}
/// `Some(true)`: it has ended well. `None`: it is still running after that time.
fn wait(p: &mut Child, time: Duration) -> Option<bool> {
    let since = Instant::now();
    loop {
        if let Ok(Some(s)) = p.try_wait() {
            return Some(s.success());
        }
        if since.elapsed() > time {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn is_old_binary(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().ends_with(".old.exe"))
}
fn handover_args(args: &[String]) -> Vec<&'static str> {
    args.iter().any(|a| a == "--try").then_some("--try").into_iter().collect()
}

/// The old program, started under its new name: wait for the running copy to end, start the new one,
/// and take its place again if it ends badly or never gets anywhere.
pub fn hand_over(pid: u32, version: &str, args: &[String]) {
    let me = exe();
    if !is_old_binary(&me) {
        return;
    }
    // smoove.old.exe → smoove.exe
    let exe = me.with_extension("").with_extension("exe");
    if exe == me {
        return;
    }
    let norm = |p: &str| p.trim_start_matches(r"\\?\").replace('/', "\\");
    if pid != 0 && pid != std::process::id() && !guard::ended(pid, Duration::from_secs(20)) {
        // Only terminate the process if it is actually this app's previous copy.
        let me_n = norm(&me.to_string_lossy());
        let exe_n = norm(&exe.to_string_lossy());
        let same = smooth_platform::util::process_path(pid).is_some_and(|p| {
            let pn = norm(&p);
            pn.eq_ignore_ascii_case(&me_n) || pn.eq_ignore_ascii_case(&exe_n)
        });
        if same {
            smooth_platform::wins::end(pid);
            let _ = guard::ended(pid, Duration::from_secs(5));
        }
    }
    let safe_args = handover_args(args);
    let start = || Command::new(&exe).args(&safe_args).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    let ok = start().is_ok_and(|mut p| {
        let new_pid = p.id();
        match wait(&mut p, Duration::from_secs(20)) {
            // An immediate exit 0 while the old instance is still alive means `guard::alone()` bounced us.
            Some(true) => !guard::running() || (pid == 0 || guard::ended(pid, Duration::from_millis(50))),
            Some(false) => false,
            None if win::there() && (pid == 0 || pid != new_pid) => true,
            None => {
                let _ = p.kill();
                let _ = p.wait();
                false
            }
        }
    });
    if ok {
        return;
    }
    // Its guard may still be busy with the taskbar, so the file can be renamed but not deleted.
    let mut bad = new(&exe);
    if std::fs::remove_file(&bad).is_err() && bad.exists() {
        bad = exe.with_extension(format!("bad.{}.exe", std::process::id()));
    }
    if std::fs::rename(&exe, &bad).and_then(|_| std::fs::rename(&me, &exe)).is_ok() {
        let mut m: Memory = store::load(&memory_file());
        m.failed = version.into();
        let _ = store::save(&memory_file(), &m);
        let _ = start();
    } else {
        // Fallback: if rename was blocked (e.g. AV lock), relaunch the known-good old binary directly.
        let _ = Command::new(&me).args(&safe_args).creation_flags(CREATE_NEW_PROCESS_GROUP.0 | DETACHED_PROCESS.0).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handover_only_runs_from_old_binary_with_safe_args() {
        assert!(is_old_binary(Path::new(r"C:\Apps\smoove.old.exe")));
        assert!(is_old_binary(Path::new(r"C:\Apps\SMOOVE.OLD.EXE")));
        assert!(!is_old_binary(Path::new(r"C:\Apps\smoove.exe")));
        assert_eq!(handover_args(&[]), Vec::<&str>::new());
        assert_eq!(handover_args(&["--try".into()]), vec!["--try"]);
        assert_eq!(handover_args(&["--uninstall".into(), "--render".into()]), Vec::<&str>::new());
        assert_eq!(handover_args(&["--uninstall".into(), "--try".into()]), vec!["--try"]);
    }
    #[test]
    fn names_of_the_files() {
        let exe = Path::new(r"C:\Some.folder\smoove.exe");
        assert_eq!(new(exe), Path::new(r"C:\Some.folder\smoove.new.exe"));
        assert_eq!(old(exe).with_extension("").with_extension("exe"), exe);
    }
    /// Two updates in a row: the second one waits for the watch of the first to end.
    #[test]
    fn waits_for_a_file_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let old = std::env::temp_dir().join(format!("smoove-room-{}.exe", std::process::id()));
        std::fs::write(&old, "the one before").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&old).unwrap();
        make_room(&old, Duration::from_millis(100));
        assert!(old.exists());
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        make_room(&old, Duration::from_secs(20));
        assert!(!old.exists());
        t.join().unwrap();
    }
    /// Something that is not the program must leave the running one alone.
    #[test]
    fn a_wrong_file_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("smoove-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("smoove.exe");
        std::fs::write(&exe, "the old one").unwrap();
        let r = Release { version: release::Version(9, 9, 9), patch: 0, notes: vec![], url: String::new(), api: String::new(), size: 0, sum: String::new(), page: String::new() };
        assert!(replace(&exe, b"not a program", &r, false).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "the old one");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
