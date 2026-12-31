//! Native Win32 Media Foundation live Camera Mirror engine (BoringNotch-style).
//!
//! Privacy & lifecycle guarantees:
//! - Hardware webcam is NEVER touched at startup or at rest.
//! - Opened ONLY while `CameraSession` is alive (Main Pill Camera tab / Camera Pill / Control Center).
//! - Dropping `CameraSession` immediately releases `IMFSourceReader` + `IMFMediaSource::Shutdown()`
//!   so the webcam LED turns off in <100 ms.
use crate::image::Pixels;
use crate::Post;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{Interface, PWSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraDevice {
    pub index: usize,
    pub name: String,
    pub symbolic_link: String,
}

#[derive(Clone, Debug)]
pub enum CameraEvent {
    Devices(Vec<CameraDevice>),
    Frame(Pixels),
    Error(String),
}

/// Enumerate available video capture devices via Media Foundation (never turns on webcam LED).
pub fn list_cameras() -> Vec<CameraDevice> {
    let mut out = Vec::new();
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        if MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_err() {
            if com_ok {
                CoUninitialize();
            }
            return out;
        }
        let mut attrs: Option<IMFAttributes> = None;
        if MFCreateAttributes(&mut attrs, 1).is_ok() {
            if let Some(a) = attrs {
                let _ = a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID);
                let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
                let mut count = 0u32;
                if MFEnumDeviceSources(&a, &mut list, &mut count).is_ok() && !list.is_null() {
                    let slice = std::slice::from_raw_parts(list, count as usize);
                    for (idx, item) in slice.iter().enumerate() {
                        if let Some(act) = item {
                            let name = read_mf_string(act, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_else(|| format!("Camera {}", idx + 1));
                            let sym = read_mf_string(act, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK).unwrap_or_default();
                            out.push(CameraDevice { index: idx, name, symbolic_link: sym });
                        }
                    }
                    CoTaskMemFree(Some(list as *const _));
                }
            }
        }
        let _ = MFShutdown();
        if com_ok {
            CoUninitialize();
        }
    }
    out
}

unsafe fn read_mf_string(act: &IMFActivate, key: &windows::core::GUID) -> Option<String> {
    let mut raw = PWSTR::null();
    let mut len = 0u32;
    act.GetAllocatedString(key, &mut raw, &mut len).ok()?;
    let s = if !raw.is_null() && len > 0 { Some(String::from_utf16_lossy(std::slice::from_raw_parts(raw.0, len as usize))) } else { None };
    if !raw.is_null() {
        CoTaskMemFree(Some(raw.0 as *const _));
    }
    s
}

/// Active webcam capture handle. Drop to stop capture and turn off the webcam LED immediately.
pub struct CameraSession {
    stop: Arc<AtomicBool>,
    mirrored: Arc<AtomicBool>,
}

impl CameraSession {
    /// Start streaming BGRA frames (downscaled to <= 480px wide at ~24 fps) from `device_index`.
    pub fn start(device_index: usize, mirrored: bool, post: Post<CameraEvent>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mir = Arc::new(AtomicBool::new(mirrored));
        let s_flag = Arc::clone(&stop);
        let m_flag = Arc::clone(&mir);
        let _ = std::thread::Builder::new().name("camera-mirror".into()).spawn(move || {
            run_capture_loop(device_index, s_flag, m_flag, post);
        });
        Self { stop, mirrored: mir }
    }

    pub fn set_mirrored(&self, on: bool) {
        self.mirrored.store(on, Ordering::Relaxed);
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for CameraSession {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_capture_loop(device_index: usize, stop: Arc<AtomicBool>, mirrored: Arc<AtomicBool>, post: Post<CameraEvent>) {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
            post(CameraEvent::Error(format!("Media Foundation failed to start: {e}")));
            if com_ok {
                CoUninitialize();
            }
            return;
        }

        let res = capture_inner(device_index, &stop, &mirrored, &post);
        if let Err(msg) = res {
            if !stop.load(Ordering::Relaxed) {
                post(CameraEvent::Error(msg));
            }
        }

        let _ = MFShutdown();
        if com_ok {
            CoUninitialize();
        }
    }
}

unsafe fn capture_inner(device_index: usize, stop: &AtomicBool, mirrored: &AtomicBool, post: &Post<CameraEvent>) -> Result<(), String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("Camera attributes error: {e}"))?;
    let a = attrs.ok_or("Missing camera attributes")?;
    a.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).map_err(|e| e.to_string())?;

    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    MFEnumDeviceSources(&a, &mut list, &mut count).map_err(|_| "No webcam detected".to_string())?;
    if list.is_null() || count == 0 {
        if !list.is_null() {
            CoTaskMemFree(Some(list as *const _));
        }
        return Err("No camera found on this PC".into());
    }

    let slice = std::slice::from_raw_parts(list, count as usize);
    let mut devs = Vec::with_capacity(count as usize);
    for (idx, item) in slice.iter().enumerate() {
        if let Some(act) = item {
            let name = read_mf_string(act, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_else(|| format!("Camera {}", idx + 1));
            let sym = read_mf_string(act, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK).unwrap_or_default();
            devs.push(CameraDevice { index: idx, name, symbolic_link: sym });
        }
    }
    post(CameraEvent::Devices(devs));

    let chosen_idx = device_index.min(count as usize - 1);
    let act = slice[chosen_idx].clone();
    CoTaskMemFree(Some(list as *const _));
    let Some(act) = act else {
        return Err("Selected camera is unavailable".into());
    };

    let source: IMFMediaSource = act.ActivateObject().map_err(|_| "Camera is busy or blocked by Windows Camera privacy settings".to_string())?;

    let mut reader_attrs: Option<IMFAttributes> = None;
    if MFCreateAttributes(&mut reader_attrs, 1).is_ok() {
        if let Some(ra) = &reader_attrs {
            let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
        }
    }

    let reader = MFCreateSourceReaderFromMediaSource(&source, reader_attrs.as_ref()).map_err(|e| {
        let _ = source.Shutdown();
        format!("Could not open camera stream: {e}")
    })?;

    // Request uncompressed 32-bit BGRA (MFVideoFormat_RGB32).
    if let Ok(mt) = MFCreateMediaType() {
        let _ = mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
        let _ = mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
        let _ = reader.SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &mt);
    }

    let cur_mt = reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32).map_err(|e| {
        let _ = source.Shutdown();
        format!("Could not read camera video format: {e}")
    })?;

    let packed = cur_mt.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or((640u64 << 32) | 480u64);
    let src_w = ((packed >> 32) & 0xFFFF_FFFF) as u32;
    let src_h = (packed & 0xFFFF_FFFF) as u32;
    let default_stride = cur_mt.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|v| v as i32).unwrap_or((src_w * 4) as i32);

    let mut last_post = Instant::now() - Duration::from_secs(1);
    while !stop.load(Ordering::Relaxed) {
        let mut flags = 0u32;
        let mut sample: Option<IMFSample> = None;
        let hr = reader.ReadSample(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, 0, None, Some(&mut flags), None, Some(&mut sample));
        if hr.is_err() || (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
            break;
        }
        if let Some(samp) = sample {
            if last_post.elapsed() >= Duration::from_millis(38) {
                if let Ok(buf) = samp.ConvertToContiguousBuffer() {
                    let mut ptr = std::ptr::null_mut();
                    let mut max_len = 0u32;
                    let mut cur_len = 0u32;
                    if buf.Lock(&mut ptr, Some(&mut max_len), Some(&mut cur_len)).is_ok() && !ptr.is_null() {
                        let raw = std::slice::from_raw_parts(ptr, cur_len as usize);
                        // Some drivers expose 2D stride via IMF2DBuffer, otherwise use MF_MT_DEFAULT_STRIDE.
                        let stride = buf
                            .cast::<IMF2DBuffer>()
                            .ok()
                            .and_then(|b2| {
                                let mut p2 = std::ptr::null_mut();
                                let mut pitch = 0i32;
                                if b2.Lock2D(&mut p2, &mut pitch).is_ok() {
                                    let _ = b2.Unlock2D();
                                    Some(pitch)
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(default_stride);
                        if let Some(px) = convert_rgb32_frame(raw, src_w, src_h, stride, 480, mirrored.load(Ordering::Relaxed)) {
                            post(CameraEvent::Frame(px));
                            last_post = Instant::now();
                        }
                        let _ = buf.Unlock();
                    }
                }
            }
        }
    }

    drop(reader);
    let _ = source.Shutdown();
    Ok(())
}

/// Convert raw Media Foundation `RGB32` (BGRX) frame into opaque premultiplied BGRA `Pixels`,
/// downscaled to at most `max_w` wide with optional horizontal mirror and top-down/bottom-up stride handling.
pub fn convert_rgb32_frame(raw: &[u8], src_w: u32, src_h: u32, stride: i32, max_w: u32, mirror: bool) -> Option<Pixels> {
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let abs_stride = stride.unsigned_abs() as usize;
    let row_bytes = (src_w as usize) * 4;
    if abs_stride < row_bytes || raw.len() < abs_stride * (src_h as usize) {
        return None;
    }
    let bottom_up = stride < 0;
    let (dst_w, dst_h) = if src_w > max_w {
        let h = ((src_h as u64 * max_w as u64) / src_w as u64).max(1) as u32;
        (max_w, h)
    } else {
        (src_w, src_h)
    };
    let mut bgra = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for dy in 0..dst_h {
        let sy_logical = ((dy as u64 * src_h as u64) / dst_h as u64) as usize;
        let sy = if bottom_up { (src_h as usize - 1).saturating_sub(sy_logical) } else { sy_logical };
        let src_row = sy * abs_stride;
        let dst_row = (dy as usize) * (dst_w as usize) * 4;
        for dx in 0..dst_w {
            let sx_raw = ((dx as u64 * src_w as u64) / dst_w as u64) as usize;
            let sx = if mirror { (src_w as usize - 1).saturating_sub(sx_raw) } else { sx_raw };
            let si = src_row + sx * 4;
            let di = dst_row + (dx as usize) * 4;
            bgra[di] = raw[si];
            bgra[di + 1] = raw[si + 1];
            bgra[di + 2] = raw[si + 2];
            bgra[di + 3] = 255;
        }
    }
    Some(Pixels { w: dst_w, h: dst_h, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_mirrors_and_downscales_rgb32_frames() {
        // 4x2 synthetic RGB32 frame (left pixel blue, right pixel red)
        let mut raw = vec![0u8; 4 * 2 * 4];
        // Row 0: x=0 -> B=255, x=3 -> R=255
        raw[0] = 255;
        raw[3 * 4 + 2] = 255;
        let normal = convert_rgb32_frame(&raw, 4, 2, 16, 480, false).unwrap();
        assert_eq!((normal.w, normal.h), (4, 2));
        assert_eq!(&normal.bgra[0..4], &[255, 0, 0, 255]);
        assert_eq!(&normal.bgra[3 * 4..3 * 4 + 4], &[0, 0, 255, 255]);

        let flipped = convert_rgb32_frame(&raw, 4, 2, 16, 480, true).unwrap();
        assert_eq!(&flipped.bgra[0..4], &[0, 0, 255, 255]);
        assert_eq!(&flipped.bgra[3 * 4..3 * 4 + 4], &[255, 0, 0, 255]);

        let scaled = convert_rgb32_frame(&raw, 4, 2, -16, 2, false).unwrap();
        assert_eq!((scaled.w, scaled.h), (2, 1));
    }

    #[test]
    fn enumerating_cameras_never_panics() {
        let _ = list_cameras();
    }
}
