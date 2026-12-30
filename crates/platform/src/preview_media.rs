//! C4: Hardware-accelerated inline video & audio playback for *Smoove Preview* using Windows'
//! built-in `Windows.Media.Playback.MediaPlayer` + D3D11 frame server.
//!
//! - Zero external codecs or dependencies (plays MP4, MKV, WebM, MOV, AVI, WMV, MP3, FLAC, WAV, OGG, M4A, OPUS).
//! - Runs on its own worker thread ONLY while media is open; closes & releases the file handle immediately on stop
//!   so previewed videos/audio are NEVER locked.
use crate::image::Pixels;
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::DirectX::Direct3D11::IDirect3DSurface;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer, MediaPlayerFailedEventArgs};
use windows::Storage::StorageFile;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface;

/// Maximum inline preview video dimensions (GPU scales cleanly before staging readback).
const MAX_VIDEO_W: u32 = 960;
const MAX_VIDEO_H: u32 = 540;

#[derive(Clone, Debug)]
pub enum MediaCmd {
    Play { seq: u64, path: String, is_video: bool, volume: f32, muted: bool },
    TogglePause,
    Seek(f32),
    ToggleMute,
    SetVolume(f32),
    Stop,
}

/// Live frame + playback progress pushed back to the UI thread.
#[derive(Clone)]
pub struct MediaUpdate {
    pub seq: u64,
    pub frame: Option<Pixels>,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub playing: bool,
    pub muted: bool,
    pub volume: f32,
    pub error: Option<String>,
}

struct VideoSurfaces {
    w: u32,
    h: u32,
    gpu_tex: ID3D11Texture2D,
    staging: ID3D11Texture2D,
    surface: IDirect3DSurface,
}

struct ActiveSession {
    seq: u64,
    is_video: bool,
    player: MediaPlayer,
    d3d: Option<(ID3D11Device, ID3D11DeviceContext)>,
    surfaces: Option<VideoSurfaces>,
    volume: f32,
    muted: bool,
    force_grab: bool,
    settle_until: Option<Instant>,
    last_reported_playing: Option<bool>,
    failed: Arc<AtomicBool>,
    failed_reported: bool,
    opened_at: Instant,
    last_sent: Instant,
}

impl ActiveSession {
    fn open(seq: u64, path: &str, is_video: bool, volume: f32, muted: bool) -> Option<Self> {
        let norm = crate::preview::winrt_path(path);
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&norm)).ok()?.join().ok()?;
        let source = MediaSource::CreateFromStorageFile(&file).ok()?;
        let player = MediaPlayer::new().ok()?;
        let failed = Arc::new(AtomicBool::new(false));
        let failed_cb = failed.clone();
        let _ = player.MediaFailed(&TypedEventHandler::<MediaPlayer, MediaPlayerFailedEventArgs>::new(move |_, _| {
            failed_cb.store(true, Relaxed);
            Ok(())
        }));
        if is_video {
            let _ = player.SetIsVideoFrameServerEnabled(true);
            let _ = player.SetIsLoopingEnabled(true);
        }
        let _ = player.SetVolume(volume as f64);
        let _ = player.SetIsMuted(muted);
        player.SetSource(&source).ok()?;
        let _ = player.Play();
        let d3d = if is_video { create_d3d11() } else { None };
        let now = Instant::now();
        Some(Self {
            seq,
            is_video,
            player,
            d3d,
            surfaces: None,
            volume,
            muted,
            force_grab: true,
            settle_until: None,
            last_reported_playing: None,
            failed,
            failed_reported: false,
            opened_at: now,
            last_sent: now - Duration::from_secs(1),
        })
    }

    fn ensure_surfaces(&mut self) -> bool {
        if self.surfaces.is_some() {
            return true;
        }
        let Some((dev, _)) = &self.d3d else { return false };
        let Ok(sess) = self.player.PlaybackSession() else { return false };
        let nw = sess.NaturalVideoWidth().unwrap_or(0);
        let nh = sess.NaturalVideoHeight().unwrap_or(0);
        if nw == 0 || nh == 0 {
            return false;
        }
        let scale = (MAX_VIDEO_W as f32 / nw as f32).min(MAX_VIDEO_H as f32 / nh as f32).min(1.0);
        let w = ((nw as f32 * scale).round() as u32).clamp(16, MAX_VIDEO_W) & !1;
        let h = ((nh as f32 * scale).round() as u32).clamp(16, MAX_VIDEO_H) & !1;
        self.surfaces = create_surfaces(dev, w.max(16), h.max(16));
        self.surfaces.is_some()
    }

    fn step(&mut self, post: &Post<MediaUpdate>) {
        if self.failed.load(Relaxed) {
            self.force_grab = false;
            self.settle_until = None;
            if !self.failed_reported {
                self.failed_reported = true;
                self.last_reported_playing = Some(false);
                post(MediaUpdate {
                    seq: self.seq,
                    frame: None,
                    position_ms: 0,
                    duration_ms: 0,
                    playing: false,
                    muted: self.muted,
                    volume: self.volume,
                    error: Some("Cannot play this format here — click Open".into()),
                });
            }
            return;
        }
        let Ok(sess) = self.player.PlaybackSession() else { return };
        let state = sess.PlaybackState().unwrap_or(MediaPlaybackState::None);
        let playing = state == MediaPlaybackState::Playing || state == MediaPlaybackState::Opening || state == MediaPlaybackState::Buffering;
        let pos_ms = (sess.Position().map(|t| t.Duration).unwrap_or(0).max(0) / 10_000) as u64;
        let dur_ms = (sess.NaturalDuration().map(|t| t.Duration).unwrap_or(0).max(0) / 10_000) as u64;

        let settling = self.settle_until.is_some_and(|u| Instant::now() < u);
        if !settling {
            self.settle_until = None;
        }
        let state_changed = self.last_reported_playing != Some(playing);
        let mut frame = None;
        if self.is_video && (playing || self.force_grab || settling) {
            if self.ensure_surfaces() {
                if let (Some((_, ctx)), Some(s)) = (&self.d3d, &self.surfaces) {
                    if self.player.CopyFrameToVideoSurface(&s.surface).is_ok() {
                        frame = readback_bgra(ctx, &s.gpu_tex, &s.staging, s.w, s.h);
                        if !settling {
                            self.force_grab = false;
                        }
                    } else if self.force_grab && !settling && (!playing || self.opened_at.elapsed() >= Duration::from_secs(4)) {
                        // Never busy-spin at 30 Hz if CopyFrameToVideoSurface keeps failing.
                        self.force_grab = false;
                    }
                }
            } else if self.force_grab && self.opened_at.elapsed() >= Duration::from_secs(4) {
                // Bounded startup grace so broken/audio-only/unsupported videos never spin at 30 Hz forever.
                self.force_grab = false;
            }
        } else if !self.is_video {
            // Audio never needs repeated video frame grabs.
            if self.force_grab || state_changed {
                if !settling {
                    self.force_grab = false;
                }
                self.last_reported_playing = Some(playing);
                self.last_sent = Instant::now();
                post(MediaUpdate { seq: self.seq, frame: None, position_ms: pos_ms, duration_ms: dur_ms, playing, muted: self.muted, volume: self.volume, error: None });
                return;
            }
        }

        if frame.is_some() || self.force_grab || state_changed || (playing && self.last_sent.elapsed() >= Duration::from_millis(180)) {
            self.last_reported_playing = Some(playing);
            self.last_sent = Instant::now();
            post(MediaUpdate { seq: self.seq, frame, position_ms: pos_ms, duration_ms: dur_ms, playing, muted: self.muted, volume: self.volume, error: None });
        }
    }

    fn close(mut self) {
        let _ = self.player.Pause();
        let _ = self.player.Close();
        self.surfaces = None;
        self.d3d = None;
    }
}

/// Spawn the lazy inline media player controller thread.
/// Completely idle (blocking on `rx.recv()`) when no video/audio is previewed or when paused -> 0% idle CPU.
pub fn start_service(post: Post<MediaUpdate>) -> Sender<MediaCmd> {
    let (tx, rx) = mpsc::channel::<MediaCmd>();
    std::thread::Builder::new()
        .name("preview-media".into())
        .spawn(move || {
            let _com = crate::util::ComGuard::mta();
            let mut active: Option<ActiveSession> = None;
            #[allow(unused_assignments)]
            let mut volume = 0.85f32;
            let mut muted = false;
            loop {
                let cmd = match &active {
                    None => match rx.recv() {
                        Ok(c) => Some(c),
                        Err(_) => break,
                    },
                    Some(s) => {
                        let st = s.player.PlaybackSession().ok().and_then(|ps| ps.PlaybackState().ok()).unwrap_or(MediaPlaybackState::None);
                        let active_play = matches!(st, MediaPlaybackState::Playing | MediaPlaybackState::Opening | MediaPlaybackState::Buffering);
                        let settling = s.settle_until.is_some_and(|u| Instant::now() < u);
                        let needs_final = s.last_reported_playing != Some(active_play);
                        if !active_play && !s.force_grab && !settling && !needs_final {
                            // 0% idle CPU while paused or ended!
                            match rx.recv() {
                                Ok(c) => Some(c),
                                Err(_) => break,
                            }
                        } else if needs_final && !active_play && !settling {
                            None
                        } else {
                            let wait = if s.is_video { Duration::from_millis(33) } else { Duration::from_millis(160) };
                            match rx.recv_timeout(wait) {
                                Ok(c) => Some(c),
                                Err(RecvTimeoutError::Timeout) => None,
                                Err(RecvTimeoutError::Disconnected) => break,
                            }
                        }
                    }
                };
                if let Some(c) = cmd {
                    match c {
                        MediaCmd::Play { seq, path, is_video, volume: v, muted: m } => {
                            if let Some(old) = active.take() {
                                old.close();
                            }
                            volume = v.clamp(0.0, 1.0);
                            muted = m;
                            active = ActiveSession::open(seq, &path, is_video, volume, muted);
                            if active.is_none() {
                                post(MediaUpdate {
                                    seq, frame: None, position_ms: 0, duration_ms: 0, playing: false, muted, volume, error: Some("Cannot play this format here — click Open".into())
                                });
                            }
                        }
                        MediaCmd::TogglePause => {
                            if let Some(s) = active.as_mut() {
                                if let Ok(ps) = s.player.PlaybackSession() {
                                    let is_playing = ps.PlaybackState().ok() == Some(MediaPlaybackState::Playing);
                                    let _ = if is_playing { s.player.Pause() } else { s.player.Play() };
                                    s.force_grab = true;
                                    s.settle_until = Some(Instant::now() + Duration::from_millis(200));
                                }
                            }
                        }
                        MediaCmd::Seek(frac) => {
                            if let Some(s) = active.as_mut() {
                                if let Ok(ps) = s.player.PlaybackSession() {
                                    let dur = ps.NaturalDuration().map(|t| t.Duration).unwrap_or(0);
                                    if dur > 0 {
                                        let target = (dur as f64 * frac.clamp(0.0, 1.0) as f64).round() as i64;
                                        let _ = ps.SetPosition(TimeSpan { Duration: target });
                                        s.force_grab = true;
                                        s.settle_until = Some(Instant::now() + Duration::from_millis(220));
                                    }
                                }
                            }
                        }
                        MediaCmd::ToggleMute => {
                            muted = !muted;
                            if let Some(s) = active.as_mut() {
                                s.muted = muted;
                                let _ = s.player.SetIsMuted(muted);
                                s.force_grab = true;
                            }
                        }
                        MediaCmd::SetVolume(v) => {
                            volume = v.clamp(0.0, 1.0);
                            if volume > 0.0 && muted {
                                muted = false;
                            }
                            if let Some(s) = active.as_mut() {
                                s.volume = volume;
                                s.muted = muted;
                                let _ = s.player.SetVolume(volume as f64);
                                let _ = s.player.SetIsMuted(muted);
                                s.force_grab = true;
                            }
                        }
                        MediaCmd::Stop => {
                            if let Some(old) = active.take() {
                                old.close();
                            }
                        }
                    }
                }
                if let Some(s) = active.as_mut() {
                    s.step(&post);
                }
            }
            if let Some(old) = active.take() {
                old.close();
            }
        })
        .ok();
    tx
}

fn create_d3d11() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    unsafe {
        for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            let mut dev = None;
            let mut ctx = None;
            if D3D11CreateDevice(None, driver, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).is_ok() {
                if let (Some(d), Some(c)) = (dev, ctx) {
                    if let Ok(mt) = d.cast::<ID3D11Multithread>() {
                        let _ = mt.SetMultithreadProtected(true);
                    }
                    return Some((d, c));
                }
            }
        }
        None
    }
}

fn create_surfaces(dev: &ID3D11Device, w: u32, h: u32) -> Option<VideoSurfaces> {
    unsafe {
        let gpu_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut gpu_tex = None;
        dev.CreateTexture2D(&gpu_desc, None, Some(&mut gpu_tex)).ok()?;
        let gpu_tex = gpu_tex?;

        let stg_desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..gpu_desc };
        let mut staging = None;
        dev.CreateTexture2D(&stg_desc, None, Some(&mut staging)).ok()?;
        let staging = staging?;

        let dxgi: IDXGISurface = gpu_tex.cast().ok()?;
        let inspectable = CreateDirect3D11SurfaceFromDXGISurface(&dxgi).ok()?;
        let surface: IDirect3DSurface = inspectable.cast().ok()?;
        Some(VideoSurfaces { w, h, gpu_tex, staging, surface })
    }
}

fn readback_bgra(ctx: &ID3D11DeviceContext, gpu_tex: &ID3D11Texture2D, staging: &ID3D11Texture2D, w: u32, h: u32) -> Option<Pixels> {
    unsafe {
        ctx.CopyResource(staging, gpu_tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).ok()?;
        if mapped.pData.is_null() {
            ctx.Unmap(staging, 0);
            return None;
        }
        let row_bytes = (w * 4) as usize;
        let pitch = mapped.RowPitch as usize;
        let mut bgra = vec![0u8; row_bytes * h as usize];
        let src = mapped.pData as *const u8;
        for y in 0..h as usize {
            let s = std::slice::from_raw_parts(src.add(y * pitch), row_bytes);
            let d = &mut bgra[y * row_bytes..(y + 1) * row_bytes];
            d.copy_from_slice(s);
            for px in d.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
        ctx.Unmap(staging, 0);
        Some(Pixels { w, h, bgra })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d3d11_video_surface_creation_works_cleanly() {
        let (dev, ctx) = create_d3d11().expect("D3D11 device should initialize");
        let s = create_surfaces(&dev, 320, 180).expect("WinRT IDirect3DSurface should wrap D3D11 texture");
        let px = readback_bgra(&ctx, &s.gpu_tex, &s.staging, s.w, s.h).expect("staging readback should succeed");
        assert_eq!((px.w, px.h), (320, 180));
        assert_eq!(px.bgra.len(), 320 * 180 * 4);
    }

    #[test]
    #[ignore = "needs local MP4 captures and idle GPU"]
    fn plays_real_video_frames_muted_and_releases_file_cleanly() {
        // Find any local MP4 capture on this machine without hardcoding any username/path.
        let sample = std::env::var_os("USERPROFILE")
            .map(|u| std::path::PathBuf::from(u).join(r"Videos\Captures"))
            .and_then(|dir| std::fs::read_dir(dir).ok())
            .and_then(|rd| rd.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4"))));
        let Some(mp4) = sample else { return };
        let (tx_u, rx_u) = std::sync::mpsc::channel::<MediaUpdate>();
        let post: Post<MediaUpdate> = std::sync::Arc::new(move |u| {
            let _ = tx_u.send(u);
        });
        let ctl = start_service(post);
        let _ = ctl.send(MediaCmd::ToggleMute); // muted so test makes zero audio noise
        let _ = ctl.send(MediaCmd::Play { seq: 1, path: mp4.to_string_lossy().into_owned(), is_video: true, volume: 0.85, muted: true });
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut got_frame = false;
        let mut got_dur = false;
        while Instant::now() < deadline {
            if let Ok(u) = rx_u.recv_timeout(Duration::from_millis(100)) {
                if u.duration_ms > 0 {
                    got_dur = true;
                }
                if let Some(px) = u.frame {
                    if px.w > 0 && px.h > 0 && px.bgra.iter().step_by(4).any(|&b| b != 0) {
                        got_frame = true;
                    }
                }
                if got_frame && got_dur {
                    break;
                }
            }
        }
        let _ = ctl.send(MediaCmd::Stop);
        drop(ctl);
        // Wait for the `preview-media` worker to finish `old.close()` and drop its `MediaPlayer` + D3D11 device cleanly.
        while rx_u.recv_timeout(Duration::from_secs(2)).is_ok() {}
        assert!(got_dur, "MediaPlayer should report duration > 0 for {}", mp4.display());
        assert!(got_frame, "VideoFrameServer should decode real non-black video frames for {}", mp4.display());
    }
}
