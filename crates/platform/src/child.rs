//! A program without a window that is asked something, and that can be stopped at any time: it and whatever it has
//! started, but nothing else, whatever that may be called.
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, E_ACCESSDENIED, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

fn create_job() -> Option<HANDLE> {
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &i as *const _ as _, size_of_val(&i) as u32).is_err() {
            let _ = CloseHandle(job);
            return None;
        }
        Some(job)
    }
}

/// Holds one program and its helpers. They end when it is cut, and with Smoove at the latest.
/// Supports multiple sequential `talk()` calls safely by giving each `talk()` its own per-call Job Object
/// (so terminating one finished child never poisons subsequent retries with `E_ACCESSDENIED`).
pub struct Leash {
    job: isize,
    call_jobs: Mutex<Vec<isize>>,
    cut: AtomicBool,
}
impl Leash {
    pub fn new() -> Option<Arc<Leash>> {
        let job = create_job()?;
        Some(Arc::new(Leash { job: job.0 as isize, call_jobs: Mutex::new(Vec::new()), cut: AtomicBool::new(false) }))
    }
    fn job(&self) -> HANDLE {
        HANDLE(self.job as _)
    }
    pub fn cut(&self) {
        self.cut.store(true, SeqCst);
        unsafe {
            let _ = TerminateJobObject(self.job(), 1);
            if let Ok(jobs) = self.call_jobs.lock() {
                for &j in jobs.iter() {
                    let _ = TerminateJobObject(HANDLE(j as _), 1);
                }
            }
        }
    }
    /// Start a program that is needed for a while and says nothing. It ends with the leash.
    pub fn start(&self, exe: &Path, args: &[&str]) -> std::io::Result<()> {
        if self.is_cut() {
            return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
        }
        let mut cmd = Command::new(exe);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
        inject_fresh_env(&mut cmd, exe);
        let mut p = cmd.spawn()?;
        if let Err(e) = unsafe { AssignProcessToJobObject(self.job(), HANDLE(p.as_raw_handle())) } {
            if e.code() != E_ACCESSDENIED && !matches!(p.try_wait(), Ok(Some(_))) {
                let _ = p.kill();
                let _ = p.wait();
                return Err(e.into());
            }
        }
        if self.is_cut() {
            self.cut();
        }
        Ok(())
    }
    pub fn is_cut(&self) -> bool {
        self.cut.load(SeqCst)
    }
    /// Attach an already-spawned child process to this leash's Job Object so `cut()` terminates its whole tree.
    pub fn attach(&self, child: &std::process::Child) -> bool {
        unsafe { AssignProcessToJobObject(self.job(), HANDLE(child.as_raw_handle())).is_ok() }
    }
}

/// Persistent warm CLI process (`Claude` / `Antigravity`) that stays idle with 0% CPU between turns
/// and terminates its entire Job Object tree on drop or cancel.
pub struct WarmChild {
    leash: Arc<Leash>,
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
}

impl WarmChild {
    pub fn spawn(exe: &Path, args: &[String], dir: &Path) -> std::io::Result<Self> {
        let leash = Leash::new().ok_or_else(|| std::io::Error::other("could not create job object"))?;
        let is_script = exe.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        let mut cmd = if is_script {
            let mut c = Command::new("cmd.exe");
            c.arg("/C").arg(exe).args(args);
            c
        } else {
            let mut c = Command::new(exe);
            c.args(args);
            c
        };
        cmd.current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0);
        inject_fresh_env(&mut cmd, exe);
        let mut child = cmd.spawn()?;
        let _ = leash.attach(&child);
        let stdin = child.stdin.take().ok_or_else(|| std::io::Error::other("missing stdin"))?;
        let stdout = std::io::BufReader::new(child.stdout.take().ok_or_else(|| std::io::Error::other("missing stdout"))?);
        Ok(Self { leash, child, stdin, stdout })
    }

    pub fn is_alive(&mut self) -> bool {
        !self.leash.is_cut() && matches!(self.child.try_wait(), Ok(None))
    }

    /// Write one NDJSON turn and stream stdout lines until `on_line` returns `false` (turn complete),
    /// `cancel` is cut, or `timeout` elapses.
    pub fn send_and_read(&mut self, cancel: &Arc<Leash>, input: &str, timeout: Duration, mut on_line: impl FnMut(&str) -> bool) -> std::io::Result<End> {
        if cancel.is_cut() || !self.is_alive() {
            return Ok(End::Cut);
        }
        self.stdin.write_all(input.as_bytes())?;
        self.stdin.flush()?;

        // Watchdog thread cuts our warm leash if `cancel` is tripped or `timeout` expires.
        let done = Arc::new(AtomicBool::new(false));
        let done_w = done.clone();
        let cancel_w = cancel.clone();
        let own_leash = self.leash.clone();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            while !done_w.load(SeqCst) {
                if cancel_w.is_cut() || start.elapsed() >= timeout {
                    own_leash.cut();
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        });

        let mut line = String::new();
        let mut ended_ok = false;
        loop {
            line.clear();
            match self.stdout.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    if cancel.is_cut() {
                        done.store(true, SeqCst);
                        return Ok(End::Cut);
                    }
                    if !on_line(&line) {
                        ended_ok = true;
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        done.store(true, SeqCst);
        if cancel.is_cut() {
            Ok(End::Cut)
        } else if ended_ok {
            Ok(End::Done(String::new()))
        } else if self.leash.is_cut() {
            Ok(End::Late)
        } else {
            Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "warm session closed"))
        }
    }
}

impl Drop for WarmChild {
    fn drop(&mut self) {
        self.leash.cut();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Leash {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.job());
        }
    }
}

/// Forward fresh Registry `PATH` (plus `exe`'s folder and fallback `node.exe` dir for `.cmd`/`.bat`) and
/// newly-added Registry env vars so AI CLIs / `ollama serve` work without restarting Smoove.
fn inject_fresh_env(cmd: &mut Command, exe: &Path) {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let push_unique = |list: &mut Vec<PathBuf>, p: PathBuf| {
        let s = p.to_string_lossy();
        if !s.contains(['"', ';']) && !list.iter().any(|x| x.as_os_str().eq_ignore_ascii_case(p.as_os_str())) {
            list.push(p);
        }
    };
    if let Some(parent) = exe.parent().filter(|p| p.is_absolute()) {
        push_unique(&mut dirs, parent.to_path_buf());
    }
    for d in path() {
        push_unique(&mut dirs, d);
    }
    // For `.cmd`/`.bat` wrappers (e.g. `%APPDATA%\npm\gemini.cmd`), ensure `node.exe` is reachable even under `fnm`/`nvm`.
    let is_script = exe.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if is_script && !dirs.iter().any(|d| d.join("node.exe").is_file()) {
        for cand in fallback_node_dirs() {
            if cand.join("node.exe").is_file() {
                push_unique(&mut dirs, cand);
                break;
            }
        }
    }
    if let Ok(joined_path) = std::env::join_paths(&dirs) {
        cmd.env("PATH", joined_path);
    }
    for key in [
        "OLLAMA_HOST",
        "OLLAMA_MODELS",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "NODE_EXTRA_CA_CERTS",
    ] {
        if std::env::var_os(key).is_none() {
            if let Some(val) = crate::util::env_var(key) {
                cmd.env(key, val);
            }
        }
    }
}

fn fallback_node_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let at = |var: &str, rest: &str| crate::util::env_var(var).map(|base| if rest.is_empty() { PathBuf::from(base) } else { PathBuf::from(base).join(rest) });
    for cand in
        [at("ProgramFiles", "nodejs"), at("NVM_SYMLINK", ""), at("LOCALAPPDATA", r"Volta\bin"), at("USERPROFILE", r".volta\bin"), at("VOLTA_HOME", "bin"), Some(PathBuf::from(r"C:\nvm4w\nodejs"))]
            .into_iter()
            .flatten()
    {
        out.push(cand);
    }
    for (base, sub) in [
        (at("FNM_DIR", "node-versions"), "installation"),
        (at("APPDATA", r"fnm\node-versions"), "installation"),
        (at("LOCALAPPDATA", r"fnm\node-versions"), "installation"),
        (at("NVM_HOME", ""), ""),
        (at("APPDATA", "nvm"), ""),
        (at("LOCALAPPDATA", "nvm"), ""),
    ] {
        if let Some(dir) = base.filter(|d| d.is_dir()) {
            let mut entries: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
            entries.sort_by_key(|e| std::cmp::Reverse(e.metadata().and_then(|m| m.modified()).ok()));
            for e in entries.into_iter().take(4) {
                let p = if sub.is_empty() { e.path() } else { e.path().join(sub) };
                out.push(p);
            }
        }
    }
    out
}

#[derive(Debug, PartialEq)]
pub enum End {
    /// It has said all it had to say, or `line` had heard enough. With the last of what it complained about.
    Done(String),
    Late,
    Cut,
}

/// Start `exe`, hand it `input` and pass on what it writes line by line, until `line` returns `false`.
pub fn talk(leash: &Arc<Leash>, exe: &Path, args: &[String], dir: &Path, input: &str, time: Duration, mut line: impl FnMut(&str) -> bool) -> std::io::Result<End> {
    if leash.is_cut() {
        return Ok(End::Cut);
    }
    let mut cmd = Command::new(exe);
    cmd.args(args).current_dir(dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
    inject_fresh_env(&mut cmd, exe);
    let mut p = cmd.spawn()?;

    // Use a dedicated per-call Job Object so terminating this child never poisons subsequent retries on `leash`.
    let call_job = create_job();
    let mut job_assigned = false;
    if let Some(cj) = call_job {
        if let Err(e) = unsafe { AssignProcessToJobObject(cj, HANDLE(p.as_raw_handle())) } {
            // Fast-exiting wrappers or MSIX/AppContainer processes can return E_ACCESSDENIED:
            // never discard stdout/stderr or kill a healthy MSIX child!
            if e.code() != E_ACCESSDENIED && !matches!(p.try_wait(), Ok(Some(_))) {
                let _ = p.kill();
                let _ = p.wait();
                unsafe {
                    let _ = CloseHandle(cj);
                }
                return Err(e.into());
            }
        } else {
            job_assigned = true;
            if let Ok(mut jobs) = leash.call_jobs.lock() {
                jobs.push(cj.0 as isize);
            }
        }
    }
    // Cut while it was being started.
    if leash.is_cut() {
        if job_assigned {
            if let Some(cj) = call_job {
                unsafe {
                    let _ = TerminateJobObject(cj, 1);
                }
            }
        } else {
            let _ = p.kill();
        }
    }
    let (mut to, out, err) = (p.stdin.take(), p.stdout.take(), p.stderr.take());
    let input = input.to_string();
    // On threads of their own, so that nobody waits for a pipe that is full.
    std::thread::spawn(move || to.take().map(|mut i| i.write_all(input.as_bytes())));
    let complaint = std::thread::spawn(move || {
        let mut all = vec![];
        let _ = err.map(|e| e.take(1 << 20).read_to_end(&mut all));
        let s = String::from_utf8_lossy(&all).trim().to_string();
        let from = s.char_indices().rev().nth(2000).map_or(0, |c| c.0);
        s[from..].to_string()
    });
    let (over, wait) = channel::<()>();
    let l = leash.clone();
    let job_raw = if job_assigned { call_job.map(|h| h.0 as isize) } else { None };
    let child_pid = p.id();
    let clock = std::thread::spawn(move || {
        let late = wait.recv_timeout(time) == Err(RecvTimeoutError::Timeout);
        if late && !l.is_cut() {
            if let Some(j) = job_raw {
                unsafe {
                    let _ = TerminateJobObject(HANDLE(j as _), 1);
                }
            } else {
                let _ = crate::wins::end(child_pid);
            }
            return true;
        }
        false
    });
    let mut out = BufReader::new(out.expect("piped"));
    let mut b = vec![];
    while out.read_until(b'\n', &mut b).is_ok_and(|n| n > 0) {
        let more = line(String::from_utf8_lossy(&b).trim());
        b.clear();
        if !more {
            break;
        }
    }
    let _ = over.send(());
    let late = clock.join().unwrap_or(false);
    // Clean up only this call's Job Object (never poisoning `leash` for a follow-up retry!).
    if let Some(cj) = call_job {
        if job_assigned {
            unsafe {
                let _ = TerminateJobObject(cj, 1);
            }
            if let Ok(mut jobs) = leash.call_jobs.lock() {
                jobs.retain(|&x| x != cj.0 as isize);
            }
        }
        unsafe {
            let _ = CloseHandle(cj);
        }
    }
    if !job_assigned {
        let _ = p.kill();
    }
    let _ = p.wait();
    let said = complaint.join().unwrap_or_default();
    Ok(if leash.is_cut() {
        End::Cut
    } else if late {
        End::Late
    } else {
        End::Done(said)
    })
}

/// Where Windows looks for programs, as it is now and as it was when this one started: whoever installs something later
/// does not have to start us again. Expands `%VAR%` even on `REG_SZ` registry entries so user tools are never dropped.
pub fn path() -> Vec<PathBuf> {
    use crate::util::{expand_env, reg_text};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let own = expand_env(&std::env::var("PATH").unwrap_or_default());
    // Expand `%VAR%` explicitly because many Windows installers write `Environment\Path` as `REG_SZ` instead of `REG_EXPAND_SZ`.
    let user = expand_env(&reg_text(HKEY_CURRENT_USER, "Environment", "Path").unwrap_or_default());
    let all = expand_env(&reg_text(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path").unwrap_or_default());
    joined(&[&own, &user, &all])
}
fn joined(lists: &[&str]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for d in lists.iter().flat_map(std::env::split_paths) {
        let s = d.to_string_lossy();
        let trimmed = s.trim().trim_matches('"');
        if trimmed.is_empty() {
            continue;
        }
        let clean = PathBuf::from(trimmed);
        if clean.is_absolute() && !out.iter().any(|x| x.as_os_str().eq_ignore_ascii_case(clean.as_os_str())) {
            out.push(clean);
        }
    }
    out
}
/// True when `p` is a regular file OR a genuine Windows MSIX App Execution Alias reparse point
/// (`IO_REPARSE_TAG_APPEXECLINK = 0x8000001B`), rejecting broken/dangling symlinks.
pub fn is_executable_file(p: &Path) -> bool {
    if p.is_file() {
        return true;
    }
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, WIN32_FIND_DATAW};
    const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
    let mut data = WIN32_FIND_DATAW::default();
    let Ok(h) = (unsafe { FindFirstFileW(&HSTRING::from(p.as_os_str()), &mut data) }) else { return false };
    unsafe {
        let _ = FindClose(h);
    }
    (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) == 0 && (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 && data.dwReserved0 == IO_REPARSE_TAG_APPEXECLINK
}

/// Inspect a PE `.exe` header (read-only, first 512 bytes) to detect `IMAGE_SUBSYSTEM_WINDOWS_GUI` (2).
/// Used to prevent spawning Electron/Desktop GUI apps (`Gemini.exe`, `Codex.exe`, `Claude.exe`, `ollama app.exe`) as CLIs.
pub fn is_windows_gui_exe(p: &Path) -> bool {
    if !p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(p) else { return false };
    let mut dos = [0u8; 64];
    if f.read_exact(&mut dos).is_err() || &dos[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]) as u64;
    if !(64..=1 << 20).contains(&pe_off) {
        return false;
    }
    use std::io::{Seek, SeekFrom};
    if f.seek(SeekFrom::Start(pe_off)).is_err() {
        return false;
    }
    let mut pe = [0u8; 96];
    if f.read_exact(&mut pe).is_err() || &pe[0..4] != b"PE\0\0" {
        return false;
    }
    // Optional header starts at pe_off + 24; Subsystem (u16) is at offset 68 inside Optional Header (pe[92..94]).
    let magic = u16::from_le_bytes([pe[24], pe[25]]);
    if magic != 0x10B && magic != 0x20B {
        return false;
    }
    let subsystem = u16::from_le_bytes([pe[92], pe[93]]);
    subsystem == 2 // IMAGE_SUBSYSTEM_WINDOWS_GUI
}

/// Where a command line tool is, in the first of these folders that has it.
pub fn find(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    find_where(name, dirs, |_| true)
}
/// Like `find`, respecting directory precedence first and `.exe` > `.cmd` > `.bat` within each directory.
pub fn find_where(name: &str, dirs: &[PathBuf], accept: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    dirs.iter().find_map(|d| ["exe", "cmd", "bat"].iter().map(|e| d.join(format!("{name}.{e}"))).find(|f| is_executable_file(f) && accept(f)))
}

/// Where a program that runs right now is, by the name of its file.
pub fn running(file: &str) -> Option<PathBuf> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut pids = vec![];
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(file) {
                pids.push(e.th32ProcessID);
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    pids.into_iter().find_map(crate::util::process_path).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};

    fn shell() -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
    }
    fn args(script: &str) -> Vec<String> {
        ["-NoProfile", "-NonInteractive", "-Command", script].map(String::from).to_vec()
    }
    fn runs(pid: u32) -> bool {
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
            let r = WaitForSingleObject(p, 0).0 != 0;
            let _ = CloseHandle(p);
            r
        }
    }
    fn gone(pid: u32) -> bool {
        let since = Instant::now();
        while runs(pid) && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        !runs(pid)
    }
    /// Starts a program that starts another one, and tells the numbers of both.
    const FAMILY: &str = "$c = Start-Process ping -ArgumentList '-n 60 127.0.0.1' -WindowStyle Hidden -PassThru; \"$PID $($c.Id)\"; Start-Sleep 60";
    fn pids(l: &str) -> Vec<u32> {
        l.split_whitespace().filter_map(|n| n.parse().ok()).collect()
    }

    #[test]
    fn a_program_that_runs_tells_where_it_is() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(running(&me.file_name().unwrap().to_string_lossy()), Some(me));
        assert_eq!(running("nobody-has-this.exe"), None);
        assert!(crate::apps::folders_of("nobody has this either").is_empty());
    }
    /// What Windows says on this computer: `cargo test -p smooth-platform -- --ignored --nocapture installed_places`.
    #[test]
    #[ignore]
    fn installed_places() {
        for n in ["ollama", "lm studio", "codex", "claude code", "antigravity cli"] {
            let dirs = crate::apps::folders_of(n);
            println!("{n}: {} folders, {}", dirs.len(), dirs.iter().any(|d| d.join("ollama.exe").is_file()));
        }
    }
    #[test]
    fn a_tool_is_found_wherever_it_was_put() {
        let dir = std::env::temp_dir().join(format!("smoove-find-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        for d in [&a, &b] {
            std::fs::create_dir_all(d).unwrap();
        }
        let dirs = [a.clone(), b.clone()];
        assert_eq!(find("tool", &dirs), None);
        std::fs::write(a.join("tool.bat"), "").unwrap();
        assert_eq!(find("tool", &dirs), Some(a.join("tool.bat")));
        std::fs::write(a.join("tool.cmd"), "").unwrap();
        assert_eq!(find("tool", &dirs), Some(a.join("tool.cmd")));
        std::fs::write(b.join("tool.exe"), "").unwrap();
        assert_eq!(find("tool", &dirs), Some(a.join("tool.cmd")), "earlier directory beats later directory");
        std::fs::write(a.join("tool.exe"), "").unwrap();
        assert_eq!(find("tool", &dirs), Some(a.join("tool.exe")), "exe beats cmd in the same directory");
        assert_eq!(find_where("tool", &dirs, |p| p.extension().and_then(|e| e.to_str()) != Some("exe")), Some(a.join("tool.cmd")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(joined(&[r"C:\a;b;C:\b", r"C:\b;;C:\c"]), [r"C:\a", r"C:\b", r"C:\c"].map(PathBuf::from));
        assert!(!crate::util::expand_env("%SystemRoot%\\System32").contains('%'));
        let now = path();
        assert!(now.iter().any(|d| d.join("cmd.exe").is_file()) && !now.iter().any(|d| d.to_string_lossy().contains('%')));
    }
    #[test]
    fn it_hears_the_question_and_answers() {
        let mut said = vec![];
        let e = talk(
            &Leash::new().unwrap(),
            &shell(),
            &args("$i = [Console]::In.ReadToEnd(); \"got $i\"; [Console]::Error.WriteLine('hm')"),
            &std::env::temp_dir(),
            "a question",
            Duration::from_secs(60),
            |l| {
                said.push(l.to_string());
                true
            },
        );
        assert_eq!((said, e.unwrap()), (vec!["got a question".to_string()], End::Done("hm".into())));
    }
    #[test]
    fn cutting_one_leaves_everything_else_running() {
        // The same program, started by somebody else, as an editor with its own copy of the tool would be.
        let mut other = Command::new(shell()).args(args("Start-Sleep 60")).creation_flags(CREATE_NO_WINDOW.0).spawn().unwrap();
        // Another question that is being answered.
        let second = Leash::new().unwrap();
        let (tell, told) = channel();
        let (s, t) = (second.clone(), tell.clone());
        let busy = std::thread::spawn(move || {
            talk(&s, &shell(), &args(FAMILY), &std::env::temp_dir(), "", Duration::from_secs(60), |l| {
                t.send((2, pids(l))).unwrap();
                true
            })
        });
        let first = Leash::new().unwrap();
        let f = first.clone();
        let asked = std::thread::spawn(move || {
            talk(&f, &shell(), &args(FAMILY), &std::env::temp_dir(), "", Duration::from_secs(60), |l| {
                tell.send((1, pids(l))).unwrap();
                true
            })
        });
        let mut got = [told.recv_timeout(Duration::from_secs(40)).unwrap(), told.recv_timeout(Duration::from_secs(40)).unwrap()];
        got.sort();
        let [(_, mine), (_, theirs)] = got;
        assert!(mine.len() == 2 && theirs.len() == 2 && mine.iter().chain(&theirs).all(|p| runs(*p)));
        first.cut();
        assert_eq!(asked.join().unwrap().unwrap(), End::Cut);
        assert!(mine.iter().all(|p| gone(*p)), "it and its helper");
        assert!(theirs.iter().all(|p| runs(*p)), "another question goes on");
        assert!(runs(other.id()), "a program of somebody else goes on");
        second.cut();
        assert_eq!(busy.join().unwrap().unwrap(), End::Cut);
        assert!(theirs.iter().all(|p| gone(*p)) && runs(other.id()));
        let _ = other.kill();
        let _ = other.wait();
    }
    #[test]
    fn a_helper_ends_with_the_leash() {
        let l = Leash::new().unwrap();
        let mark = std::env::temp_dir().join(format!("smoove-helper-{}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        l.start(&shell(), &["-NoProfile", "-Command", &format!("Set-Content '{}' $PID; Start-Sleep 60", mark.display())]).unwrap();
        let since = Instant::now();
        let pid = loop {
            if let Some(p) = std::fs::read_to_string(&mark).ok().and_then(|s| s.trim().trim_start_matches('\u{feff}').parse::<u32>().ok()) {
                break p;
            }
            assert!(since.elapsed() < Duration::from_secs(40));
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(runs(pid));
        drop(l);
        assert!(gone(pid));
        let _ = std::fs::remove_file(mark);
    }
    #[test]
    fn it_does_not_wait_forever() {
        let since = Instant::now();
        let e = talk(&Leash::new().unwrap(), &shell(), &args("Start-Sleep 60"), &std::env::temp_dir(), "", Duration::from_millis(300), |_| true);
        assert_eq!(e.unwrap(), End::Late);
        assert!(since.elapsed() < Duration::from_secs(20));
        // Given up before it began.
        let l = Leash::new().unwrap();
        l.cut();
        let since = Instant::now();
        assert_eq!(talk(&l, &shell(), &args("Start-Sleep 60"), &std::env::temp_dir(), "", Duration::from_secs(60), |_| true).unwrap(), End::Cut);
        assert!(since.elapsed() < Duration::from_secs(20));
    }
    #[test]
    fn tools_are_found_where_windows_looks() {
        let dir = shell().parent().unwrap().to_path_buf();
        assert!(find("powershell", &[dir]).is_some_and(|p| p.is_absolute() && p.ends_with("powershell.exe")));
        assert_eq!(find("no-such-tool-here", &[]), None);
    }
}
