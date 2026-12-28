//! Which programs open a kind of file, as Windows lists them under *Open with*.
use std::path::Path;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

/// These start something instead of showing a file, so nobody opens them by dropping them somewhere.
const RUN: &[&str] = &["exe", "com", "bat", "cmd", "msi", "msix", "appx", "scr", "pif", "lnk", "url", "reg", "cpl", "msc", "hta", "application", "appref-ms"];
/// And these would run what is dropped on them.
const RUNNERS: &[&str] = &["cmd", "powershell", "pwsh", "wscript", "cscript", "mshta", "rundll32", "msiexec", "regedit", "regsvr32", "wsl", "bash"];

fn kind(file: &str) -> Option<String> {
    let p = Path::new(file);
    let e = p.extension()?.to_string_lossy().to_lowercase();
    (!RUN.contains(&e.as_str()) && !p.is_dir()).then(|| format!(".{e}"))
}
unsafe fn handlers(ext: &str) -> Vec<(String, IAssocHandler)> {
    unsafe {
        let mut out = vec![];
        let Ok(all) = SHAssocEnumHandlers(&HSTRING::from(ext), ASSOC_FILTER_NONE) else { return out };
        let mut one = [None];
        while all.Next(&mut one, None).is_ok() {
            let Some(h) = one[0].take() else { break };
            let Ok(p) = h.GetName() else { continue };
            let name = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
            if !RUNNERS.contains(&crate::util::file_stem(&name).to_lowercase().as_str()) {
                out.push((name, h));
            }
        }
        out
    }
}
/// Those that open every one of these files: programs by their path, store apps by their id. Asks the shell, so not for the
/// thread that draws.
pub fn all(files: &[String]) -> Vec<String> {
    let mut kinds: Vec<_> = files.iter().map(|f| kind(f)).collect();
    kinds.sort();
    kinds.dedup();
    let mut out: Option<Vec<String>> = None;
    for k in kinds {
        let Some(k) = k else { return vec![] };
        let names: Vec<String> = unsafe { handlers(&k) }.into_iter().map(|h| h.0).collect();
        out = Some(match out {
            None => names,
            Some(v) => v.into_iter().filter(|a| names.iter().any(|b| same(a, b))).collect(),
        });
    }
    out.unwrap_or_default()
}
pub fn same(a: &str, b: &str) -> bool {
    !a.is_empty() && a.replace('/', "\\").eq_ignore_ascii_case(&b.replace('/', "\\"))
}
/// Open files with the one of these names that Windows lists for them. `data` makes the object that is handed over. Never
/// runs a file, and never puts a command line together. On a thread with an apartment of its own.
pub fn open(files: &[String], with: &[String], data: impl Fn(&[String]) -> Result<IDataObject>) -> bool {
    let mut kinds: Vec<(String, Vec<String>)> = vec![];
    for f in files {
        let Some(k) = kind(f) else { return false };
        match kinds.iter_mut().find(|x| x.0 == k) {
            Some(x) => x.1.push(f.clone()),
            None => kinds.push((k, vec![f.clone()])),
        }
    }
    !kinds.is_empty()
        && kinds.iter().all(|(k, f)| unsafe {
            let Some((_, h)) = handlers(k).into_iter().find(|h| with.iter().any(|w| same(w, &h.0))) else { return false };
            data(f).is_ok_and(|d| h.Invoke(&d).is_ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn on_its_own<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::spawn(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            f()
        })
        .join()
        .unwrap()
    }
    #[test]
    fn what_runs_is_opened_by_nobody() {
        for f in ["a.exe", "a.BAT", "a.lnk", "a.msi", "noend", r"C:\Windows"] {
            assert_eq!(kind(f), None, "{f}");
        }
        assert_eq!(kind(r"C:\x\A.TXT").as_deref(), Some(".txt"));
        assert!(on_its_own(|| all(&["a.txt".into(), "b.exe".into()])).is_empty());
        assert!(!on_its_own(|| open(&["a.exe".into()], &["x".into()], |_| panic!("not even asked"))));
        assert!(!on_its_own(|| open(&["a.txt".into()], &[r"C:\nobody.exe".into()], |_| panic!("nobody opens it"))));
    }
    #[test]
    fn windows_knows_who_opens_text() {
        let v = on_its_own(|| all(&["a.txt".into()]));
        assert!(v.iter().any(|n| n.to_lowercase().contains("notepad")), "{v:?}");
        assert!(!v.iter().any(|n| n.to_lowercase().contains("powershell")));
        // Whoever opens both is among those who open one.
        let both = on_its_own(|| all(&["a.txt".into(), "b.png".into()]));
        assert!(both.iter().all(|b| v.iter().any(|a| same(a, b))));
    }
    /// `SMOOVE_OPENER`: a program that is registered for the kind of `SMOOVE_OPEN`, files with | between them.
    #[test]
    #[ignore = "opens files with a program"]
    fn open_them() {
        let (with, files) = (std::env::var("SMOOVE_OPENER").unwrap(), std::env::var("SMOOVE_OPEN").unwrap());
        let files: Vec<String> = files.split('|').map(String::from).collect();
        let v = on_its_own({
            let f = files.clone();
            move || all(&f)
        });
        assert!(v.iter().any(|h| same(h, &with)), "{v:?}");
        let data = |f: &[String]| unsafe {
            let ids: Vec<_> = f.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p)) as *const Common::ITEMIDLIST).collect();
            SHCreateShellItemArrayFromIDLists(&ids)?.BindToHandler(None, &BHID_DataObject)
        };
        assert!(on_its_own(move || open(&files, &[with], data)));
    }
    #[test]
    #[ignore = "prints the programs of whoever runs it"]
    fn list_them() {
        for e in ["a.txt", "a.png", "a.mp4", "a.html", "a.rs"] {
            println!("{e}: {:#?}", on_its_own(move || all(&[e.into()])));
        }
    }
}
