//! Event-driven WASAPI microphone capture, audio device enumeration, smooth media ducking,
//! and synthesized start/stop audio cues. Audio stays strictly in RAM (never written to disk).
use crate::util::take;
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, SetEvent, WaitForSingleObject};

/// Sample rate required by Whisper (16 kHz mono 16-bit PCM).
pub const SAMPLE_RATE: u32 = 16_000;
/// Hard safety cap: 60 seconds in RAM (~1.92 MB).
pub const MAX_SAMPLES: usize = (SAMPLE_RATE as usize) * 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct CapturedAudio {
    pub samples: Vec<i16>,
    pub duration_ms: u32,
    pub peak_rms: f32,
}

struct ComGuard(bool);
impl ComGuard {
    fn init() -> Self {
        let ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        Self(ok)
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn device_id(d: &IMMDevice) -> String {
    unsafe { d.GetId().ok().map(take).unwrap_or_default() }
}

fn device_name(d: &IMMDevice) -> String {
    unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&DEVPKEY_Device_FriendlyName as *const _ as *const PROPERTYKEY)).map(|v| v.to_string()).unwrap_or_default() }
}

fn enum_flow(e: &IMMDeviceEnumerator, flow: EDataFlow) -> Vec<AudioDevice> {
    unsafe {
        let def_id = e.GetDefaultAudioEndpoint(flow, eConsole).ok().map(|d| device_id(&d)).unwrap_or_default();
        let Ok(col) = e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
            return vec![];
        };
        let count = col.GetCount().unwrap_or(0);
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            let Ok(d) = col.Item(i) else { continue };
            let id = device_id(&d);
            let name = device_name(&d);
            if !id.is_empty() && !name.is_empty() {
                let default = !def_id.is_empty() && id == def_id;
                out.push(AudioDevice { id, name, default });
            }
        }
        out
    }
}

/// Enumerate active Windows microphone (input) and speaker/headphone (output) devices.
pub fn list_audio_devices() -> (Vec<AudioDevice>, Vec<AudioDevice>) {
    let _com = ComGuard::init();
    let Ok(e) = enumerator() else {
        return (vec![], vec![]);
    };
    (enum_flow(&e, eCapture), enum_flow(&e, eRender))
}

fn pick_endpoint(e: &IMMDeviceEnumerator, flow: EDataFlow, wanted_id: &str) -> Result<IMMDevice> {
    unsafe {
        if !wanted_id.trim().is_empty() {
            let wide: Vec<u16> = wanted_id.encode_utf16().chain(std::iter::once(0)).collect();
            if let Ok(d) = e.GetDevice(PCWSTR(wide.as_ptr())) {
                if d.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE) {
                    return Ok(d);
                }
            }
        }
        e.GetDefaultAudioEndpoint(flow, eConsole)
    }
}

/// Active microphone recording handle. Dropping or calling `stop()` cleanly halts capture
/// and releases the microphone immediately.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<CapturedAudio>>,
}

impl Recorder {
    pub fn start(input_device: String, on_level: Post<f32>, on_error: Post<String>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let handle = std::thread::Builder::new().name("voice-cap".into()).spawn(move || capture_loop(input_device, stop_bg, on_level, on_error)).ok();
        Self { stop, handle }
    }

    pub fn stop(mut self) -> CapturedAudio {
        self.stop.store(true, Relaxed);
        self.handle.take().and_then(|h| h.join().ok()).unwrap_or_default()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        // Detach on cancel/drop so a stalled Bluetooth/WASAPI driver never blocks the UI thread.
        let _ = self.handle.take();
    }
}

fn capture_loop(input_device: String, stop: Arc<AtomicBool>, on_level: Post<f32>, on_error: Post<String>) -> CapturedAudio {
    let _com = ComGuard::init();
    let Ok(e) = enumerator() else {
        on_error("No microphone found".into());
        return CapturedAudio::default();
    };
    let Ok(dev) = pick_endpoint(&e, eCapture, &input_device) else {
        on_error("No microphone found".into());
        return CapturedAudio::default();
    };
    let Ok(client) = (unsafe { dev.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else {
        on_error("Could not open microphone".into());
        return CapturedAudio::default();
    };

    let fmt = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: SAMPLE_RATE, nAvgBytesPerSec: SAMPLE_RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };

    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    // 100 ms buffer duration (in 100-ns units).
    if unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &fmt, None) }.is_err() {
        on_error("Could not initialize microphone".into());
        return CapturedAudio::default();
    }

    let Ok(evt) = (unsafe { CreateEventW(None, false, false, None) }) else {
        on_error("Could not start microphone".into());
        return CapturedAudio::default();
    };
    struct EventGuard(HANDLE);
    impl Drop for EventGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _evt_guard = EventGuard(evt);

    if unsafe { client.SetEventHandle(evt) }.is_err() {
        on_error("Could not start microphone".into());
        return CapturedAudio::default();
    }
    let Ok(cap) = (unsafe { client.GetService::<IAudioCaptureClient>() }) else {
        on_error("Could not start microphone".into());
        return CapturedAudio::default();
    };
    if unsafe { client.Start() }.is_err() {
        on_error("Could not start microphone".into());
        return CapturedAudio::default();
    }

    let mut samples: Vec<i16> = Vec::with_capacity(SAMPLE_RATE as usize * 8);
    let mut peak_rms: f32 = 0.0;
    let started = Instant::now();
    let mut last_level = Instant::now();
    let mut recent_sq: f64 = 0.0;
    let mut recent_n: usize = 0;

    while !stop.load(Relaxed) && samples.len() < MAX_SAMPLES {
        let wait = unsafe { WaitForSingleObject(evt, 35) };
        if stop.load(Relaxed) {
            break;
        }
        if wait != WAIT_OBJECT_0 && last_level.elapsed() >= Duration::from_millis(40) {
            on_level(0.0);
            last_level = Instant::now();
        }
        loop {
            let next = match unsafe { cap.GetNextPacketSize() } {
                Ok(n) => n,
                Err(err) => {
                    if err.code() == AUDCLNT_E_DEVICE_INVALIDATED {
                        on_error("Microphone disconnected".into());
                    } else {
                        on_error("Could not read microphone".into());
                    }
                    stop.store(true, Relaxed);
                    break;
                }
            };
            if next == 0 {
                break;
            }
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut buf_flags: u32 = 0;
            if unsafe { cap.GetBuffer(&mut ptr, &mut frames, &mut buf_flags, None, None) }.is_err() {
                break;
            }
            let n = (frames as usize).min(MAX_SAMPLES.saturating_sub(samples.len()));
            let silent = (buf_flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || ptr.is_null();
            if silent {
                samples.resize(samples.len() + n, 0);
                recent_n += n;
            } else {
                let slice = unsafe { std::slice::from_raw_parts(ptr as *const i16, n) };
                samples.extend_from_slice(slice);
                for &s in slice {
                    let f = s as f64 / 32768.0;
                    recent_sq += f * f;
                }
                recent_n += n;
            }
            let _ = unsafe { cap.ReleaseBuffer(frames) };
            if samples.len() >= MAX_SAMPLES {
                break;
            }
        }
        if last_level.elapsed() >= Duration::from_millis(33) {
            let rms = if recent_n > 0 { (recent_sq / recent_n as f64).sqrt() as f32 } else { 0.0 };
            peak_rms = peak_rms.max(rms);
            on_level((rms * 4.5).clamp(0.0, 1.0));
            recent_sq = 0.0;
            recent_n = 0;
            last_level = Instant::now();
        }
    }

    let _ = unsafe { client.Stop() };
    let _ = unsafe { SetEvent(evt) };
    if samples.len() >= MAX_SAMPLES && !stop.load(Relaxed) {
        on_level(0.0);
        on_error("__MAX_SAMPLES__".into());
    }
    let duration_ms = ((samples.len() as u64 * 1000) / SAMPLE_RATE as u64).max(started.elapsed().as_millis() as u64).min(u32::MAX as u64) as u32;
    CapturedAudio { samples, duration_ms, peak_rms }
}

/// Lightweight PCM preprocessing for sharper Whisper transcription:
/// 1) Removes DC offset.
/// 2) Trims long leading/trailing silence (leaving ~120 ms padding so Whisper doesn't clip first/last phonemes).
/// 3) Gently boosts quiet microphones toward ~-6 dBFS without clipping.
pub fn preprocess_pcm_16k(samples: &[i16]) -> Vec<i16> {
    if samples.len() < 640 {
        return samples.to_vec();
    }
    let mean = samples.iter().map(|&s| s as f64).sum::<f64>() / samples.len() as f64;
    let mut centered: Vec<f32> = samples.iter().map(|&s| (s as f64 - mean) as f32).collect();

    let win = 320usize; // 20 ms at 16 kHz
    let pad = 1920usize; // 120 ms safety margin
    let mut first = 0usize;
    let mut last = centered.len();
    let mut found_voice = false;
    for (idx, chunk) in centered.chunks(win).enumerate() {
        let rms = (chunk.iter().map(|&x| (x / 32768.0).powi(2)).sum::<f32>() / chunk.len().max(1) as f32).sqrt();
        if rms > 0.008 {
            if !found_voice {
                first = (idx * win).saturating_sub(pad);
                found_voice = true;
            }
            last = ((idx + 1) * win + pad).min(centered.len());
        }
    }
    if found_voice && last > first + win * 4 {
        centered = centered[first..last].to_vec();
    }

    let peak = centered.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    let gain = if peak > 120.0 && peak < 18000.0 { (18000.0 / peak).min(4.0) } else { 1.0 };
    centered.into_iter().map(|x| (x * gain).clamp(-32767.0, 32767.0).round() as i16).collect()
}

/// Encode 16 kHz mono 16-bit PCM samples into an in-memory WAV byte buffer (with preprocessing).
pub fn encode_wav_16k_mono(samples: &[i16]) -> Vec<u8> {
    let clean = preprocess_pcm_16k(samples);
    let samples = clean.as_slice();
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Serializes duck/restore lifecycles so rapid restarts never snapshot a ducked 20% volume as `orig`.
static DUCK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// RAII handle that smoothly ducks other active audio sessions to 20% while held,
/// and smoothly restores their exact original volumes when dropped.
pub struct MediaDuckGuard {
    tx: Option<mpsc::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl MediaDuckGuard {
    pub fn start(output_device: String) -> Self {
        let (tx, rx) = mpsc::channel();
        let handle = std::thread::Builder::new().name("voice-duck".into()).spawn(move || duck_thread(output_device, rx)).ok();
        Self { tx: Some(tx), handle }
    }

    /// Synchronously restore ducked sessions (used on app exit so volumes are never left at 20%).
    pub fn restore_sync(mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for MediaDuckGuard {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(());
        }
        // Detach so the ~72 ms restore ramp finishes cleanly without blocking the UI thread;
        // `DUCK_LOCK` guarantees any subsequent `MediaDuckGuard::start` waits for it to finish.
        let _ = self.handle.take();
    }
}

fn duck_thread(output_device: String, rx: mpsc::Receiver<()>) {
    let _guard = DUCK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if rx.try_recv().is_ok() {
        return;
    }
    let _com = ComGuard::init();
    let Ok(e) = enumerator() else { return };
    let Ok(dev) = pick_endpoint(&e, eRender, &output_device) else { return };
    let Ok(mgr) = (unsafe { dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }) else { return };
    let Ok(list) = (unsafe { mgr.GetSessionEnumerator() }) else { return };
    let count = unsafe { list.GetCount().unwrap_or(0) };
    let my_pid = unsafe { GetCurrentProcessId() };

    let mut targets: Vec<(ISimpleAudioVolume, f32)> = Vec::new();
    for i in 0..count {
        let Ok(ctl) = (unsafe { list.GetSession(i) }) else { continue };
        let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
        let pid = unsafe { ctl2.GetProcessId().unwrap_or(0) };
        if pid == 0 || pid == my_pid {
            continue;
        }
        let state = unsafe { ctl.GetState().unwrap_or(AudioSessionStateInactive) };
        if state != AudioSessionStateActive {
            continue;
        }
        let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
        let muted = unsafe { vol.GetMute().map(|b| b.as_bool()).unwrap_or(true) };
        let orig = unsafe { vol.GetMasterVolume().unwrap_or(0.0) };
        if !muted && orig > 0.05 {
            targets.push((vol, orig));
        }
    }

    if targets.is_empty() {
        return;
    }

    // Smooth 4-step fade down to 20% over ~60 ms.
    const DUCK_FACTOR: f32 = 0.20;
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        let factor = 1.0 - (1.0 - DUCK_FACTOR) * t;
        for (vol, orig) in &targets {
            let _ = unsafe { vol.SetMasterVolume((orig * factor).clamp(0.0, 1.0), std::ptr::null()) };
        }
        if step < 4 {
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    // Wait until dropped (or safety timeout 65 s so audio is never stuck ducked).
    let _ = rx.recv_timeout(Duration::from_secs(65));

    // Smooth 4-step fade back up to exact original volume.
    for step in 1..=4 {
        let t = step as f32 / 4.0;
        let factor = DUCK_FACTOR + (1.0 - DUCK_FACTOR) * t;
        for (vol, orig) in &targets {
            let _ = unsafe { vol.SetMasterVolume((orig * factor).clamp(0.0, 1.0), std::ptr::null()) };
        }
        if step < 4 {
            std::thread::sleep(Duration::from_millis(18));
        }
    }
}

/// Play a gentle ~28 ms synthesized chime on the chosen (or default) output device.
/// Never blocks the caller and never requires external audio files.
pub fn play_chime(start: bool, output_device: String) {
    let _ = std::thread::Builder::new().name("voice-chime".into()).spawn(move || {
        let _com = ComGuard::init();
        let Ok(e) = enumerator() else { return };
        let Ok(dev) = pick_endpoint(&e, eRender, &output_device) else { return };
        let Ok(client) = (unsafe { dev.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else { return };

        let rate = 48_000u32;
        let fmt = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: rate, nAvgBytesPerSec: rate * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 500_000, 0, &fmt, None) }.is_err() {
            return;
        }
        let Ok(render) = (unsafe { client.GetService::<IAudioRenderClient>() }) else { return };
        let Ok(buf_frames) = (unsafe { client.GetBufferSize() }) else { return };
        let frames = ((rate as f32 * 0.032) as u32).min(buf_frames);
        if frames == 0 {
            return;
        }
        let Ok(ptr) = (unsafe { render.GetBuffer(frames) }) else { return };
        let out = unsafe { std::slice::from_raw_parts_mut(ptr as *mut i16, frames as usize) };
        let (f0, f1) = if start { (520.0_f32, 740.0_f32) } else { (620.0_f32, 440.0_f32) };
        let mut phase = 0.0_f32;
        for (i, sample) in out.iter_mut().enumerate() {
            let p = i as f32 / frames as f32;
            let env = (p * std::f32::consts::PI).sin();
            let freq = f0 + (f1 - f0) * p;
            phase += 2.0 * std::f32::consts::PI * freq / rate as f32;
            let v = phase.sin() * env * 0.11;
            *sample = (v * 32767.0) as i16;
        }
        let _ = unsafe { render.ReleaseBuffer(frames, 0) };
        if unsafe { client.Start() }.is_ok() {
            std::thread::sleep(Duration::from_millis(45));
            let _ = unsafe { client.Stop() };
        }
    });
}

/// Ultra-low-CPU offline WASAPI wake-word listener.
/// Keeps a tiny 0.4 s pre-roll ring buffer (~12 KB RAM) and emits speech bursts (0.5–2.8 s)
/// ONLY when voice energy rises above the VAD threshold, so idle CPU is ~0.05% with zero Whisper calls.
pub struct WakeListener {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl WakeListener {
    pub fn start(input_device: String, on_speech: Post<Vec<i16>>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let handle = std::thread::Builder::new().name("voice-wake".into()).spawn(move || wake_loop(input_device, stop_bg, on_speech)).ok();
        Self { stop, handle }
    }
}

impl Drop for WakeListener {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        let _ = self.handle.take();
    }
}

fn wake_loop(input_device: String, stop: Arc<AtomicBool>, on_speech: Post<Vec<i16>>) {
    use std::collections::VecDeque;
    const PRE_ROLL: usize = (SAMPLE_RATE as usize * 4) / 10; // 0.4 s pre-roll so "Hey" is never clipped
    const MIN_BURST: usize = (SAMPLE_RATE as usize * 45) / 100; // 0.45 s minimum speech burst
    const MAX_BURST: usize = (SAMPLE_RATE as usize * 28) / 10; // 2.8 s max burst (fits "Hey Smoove, stop music")

    let _com = ComGuard::init();
    let Ok(e) = enumerator() else { return };
    let Ok(dev) = pick_endpoint(&e, eCapture, &input_device) else { return };
    let Ok(client) = (unsafe { dev.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else { return };

    let fmt = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: SAMPLE_RATE, nAvgBytesPerSec: SAMPLE_RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &fmt, None) }.is_err() {
        return;
    }
    let Ok(evt) = (unsafe { CreateEventW(None, false, false, None) }) else { return };
    struct EvtGuard(HANDLE);
    impl Drop for EvtGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
    let _evt_guard = EvtGuard(evt);
    if unsafe { client.SetEventHandle(evt) }.is_err() {
        return;
    }
    let Ok(cap) = (unsafe { client.GetService::<IAudioCaptureClient>() }) else { return };
    if unsafe { client.Start() }.is_err() {
        return;
    }

    let mut pre: VecDeque<i16> = VecDeque::with_capacity(PRE_ROLL + 1024);
    let mut burst: Vec<i16> = Vec::with_capacity(MAX_BURST);
    let mut capturing = false;
    let mut quiet_since: Option<Instant> = None;
    let mut cooldown_until: Option<Instant> = None;
    let mut noise_floor: f32 = 0.006;

    while !stop.load(Relaxed) {
        let _ = unsafe { WaitForSingleObject(evt, 60) };
        if stop.load(Relaxed) {
            break;
        }
        let mut chunk_sq = 0.0_f64;
        let mut chunk_n = 0usize;
        let mut chunk_buf: Vec<i16> = Vec::new();
        loop {
            let Ok(next) = (unsafe { cap.GetNextPacketSize() }) else {
                stop.store(true, Relaxed);
                break;
            };
            if next == 0 {
                break;
            }
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut buf_flags: u32 = 0;
            if unsafe { cap.GetBuffer(&mut ptr, &mut frames, &mut buf_flags, None, None) }.is_err() {
                break;
            }
            let n = frames as usize;
            let silent = (buf_flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || ptr.is_null();
            if silent {
                chunk_buf.resize(chunk_buf.len() + n, 0);
            } else {
                let slice = unsafe { std::slice::from_raw_parts(ptr as *const i16, n) };
                chunk_buf.extend_from_slice(slice);
                for &s in slice {
                    let f = s as f64 / 32768.0;
                    chunk_sq += f * f;
                }
            }
            chunk_n += n;
            let _ = unsafe { cap.ReleaseBuffer(frames) };
        }
        if chunk_n == 0 {
            continue;
        }
        let rms = (chunk_sq / chunk_n as f64).sqrt() as f32;
        let now = Instant::now();
        let in_cooldown = cooldown_until.is_some_and(|u| now < u);
        let dyn_start = (noise_floor * 2.1).clamp(0.010, 0.038);
        let dyn_end = (dyn_start * 0.55).clamp(0.006, 0.022);

        if !capturing {
            if rms < dyn_start {
                noise_floor = (noise_floor * 0.96 + rms * 0.04).clamp(0.002, 0.025);
            }
            for &s in &chunk_buf {
                if pre.len() >= PRE_ROLL {
                    pre.pop_front();
                }
                pre.push_back(s);
            }
            if !in_cooldown && rms >= dyn_start {
                capturing = true;
                quiet_since = None;
                burst.clear();
                burst.extend(pre.iter().copied());
            }
        } else {
            let room = MAX_BURST.saturating_sub(burst.len());
            let take_n = room.min(chunk_buf.len());
            burst.extend_from_slice(&chunk_buf[..take_n]);
            if rms < dyn_end {
                quiet_since.get_or_insert(now);
            } else {
                quiet_since = None;
            }
            let ended = burst.len() >= MAX_BURST || quiet_since.is_some_and(|q| now.saturating_duration_since(q) >= Duration::from_millis(400));
            if ended {
                if burst.len() >= MIN_BURST {
                    on_speech(std::mem::take(&mut burst));
                    cooldown_until = Some(now + Duration::from_millis(1200));
                } else {
                    burst.clear();
                }
                capturing = false;
                quiet_since = None;
                pre.clear();
            }
        }
    }
    let _ = unsafe { client.Stop() };
}

/// Handle to an active background TTS playback (drop or call `stop()` for instant cancellation).
pub struct TtsHandle {
    stop: Arc<AtomicBool>,
}

impl TtsHandle {
    pub fn from_stop(stop: Arc<AtomicBool>) -> Self {
        Self { stop }
    }
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
}

impl Drop for TtsHandle {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

pub fn speak_windows_with_stop(text: String, output_device: String, duck: bool, stop: Arc<AtomicBool>, on_done: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("voice-tts-win".into()).spawn(move || {
        let _duck = if duck { Some(MediaDuckGuard::start(output_device.clone())) } else { None };
        if let Some(wav) = synthesize_windows_wav(&text) {
            if !stop.load(Relaxed) {
                play_wav_sync(&wav, &output_device, &stop);
            }
        }
        if let Some(d) = _duck {
            d.restore_sync();
        }
        on_done();
    });
}

/// Synthesize `text` using Windows' built-in WinRT SpeechSynthesizer (0 MB download)
/// and stream the resulting PCM audio to `output_device` via WASAPI.
pub fn speak_windows(text: String, output_device: String, duck: bool, on_done: impl FnOnce() + Send + 'static) -> TtsHandle {
    let stop = Arc::new(AtomicBool::new(false));
    speak_windows_with_stop(text, output_device, duck, stop.clone(), on_done);
    TtsHandle { stop }
}

/// Play an already-synthesized WAV byte buffer (e.g. from offline Piper TTS) on `output_device` with an external stop flag.
pub fn play_wav_bytes_with_stop(wav: Vec<u8>, output_device: String, duck: bool, stop: Arc<AtomicBool>, on_done: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("voice-tts-play".into()).spawn(move || {
        let _duck = if duck { Some(MediaDuckGuard::start(output_device.clone())) } else { None };
        if !stop.load(Relaxed) {
            play_wav_sync(&wav, &output_device, &stop);
        }
        if let Some(d) = _duck {
            d.restore_sync();
        }
        on_done();
    });
}

fn synthesize_windows_wav(text: &str) -> Option<Vec<u8>> {
    use windows::Media::SpeechSynthesis::SpeechSynthesizer;
    use windows::Storage::Streams::DataReader;
    let _com = ComGuard::init();
    let synth = SpeechSynthesizer::new().ok()?;
    let op = synth.SynthesizeTextToStreamAsync(&windows::core::HSTRING::from(text)).ok()?;
    let stream = op.join().ok()?;
    let size = stream.Size().ok()?.min(32 * 1024 * 1024) as u32;
    if size < 44 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let _ = reader.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

fn parse_wav_pcm(wav: &[u8]) -> Option<(u16, u32, u16, &[u8])> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut channels = 1u16;
    let mut sample_rate = 16000u32;
    let mut bits = 16u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let len = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(len).min(wav.len());
        if id == b"fmt " && body_end >= body_start + 16 {
            channels = u16::from_le_bytes([wav[body_start + 2], wav[body_start + 3]]);
            sample_rate = u32::from_le_bytes(wav[body_start + 4..body_start + 8].try_into().ok()?);
            bits = u16::from_le_bytes([wav[body_start + 14], wav[body_start + 15]]);
        } else if id == b"data" {
            data = Some(&wav[body_start..body_end]);
            break;
        }
        pos = body_end + (len & 1);
    }
    let pcm = data?;
    if channels == 0 || sample_rate == 0 || bits != 16 {
        return None;
    }
    Some((channels, sample_rate, bits, pcm))
}

fn play_wav_sync(wav: &[u8], output_device: &str, stop: &AtomicBool) {
    let Some((channels, sample_rate, bits, pcm)) = parse_wav_pcm(wav) else { return };
    let block_align = channels * (bits / 8);
    if block_align == 0 || pcm.is_empty() {
        return;
    }
    // Downmix to mono i16 and linear-resample to 48 kHz mono 16-bit PCM (matches `play_chime`,
    // accepted reliably by 100% of Windows WASAPI endpoints via AUTOCONVERTPCM).
    let in_frames = pcm.len() / block_align as usize;
    if in_frames == 0 {
        return;
    }
    let mut mono = Vec::with_capacity(in_frames);
    let ch = channels as usize;
    for f in 0..in_frames {
        let mut acc = 0i32;
        for c in 0..ch {
            let off = (f * ch + c) * 2;
            acc += i16::from_le_bytes([pcm[off], pcm[off + 1]]) as i32;
        }
        mono.push((acc / ch as i32) as i16);
    }
    const OUT_RATE: u32 = 48_000;
    let out_samples: Vec<i16> = if sample_rate == OUT_RATE {
        mono
    } else {
        let ratio = sample_rate as f64 / OUT_RATE as f64;
        let out_len = ((mono.len() as f64) / ratio).ceil().max(1.0) as usize;
        let mut res = Vec::with_capacity(out_len);
        for i in 0..out_len {
            let pos = i as f64 * ratio;
            let idx = (pos as usize).min(mono.len() - 1);
            let next = (idx + 1).min(mono.len() - 1);
            let frac = (pos - idx as f64) as f32;
            let s = mono[idx] as f32 * (1.0 - frac) + mono[next] as f32 * frac;
            res.push(s.clamp(-32767.0, 32767.0).round() as i16);
        }
        res
    };

    let _com = ComGuard::init();
    let Ok(e) = enumerator() else { return };
    let Ok(dev) = pick_endpoint(&e, eRender, output_device) else { return };
    let Ok(client) = (unsafe { dev.Activate::<IAudioClient>(CLSCTX_ALL, None) }) else { return };
    let fmt = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: OUT_RATE, nAvgBytesPerSec: OUT_RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
    let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if unsafe { client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &fmt, None) }.is_err() {
        return;
    }
    let Ok(buf_frames) = (unsafe { client.GetBufferSize() }) else { return };
    let Ok(render) = (unsafe { client.GetService::<IAudioRenderClient>() }) else { return };
    if unsafe { client.Start() }.is_err() {
        return;
    }

    let total_frames = out_samples.len();
    let mut written = 0usize;
    while written < total_frames && !stop.load(Relaxed) {
        let pad = unsafe { client.GetCurrentPadding() }.unwrap_or(buf_frames);
        let avail = buf_frames.saturating_sub(pad) as usize;
        if avail == 0 {
            std::thread::sleep(Duration::from_millis(12));
            continue;
        }
        let to_write = avail.min(total_frames - written);
        if let Ok(dst) = unsafe { render.GetBuffer(to_write as u32) } {
            unsafe {
                std::ptr::copy_nonoverlapping(out_samples.as_ptr().add(written) as *const u8, dst, to_write * 2);
                let _ = render.ReleaseBuffer(to_write as u32, 0);
            }
            written += to_write;
        } else {
            break;
        }
    }
    // Drain tail cleanly unless stopped early.
    let drain_deadline = Instant::now() + Duration::from_millis(450);
    while !stop.load(Relaxed) && Instant::now() < drain_deadline {
        let pad = unsafe { client.GetCurrentPadding() }.unwrap_or(0);
        if pad == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let _ = unsafe { client.Stop() };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_valid_16k_mono_wav_header() {
        let wav = encode_wav_16k_mono(&[0, 1000, -1000, 32767]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(wav.len(), 44 + 8);
    }
}
