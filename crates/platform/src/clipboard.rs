//! Reading and writing the clipboard. Anything a password manager marks as secret is ignored.
use crate::image::Pixels;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Shell::*;

static SUPPRESS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

/// Temporarily tell Smoove's clipboard history watcher to ignore transient internal probes (e.g. Preview).
pub fn suppress_for(ms: u64) {
    let until = unsafe { GetTickCount64() }.saturating_add(ms);
    SUPPRESS_UNTIL_MS.store(until, Relaxed);
}

pub fn is_suppressed() -> bool {
    let until = SUPPRESS_UNTIL_MS.load(Relaxed);
    until != 0 && unsafe { GetTickCount64() } < until
}

pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Clip {
    Text(String),
    Files(Vec<String>),
    Image(Pixels),
    /// A picture as a PNG file has it, with whatever is transparent in it.
    Png(Vec<u8>),
}

pub(crate) struct Open;
impl Open {
    pub(crate) fn new(owner: isize) -> Option<Open> {
        // Another program may be holding it for a moment.
        for _ in 0..8 {
            if unsafe { OpenClipboard(Some(crate::util::hwnd(owner))) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// The window that last put something in.
pub fn owner() -> isize {
    unsafe { GetClipboardOwner() }.map_or(0, crate::util::id)
}
/// The program that window belongs to, if it can be told.
pub fn owner_program() -> Option<String> {
    let h = unsafe { GetClipboardOwner() }.ok()?;
    crate::util::process_path(crate::wins::pid(h))
}
/// Ask to be told, through `WM_CLIPBOARDUPDATE`, when the clipboard changes.
pub fn watch(h: isize) {
    unsafe {
        let _ = AddClipboardFormatListener(crate::util::hwnd(h));
    }
}

/// More than this is not something to keep a note of.
const LONGEST: usize = 200_000;
/// Largest raw clipboard image blob we will copy out of global memory (64 MiB).
const MAX_IMAGE_BYTES: usize = 64 << 20;
/// Nor are more files than this. A part of them would look like all, and long lists take Windows ever longer.
const MOST_FILES: u32 = 2_000;
/// The name under which programs leave a picture as a PNG file.
const PNG: PCWSTR = w!("PNG");

/// Text in a block of memory that another program filled, with or without a zero at its end.
/// # Safety
/// `g` must be a live handle.
pub unsafe fn text_in(g: HGLOBAL) -> Option<String> {
    let b = unsafe { copy(g, LONGEST.saturating_mul(2).saturating_add(16)) }?;
    let t = crate::util::text(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>());
    (!t.trim().is_empty() && t.len() < LONGEST).then_some(t)
}
fn bytes(format: u32, max: usize) -> Option<Vec<u8>> {
    unsafe { copy(HGLOBAL(GetClipboardData(format).ok()?.0), max) }
}
unsafe fn copy(g: HGLOBAL, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let size = GlobalSize(g);
        if size == 0 || size > max {
            return None;
        }
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}

pub fn read(owner: isize) -> Option<Clip> {
    read_changed(owner, &mut 0)
}

/// Read clipboard directly from any thread, even during an internal suppression window (used by Smoove Preview probe).
pub fn read_direct(_owner: isize) -> Option<Clip> {
    let _open = Open::new(0)?;
    read_open()
}

/// Several notifications may refer to the same clipboard contents. Check while
/// open, before copying or decoding a potentially large bitmap. Zero is unknown.
pub fn read_changed(owner: isize, last: &mut u32) -> Option<Clip> {
    if is_suppressed() {
        *last = sequence_number();
        return None;
    }
    unsafe {
        let _open = Open::new(owner)?;
        let sequence = GetClipboardSequenceNumber();
        if sequence != 0 && sequence == *last {
            return None;
        }
        let clip = read_open()?;
        *last = GetClipboardSequenceNumber();
        Some(clip)
    }
}

/// Private format marking a clipboard restored by Smoove Preview so `has_excluded_format()`
/// distinguishes our own `Win+V` suppression flags from a password manager secret.
const SMOOVE_RESTORED: PCWSTR = w!("SmoovePreviewRestored");

/// True when the clipboard currently holds a password-manager / excluded format that must never be clobbered.
pub fn has_excluded_format() -> bool {
    unsafe {
        let has = |f: u32| IsClipboardFormatAvailable(f).is_ok();
        if has(RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"))) {
            return true;
        }
        // If Smoove itself restored this clipboard with Win+V suppression flags, it is NOT a password-manager secret.
        // Any subsequent user/app copy calls EmptyClipboard(), clearing this marker automatically.
        let smoove_restored = has(RegisterClipboardFormatW(SMOOVE_RESTORED));
        if !smoove_restored && has(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))) {
            return true;
        }
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if !smoove_restored && has(history) {
            // Fail closed under clipboard contention while a password manager may be writing.
            let Some(_open) = Open::new(0) else { return true };
            if bytes(history, 16).is_some_and(|b| if b.len() >= 4 { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0 } else { b.first() == Some(&0) }) {
                return true;
            }
        }
        false
    }
}

/// Raw snapshot of all HGLOBAL-backed clipboard formats so 3rd-party Preview probes can
/// round-trip rich text, HTML, >200 KB text, PNG/DIB, and Cut (`Preferred DropEffect`) losslessly.
pub struct RawSnapshot {
    formats: Vec<(u32, Vec<u8>)>,
}

/// Snapshot all copyable HGLOBAL-backed formats currently on the clipboard (up to 16 MiB total).
/// Returns `Some(empty)` when the clipboard is empty, `Some(snap)` when all primary data was captured,
/// or `None` if the clipboard holds non-copyable data that should not be overwritten.
pub fn snapshot_raw() -> Option<RawSnapshot> {
    const MAX_SNAP_TOTAL: usize = 16 << 20;
    unsafe {
        if CountClipboardFormats() == 0 {
            return Some(RawSnapshot { formats: Vec::new() });
        }
        let _open = Open::new(0)?;
        let mut formats = Vec::new();
        let mut total = 0usize;
        let mut fmt = EnumClipboardFormats(0);
        while fmt != 0 {
            // Only copy HGLOBAL-backed standard formats (Unicode text, HDROP, DIB) and registered formats (>= 0xC000).
            // Skip GDI handles (CF_BITMAP/CF_ENHMETAFILE/CF_PALETTE) and auto-synthesized legacy formats (CF_TEXT/CF_OEMTEXT/CF_LOCALE).
            let copyable = fmt == CF_UNICODETEXT.0 as u32 || fmt == CF_HDROP.0 as u32 || fmt == CF_DIB.0 as u32 || fmt >= 0xC000;
            if copyable {
                let remain = MAX_SNAP_TOTAL.saturating_sub(total);
                if remain > 0 {
                    if let Some(data) = bytes(fmt, remain) {
                        total = total.saturating_add(data.len());
                        formats.push((fmt, data));
                    }
                }
            }
            fmt = EnumClipboardFormats(fmt);
        }
        if formats.is_empty() {
            None
        } else {
            Some(RawSnapshot { formats })
        }
    }
}

/// Restore a `RawSnapshot` privately without polluting Windows `Win+V` or Cloud Clipboard history.
pub fn restore_raw(owner: isize, snap: &RawSnapshot) {
    unsafe {
        let Some(_open) = Open::new(owner) else { return };
        let _ = EmptyClipboard();
        if snap.formats.is_empty() {
            return;
        }
        let mut wrote_any = false;
        for (fmt, data) in &snap.formats {
            if put(*fmt, data) {
                wrote_any = true;
            }
        }
        if wrote_any {
            let zero = 0u32.to_le_bytes();
            let one = 1u32.to_le_bytes();
            let _ = put(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")), &zero);
            let _ = put(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")), &zero);
            let _ = put(RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")), &zero);
            let _ = put(RegisterClipboardFormatW(SMOOVE_RESTORED), &one);
        }
    }
}

/// True only when the clipboard currently contains zero formats.
pub fn is_empty() -> bool {
    unsafe { CountClipboardFormats() == 0 }
}

/// Empty the clipboard (used only to restore an originally-empty clipboard after a 3rd-party preview probe).
pub fn clear(owner: isize) {
    unsafe {
        let Some(_open) = Open::new(owner) else { return };
        let _ = EmptyClipboard();
    }
}

/// End any active internal clipboard suppression window immediately.
pub fn clear_suppression() {
    SUPPRESS_UNTIL_MS.store(0, Relaxed);
}

fn read_open() -> Option<Clip> {
    unsafe {
        let has = |f: u32| IsClipboardFormatAvailable(f).is_ok();
        for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")] {
            if has(RegisterClipboardFormatW(name)) {
                return None;
            }
        }
        let history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if has(history) && bytes(history, 16).is_some_and(|b| b.first() == Some(&0)) {
            return None;
        }
        if has(CF_HDROP.0 as u32) {
            let d = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
            return Some(Clip::Files(dropped(d))).filter(|c| *c != Clip::Files(vec![]));
        }
        if has(CF_UNICODETEXT.0 as u32) {
            return text_in(HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0)).map(Clip::Text);
        }
        // The usual bitmap knows nothing of transparency.
        let png = RegisterClipboardFormatW(PNG);
        if let Some(b) = has(png).then(|| bytes(png, MAX_IMAGE_BYTES)).flatten().filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")) {
            return Some(Clip::Png(b));
        }
        if has(CF_DIB.0 as u32) {
            return dib(&bytes(CF_DIB.0 as u32, MAX_IMAGE_BYTES)?).map(Clip::Image);
        }
        None
    }
}

/// Paths carried by a drag or a file copy; none if there are too many.
pub fn dropped(d: HDROP) -> Vec<String> {
    unsafe {
        let n = DragQueryFileW(d, u32::MAX, None);
        if n > MOST_FILES {
            return vec![];
        }
        (0..n)
            .map(|i| {
                let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                DragQueryFileW(d, i, Some(&mut b));
                crate::util::text(&b)
            })
            .collect()
    }
}

/// A device-independent bitmap. GDI converts every variant for us.
fn dib(b: &[u8]) -> Option<Pixels> {
    unsafe {
        if b.len() < size_of::<BITMAPINFOHEADER>() {
            return None;
        }
        let h = std::ptr::read_unaligned(b.as_ptr() as *const BITMAPINFOHEADER);
        let (w, rows) = (h.biWidth, h.biHeight.unsigned_abs());
        if h.biSize < 40 || w <= 0 || crate::image::checked_buf_len(w as u32, rows).is_none() || !matches!(h.biBitCount, 8 | 16 | 24 | 32) {
            return None;
        }
        if h.biCompression != BI_RGB.0 && h.biCompression != BI_BITFIELDS.0 {
            return None;
        }
        if h.biClrUsed > 256 {
            return None;
        }
        let colors = if h.biBitCount <= 8 {
            if h.biClrUsed > 0 {
                h.biClrUsed
            } else {
                1 << h.biBitCount
            }
        } else {
            h.biClrUsed
        };
        let masks: usize = if h.biCompression == BI_BITFIELDS.0 && h.biSize == 40 { 12 } else { 0 };
        let start = (h.biSize as usize).checked_add(masks)?.checked_add((colors as usize).checked_mul(4)?)?;
        let stride = (w as usize).checked_mul(h.biBitCount as usize)?.div_ceil(32).checked_mul(4)?;
        let need = start.checked_add(stride.checked_mul(rows as usize)?)?;
        if b.len() < need {
            return None;
        }
        let dc = GetDC(None);
        let bmp = CreateDIBitmap(dc, Some(&h), CBM_INIT as u32, Some(b.as_ptr().add(start) as _), Some(b.as_ptr() as *const BITMAPINFO), DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let p = crate::image::from_hbitmap(bmp);
        let _ = DeleteObject(bmp.into());
        let mut p = p?;
        p.bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
        Some(p)
    }
}

/// The picture on white paper, from the bottom row up.
fn as_dib(p: &Pixels) -> Vec<u8> {
    let h = BITMAPINFOHEADER { biSize: 40, biWidth: p.w as i32, biHeight: p.h as i32, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut b = Vec::with_capacity(40 + p.bgra.len());
    b.extend_from_slice(unsafe { std::slice::from_raw_parts(&h as *const _ as *const u8, 40) });
    for row in p.bgra.chunks_exact(p.w as usize * 4).rev() {
        b.extend(row.as_chunks::<4>().0.iter().flat_map(|q| {
            let rest = 255 - q[3];
            [q[0].saturating_add(rest), q[1].saturating_add(rest), q[2].saturating_add(rest), 255]
        }));
    }
    b
}
fn put(format: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(g);
        if SetClipboardData(format, Some(HANDLE(g.0))).is_ok() {
            true
        } else {
            let _ = GlobalFree(Some(g));
            false
        }
    }
}
pub fn write(owner: isize, c: &Clip) -> bool {
    write_with_flags(owner, c, false)
}

/// Restore a clipboard item privately so Windows `Win+V` / Cloud Clipboard history does not log a duplicate.
pub fn write_private(owner: isize, c: &Clip) -> bool {
    write_with_flags(owner, c, true)
}

fn write_with_flags(owner: isize, c: &Clip, exclude_history: bool) -> bool {
    unsafe {
        let Some(_open) = Open::new(owner) else { return false };
        let _ = EmptyClipboard();
        let ok = match c {
            Clip::Text(t) => put(CF_UNICODETEXT.0 as u32, &t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>()),
            Clip::Files(f) => {
                // DROPFILES: offset 20, unicode names, a double zero at the end.
                let mut b = vec![0u8; 20];
                b[0] = 20;
                b[16] = 1;
                b.extend(f.iter().flat_map(|f| f.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes));
                put(CF_HDROP.0 as u32, &b)
            }
            Clip::Image(p) => put(CF_DIB.0 as u32, &as_dib(p)),
            // Both, because half of all programs know only one of them.
            Clip::Png(b) => {
                let plain = crate::image::decode(b, 0).is_ok_and(|p| put(CF_DIB.0 as u32, &as_dib(&p)));
                put(RegisterClipboardFormatW(PNG), b) || plain
            }
        };
        if ok && exclude_history {
            let zero = 0u32.to_le_bytes();
            let _ = put(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")), &zero);
            let _ = put(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")), &zero);
            let _ = put(RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")), &zero);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn oversized_and_malformed_dibs_are_rejected() {
        let raw = |h: BITMAPINFOHEADER| unsafe { std::slice::from_raw_parts(&h as *const _ as *const u8, size_of::<BITMAPINFOHEADER>()).to_vec() };
        assert!(dib(&raw(BITMAPINFOHEADER { biSize: 40, biWidth: 20_000, biHeight: 20_000, biPlanes: 1, biBitCount: 32, ..Default::default() })).is_none());
        assert!(dib(&raw(BITMAPINFOHEADER { biSize: u32::MAX, biWidth: 1, biHeight: 1, biPlanes: 1, biBitCount: 32, ..Default::default() })).is_none());
        assert!(dib(&raw(BITMAPINFOHEADER { biSize: 40, biWidth: 1, biHeight: i32::MIN, biPlanes: 1, biBitCount: 32, ..Default::default() })).is_none());
    }
    #[test]
    fn transparent_pictures_lie_on_white() {
        // Clear, half red (premultiplied), solid blue, above a row of black.
        let top = [[0, 0, 0, 0], [0, 0, 128, 128], [255, 0, 0, 255]];
        let p = Pixels { w: 3, h: 2, bgra: top.into_iter().chain([[0, 0, 0, 255]; 3]).flatten().collect() };
        let back = dib(&as_dib(&p)).unwrap();
        let want = [[255, 255, 255, 255], [127, 127, 255, 255], [255, 0, 0, 255]];
        assert_eq!((back.w, back.h), (3, 2));
        assert_eq!(back.bgra, want.into_iter().chain([[0, 0, 0, 255]; 3]).flatten().collect::<Vec<u8>>());
    }
    #[test]
    fn many_files_are_kept_whole_or_not_at_all() {
        let kept = |n: u32| {
            let paths: Vec<String> = (0..n).map(|i| format!(r"C:\Trip\{i}.jpg")).collect();
            // DROPFILES, as in `write`.
            let mut b = vec![0u8; 20];
            b[0] = 20;
            b[16] = 1;
            b.extend(paths.iter().flat_map(|p| p.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes));
            unsafe {
                let g = GlobalAlloc(GMEM_FIXED, b.len()).unwrap();
                std::ptr::copy_nonoverlapping(b.as_ptr(), g.0 as *mut u8, b.len());
                let v = dropped(HDROP(g.0));
                let _ = GlobalFree(Some(g));
                (v == paths, v.len())
            }
        };
        assert_eq!(kept(800), (true, 800));
        assert_eq!(kept(MOST_FILES), (true, 2000));
        assert_eq!(kept(MOST_FILES + 1), (false, 0));
    }
}
