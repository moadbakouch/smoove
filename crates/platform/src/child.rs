//! A program without a window that is asked something, and that can be stopped at any time: it and whatever it has
//! started, but nothing else, whatever that may be called.
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, SetHandleInformation, E_ACCESSDENIED, HANDLE, HANDLE_FLAG_INHERIT, STILL_ACTIVE};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Console::{ClosePseudoConsole, CreatePseudoConsole, COORD, HPCON};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList, ResumeThread, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

/// Headless ConPTY child process whose descendants (e.g. `node.exe`, `agy.exe --bg-updater`,
/// `powershell.exe`) inherit an invisible PseudoConsole instead of spawning visible `conhost.exe` windows.
struct HiddenProc {
    process: HANDLE,
    pid: u32,
    pty: Option<HPCON>,
    pty_in: Option<HANDLE>,
}
// Kernel process/ConPTY handles are exclusively owned by `HiddenProc` and safe to move across threads.
unsafe impl Send for HiddenProc {}

impl HiddenProc {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn is_alive(&self) -> bool {
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(self.process, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32 }
    }
    fn try_wait_code(&self) -> Option<u32> {
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(self.process, &mut code).is_ok() } && code != STILL_ACTIVE.0 as u32 {
            Some(code)
        } else {
            None
        }
    }
    fn kill(&self) {
        unsafe {
            let _ = TerminateProcess(self.process, 1);
        }
    }
    fn wait(&self) {
        unsafe {
            let _ = WaitForSingleObject(self.process, 5000);
        }
    }
}

impl Drop for HiddenProc {
    fn drop(&mut self) {
        unsafe {
            if let Some(p) = self.pty.take() {
                ClosePseudoConsole(p);
            }
            if let Some(h) = self.pty_in.take() {
                let _ = CloseHandle(h);
            }
            let _ = CloseHandle(self.process);
        }
    }
}

fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..backslashes * 2 + 1 {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..backslashes * 2 {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Environment variables injected into all hidden CLI subprocesses to suppress background
/// self-updaters (e.g. `agy.exe --bg-updater`, which detaches and flashes `conhost.exe`) and
/// interactive update prompts.
const SUPPRESS_UPDATER_ENV: &[(&str, &str)] = &[
    // Older `agy.exe` builds only honor literal `"true"`; newer ones accept `"true"`, `"1"`, or `"on"`.
    ("AGY_CLI_DISABLE_AUTO_UPDATE", "true"),
    ("AGY_NO_AUTO_UPDATE", "1"),
    ("AGY_DISABLE_AUTO_UPDATE", "1"),
    ("DISABLE_AUTOUPDATER", "1"),
    ("DISABLE_UPDATES", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    ("NO_UPDATE_NOTIFIER", "1"),
    ("NPM_CONFIG_UPDATE_NOTIFIER", "false"),
    ("CI", "1"),
];

fn build_env_block(exe: &Path) -> Vec<u16> {
    let mut vars: std::collections::BTreeMap<String, String> = std::env::vars().collect();
    // Fresh PATH + node fallback dirs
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
    let is_script = exe.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if is_script && !dirs.iter().any(|d| d.join("node.exe").is_file()) {
        for cand in fallback_node_dirs() {
            if cand.join("node.exe").is_file() {
                push_unique(&mut dirs, cand);
                break;
            }
        }
    }
    if let Ok(joined) = std::env::join_paths(&dirs) {
        let key = vars.keys().find(|k| k.eq_ignore_ascii_case("PATH")).cloned().unwrap_or_else(|| "PATH".into());
        vars.insert(key, joined.to_string_lossy().into_owned());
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
        if !vars.keys().any(|k| k.eq_ignore_ascii_case(key)) {
            if let Some(val) = crate::util::env_var(key) {
                vars.insert(key.to_string(), val);
            }
        }
    }
    // Suppress background self-updaters and interactive prompts in AI CLIs.
    for &(k, v) in SUPPRESS_UPDATER_ENV {
        vars.retain(|existing, _| !existing.eq_ignore_ascii_case(k));
        vars.insert(k.to_string(), v.to_string());
    }

    let mut block: Vec<u16> = Vec::new();
    for (k, v) in vars {
        if k.is_empty() || k.contains('\0') || v.contains('\0') {
            continue;
        }
        block.extend(k.encode_utf16());
        block.push(b'=' as u16);
        block.extend(v.encode_utf16());
        block.push(0);
    }
    block.push(0);
    block
}

fn make_pipe(inherit_read: bool, inherit_write: bool) -> std::io::Result<(HANDLE, HANDLE)> {
    let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: std::ptr::null_mut(), bInheritHandle: true.into() };
    let (mut r, mut w) = (HANDLE::default(), HANDLE::default());
    unsafe {
        CreatePipe(&mut r, &mut w, Some(&sa), 0).map_err(std::io::Error::from)?;
        if !inherit_read {
            let _ = SetHandleInformation(r, HANDLE_FLAG_INHERIT.0, Default::default());
        }
        if !inherit_write {
            let _ = SetHandleInformation(w, HANDLE_FLAG_INHERIT.0, Default::default());
        }
    }
    Ok((r, w))
}

static SPAWN_LOCK: Mutex<()> = Mutex::new(());

struct OwnedHandle(HANDLE);
impl OwnedHandle {
    fn into_raw(self) -> HANDLE {
        let h = self.0;
        std::mem::forget(self);
        h
    }
}
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct OwnedPty(HPCON);
impl OwnedPty {
    fn into_raw(self) -> HPCON {
        let p = self.0;
        std::mem::forget(self);
        p
    }
}
impl Drop for OwnedPty {
    fn drop(&mut self) {
        unsafe {
            ClosePseudoConsole(self.0);
        }
    }
}

/// Public handle for a hidden ConPTY child process (used by installer/login jobs).
pub struct ConPtyChild {
    proc: HiddenProc,
}
impl ConPtyChild {
    pub fn try_wait_code(&self) -> Option<u32> {
        self.proc.try_wait_code()
    }
    pub fn kill(&self) {
        self.proc.kill();
    }
    pub fn wait(&self) {
        self.proc.wait();
    }
}

/// Spawn any executable or `.cmd`/`.bat` inside an invisible ConPTY with fresh Registry PATH/env
/// and optional Job Object attachment while suspended (so fast grandchildren never escape).
pub fn spawn_hidden(exe: &Path, args: &[String], dir: &Path, leash: Option<&Arc<Leash>>) -> std::io::Result<(ConPtyChild, File, File, File)> {
    let job = leash.map(|l| l.job());
    let (proc, _assigned, stdin, stdout, stderr) = spawn_hidden_conpty(exe, args, dir, job)?;
    Ok((ConPtyChild { proc }, stdin, stdout, stderr))
}

/// Spawn `exe` with clean redirected `stdin`/`stdout`/`stderr` pipes attached to an invisible
/// Windows PseudoConsole (ConPTY) so grandchildren never flash visible `conhost.exe` windows.
/// When `assign_job` is `Some`, the child is created `CREATE_SUSPENDED`, assigned to the Job Object,
/// and resumed before returning so fast grandchildren cannot escape the job.
fn spawn_hidden_conpty(exe: &Path, args: &[String], dir: &Path, assign_job: Option<HANDLE>) -> std::io::Result<(HiddenProc, bool, File, File, File)> {
    let is_script = exe.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    let cmdline = if is_script {
        let mut inner = quote_win_arg(&exe.to_string_lossy());
        for a in args {
            inner.push(' ');
            inner.push_str(&quote_win_arg(a));
        }
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let cmd_exe = format!(r"{sys_root}\System32\cmd.exe");
        // Wrap the entire `/C` payload in outer quotes so `cmd.exe` never strips quotes from `exe` + `args`.
        format!("\"{cmd_exe}\" /C \"{inner}\"")
    } else {
        let mut c = quote_win_arg(&exe.to_string_lossy());
        for a in args {
            c.push(' ');
            c.push_str(&quote_win_arg(a));
        }
        c
    };
    let mut cmd_w: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
    let dir_w: Vec<u16> = dir.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    let env_w = build_env_block(exe);

    // Serialize inheritable pipe creation + CreateProcessW + child-end close so concurrent spawns
    // never leak stdout/stderr write handles into sibling processes.
    let _spawn_guard = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    // Create headless ConPTY BEFORE the inheritable stdio pipes so `conhost.exe` never inherits
    // `in_r`/`out_w`/`err_w`. RAII guards prevent leaks on any early error path.
    let mut pty_setup = (|| -> Option<(OwnedPty, OwnedHandle, OwnedHandle)> {
        let (pty_in_r, pty_in_w) = make_pipe(false, false).ok()?;
        let (pty_in_r, pty_in_w) = (OwnedHandle(pty_in_r), OwnedHandle(pty_in_w));
        let (pty_out_r, pty_out_w) = make_pipe(false, false).ok()?;
        let (pty_out_r, pty_out_w) = (OwnedHandle(pty_out_r), OwnedHandle(pty_out_w));
        let hpc = unsafe { CreatePseudoConsole(COORD { X: 120, Y: 30 }, pty_in_r.0, pty_out_w.0, 0).ok()? };
        drop(pty_in_r);
        drop(pty_out_w);
        Some((OwnedPty(hpc), pty_in_w, pty_out_r))
    })();

    let (in_r, in_w) = make_pipe(true, false)?;
    let (in_r, in_w) = (OwnedHandle(in_r), OwnedHandle(in_w));
    let (out_r, out_w) = make_pipe(false, true)?;
    let (out_r, out_w) = (OwnedHandle(out_r), OwnedHandle(out_w));
    let (err_r, err_w) = make_pipe(false, true)?;
    let (err_r, err_w) = (OwnedHandle(err_r), OwnedHandle(err_w));
    let mut inherit_list = [in_r.0, out_w.0, err_w.0];

    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
    si.StartupInfo.wShowWindow = SW_HIDE.0 as u16;
    si.StartupInfo.hStdInput = in_r.0;
    si.StartupInfo.hStdOutput = out_w.0;
    si.StartupInfo.hStdError = err_w.0;

    // Pointer-aligned storage for PROC_THREAD_ATTRIBUTE_LIST.
    let mut attr_buf: Vec<usize> = Vec::new();
    let mut attr_init = false;
    let mut flags = CREATE_UNICODE_ENVIRONMENT;
    if assign_job.is_some() {
        flags |= CREATE_SUSPENDED;
    }
    let mut pty_handle: Option<OwnedPty> = None;
    let mut pty_in_keep: Option<OwnedHandle> = None;
    let mut pty_out_drain: Option<OwnedHandle> = None;

    let attr_count = if pty_setup.is_some() { 2 } else { 1 };
    let mut size = 0usize;
    unsafe {
        let _ = InitializeProcThreadAttributeList(None, attr_count, None, &mut size);
    }
    if size > 0 {
        attr_buf.resize(size.div_ceil(size_of::<usize>()), 0);
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(attr_buf.as_mut_ptr() as *mut _);
        if unsafe { InitializeProcThreadAttributeList(Some(list), attr_count, None, &mut size) }.is_ok() {
            attr_init = true;
            let _ = unsafe { UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, Some(inherit_list.as_mut_ptr() as *const _), size_of_val(&inherit_list), None, None) };
            si.lpAttributeList = list;
            flags |= EXTENDED_STARTUPINFO_PRESENT;
            if let Some((hpc, pin, pout)) = pty_setup.take() {
                if unsafe { UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, Some(hpc.0 .0 as *const _), size_of::<HPCON>(), None, None) }.is_ok() {
                    pty_handle = Some(hpc);
                    pty_in_keep = Some(pin);
                    pty_out_drain = Some(pout);
                } else {
                    flags |= CREATE_NO_WINDOW;
                }
            } else {
                flags |= CREATE_NO_WINDOW;
            }
        }
    }
    if !attr_init {
        drop(pty_setup);
        flags |= CREATE_NO_WINDOW;
    }

    let mut pi = PROCESS_INFORMATION::default();
    let res = unsafe { CreateProcessW(PCWSTR::null(), Some(PWSTR(cmd_w.as_mut_ptr())), None, None, true, flags, Some(env_w.as_ptr() as *const _), PCWSTR(dir_w.as_ptr()), &si.StartupInfo, &mut pi) };

    if attr_init {
        unsafe {
            DeleteProcThreadAttributeList(si.lpAttributeList);
        }
    }
    // Always close child ends in parent.
    drop(in_r);
    drop(out_w);
    drop(err_w);

    if let Err(e) = res {
        return Err(std::io::Error::from(e));
    }

    let mut job_assigned = false;
    if let Some(job) = assign_job {
        job_assigned = unsafe { AssignProcessToJobObject(job, pi.hProcess).is_ok() };
        unsafe {
            let _ = ResumeThread(pi.hThread);
        }
    }
    unsafe {
        let _ = CloseHandle(pi.hThread);
    }
    // Drain PTY output pipe on a tiny detached thread so grandchildren writing to CONOUT$ never block.
    if let Some(pout) = pty_out_drain {
        let mut f = unsafe { File::from_raw_handle(pout.into_raw().0 as _) };
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while f.read(&mut buf).is_ok_and(|n| n > 0) {}
        });
    }

    let proc = HiddenProc { process: pi.hProcess, pid: pi.dwProcessId, pty: pty_handle.map(OwnedPty::into_raw), pty_in: pty_in_keep.map(OwnedHandle::into_raw) };
    let stdin = unsafe { File::from_raw_handle(in_w.into_raw().0 as _) };
    let stdout = unsafe { File::from_raw_handle(out_r.into_raw().0 as _) };
    let stderr = unsafe { File::from_raw_handle(err_r.into_raw().0 as _) };
    Ok((proc, job_assigned, stdin, stdout, stderr))
}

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
    job_assigned: bool,
    child: HiddenProc,
    stdin: File,
    stdout: BufReader<File>,
}

impl WarmChild {
    pub fn spawn(exe: &Path, args: &[String], dir: &Path) -> std::io::Result<Self> {
        let leash = Leash::new().ok_or_else(|| std::io::Error::other("could not create job object"))?;
        let (child, job_assigned, stdin, stdout, mut stderr) = spawn_hidden_conpty(exe, args, dir, Some(leash.job()))?;
        // Drain stderr so warm child never blocks on a full stderr pipe.
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while stderr.read(&mut buf).is_ok_and(|n| n > 0) {}
        });
        Ok(Self { leash, job_assigned, child, stdin, stdout: BufReader::new(stdout) })
    }

    pub fn is_alive(&mut self) -> bool {
        !self.leash.is_cut() && self.child.is_alive()
    }

    /// Write one NDJSON turn and stream stdout lines until `on_line` returns `false` (turn complete),
    /// `cancel` is cut, or `timeout` elapses.
    pub fn send_and_read(&mut self, cancel: &Arc<Leash>, input: &str, timeout: Duration, mut on_line: impl FnMut(&str) -> bool) -> std::io::Result<End> {
        if cancel.is_cut() {
            return Ok(End::Cut);
        }
        if !self.is_alive() {
            return Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "warm session not alive"));
        }

        // Start watchdog BEFORE `stdin.write_all` so even a wedged stdin pipe is interrupted on cancel/timeout.
        let done = Arc::new(AtomicBool::new(false));
        let done_w = done.clone();
        let cancel_w = cancel.clone();
        let own_leash = self.leash.clone();
        let job_assigned = self.job_assigned;
        let child_pid = self.child.pid();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            while !done_w.load(SeqCst) {
                if cancel_w.is_cut() || start.elapsed() >= timeout {
                    own_leash.cut();
                    if !job_assigned {
                        let _ = crate::wins::end(child_pid);
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        });

        if let Err(e) = self.stdin.write_all(input.as_bytes()).and_then(|_| self.stdin.flush()) {
            done.store(true, SeqCst);
            return if cancel.is_cut() { Ok(End::Cut) } else { Err(e) };
        }

        let mut buf = Vec::new();
        let mut ended_ok = false;
        loop {
            buf.clear();
            match self.stdout.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    if cancel.is_cut() {
                        done.store(true, SeqCst);
                        return Ok(End::Cut);
                    }
                    let line = String::from_utf8_lossy(&buf);
                    if !on_line(line.trim()) {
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
        self.child.kill();
        self.child.wait();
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
    for &(k, v) in SUPPRESS_UPDATER_ENV {
        cmd.env(k, v);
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
    // Use a dedicated per-call Job Object so terminating this child never poisons subsequent retries on `leash`.
    let call_job = create_job();
    let (p, job_assigned, mut to, out, err) = spawn_hidden_conpty(exe, args, dir, call_job)?;
    if job_assigned {
        if let Some(cj) = call_job {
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
            p.kill();
        }
    }
    let input = input.to_string();
    // On threads of their own, so that nobody waits for a pipe that is full.
    std::thread::spawn(move || {
        let _ = to.write_all(input.as_bytes());
        drop(to);
    });
    let complaint = std::thread::spawn(move || {
        let mut all = vec![];
        let _ = err.take(1 << 20).read_to_end(&mut all);
        let s = String::from_utf8_lossy(&all).trim().to_string();
        let from = s.char_indices().rev().nth(2000).map_or(0, |c| c.0);
        s[from..].to_string()
    });
    let (over, wait) = channel::<()>();
    let l = leash.clone();
    let job_raw = if job_assigned { call_job.map(|h| h.0 as isize) } else { None };
    let child_pid = p.pid();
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
    let mut out = BufReader::new(out);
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
        p.kill();
    }
    p.wait();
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
    fn env_block_disables_cli_auto_updaters_without_duplicates() {
        let block = build_env_block(&shell());
        let text = String::from_utf16_lossy(&block);
        let entries: Vec<&str> = text.split('\0').filter(|s| !s.is_empty()).collect();
        for &(k, v) in SUPPRESS_UPDATER_ENV {
            let expected = format!("{k}={v}");
            assert!(entries.contains(&expected.as_str()), "missing {expected} in child env block");
            let count = entries.iter().filter(|e| e.split_once('=').is_some_and(|(ek, _)| ek.eq_ignore_ascii_case(k))).count();
            assert_eq!(count, 1, "duplicate case-variant key for {k}");
        }
    }
    #[test]
    fn hidden_conpty_attaches_pseudoconsole() {
        let leash = Leash::new().unwrap();
        let (proc, _assigned, _stdin, mut out, _err) = spawn_hidden_conpty(&shell(), &args("Write-Output 'ok'"), &std::env::temp_dir(), Some(leash.job())).unwrap();
        assert!(proc.pty.is_some(), "expected headless ConPTY attachment");
        drop(_stdin);
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        proc.wait();
        assert!(s.contains("ok"));
    }
    #[test]
    fn tools_are_found_where_windows_looks() {
        let dir = shell().parent().unwrap().to_path_buf();
        assert!(find("powershell", &[dir]).is_some_and(|p| p.is_absolute() && p.ends_with("powershell.exe")));
        assert_eq!(find("no-such-tool-here", &[]), None);
    }
}
