//! Pictures in and out of memory: icons, files, bitmaps.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Upper bounds for decoded bitmaps (covers 8K/16K ultrawide screenshots while blocking image bombs).
pub(crate) const MAX_SIDE: u32 = 16_384;
pub(crate) const MAX_PIXELS: u64 = 64_000_000;

/// Byte length of an RGBA/BGRA buffer if dimensions are non-zero and within safe limits.
pub(crate) fn checked_buf_len(w: u32, h: u32) -> Option<usize> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    let pixels = (w as u64).checked_mul(h as u64)?;
    if pixels > MAX_PIXELS {
        return None;
    }
    usize::try_from(pixels.checked_mul(4)?).ok()
}

/// Premultiplied BGRA.
#[derive(Clone, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}
impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

impl Pixels {
    pub fn rgba(&self) -> Vec<u8> {
        self.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect()
    }
    /// Shrink by averaging; used for colour extraction and blurring.
    pub fn shrink(&self, w: u32, h: u32) -> Pixels {
        let (w, h) = (w.clamp(1, self.w.max(1)), h.clamp(1, self.h.max(1)));
        let Some(cap) = checked_buf_len(w, h) else {
            return Pixels { w: 1, h: 1, bgra: vec![0; 4] };
        };
        let mut out = Vec::with_capacity(cap);
        let (sw, sh) = (self.w as usize, self.h as usize);
        let (dw, dh) = (w as usize, h as usize);
        for y in 0..dh {
            let y0 = y * sh / dh;
            let y1 = ((y + 1) * sh / dh).max(y0 + 1).min(sh);
            for x in 0..dw {
                let x0 = x * sw / dw;
                let x1 = ((x + 1) * sw / dw).max(x0 + 1).min(sw);
                let mut s = [0u64; 4];
                for yy in y0..y1 {
                    let row_start = (yy * sw + x0) * 4;
                    let row_end = (yy * sw + x1) * 4;
                    if let Some(slice) = self.bgra.get(row_start..row_end) {
                        for p in slice.as_chunks::<4>().0 {
                            for i in 0..4 {
                                s[i] += p[i] as u64;
                            }
                        }
                    }
                }
                let n = ((y1 - y0) * (x1 - x0)).max(1) as u64;
                out.extend(s.map(|v| (v / n) as u8));
            }
        }
        Pixels { w, h, bgra: out }
    }
    /// Three box passes: close to a Gaussian and fast.
    pub fn blur(&mut self, radius: usize) {
        let (w, h) = (self.w as usize, self.h as usize);
        if w == 0 || h == 0 || radius == 0 {
            return;
        }
        let mut tmp = vec![0u8; self.bgra.len()];
        let pass = |src: &[u8], dst: &mut [u8], n: usize, lines: usize, step: usize, line: usize| {
            for l in 0..lines {
                let at = |i: isize| l * line + (i.clamp(0, n as isize - 1) as usize) * step;
                for c in 0..4 {
                    let r = radius as isize;
                    let mut sum: u32 = (-r..=r).map(|i| src[at(i) + c] as u32).sum();
                    for i in 0..n as isize {
                        dst[at(i) + c] = (sum / (2 * r as u32 + 1)) as u8;
                        sum = sum + src[at(i + r + 1) + c] as u32 - src[at(i - r) + c] as u32;
                    }
                }
            }
        };
        for _ in 0..3 {
            pass(&self.bgra, &mut tmp, w, h, 4, w * 4);
            pass(&tmp, &mut self.bgra, h, w, w * 4, 4);
        }
    }
}

/// Keeps COM initialized once per thread (without calling `CoUninitialize` in a TLS destructor during
/// `DLL_PROCESS_DETACH` or tearing down `windowscodecs.dll` between consecutive WIC calls).
pub(crate) fn wic() -> Result<IWICImagingFactory> {
    thread_local! {
        static INIT: () = {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
        };
    }
    INIT.with(|_| {});
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}
fn copy_out(f: &IWICImagingFactory, src: &IWICBitmapSource, max: u32) -> Result<Pixels> {
    unsafe {
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || (w as u64).saturating_mul(h as u64) > MAX_PIXELS {
            return Err(E_FAIL.into());
        }
        let mut src = src.clone();
        if max > 0 && w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            (w, h) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
            let s = f.CreateBitmapScaler()?;
            s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
            src = s.cast()?;
        }
        let len = checked_buf_len(w, h).ok_or_else(|| Error::from(E_FAIL))?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = vec![0u8; len];
        c.CopyPixels(std::ptr::null(), w.checked_mul(4).ok_or_else(|| Error::from(E_FAIL))?, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}
/// The endings of all files Windows has a decoder for, as `.jpg,.png`.
pub fn endings() -> String {
    unsafe {
        let Ok(all) = wic().and_then(|f| f.CreateComponentEnumerator(WICDecoder.0 as u32, WICComponentEnumerateDefault.0 as u32)) else { return String::new() };
        let mut out = String::new();
        let mut one = [None];
        while all.Next(&mut one, None).is_ok() {
            let Some(i) = one[0].take().and_then(|x| x.cast::<IWICBitmapCodecInfo>().ok()) else { break };
            let (mut b, mut n) = ([0u16; 512], 0);
            if i.GetFileExtensions(&mut b, &mut n).is_ok() {
                out += &String::from_utf16_lossy(&b[..(n as usize).saturating_sub(1).min(b.len())]);
                out.push(',');
            }
        }
        out
    }
}
/// Decode a picture file, scaled down so that its longer side is at most `max` (0: as it is).
pub fn load(path: &str, max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        // Icon files hold several sizes; take the biggest.
        let mut best: Option<(u32, IWICBitmapFrameDecode)> = None;
        for i in 0..d.GetFrameCount()?.min(16) {
            let fr = d.GetFrame(i)?;
            let (mut w, mut h) = (0, 0);
            fr.GetSize(&mut w, &mut h)?;
            if best.as_ref().is_none_or(|b| w > b.0) {
                best = Some((w, fr));
            }
        }
        let (_, fr) = best.ok_or(Error::from(E_FAIL))?;
        let oriented = apply_exif_orientation(&f, &fr).unwrap_or_else(|| fr.cast().unwrap());
        copy_out(&f, &oriented, max)
    }
}

/// Apply EXIF orientation tag (`/app1/ifd/{ushort=274}`) via WIC `IWICBitmapFlipRotator` when present.
fn apply_exif_orientation(f: &IWICImagingFactory, fr: &IWICBitmapFrameDecode) -> Option<IWICBitmapSource> {
    unsafe {
        let reader = fr.GetMetadataQueryReader().ok()?;
        let mut prop = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
        reader.GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut prop).ok()?;
        let raw_ptr = &prop as *const _ as *const u8;
        // PROPVARIANT layout on x64: vt (u16) at offset 0, value (u16) at offset 8.
        let vt = std::ptr::read_unaligned(raw_ptr as *const u16);
        let orientation = if vt == 18 /* VT_UI2 */ || vt == 2
        /* VT_I2 */
        {
            std::ptr::read_unaligned(raw_ptr.add(8) as *const u16)
        } else {
            let _ = windows::Win32::System::Com::StructuredStorage::PropVariantClear(&mut prop);
            return None;
        };
        let _ = windows::Win32::System::Com::StructuredStorage::PropVariantClear(&mut prop);
        let opts = match orientation {
            2 => WICBitmapTransformFlipHorizontal,
            3 => WICBitmapTransformRotate180,
            4 => WICBitmapTransformFlipVertical,
            5 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
            6 => WICBitmapTransformRotate90,
            7 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
            8 => WICBitmapTransformRotate270,
            _ => return None,
        };
        let rot = f.CreateBitmapFlipRotator().ok()?;
        let src: IWICBitmapSource = fr.cast().ok()?;
        rot.Initialize(&src, opts).ok()?;
        rot.cast().ok()
    }
}
pub fn decode(bytes: &[u8], max: u32) -> Result<Pixels> {
    unsafe {
        let f = wic()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(bytes)?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let fr = d.GetFrame(0)?;
        let oriented = apply_exif_orientation(&f, &fr).unwrap_or_else(|| fr.cast().unwrap());
        copy_out(&f, &oriented, max)
    }
}
pub fn save_png(path: &std::path::Path, p: &Pixels) -> Result<()> {
    unsafe {
        let f = wic()?;
        let bmp = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&s, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or(Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(p.w, p.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        fr.SetPixelFormat(&mut fmt)?;
        fr.WriteSource(&c, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()
    }
}

/// Encode `Pixels` as PNG bytes completely in memory via COM `CreateStreamOnHGlobal` (zero temp files).
pub fn encode_png(p: &Pixels) -> Result<Vec<u8>> {
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    unsafe {
        let f = wic()?;
        let bmp = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let stream = CreateStreamOnHGlobal(HGLOBAL::default(), true)?;
        let e = f.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        e.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut fr = None;
        e.CreateNewFrame(&mut fr, std::ptr::null_mut())?;
        let fr = fr.ok_or_else(|| Error::from(E_FAIL))?;
        fr.Initialize(None)?;
        fr.SetSize(p.w, p.h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        fr.SetPixelFormat(&mut fmt)?;
        fr.WriteSource(&c, std::ptr::null())?;
        fr.Commit()?;
        e.Commit()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME)?;
        let hmem = GetHGlobalFromStream(&stream)?;
        let cap = GlobalSize(hmem);
        let actual = (stat.cbSize as usize).min(cap);
        if actual == 0 {
            return Err(E_FAIL.into());
        }
        let ptr = GlobalLock(hmem) as *const u8;
        if ptr.is_null() {
            return Err(E_FAIL.into());
        }
        let out = std::slice::from_raw_parts(ptr, actual).to_vec();
        let _ = GlobalUnlock(hmem);
        Ok(out)
    }
}

/// Pixels of a GDI bitmap. Frees nothing.
pub fn from_hbitmap(b: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut m = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as _)) == 0 || m.bmWidth <= 0 || m.bmHeight == 0 {
            return None;
        }
        let (w, h) = (m.bmWidth, m.bmHeight.unsigned_abs());
        let h_i32 = i32::try_from(h).ok()?;
        let len = checked_buf_len(w as u32, h)?;
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h_i32, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bgra = vec![0u8; len];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h, Some(bgra.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n != 0).then_some(Pixels { w: w as u32, h, bgra })
    }
}
fn premultiply(p: &mut Pixels) {
    for q in p.bgra.as_chunks_mut::<4>().0 {
        let a = q[3] as u32;
        for c in &mut q[..3] {
            *c = (*c as u32 * a / 255) as u8;
        }
    }
}
pub fn from_hicon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut i = ICONINFO::default();
        GetIconInfo(icon, &mut i).ok()?;
        let color = (!i.hbmColor.is_invalid()).then(|| from_hbitmap(i.hbmColor)).flatten();
        let mask = from_hbitmap(i.hbmMask);
        let _ = DeleteObject(i.hbmColor.into());
        let _ = DeleteObject(i.hbmMask.into());
        let mut p = color?;
        if p.bgra.as_chunks::<4>().0.iter().all(|q| q[3] == 0) {
            // An old icon without alpha: the mask says what is transparent.
            let m = mask?;
            for (q, m) in p.bgra.as_chunks_mut::<4>().0.iter_mut().zip(m.bgra.as_chunks::<4>().0) {
                q[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        premultiply(&mut p);
        Some(p)
    }
}
/// Shrink a picture so that its longer side is at most `max`, smoothly.
pub fn fit(p: Pixels, max: u32) -> Pixels {
    if p.w.max(p.h) <= max {
        return p;
    }
    let small = || unsafe {
        let f = wic()?;
        let b = f.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.bgra)?;
        copy_out(&f, &b.cast()?, max)
    };
    small().unwrap_or(p)
}
/// Trim transparent margins, so icons from different sources end up the same size.
pub fn trim(p: Pixels) -> Pixels {
    let (w, h) = (p.w as usize, p.h as usize);
    let on = |x: usize, y: usize| p.bgra[(y * w + x) * 4 + 3] > 12;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if on(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
            }
        }
    }
    if x1 <= x0 {
        return p;
    }
    // Keep it square and centred.
    let s = (x1 - x0).max(y1 - y0);
    if s * 100 >= w.max(h) * 92 {
        return p;
    }
    let (cx, cy) = (x0 + x1, y0 + y1);
    let mut out = vec![0u8; s * s * 4];
    for y in 0..s {
        for x in 0..s {
            let (sx, sy) = ((cx + 2 * x) as isize - s as isize, (cy + 2 * y) as isize - s as isize);
            let (sx, sy) = (sx / 2, sy / 2);
            if sx >= 0 && sy >= 0 && (sx as usize) < w && (sy as usize) < h {
                let i = (sy as usize * w + sx as usize) * 4;
                out[(y * s + x) * 4..][..4].copy_from_slice(&p.bgra[i..i + 4]);
            }
        }
    }
    Pixels { w: s as u32, h: s as u32, bgra: out }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trimming_keeps_the_drawing() {
        let mut p = Pixels { w: 32, h: 32, bgra: vec![0; 32 * 32 * 4] };
        for y in 12..20 {
            for x in 8..24 {
                p.bgra[(y * 32 + x) * 4 + 3] = 255;
            }
        }
        let t = trim(p);
        assert_eq!((t.w, t.h), (16, 16));
        assert_eq!(t.bgra.as_chunks::<4>().0.iter().filter(|q| q[3] == 255).count(), 8 * 16);
    }
    #[test]
    fn image_bounds_block_bombs() {
        assert_eq!(checked_buf_len(3840, 2160), Some(3840 * 2160 * 4));
        assert_eq!(checked_buf_len(7680, 4320), Some(7680 * 4320 * 4));
        assert_eq!(checked_buf_len(0, 100), None);
        assert_eq!(checked_buf_len(MAX_SIDE + 1, 10), None);
        assert_eq!(checked_buf_len(16_384, 16_384), None);
        assert_eq!(checked_buf_len(u32::MAX, u32::MAX), None);
    }
    #[test]
    fn blur_keeps_brightness() {
        let mut p = Pixels { w: 40, h: 20, bgra: vec![100; 40 * 20 * 4] };
        p.blur(6);
        assert!(p.bgra.iter().all(|v| *v == 100));
        assert_eq!(p.shrink(4, 4).bgra, vec![100; 64]);
    }
    #[test]
    fn encode_png_round_trips_in_memory() {
        let p = Pixels { w: 16, h: 12, bgra: [40u8, 120, 220, 255].repeat(16 * 12) };
        let png = encode_png(&p).expect("in-memory PNG encoding should succeed");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let back = decode(&png, 0).expect("decoded PNG should match");
        assert_eq!((back.w, back.h), (16, 12));
    }
}
