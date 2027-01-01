//! What another program hands over when something of it is let go on us. Files are the easy case. A browser, a mail program, an
//! open zip folder or a phone has none to point at: it only describes them, and whoever wants them reads them out of it.
use smooth_core::shelf::{safe_name, safe_path};
use smooth_platform::clipboard;
use smooth_platform::util::data_dir;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::StructuredStorage::StgCreateDocfile;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::*;

/// More than this in one go is a mistake, or somebody means harm.
const MOST: usize = 5000;
/// Files another program keeps in the temporary folder are often gone the moment they were let go. Larger ones are not copied:
/// until that is done, everything else waits.
const COPIED: u64 = 256 << 20;
const COPIED_FILES: usize = 2000;

/// What was let go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fell {
    pub files: Vec<String>,
    pub text: Option<String>,
    /// An address, and what the page calls itself.
    pub link: Option<(String, String)>,
    pub later: Option<Later>,
    /// How many files the other program named and did not hand over.
    pub lost: usize,
}
/// Files that take their time, from a program that waits for us to read them on another thread.
#[derive(Clone)]
pub struct Later(Arc<Mutex<Option<Waiting>>>);
struct Waiting {
    data: AgileReference<IDataObject>,
    asks: AgileReference<IDataObjectAsyncCapability>,
    took: bool,
}
impl Drop for Waiting {
    /// The other program must hear of the end, whatever that is.
    fn drop(&mut self) {
        let (hr, effect) = if self.took { (S_OK, DROPEFFECT_COPY) } else { (E_ABORT, DROPEFFECT_NONE) };
        if let Ok(a) = self.asks.resolve() {
            unsafe {
                let _ = a.EndOperation(hr, None, effect.0);
            }
        }
    }
}
impl Later {
    fn new(d: &IDataObject) -> Option<Later> {
        let a: IDataObjectAsyncCapability = d.cast().ok()?;
        unsafe {
            if !a.GetAsyncMode().ok()?.as_bool() {
                return None;
            }
            let (data, asks) = (AgileReference::new(d).ok()?, AgileReference::new(&a).ok()?);
            a.StartOperation(None).ok()?;
            Some(Later(Arc::new(Mutex::new(Some(Waiting { data, asks, took: false })))))
        }
    }
    /// Slow; on a thread of its own that has started OLE.
    /// Says too how many could not be read.
    pub fn read(self) -> (Vec<String>, usize) {
        let Some(mut w) = self.0.lock().unwrap_or_else(|e| e.into_inner()).take() else { return (vec![], 0) };
        let got = w.data.resolve().map(|d| described(&d, &new_place())).unwrap_or_default();
        w.took = !got.0.is_empty() && got.1 == 0;
        got
    }
}
impl std::fmt::Debug for Later {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Later")
    }
}
impl PartialEq for Later {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

/// Where files that exist nowhere else are kept.
pub fn place() -> PathBuf {
    data_dir().join("shelf")
}
fn new_place() -> PathBuf {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros());
    place().join(format!("{n:x}"))
}

fn named(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}
fn format(cf: u16, lindex: i32, tymed: i32) -> FORMATETC {
    FORMATETC { cfFormat: cf, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex, tymed: tymed as u32 }
}
fn in_memory(cf: u16) -> FORMATETC {
    format(cf, -1, TYMED_HGLOBAL.0)
}
/// Whether there is anything in it that we can keep.
pub fn useful(d: &IDataObject) -> bool {
    let all = [CF_HDROP.0, CF_UNICODETEXT.0, named(CFSTR_FILEDESCRIPTORW), named(CFSTR_INETURLW), named(CFSTR_SHELLIDLIST)];
    all.iter().any(|f| unsafe { d.QueryGetData(&in_memory(*f)) }.is_ok())
}
/// The memory of one format, for as long as `f` runs.
fn memory<R>(d: &IDataObject, cf: u16, f: impl FnOnce(HGLOBAL) -> Option<R>) -> Option<R> {
    unsafe {
        let mut m = d.GetData(&in_memory(cf)).ok()?;
        let r = if m.tymed == TYMED_HGLOBAL.0 as u32 { f(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        r
    }
}
fn bytes(h: HGLOBAL) -> Option<Vec<u8>> {
    unsafe {
        let (n, p) = (GlobalSize(h), GlobalLock(h) as *const u8);
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(h);
        Some(v)
    }
}
pub fn files(d: &IDataObject) -> Vec<String> {
    memory(d, CF_HDROP.0, |h| Some(clipboard::dropped(HDROP(h.0)))).unwrap_or_default()
}

/// Everything that can be had out of it. `keeps`: it stays with us, so what would be gone in a moment is copied.
pub fn take(d: &IDataObject, keeps: bool) -> Fell {
    let list = files(d);
    if !list.is_empty() {
        let list = if keeps { lasting(list) } else { list };
        return Fell { files: list, ..Default::default() };
    }
    let text = memory(d, CF_UNICODETEXT.0, |h| unsafe { clipboard::text_in(h) }).filter(|t| !t.trim().is_empty());
    let what = descriptors(d);
    let url = memory(d, named(CFSTR_INETURLW), |h| unsafe { clipboard::text_in(h) }).or_else(|| text.clone()).and_then(|t| smooth_core::shelf::link(&t).map(String::from));
    // A link comes with a small file that leads to it, and the name of that is the title of the page.
    let shortcut = match &what[..] {
        [] => Some(String::new()),
        [one] => one.name.to_ascii_lowercase().ends_with(".url").then(|| one.name[..one.name.len() - 4].to_string()),
        _ => None,
    };
    if let (Some(url), Some(title)) = (url, shortcut) {
        return Fell { link: Some((url, title)), ..Default::default() };
    }
    if !what.is_empty() && keeps {
        if let Some(l) = Later::new(d) {
            return Fell { later: Some(l), ..Default::default() };
        }
        let (files, lost) = described(d, &new_place());
        if !files.is_empty() || lost > 0 && text.is_none() {
            return Fell { files, lost, ..Default::default() };
        }
    }
    if text.is_none() {
        return Fell { files: of_windows(d), ..Default::default() };
    }
    Fell { text, ..Default::default() }
}

/// Things of Windows that are no files, such as an app from Start.
fn of_windows(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(all) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(d) else { return vec![] };
        let n = all.GetCount().unwrap_or(0).min(MOST as u32);
        (0..n)
            .filter_map(|i| {
                let name = all.GetItemAt(i).ok()?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
                let s = name.to_string().ok();
                CoTaskMemFree(Some(name.0 as _));
                // The id of an app, such as `Chrome`, says by itself nothing about where it is from.
                s.map(|s| if !s.contains(['\\', ':']) { format!("shell:AppsFolder\\{s}") } else { s })
            })
            .collect()
    }
}

struct Described {
    name: String,
    folder: bool,
    size: Option<u64>,
}
fn descriptors(d: &IDataObject) -> Vec<Described> {
    memory(d, named(CFSTR_FILEDESCRIPTORW), |h| bytes(h).map(|b| parse(&b))).unwrap_or_default().0
}
/// `b` comes from another program: its number of files may be a lie. Says too how many were too many.
fn parse(b: &[u8]) -> (Vec<Described>, usize) {
    let one = std::mem::size_of::<FILEDESCRIPTORW>();
    let Some((head, rest)) = b.split_at_checked(4) else { return (vec![], 0) };
    let n = (u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize).min(rest.len() / one);
    let list = rest
        .chunks_exact(one)
        .take(n.min(MOST))
        .map(|c| {
            let f = unsafe { std::ptr::read_unaligned(c.as_ptr() as *const FILEDESCRIPTORW) };
            let (name, flags, attributes) = (f.cFileName, f.dwFlags, f.dwFileAttributes);
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            Described {
                name: String::from_utf16_lossy(&name[..end]),
                folder: flags & FD_ATTRIBUTES.0 as u32 != 0 && attributes & 0x10 != 0,
                size: (flags & FD_FILESIZE.0 as u32 != 0).then_some((f.nFileSizeHigh as u64) << 32 | f.nFileSizeLow as u64),
            }
        })
        .collect();
    (list, n.saturating_sub(MOST))
}
/// `path`, or `path (2)` if that is taken: two mails may have the same subject.
fn free(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let part = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned());
    let (stem, ext) = (part(path.file_stem()).unwrap_or_default(), part(path.extension()).map_or(String::new(), |e| format!(".{e}")));
    (2..).map(|n| path.with_file_name(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(path)
}
/// Read them into `dir`. Says what is in there then, without what lies in folders of its own, and how many could not be read.
fn described(d: &IDataObject, dir: &Path) -> (Vec<String>, usize) {
    let (list, mut lost) = memory(d, named(CFSTR_FILEDESCRIPTORW), |h| bytes(h).map(|b| parse(&b))).unwrap_or_default();
    let (mut top, mut read): (Vec<PathBuf>, usize) = (vec![], 0);
    for (i, f) in list.iter().enumerate() {
        let Some(name) = safe_path(&f.name) else {
            lost += 1;
            continue;
        };
        let path = if f.folder { dir.join(&name) } else { free(dir.join(&name)) };
        let ok = if f.folder {
            std::fs::create_dir_all(&path).is_ok()
        } else {
            let made = path.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok());
            let ok = made && contents(d, i as i32, f.size, &path).is_some();
            if ok {
                from_outside(&path);
            } else if made {
                let _ = std::fs::remove_file(&path);
            }
            ok
        };
        lost += !ok as usize;
        read += (ok && !f.folder) as usize;
        let first = path.strip_prefix(dir).ok().and_then(|p| p.components().next()).map(|c| dir.join(c));
        if let Some(t) = first.filter(|t| ok && !top.contains(t)) {
            top.push(t);
        }
    }
    // Folders with nothing of what was in them are of no use to anybody.
    if top.is_empty() || read == 0 && lost > 0 {
        let _ = std::fs::remove_dir_all(dir);
        top.clear();
    }
    (top.iter().map(|p| p.to_string_lossy().into_owned()).collect(), lost)
}
fn contents(d: &IDataObject, i: i32, size: Option<u64>, to: &Path) -> Option<()> {
    unsafe {
        let want = format(named(CFSTR_FILECONTENTS), i, TYMED_ISTREAM.0 | TYMED_HGLOBAL.0 | TYMED_ISTORAGE.0);
        let mut m = d.GetData(&want).ok()?;
        let done = match TYMED(m.tymed as i32) {
            TYMED_ISTREAM => (*m.u.pstm).as_ref().and_then(|s| copy(s, size, to)),
            TYMED_HGLOBAL => bytes(m.u.hGlobal).and_then(|b| {
                // The memory may be a little larger than what is in it.
                let n = size.map_or(b.len(), |n| n as usize);
                std::fs::write(to, b.get(..n)?).ok()
            }),
            // A mail of Outlook is a storage and becomes a .msg file.
            TYMED_ISTORAGE => (*m.u.pstg).as_ref().and_then(|s| {
                let out = StgCreateDocfile(&HSTRING::from(to), STGM_CREATE | STGM_READWRITE | STGM_SHARE_EXCLUSIVE, None).ok()?;
                s.CopyTo(None, None, &out).ok()?;
                out.Commit(STGC_DEFAULT.0 as u32).ok()
            }),
            _ => None,
        };
        ReleaseStgMedium(&mut m);
        done
    }
}
fn copy(s: &IStream, size: Option<u64>, to: &Path) -> Option<()> {
    // Some hand it over the way they wrote it: with its position at the end.
    unsafe {
        let _ = s.Seek(0, STREAM_SEEK_SET, None);
    }
    let mut sum = 0u64;
    let mut out = std::fs::File::create_new(to).ok()?;
    let mut buf = vec![0u8; 256 << 10];
    loop {
        let mut n = 0u32;
        let hr = unsafe { s.Read(buf.as_mut_ptr() as _, buf.len() as u32, Some(&mut n)) };
        if hr.is_err() {
            return None;
        }
        if n == 0 {
            // Less than it said: the phone was unplugged, or the connection is gone.
            return (sum >= size.unwrap_or(0)).then_some(());
        }
        sum += n as u64;
        out.write_all(buf.get(..n as usize)?).ok()?;
    }
}
/// Mark it like a download, so that Windows asks before it runs.
fn from_outside(path: &Path) {
    let mut s = path.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    let _ = std::fs::write(s, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// Copies nothing on the shelf leads to, such as those that were only sent on. Not those of the last hour: somebody may be at it.
pub fn orphans(used: &[String]) -> Vec<String> {
    left_over(&place(), used, std::time::Duration::from_secs(3600))
}
fn left_over(place: &Path, used: &[String], old: std::time::Duration) -> Vec<String> {
    let all = std::fs::read_dir(place).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let old = |e: &std::fs::DirEntry| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d >= old));
    // Windows does not care how a path is spelled.
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let wanted = |p: &Path| used.iter().any(|u| low(Path::new(u)).starts_with(low(p)));
    all.filter(|e| old(e) && !wanted(&e.path())).map(|e| e.path().to_string_lossy().into_owned()).collect()
}

/// Files in the temporary folder belong to a program that may delete them at once, as 7-Zip does.
fn lasting(list: Vec<String>) -> Vec<String> {
    let temp = std::env::temp_dir();
    let temp = std::fs::canonicalize(&temp).unwrap_or(temp);
    let (mut left, mut count, mut dir) = (COPIED, COPIED_FILES, None);
    list.into_iter()
        .map(|f| {
            let p = Path::new(&f);
            if !std::fs::canonicalize(p).is_ok_and(|r| r.starts_with(&temp)) {
                return f;
            }
            let Some(name) = p.file_name().and_then(|n| safe_name(&n.to_string_lossy())) else { return f };
            let Some(n) = weigh(p, left, &mut count) else { return f };
            let to = free(dir.get_or_insert_with(new_place).join(name));
            if copy_all(p, &to).is_err() {
                let _ = if to.is_dir() { std::fs::remove_dir_all(&to) } else { std::fs::remove_file(&to) };
                return f;
            }
            left -= n;
            to.to_string_lossy().into_owned()
        })
        .collect()
}
/// How large it is with everything in it, if that is no more than `most` in no more than `files`.
fn weigh(p: &Path, most: u64, files: &mut usize) -> Option<u64> {
    *files = files.checked_sub(1)?;
    let m = std::fs::symlink_metadata(p).ok()?;
    if !m.is_dir() {
        return (m.is_file() && m.len() <= most).then_some(m.len());
    }
    let mut sum = 0;
    for e in std::fs::read_dir(p).ok()?.flatten() {
        sum += weigh(&e.path(), most - sum, files)?;
    }
    Some(sum)
}
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    if !from.is_dir() {
        return std::fs::copy(from, to).map(|_| ());
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        copy_all(&e.path(), &to.join(e.file_name()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::ManuallyDrop;

    /// A program with files that exist only in its memory, and perhaps a link and a text.
    #[implement(IDataObject)]
    struct Program {
        files: Vec<(&'static str, Option<&'static [u8]>)>,
        words: Vec<(u16, &'static str)>,
        as_stream: bool,
    }
    fn global(b: &[u8]) -> STGMEDIUM {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, b.len().max(1)).unwrap();
            std::ptr::copy_nonoverlapping(b.as_ptr(), GlobalLock(h) as *mut u8, b.len());
            let _ = GlobalUnlock(h);
            STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: h }, pUnkForRelease: ManuallyDrop::new(None) }
        }
    }
    impl IDataObject_Impl for Program_Impl {
        fn GetData(&self, f: *const FORMATETC) -> Result<STGMEDIUM> {
            let f = unsafe { *f };
            if let Some((_, t)) = self.words.iter().find(|w| w.0 == f.cfFormat) {
                return Ok(global(&t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>()));
            }
            if f.cfFormat == named(CFSTR_FILEDESCRIPTORW) && !self.files.is_empty() {
                let mut b = (self.files.len() as u32).to_le_bytes().to_vec();
                for (name, data) in &self.files {
                    let mut d = FILEDESCRIPTORW {
                        dwFlags: (FD_ATTRIBUTES.0 | FD_FILESIZE.0) as u32,
                        dwFileAttributes: if data.is_none() { 0x10 } else { 0x80 },
                        nFileSizeLow: data.map_or(0, |d| d.len() as u32),
                        ..Default::default()
                    };
                    let mut wide = [0u16; 260];
                    name.encode_utf16().enumerate().for_each(|(i, c)| wide[i] = c);
                    d.cFileName = wide;
                    b.extend(unsafe { std::slice::from_raw_parts(&d as *const _ as *const u8, std::mem::size_of_val(&d)) });
                }
                return Ok(global(&b));
            }
            if f.cfFormat == named(CFSTR_FILECONTENTS) {
                let b = self.files.get(f.lindex as usize).and_then(|f| f.1).ok_or(E_INVALIDARG)?;
                if self.as_stream {
                    let s = unsafe { SHCreateMemStream(Some(b)) };
                    return Ok(STGMEDIUM { tymed: TYMED_ISTREAM.0 as u32, u: STGMEDIUM_0 { pstm: ManuallyDrop::new(s) }, pUnkForRelease: ManuallyDrop::new(None) });
                }
                return Ok(global(b));
            }
            Err(DV_E_FORMATETC.into())
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn QueryGetData(&self, f: *const FORMATETC) -> HRESULT {
            let cf = unsafe { (*f).cfFormat };
            if self.words.iter().any(|w| w.0 == cf) || cf == named(CFSTR_FILEDESCRIPTORW) && !self.files.is_empty() {
                S_OK
            } else {
                DV_E_FORMATETC
            }
        }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
            E_NOTIMPL
        }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EnumFormatEtc(&self, _: u32) -> Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
            Err(E_NOTIMPL.into())
        }
        fn DUnadvise(&self, _: u32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }
    fn program(files: Vec<(&'static str, Option<&'static [u8]>)>, words: Vec<(u16, &'static str)>, as_stream: bool) -> IDataObject {
        Program { files, words, as_stream }.into()
    }

    #[test]
    fn files_out_of_another_program_land_in_our_folder_and_nowhere_else() {
        for as_stream in [false, true] {
            let dir = std::env::temp_dir().join(format!("smoove-in-{}-{as_stream}", std::process::id()));
            let home = dir.join("a");
            let d = program(
                vec![("one.txt", Some(b"hello")), ("Trip", None), (r"Trip\two.bin", Some(&[7; 300_000])), (r"..\out.txt", Some(b"bad")), (r"..\..\x\out.txt", Some(b"bad")), ("empty.txt", Some(b""))],
                vec![],
                as_stream,
            );
            assert!(useful(&d));
            let (got, lost) = described(&d, &home);
            assert_eq!(lost, 2, "those that lead out of it");
            let names: Vec<_> = got.iter().map(|g| Path::new(g).strip_prefix(&home).unwrap().to_string_lossy().into_owned()).collect();
            assert_eq!(names, ["one.txt", "Trip", "empty.txt"]);
            assert_eq!(std::fs::read(home.join("one.txt")).unwrap(), b"hello");
            assert_eq!(std::fs::read(home.join(r"Trip\two.bin")).unwrap(), [7; 300_000]);
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing beside it");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    #[test]
    fn two_of_the_same_name_are_two_and_what_fails_is_counted() {
        let dir = std::env::temp_dir().join(format!("smoove-same-{}", std::process::id()));
        let d = program(vec![("Re.msg", Some(b"one")), ("Re.msg", Some(b"two")), ("Trip", None)], vec![], true);
        let (got, lost) = described(&d, &dir);
        assert_eq!((got.len(), lost), (3, 0));
        assert_eq!(std::fs::read(dir.join("Re (2).msg")).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&dir);
        // A stream that stands at its end, and one that is shorter than it should be.
        let s = unsafe { SHCreateMemStream(Some(b"hello")) }.unwrap();
        unsafe { s.Seek(0, STREAM_SEEK_END, None) }.unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        assert!(copy(&s, Some(5), &dir.join("a")).is_some());
        assert_eq!(std::fs::read(dir.join("a")).unwrap(), b"hello");
        assert!(copy(&s, Some(6), &dir.join("b")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn copies_nobody_has_are_found() {
        let dir = std::env::temp_dir().join(format!("smoove-orphan-{}", std::process::id()));
        for d in ["1a", "1b"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let used = [dir.join(r"1a\x.txt").to_string_lossy().into_owned()];
        assert_eq!(left_over(&dir, &used, std::time::Duration::ZERO), [dir.join("1b").to_string_lossy()]);
        assert!(left_over(&dir, &used, std::time::Duration::from_secs(60)).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_link_is_a_link_and_a_picture_of_a_page_is_a_file() {
        let url = named(CFSTR_INETURLW);
        let d = program(vec![("A page.url", Some(b"[InternetShortcut]"))], vec![(url, "https://example.com/a"), (CF_UNICODETEXT.0, "https://example.com/a")], true);
        assert_eq!(take(&d, true), Fell { link: Some(("https://example.com/a".into(), "A page".into())), ..Default::default() });
        let d = program(vec![], vec![(CF_UNICODETEXT.0, "https://example.com/b")], true);
        assert_eq!(take(&d, true).link, Some(("https://example.com/b".into(), String::new())));
        let d = program(vec![], vec![(CF_UNICODETEXT.0, "just words")], true);
        assert_eq!(take(&d, true), Fell { text: Some("just words".into()), ..Default::default() });
        // Nothing is written for something that is not kept.
        let d = program(vec![("photo.png", Some(b"x"))], vec![(url, "https://example.com/photo.png")], true);
        assert!(take(&d, false).files.is_empty());
    }
    #[test]
    fn a_lie_about_the_number_of_files_does_no_harm() {
        assert!(parse(&[]).0.is_empty() && parse(&[1, 0]).0.is_empty() && parse(&u32::MAX.to_le_bytes()).0.is_empty());
        let mut b = u32::MAX.to_le_bytes().to_vec();
        b.extend([0xff; std::mem::size_of::<FILEDESCRIPTORW>()]);
        b.extend([0xff; 100]);
        let (list, lost) = parse(&b);
        assert_eq!((list.len(), lost), (1, 0));
    }
    #[test]
    fn what_lies_in_the_temporary_folder_is_weighed_first() {
        let dir = std::env::temp_dir().join(format!("smoove-weigh-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("a"), [0; 100]).unwrap();
        std::fs::write(dir.join(r"in\b"), [0; 50]).unwrap();
        let weigh = |p: &Path, most, files: usize| weigh(p, most, &mut { files });
        assert_eq!((weigh(&dir, 1000, 9), weigh(&dir, 150, 9), weigh(&dir, 149, 9), weigh(&dir, 1000, 3)), (Some(150), Some(150), None, None));
        let to = dir.with_extension("copy");
        copy_all(&dir, &to).unwrap();
        assert_eq!(weigh(&to, 1000, 9), Some(150));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&to);
    }
}
