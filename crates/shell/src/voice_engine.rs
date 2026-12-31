//! Local on-demand Whisper STT engine (download, warm localhost server, one-shot CLI fallback,
//! and one-click cleanup). Never runs or downloads anything until the user enables Voice.
use smooth_core::config::{VoiceLang, VoiceModel};
use smooth_platform as os;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

fn hidden_cmd(prog: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(prog);
    c.creation_flags(CREATE_NO_WINDOW.0);
    c
}
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const WHISPER_RELEASES_API: &str = "https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=10";
const WHISPER_BIN_FALLBACK_URL: &str = "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip";
const MODEL_FAST_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin";
const MODEL_ACCURATE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin";
const PIPER_BIN_URL: &str = "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip";
const PIPER_VOICE_ONNX_URL: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/lessac/medium/en_US-lessac-medium.onnx";
const PIPER_VOICE_JSON_URL: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/lessac/medium/en_US-lessac-medium.onnx.json";

/// Find the newest `whisper-bin-x64.zip` release asset on GitHub (skipping source-only tags),
/// falling back to the verified `b5907` build asset if the API is rate-limited.
fn resolve_whisper_bin_url() -> String {
    if let Ok(json) = os::web::get(WHISPER_RELEASES_API) {
        if let Ok(releases) = serde_json::from_str::<serde_json::Value>(&json) {
            if let Some(arr) = releases.as_array() {
                for rel in arr {
                    if let Some(assets) = rel.get("assets").and_then(|a| a.as_array()) {
                        for asset in assets {
                            let name = asset.get("name").and_then(|n| n.as_str()).unwrap_or("");
                            if name.eq_ignore_ascii_case("whisper-bin-x64.zip") {
                                if let Some(url) = asset.get("browser_download_url").and_then(|u| u.as_str()) {
                                    if url.starts_with("https://") {
                                        return url.to_string();
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    WHISPER_BIN_FALLBACK_URL.to_string()
}

const FAST_BYTES_EST: usize = 60_000_000;
const ACCURATE_BYTES_EST: usize = 190_000_000;
const BIN_BYTES_EST: usize = 12_000_000;
const WARM_IDLE_SECS: u64 = 600;

struct WarmWhisper {
    child: Child,
    leash: Option<Arc<os::child::Leash>>,
    port: u16,
    model: VoiceModel,
    last_used: Instant,
}

static WARM_WHISPER: Mutex<Option<WarmWhisper>> = Mutex::new(None);
static WARM_START_LOCK: Mutex<()> = Mutex::new(());
static TMP_WAV_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Directory where Smoove stores optional local voice binaries and models.
pub fn voice_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("Smoove").join("voice")
    } else {
        PathBuf::from("voice")
    }
}

pub fn model_filename(model: VoiceModel) -> &'static str {
    match model {
        VoiceModel::Fast => "ggml-base-q5_1.bin",
        VoiceModel::Accurate => "ggml-small-q5_1.bin",
    }
}

pub fn model_path(model: VoiceModel) -> PathBuf {
    voice_dir().join(model_filename(model))
}

pub fn cli_path() -> PathBuf {
    find_exe(&voice_dir(), "whisper-cli.exe").unwrap_or_else(|| voice_dir().join("whisper-cli.exe"))
}

pub fn server_path() -> PathBuf {
    find_exe(&voice_dir(), "whisper-server.exe").unwrap_or_else(|| voice_dir().join("whisper-server.exe"))
}

fn find_exe(root: &Path, name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        let direct = dir.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if depth == 0 {
            return None;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return None };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(found) = walk(&p, name, depth - 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    walk(root, name, 3)
}

/// True when both the Whisper binary (with companion DLLs) and the selected model are installed locally.
pub fn is_ready(model: VoiceModel) -> bool {
    let cli = cli_path();
    let dll_ok = cli.parent().is_some_and(|d| d.join("whisper.dll").is_file() || d.join("ggml.dll").is_file() || d.join("ggml-base.dll").is_file());
    cli.is_file() && dll_ok && model_path(model).is_file()
}

/// Total disk bytes used by `%LOCALAPPDATA%\Smoove\voice\`.
pub fn voice_disk_bytes() -> u64 {
    fn walk(dir: &Path) -> u64 {
        let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
        let mut total = 0u64;
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                total = total.saturating_add(walk(&p));
            } else if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
        total
    }
    walk(&voice_dir())
}

/// Stop any warm Whisper server process and free its RAM.
pub fn unload_warm_whisper() {
    if let Ok(mut guard) = WARM_WHISPER.lock() {
        if let Some(mut w) = guard.take() {
            if let Some(l) = w.leash.take() {
                l.cut();
            }
            let _ = w.child.kill();
            let _ = w.child.wait();
        }
    }
}

/// Reap the warm Whisper server if it has been idle for 10 minutes.
pub fn reap_idle_warm_whisper() {
    if let Ok(mut guard) = WARM_WHISPER.lock() {
        if let Some(w) = guard.as_ref() {
            if w.last_used.elapsed() >= Duration::from_secs(WARM_IDLE_SECS) {
                if let Some(mut old) = guard.take() {
                    if let Some(l) = old.leash.take() {
                        l.cut();
                    }
                    let _ = old.child.kill();
                    let _ = old.child.wait();
                }
            }
        }
    }
}

pub fn is_warm_whisper_running() -> bool {
    let Ok(mut guard) = WARM_WHISPER.lock() else { return false };
    if let Some(w) = guard.as_mut() {
        if matches!(w.child.try_wait(), Ok(None)) {
            return true;
        }
        *guard = None;
    }
    false
}

/// Delete all downloaded Whisper binaries and models from disk.
pub fn delete_voice_data() -> std::io::Result<()> {
    unload_warm_whisper();
    let dir = voice_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

/// Download `whisper.cpp` Windows x64 binaries (if missing) and the selected GGML model.
pub fn download_voice_assets(model: VoiceModel, cancel: Arc<AtomicBool>, on_progress: impl Fn(f32, String)) -> Result<(), String> {
    let dir = voice_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create voice folder: {e}"))?;

    // Step 1: Download & extract whisper.cpp binaries if needed.
    if !cli_path().is_file() {
        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        on_progress(0.04, "Downloading local voice engine…".into());
        let bin_url = resolve_whisper_bin_url();
        let zip_bytes = os::web::fetch_cancellable(&bin_url, 64 << 20, &cancel, |got| {
            let frac = (got as f32 / BIN_BYTES_EST as f32).clamp(0.0, 1.0);
            on_progress(0.04 + frac * 0.22, format!("Downloading local voice engine ({:.1} MB)…", got as f32 / 1_048_576.0));
        })
        .map_err(|e| if cancel.load(Relaxed) { "Cancelled".into() } else { format!("Could not download voice engine: {e}") })?;

        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        let zip_path = dir.join("whisper-bin-x64.zip");
        struct ZipGuard(PathBuf);
        impl Drop for ZipGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        std::fs::write(&zip_path, &zip_bytes).map_err(|e| format!("Could not save voice archive: {e}"))?;
        let _zip_guard = ZipGuard(zip_path.clone());

        on_progress(0.28, "Extracting local voice engine…".into());
        let status = hidden_cmd("tar")
            .args(["-xf"])
            .arg(&zip_path)
            .args(["-C"])
            .arg(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("Could not extract voice engine: {e}"))?;
        if !status.success() || !cli_path().is_file() {
            return Err("Voice engine archive did not contain whisper-cli.exe".into());
        }
    }

    // Step 2: Download selected model if needed.
    let target = model_path(model);
    if !target.is_file() {
        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        let (url, est, label) = match model {
            VoiceModel::Fast => (MODEL_FAST_URL, FAST_BYTES_EST, "Fast model (~60 MB)"),
            VoiceModel::Accurate => (MODEL_ACCURATE_URL, ACCURATE_BYTES_EST, "Accurate model (~190 MB)"),
        };
        on_progress(0.32, format!("Downloading {label}…"));
        let bytes = os::web::fetch_cancellable(url, 260 << 20, &cancel, |got| {
            let frac = (got as f32 / est as f32).clamp(0.0, 1.0);
            on_progress(0.32 + frac * 0.64, format!("Downloading {label} ({:.1} MB)…", got as f32 / 1_048_576.0));
        })
        .map_err(|e| if cancel.load(Relaxed) { "Cancelled".into() } else { format!("Could not download voice model: {e}") })?;

        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        if bytes.len() < 1_000_000 {
            return Err("Downloaded voice model looks incomplete".into());
        }
        let part = target.with_extension("bin.part");
        std::fs::write(&part, &bytes).map_err(|e| format!("Could not save voice model: {e}"))?;
        std::fs::rename(&part, &target).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Could not finalize voice model: {e}")
        })?;
    }

    on_progress(1.0, "Local voice is ready".into());
    Ok(())
}

fn lang_code(lang: VoiceLang) -> &'static str {
    match lang {
        VoiceLang::Auto => "auto",
        VoiceLang::En => "en",
        VoiceLang::Fr => "fr",
    }
}

/// Transcribe an in-memory 16 kHz mono WAV buffer using local Whisper.
/// Uses the warm `127.0.0.1` `whisper-server` when `warm` is true (zero disk write for audio),
/// falling back to one-shot hidden `whisper-cli.exe` with immediate temp-file deletion.
pub fn transcribe(wav_bytes: &[u8], model: VoiceModel, lang: VoiceLang, warm: bool, prompt: &str) -> Result<String, String> {
    if !is_ready(model) {
        return Err("Local voice model is not downloaded yet".into());
    }
    if warm && server_path().is_file() {
        if let Ok(text) = transcribe_via_warm_server(wav_bytes, model, lang, prompt) {
            return Ok(text);
        }
    }
    transcribe_via_cli(wav_bytes, model, lang, prompt)
}

fn ensure_warm_server(model: VoiceModel) -> Result<u16, String> {
    let _start_guard = WARM_START_LOCK.lock().map_err(|_| "Voice start lock poisoned".to_string())?;
    {
        let mut guard = WARM_WHISPER.lock().map_err(|_| "Voice lock poisoned".to_string())?;
        if let Some(w) = guard.as_mut() {
            if w.model == model && matches!(w.child.try_wait(), Ok(None)) {
                w.last_used = Instant::now();
                return Ok(w.port);
            }
            if let Some(l) = w.leash.take() {
                l.cut();
            }
            let _ = w.child.kill();
            let _ = w.child.wait();
            *guard = None;
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Could not pick local port: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    drop(listener);

    let srv = server_path();
    let mdl = model_path(model);
    let mut cmd: Command = hidden_cmd(&srv);
    cmd.args(["-m"]).arg(&mdl).args(["--host", "127.0.0.1", "--port", &port.to_string(), "-t", "4"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("Could not start local voice server: {e}"))?;
    let leash = os::child::Leash::new();
    if let Some(l) = &leash {
        let _ = l.attach(&child);
    }

    // Wait up to 4.5 s for localhost server to accept connections (checking early exit).
    let deadline = Instant::now() + Duration::from_millis(4500);
    let mut ready = false;
    while Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        if TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_millis(120)).is_ok() {
            ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    if !ready {
        if let Some(l) = leash {
            l.cut();
        }
        let _ = child.kill();
        let _ = child.wait();
        return Err("Local voice server did not start in time".into());
    }

    let mut guard = WARM_WHISPER.lock().map_err(|_| "Voice lock poisoned".to_string())?;
    *guard = Some(WarmWhisper { child, leash, port, model, last_used: Instant::now() });
    Ok(port)
}

fn decode_http_body(headers: &str, body: &str) -> String {
    if headers.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        let mut out = String::new();
        let mut rest = body;
        while let Some((len_hex, after)) = rest.split_once("\r\n") {
            let Ok(len) = usize::from_str_radix(len_hex.trim(), 16) else { break };
            if len == 0 || after.len() < len {
                break;
            }
            out.push_str(&after[..len]);
            rest = after[len..].strip_prefix("\r\n").unwrap_or(&after[len..]);
        }
        return out;
    }
    body.to_string()
}

fn transcribe_via_warm_server(wav_bytes: &[u8], model: VoiceModel, lang: VoiceLang, prompt: &str) -> Result<String, String> {
    let port = ensure_warm_server(model)?;
    let boundary = "----SmooveVoiceBoundary7f9a";
    let mut body = Vec::with_capacity(wav_bytes.len() + 768);
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"response_format\"\r\n\r\njson\r\n").as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\n{}\r\n", lang_code(lang)).as_bytes());
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"temperature\"\r\n\r\n0.0\r\n").as_bytes());
    if !prompt.is_empty() {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"prompt\"\r\n\r\n{prompt}\r\n").as_bytes());
    }
    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = format!("POST /inference HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let mut stream = TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().unwrap(), Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(25)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(&body).map_err(|e| e.to_string())?;

    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).map_err(|e| e.to_string())?;
    let raw = String::from_utf8_lossy(&resp);
    let (head, body_raw) = raw.split_once("\r\n\r\n").ok_or_else(|| "Bad voice server response".to_string())?;
    let status_line = head.lines().next().unwrap_or("");
    if !status_line.contains(" 200") {
        return Err(format!("Voice server HTTP error: {status_line}"));
    }
    let json_part = decode_http_body(head, body_raw);
    let parsed: serde_json::Value = serde_json::from_str(json_part.trim()).map_err(|e| format!("Bad voice server response: {e}"))?;
    let text = parsed.get("text").and_then(|v| v.as_str()).ok_or_else(|| "Voice server returned no text".to_string())?.trim().to_string();
    Ok(text)
}

fn transcribe_via_cli(wav_bytes: &[u8], model: VoiceModel, lang: VoiceLang, prompt: &str) -> Result<String, String> {
    let seq = TMP_WAV_SEQ.fetch_add(1, Relaxed);
    let tmp = std::env::temp_dir().join(format!("smoove-voice-{}-{seq}.wav", std::process::id()));
    struct TmpGuard(PathBuf);
    impl Drop for TmpGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    std::fs::write(&tmp, wav_bytes).map_err(|e| format!("Could not buffer audio: {e}"))?;
    let _guard = TmpGuard(tmp.clone());

    let mut cmd = hidden_cmd(cli_path());
    cmd.args(["-m"]).arg(model_path(model)).args(["-l", lang_code(lang), "--no-timestamps", "-np", "-t", "4", "-tp", "0.0", "--suppress-nst"]);
    if !prompt.is_empty() {
        cmd.args(["--prompt", prompt]);
    }
    let mut child = cmd.arg("-f").arg(&tmp).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("Could not run local voice engine: {e}"))?;

    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_h = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(mut r) = out_pipe.take() {
            let _ = r.read_to_end(&mut v);
        }
        v
    });
    let err_h = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(mut r) = err_pipe.take() {
            let _ = r.read_to_end(&mut v);
        }
        v
    });

    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("Local voice engine timed out".to_string());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => break Err(format!("Could not run local voice engine: {e}")),
        }
    }?;
    let stdout = out_h.join().unwrap_or_default();
    let stderr = err_h.join().unwrap_or_default();

    if !status.success() {
        let err = String::from_utf8_lossy(&stderr);
        return Err(format!("Voice engine failed: {}", err.lines().last().unwrap_or("unknown error")));
    }
    let text = String::from_utf8_lossy(&stdout).lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
    Ok(text)
}

/// Directory for optional offline Piper neural TTS engine & voice model.
pub fn tts_dir() -> PathBuf {
    voice_dir().join("tts")
}

pub fn piper_exe_path() -> PathBuf {
    tts_dir().join("piper").join("piper.exe")
}

pub fn piper_model_path() -> PathBuf {
    tts_dir().join("en_US-lessac-medium.onnx")
}

pub fn tts_ready() -> bool {
    piper_exe_path().is_file() && piper_model_path().is_file() && tts_dir().join("en_US-lessac-medium.onnx.json").is_file()
}

/// Delete optional offline Piper TTS files.
pub fn delete_tts_assets() -> Result<(), String> {
    let dir = tts_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("Could not delete TTS files: {e}"))?;
    }
    Ok(())
}

/// Download Piper Windows x64 binary + `en_US-lessac-medium` ONNX neural voice (~60 MB).
pub fn download_tts_assets(cancel: Arc<AtomicBool>, mut on_progress: impl FnMut(f32, String)) -> Result<(), String> {
    let dir = tts_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create TTS folder: {e}"))?;

    if !piper_exe_path().is_file() {
        on_progress(0.05, "Downloading offline voice engine…".into());
        let zip_bytes = os::web::fetch_cancellable(PIPER_BIN_URL, 60_000_000, &cancel, |got| {
            let frac = (got as f32 / 18_000_000.0).clamp(0.0, 1.0);
            on_progress(0.05 + frac * 0.30, format!("Downloading voice engine ({:.1} MB)…", got as f32 / 1_000_000.0));
        })
        .map_err(|e| format!("Could not download voice engine: {e}"))?;
        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        on_progress(0.36, "Extracting voice engine…".into());
        let zip_path = dir.join("piper.zip");
        std::fs::write(&zip_path, &zip_bytes).map_err(|e| format!("Could not save voice zip: {e}"))?;
        let status = hidden_cmd("tar").args(["-xf"]).arg(&zip_path).arg("-C").arg(&dir).status().map_err(|e| format!("Could not extract voice engine: {e}"))?;
        let _ = std::fs::remove_file(&zip_path);
        if !status.success() || !piper_exe_path().is_file() {
            return Err("Voice engine archive did not contain piper.exe".into());
        }
    }

    let onnx = piper_model_path();
    if !onnx.is_file() {
        on_progress(0.40, "Downloading natural neural voice…".into());
        let bytes = os::web::fetch_cancellable(PIPER_VOICE_ONNX_URL, 120_000_000, &cancel, |got| {
            let frac = (got as f32 / 63_000_000.0).clamp(0.0, 1.0);
            on_progress(0.40 + frac * 0.55, format!("Downloading voice ({:.1} MB)…", got as f32 / 1_000_000.0));
        })
        .map_err(|e| format!("Could not download neural voice: {e}"))?;
        if cancel.load(Relaxed) {
            return Err("Cancelled".into());
        }
        let part = onnx.with_extension("onnx.part");
        std::fs::write(&part, &bytes).map_err(|e| format!("Could not save voice model: {e}"))?;
        std::fs::rename(&part, &onnx).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Could not finalize voice model: {e}")
        })?;
    }

    let json_path = dir.join("en_US-lessac-medium.onnx.json");
    if !json_path.is_file() {
        let bytes = os::web::fetch_cancellable(PIPER_VOICE_JSON_URL, 2_000_000, &cancel, |_| {}).map_err(|e| format!("Could not download voice config: {e}"))?;
        std::fs::write(&json_path, &bytes).map_err(|e| format!("Could not save voice config: {e}"))?;
    }

    on_progress(1.0, "Offline speaking voice is ready".into());
    Ok(())
}

/// Synthesize `text` to WAV bytes using offline Piper neural voice.
pub fn synthesize_piper(text: &str) -> Result<Vec<u8>, String> {
    if !tts_ready() {
        return Err("Offline speaking voice is not downloaded".into());
    }
    let seq = TMP_WAV_SEQ.fetch_add(1, Relaxed);
    let tmp = std::env::temp_dir().join(format!("smoove-tts-{}-{seq}.wav", std::process::id()));
    struct TmpGuard(PathBuf);
    impl Drop for TmpGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _guard = TmpGuard(tmp.clone());

    let mut child = hidden_cmd(piper_exe_path())
        .current_dir(tts_dir().join("piper"))
        .args(["--model"])
        .arg(piper_model_path())
        .args(["--output_file"])
        .arg(&tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not run piper: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("Offline voice timed out".to_string());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => break Err(format!("Offline voice error: {e}")),
        }
    }?;
    if !status.success() {
        return Err("Offline voice synthesis failed".into());
    }
    std::fs::read(&tmp).map_err(|e| format!("Could not read synthesized audio: {e}"))
}
