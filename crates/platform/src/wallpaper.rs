//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::take;
use windows::core::*;
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
pub fn current(x: i32, y: i32) -> Picture {
    let read = || -> Result<Picture> {
        unsafe {
            let d = desktop()?;
            let mut path = String::new();
            for i in 0..d.GetMonitorDevicePathCount()? {
                let m = d.GetMonitorDevicePathAt(i)?;
                let r: RECT = d.GetMonitorRECT(PCWSTR(m.0)).unwrap_or_default();
                let here = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                let p = if here { d.GetWallpaper(PCWSTR(m.0)).map(take).unwrap_or_default() } else { String::new() };
                CoTaskMemFree(Some(m.0 as _));
                if here {
                    path = p;
                    break;
                }
            }
            if path.is_empty() {
                path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
            }
            if !path.is_empty() && std::path::Path::new(&path).is_file() {
                return Ok(Picture::File(path));
            }
            // Live wallpapers leave a copy of a frame here, and so does Windows itself.
            if let Some(a) = std::env::var_os("APPDATA") {
                let p = std::path::Path::new(&a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
                if !path.is_empty() && p.is_file() {
                    return Ok(Picture::File(p.to_string_lossy().into_owned()));
                }
            }
            let c = d.GetBackgroundColor()?.0;
            Ok(Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8))
        }
    };
    read().unwrap_or(Picture::Colour(20, 22, 30))
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    let plain = |r: u8, g: u8, b: u8| Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) };
    match p {
        Picture::Colour(r, g, b) => plain(*r, *g, *b),
        Picture::File(f) => match image::load(f, w.max(h) * 2) {
            Ok(i) => crop(&i, w, h),
            Err(_) => plain(20, 22, 30),
        },
    }
}
/// The middle of a picture, as large as it can be at this shape.
pub fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

/// Framing modes supported by Windows' desktop wallpaper API.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WallpaperFit {
    #[default]
    Fill,
    Fit,
    Stretch,
    Tile,
    Center,
    Span,
}
impl WallpaperFit {
    pub const ALL: [WallpaperFit; 6] = [Self::Fill, Self::Fit, Self::Stretch, Self::Tile, Self::Center, Self::Span];
    fn to_win(self) -> DESKTOP_WALLPAPER_POSITION {
        match self {
            Self::Fill => DWPOS_FILL,
            Self::Fit => DWPOS_FIT,
            Self::Stretch => DWPOS_STRETCH,
            Self::Tile => DWPOS_TILE,
            Self::Center => DWPOS_CENTER,
            Self::Span => DWPOS_SPAN,
        }
    }
    fn from_win(p: DESKTOP_WALLPAPER_POSITION) -> Self {
        match p {
            DWPOS_FIT => Self::Fit,
            DWPOS_STRETCH => Self::Stretch,
            DWPOS_TILE => Self::Tile,
            DWPOS_CENTER => Self::Center,
            DWPOS_SPAN => Self::Span,
            _ => Self::Fill,
        }
    }
}

pub fn get_position() -> WallpaperFit {
    unsafe { desktop().and_then(|d| d.GetPosition()).map(WallpaperFit::from_win).unwrap_or_default() }
}

pub fn set_position(fit: WallpaperFit) -> bool {
    unsafe { desktop().and_then(|d| d.SetPosition(fit.to_win())).is_ok() }
}

pub fn set(path: &str) -> bool {
    set_on(path, None)
}

/// Apply a static image wallpaper to all monitors (`monitor_rect = None`) or to the monitor matching `(x, y)`.
pub fn set_on(path: &str, monitor_xy: Option<(i32, i32)>) -> bool {
    unsafe {
        let Ok(d) = desktop() else { return false };
        if let Some((x, y)) = monitor_xy {
            if let Ok(n) = d.GetMonitorDevicePathCount() {
                for i in 0..n {
                    let Ok(m) = d.GetMonitorDevicePathAt(i) else { continue };
                    let r: RECT = d.GetMonitorRECT(PCWSTR(m.0)).unwrap_or_default();
                    let hit = x >= r.left && x < r.right && y >= r.top && y < r.bottom;
                    let ok = if hit { d.SetWallpaper(PCWSTR(m.0), &HSTRING::from(path)).is_ok() } else { false };
                    CoTaskMemFree(Some(m.0 as _));
                    if hit {
                        return ok;
                    }
                }
            }
        }
        d.SetWallpaper(PCWSTR::null(), &HSTRING::from(path)).is_ok()
    }
}

/// The one after `now`, among those in the same folder if there are others in it, and the first after the last.
pub fn after<'a>(list: &'a [String], now: &str) -> Option<&'a String> {
    let folder = |p: &str| std::path::Path::new(p).parent().map(|d| d.to_string_lossy().to_lowercase());
    let same: Vec<&String> = list.iter().filter(|p| folder(p) == folder(now)).collect();
    let all = if same.len() > 1 { same } else { list.iter().collect() };
    let at = all.iter().position(|p| p.eq_ignore_ascii_case(now)).map_or(0, |i| i + 1);
    all.get(at % all.len().max(1)).copied()
}

/// The endings of pictures this computer can decode.
fn decodes(ending: &str) -> bool {
    static LIST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    smooth_core::live::PICTURES.contains(&ending)
        || smooth_core::live::MAYBE_PICTURES.contains(&ending) && LIST.get_or_init(|| image::endings().to_lowercase()).split(',').any(|e| e.trim_start_matches('.') == ending)
}
/// Can this be on the desktop, as a picture or as a film?
fn fits(p: &std::path::Path) -> bool {
    let ending = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    p.file_name().is_some_and(|n| !n.to_string_lossy().starts_with('.')) && (decodes(&ending) || moves(&p.to_string_lossy()))
}
/// Is it a film, or a picture that moves?
pub fn moves(path: &str) -> bool {
    crate::live::has_player()
        && (smooth_core::live::is_film(path)
            || path.to_lowercase().ends_with(".webp") && {
                let mut head = [0u8; 32];
                std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head)).is_ok() && smooth_core::live::webp_moves(&head)
            })
}

/// Pictures and films to choose from: those in `folder`, or without one those next to the current picture, in
/// Pictures\Wallpapers, and the ones that come with Windows.
pub fn choices(folder: &str, max: usize) -> Vec<String> {
    let mut dirs = vec![];
    if !folder.is_empty() {
        dirs.push(std::path::PathBuf::from(folder));
    } else {
        if let Picture::File(f) = current(0, 0) {
            dirs.extend(std::path::Path::new(&f).parent().filter(|p| !p.ends_with("Themes")).map(|p| p.to_path_buf()));
        }
        if let Some(h) = std::env::var_os("USERPROFILE") {
            dirs.push(std::path::Path::new(&h).join(r"Pictures\Wallpapers"));
        }
        if let Some(w) = std::env::var_os("WINDIR") {
            let web = std::path::Path::new(&w).join(r"Web\Wallpaper");
            dirs.extend(std::fs::read_dir(web).into_iter().flatten().flatten().map(|d| d.path()));
        }
    }
    let mut out: Vec<String> = vec![];
    for d in dirs {
        let files = std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path());
        let mut v: Vec<String> = files.filter(|p| fits(p)).map(|p| p.to_string_lossy().into_owned()).collect();
        v.sort_by_cached_key(|p| p.to_lowercase());
        for p in v {
            if out.len() == max {
                return out;
            }
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// What a film looks like: what Windows shows for it, or a picture taken by the player, which knows more formats.
pub fn film_picture(path: &str, max: u32) -> Option<Pixels> {
    if let Some(p) = crate::apps::thumbnail(path, max as i32) {
        return Some(p);
    }
    let about = std::fs::metadata(path).ok()?;
    let name = crate::util::sha256(format!("{path}|{}|{:?}", about.len(), about.modified().ok()).as_bytes());
    let all = crate::util::data_dir().join("cache").join("films");
    let (file, none) = (all.join(format!("{}.jpg", &name[..24])), all.join(format!("{}.none", &name[..24])));
    if !file.is_file() {
        // One player at a time is enough. Who waited may find the work done.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !file.is_file() {
            // What could not be taken is tried again the next day.
            let lately = |m: std::fs::Metadata| m.modified().ok()?.elapsed().ok().map(|t| t.as_secs() < 86_400);
            if std::fs::metadata(&none).ok().and_then(lately) == Some(true) {
                return None;
            }
            if std::fs::read_dir(&all).is_ok_and(|d| d.count() > 1200) {
                let _ = std::fs::remove_dir_all(&all);
            }
            let dir = all.join("new");
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).ok()?;
            let done = crate::live::take_picture(path, &dir);
            // Put in its place whole, or not at all.
            if std::fs::rename(dir.join("00000001.jpg"), &file).is_err() {
                if done {
                    let _ = std::fs::write(&none, b"");
                }
                return None;
            }
        }
    }
    image::load(&file.to_string_lossy(), max).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_picture_is_another_one_until_all_were_there() {
        let v = [r"C:\w\a.jpg", r"C:\w\b.jpg", r"C:\w\c.jpg", r"C:\Windows\x.jpg"].map(String::from);
        let next = |now: &str| after(&v, now).map(|s| s.as_str());
        assert_eq!((next(r"C:\w\a.jpg"), next(r"c:\W\B.jpg"), next(r"C:\w\c.jpg")), (Some(r"C:\w\b.jpg"), Some(r"C:\w\c.jpg"), Some(r"C:\w\a.jpg")));
        // Alone in its folder, or not in the list at all.
        assert_eq!((next(r"C:\Windows\x.jpg"), next("")), (Some(r"C:\w\a.jpg"), Some(r"C:\w\a.jpg")));
        assert_eq!(after(&[], "a"), None);
    }
}
