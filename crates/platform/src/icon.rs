//! The icons in program files, in the size they were drawn in. Windows' own way takes the nearest size
//! and stretches it roughly, and for a game Steam keeps no more than 32×32 pixels.
use crate::image::{self, Pixels};
use smooth_core::folder_search::{is_noise_binary, should_skip_dir};
use smooth_core::search::fold;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// One picture of an icon: its side, its colours in bits, and the number of the resource it is in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Face {
    side: u32,
    bits: u16,
    id: u16,
}

/// The pictures an icon consists of, from its directory in the file.
fn faces(dir: &[u8]) -> Vec<Face> {
    let n = dir.get(4..6).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let side = |b: u8| if b == 0 { 256 } else { b as u32 };
    dir.get(6..).unwrap_or(&[]).as_chunks::<14>().0.iter().take(n).map(|e| Face { side: side(e[0]), bits: u16::from_le_bytes([e[6], e[7]]), id: u16::from_le_bytes([e[12], e[13]]) }).collect()
}
/// The smallest one that need not be enlarged for `px`, or else the largest; of the same size the one with most colours.
fn best(faces: &[Face], px: u32) -> Option<Face> {
    let enough = faces.iter().filter(|f| f.side >= px).min_by_key(|f| (f.side, std::cmp::Reverse(f.bits)));
    enough.or_else(|| faces.iter().max_by_key(|f| (f.side, f.bits))).copied()
}

struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }
}
impl Module {
    /// Only as data: nothing of it runs.
    fn open(path: &str) -> Option<Module> {
        unsafe { LoadLibraryExW(&HSTRING::from(path), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).ok().map(Module) }
    }
    fn read(&self, name: PCWSTR, kind: PCWSTR) -> Option<&[u8]> {
        unsafe {
            let r = FindResourceW(Some(self.0), name, kind);
            if r.is_invalid() {
                return None;
            }
            let (len, at) = (SizeofResource(Some(self.0), r) as usize, LockResource(LoadResource(Some(self.0), r).ok()?) as *const u8);
            (!at.is_null() && len > 0).then(|| std::slice::from_raw_parts(at, len))
        }
    }
    /// The directory of an icon by its place in the file, or by its number when that is negative.
    fn icon(&self, index: i32) -> Option<&[u8]> {
        struct Search<'a> {
            of: &'a Module,
            left: i32,
            found: Option<&'a [u8]>,
        }
        unsafe extern "system" fn each(_: HMODULE, kind: PCWSTR, name: PCWSTR, at: isize) -> BOOL {
            let s = unsafe { &mut *(at as *mut Search) };
            if s.left == 0 {
                s.found = s.of.read(name, kind);
            }
            s.left -= 1;
            BOOL::from(s.left >= 0)
        }
        if index < 0 {
            return self.read(PCWSTR(index.unsigned_abs() as u16 as usize as *const u16), RT_GROUP_ICON);
        }
        let mut s = Search { of: self, left: index, found: None };
        let _ = unsafe { EnumResourceNamesW(Some(self.0), RT_GROUP_ICON, Some(each), &mut s as *mut Search as isize) };
        s.found
    }
}

/// An icon of a program for a place `px` wide, and how large the largest one in there is.
pub fn from_program(path: &str, index: i32, px: u32) -> Option<(Pixels, u32)> {
    let m = Module::open(path)?;
    let all = faces(m.icon(index)?);
    let face = best(&all, px)?;
    let bytes = m.read(PCWSTR(face.id as usize as *const u16), RT_ICON)?;
    let p = unsafe {
        let h = CreateIconFromResourceEx(bytes, true, 0x0003_0000, face.side as i32, face.side as i32, LR_DEFAULTCOLOR).ok()?;
        let p = image::from_hicon(h);
        let _ = DestroyIcon(h);
        p?
    };
    Some((image::fit(p, px), all.iter().map(|f| f.side).max().unwrap_or(0)))
}

/// The part of Steam's list of everything it knows (`appinfo.vdf`) that is about one app.
fn steam_entry(list: &mut (impl Read + Seek), app: u32) -> Option<Vec<u8>> {
    let number = |list: &mut dyn Read| {
        let mut b = [0u8; 4];
        list.read_exact(&mut b).ok().map(|_| u32::from_le_bytes(b))
    };
    let kind = number(list)?;
    // The last byte is the version. Since 41 there is the place of a table of names behind the head.
    if kind >> 8 != 0x07_5644 || !(39..=48).contains(&(kind & 0xff)) {
        return None;
    }
    list.seek(SeekFrom::Current(if kind & 0xff >= 41 { 12 } else { 4 })).ok()?;
    loop {
        let (id, size) = (number(list)?, number(list)?);
        if id == 0 {
            return None;
        }
        if id == app {
            let mut out = vec![];
            list.take(size.min(1 << 22) as u64).read_to_end(&mut out).ok()?;
            return Some(out);
        }
        list.seek(SeekFrom::Current(size as i64)).ok()?;
    }
}
/// Names of files that Steam makes from what is in them: 40 digits.
fn hashes(data: &[u8]) -> impl Iterator<Item = &str> {
    let digit = |b: &u8| matches!(b, b'0'..=b'9' | b'a'..=b'f');
    data.split(move |b| !digit(b)).filter(|s| s.len() == 40).filter_map(|s| std::str::from_utf8(s).ok())
}
/// The icon Steam puts on the desktop for a game.
pub fn of_steam(steam: &Path, app: &str, px: u32) -> Option<Pixels> {
    let mut list = std::io::BufReader::new(std::fs::File::open(steam.join("appcache/appinfo.vdf")).ok()?);
    let entry = steam_entry(&mut list, app.parse().ok()?)?;
    let file = hashes(&entry).map(|h| steam.join(format!("steam/games/{h}.ico"))).find(|f| f.is_file())?;
    let p = image::load(&file.to_string_lossy(), 0).ok()?;
    (p.w >= 48).then(|| image::fit(p, px))
}

/// Letters and digits only, for comparing names.
fn plain(s: &str) -> String {
    s.chars().map(fold).filter(|c| c.is_alphanumeric()).collect()
}
/// How much the name of a program looks like that of its game: the smaller the better.
fn unlike(file: &str, game: &str) -> u8 {
    let (f, g) = (plain(file.rsplit_once('.').map_or(file, |f| f.0)), plain(game));
    let initials: String = game.split_whitespace().filter_map(|w| w.chars().next()).map(fold).collect();
    match () {
        _ if f == g => 0,
        _ if !g.is_empty() && (f.starts_with(&g) || f.len() > 2 && g.starts_with(&f)) => 1,
        _ if f.len() > 2 && (f.contains(&g) || g.contains(&f) || initials.len() > 2 && f.starts_with(&initials)) => 2,
        _ => 3,
    }
}

/// The icon of the game that is installed in a folder.
pub fn of_game(dir: &Path, name: &str, px: u32) -> Option<Pixels> {
    let mut found: Vec<(u8, usize, PathBuf)> = vec![];
    let (mut open, mut left) = (vec![(dir.to_path_buf(), 0)], 4_000);
    while let Some((d, depth)) = open.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            left -= 1;
            if left < 0 {
                open.clear();
                break;
            }
            let (file, path) = (e.file_name().to_string_lossy().into_owned(), e.path());
            // Not through links, which may lead anywhere.
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() && depth < 5 && !should_skip_dir(&file, &path.to_string_lossy()) {
                open.push((path, depth + 1));
            } else if kind.is_file() && file.to_ascii_lowercase().ends_with(".exe") && !is_noise_binary(&file) {
                found.push((unlike(&file, name), depth, path));
            }
        }
    }
    found.sort();
    let mut icons = found.iter().take(8).filter_map(|f| from_program(&f.2.to_string_lossy(), 0, px));
    // Smaller ones are no better than what Steam has.
    icons.find(|i| i.1 >= 48).map(|i| i.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn takes_the_size_that_fits() {
        let face = |side, bits, id| Face { side, bits, id };
        let mut dir = vec![0, 0, 1, 0, 3, 0];
        for (side, bits, id) in [(32u8, 32u16, 1u16), (0, 32, 2), (48, 8, 3)] {
            dir.extend([side, side, 0, 0, 1, 0]);
            dir.extend(bits.to_le_bytes());
            dir.extend(1000u32.to_le_bytes());
            dir.extend(id.to_le_bytes());
        }
        let all = faces(&dir);
        assert_eq!(all, [face(32, 32, 1), face(256, 32, 2), face(48, 8, 3)]);
        assert_eq!((best(&all, 64), best(&all, 40), best(&all, 32)), (Some(all[1]), Some(all[2]), Some(all[0])));
        assert_eq!(best(&all[..1], 64), Some(all[0]));
        assert_eq!(best(&[face(48, 8, 1), face(48, 32, 2)], 40), Some(face(48, 32, 2)));
        // Whatever is in a broken file, it is no reason to crash.
        for cut in 0..dir.len() {
            faces(&dir[..cut]);
        }
        assert_eq!(faces(&[0, 0, 1, 0, 255, 255]), []);
    }
    #[test]
    fn a_program_has_a_sharp_icon() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let explorer = format!(r"{}\explorer.exe", std::env::var("SystemRoot").unwrap());
        for px in [32, 64, 96] {
            let (p, largest) = from_program(&explorer, 0, px).unwrap();
            assert_eq!((p.w, p.h, largest), (px, px, 256));
        }
        assert!(from_program(&explorer, 9999, 64).is_none() && from_program(r"C:\nowhere\x.exe", 0, 64).is_none());
    }
    #[test]
    fn finds_a_game_in_the_list_of_steam() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        for version in [0x0756_4428u32, 0x0756_4429] {
            let mut list = version.to_le_bytes().to_vec();
            list.extend(vec![0; if version & 0xff == 0x29 { 12 } else { 4 }]);
            for (id, text) in [(10u32, "nothing here"), (20, &format!("icon\0{hash}\0abc"))] {
                list.extend(id.to_le_bytes());
                list.extend((text.len() as u32).to_le_bytes());
                list.extend(text.as_bytes());
            }
            list.extend([0; 4]);
            let of = |l: &[u8], app| steam_entry(&mut std::io::Cursor::new(l), app);
            assert_eq!(hashes(&of(&list, 20).unwrap()).collect::<Vec<_>>(), [hash]);
            assert_eq!(hashes(&of(&list, 10).unwrap()).count(), 0);
            assert!(of(&list, 30).is_none() && of(b"something else entirely", 10).is_none());
            for cut in 0..list.len() {
                of(&list[..cut], 20);
            }
        }
    }
    #[test]
    fn finds_the_program_that_is_the_game() {
        let rank = |f: &str| unlike(f, "The Witcher 3: Wild Hunt");
        assert!(unlike("RocketLeague.exe", "Rocket League") < unlike("Helper.exe", "Rocket League"));
        assert!(unlike("MarvelRivals_Launcher.exe", "Marvel Rivals") < unlike("tool.exe", "Marvel Rivals"));
        assert!(rank("witcher3.exe") < rank("editor.exe"));
        assert!(unlike("tslgame.exe", "PUBG") == 3 && unlike("ab.exe", "abacus") == 3);
    }
}
