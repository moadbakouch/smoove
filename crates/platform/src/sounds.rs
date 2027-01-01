//! Puts other sounds in the place of those of Windows, and plays them to somebody who chooses.
use crate::match_win;
use crate::util::{self, data_dir};
use smooth_core::match_win::{Part, RegTarget, RegValue};
use smooth_core::sounds::{own_file, Choice, SoundEvent, SoundSet, Sounds};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};
use windows::core::*;
use windows::Foundation::TimeSpan;
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use windows::Win32::Foundation::{LocalFree, HLOCAL, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT, SND_SYSTEM};
use windows::Win32::Security::Authorization::{
    ConvertStringSidToSidW, GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W, GRANT_ACCESS, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows::Win32::Security::{ACL, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE, PSECURITY_DESCRIPTOR, PSID};
use windows::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

fn dir() -> PathBuf {
    data_dir().join("sounds")
}

/// Grant Read & Execute to `ALL APPLICATION PACKAGES` (`S-1-15-2-1`), `ALL RESTRICTED APPLICATION PACKAGES`
/// (`S-1-15-2-2`), and `NT AUTHORITY\LOCAL SERVICE` (`S-1-5-19`) on `path` so Windows 11's AppContainer
/// toast host (`ShellExperienceHost.exe`) and `Audiosrv` can read custom `.wav` files in `%LOCALAPPDATA%`.
/// Requires no Administrator privileges because the current user owns their `%LOCALAPPDATA%\Smoove\sounds` folder.
fn grant_windows_audio_read(path: &Path, inherit: bool) -> bool {
    const SIDS: [PCWSTR; 3] = [w!("S-1-15-2-1"), w!("S-1-15-2-2"), w!("S-1-5-19")];
    unsafe {
        let mut sids = Vec::with_capacity(SIDS.len());
        for s in SIDS {
            let mut sid = PSID::default();
            if ConvertStringSidToSidW(s, &mut sid).is_ok() && !sid.0.is_null() {
                sids.push(sid);
            }
        }
        if sids.is_empty() {
            return false;
        }
        let path_h = HSTRING::from(path.as_os_str());
        let mut old_dacl: *mut ACL = std::ptr::null_mut();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let got = GetNamedSecurityInfoW(&path_h, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(&mut old_dacl), None, &mut sd);
        if got.is_err() {
            for sid in sids {
                let _ = LocalFree(Some(HLOCAL(sid.0)));
            }
            return false;
        }
        let inheritance = if inherit { OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE } else { Default::default() };
        let entries: Vec<EXPLICIT_ACCESS_W> = sids
            .iter()
            .map(|&sid| EXPLICIT_ACCESS_W {
                grfAccessPermissions: (FILE_GENERIC_READ | FILE_GENERIC_EXECUTE).0,
                grfAccessMode: GRANT_ACCESS,
                grfInheritance: inheritance,
                Trustee: TRUSTEE_W {
                    pMultipleTrustee: std::ptr::null_mut(),
                    MultipleTrusteeOperation: Default::default(),
                    TrusteeForm: TRUSTEE_IS_SID,
                    TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
                    ptstrName: PWSTR(sid.0 as *mut u16),
                },
            })
            .collect();
        let mut new_dacl: *mut ACL = std::ptr::null_mut();
        let ok = SetEntriesInAclW(Some(&entries), if old_dacl.is_null() { None } else { Some(old_dacl) }, &mut new_dacl).is_ok()
            && SetNamedSecurityInfoW(&path_h, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(new_dacl), None).is_ok();
        if !new_dacl.is_null() {
            let _ = LocalFree(Some(HLOCAL(new_dacl as *mut _)));
        }
        if !sd.0.is_null() {
            let _ = LocalFree(Some(HLOCAL(sd.0)));
        }
        for sid in sids {
            let _ = LocalFree(Some(HLOCAL(sid.0)));
        }
        ok
    }
}

/// Ensure `dir` (and any pre-existing `.wav` files inside it) can be read by Windows 11's AppContainer toast host.
fn ensure_dir_readable(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let _ = grant_windows_audio_read(dir, true);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("wav")) {
            let _ = grant_windows_audio_read(&p, false);
        }
    }
}

fn ensure_default_dir_readable_once(dir: &Path) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Relaxed) {
        ensure_dir_readable(dir);
    }
}

fn notify_sound_change() {
    let what = w!("AppEvents");
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(what.as_ptr() as isize), SMTO_ABORTIFHUNG, 500, None);
    }
}

/// The file with this sound, made when it is not there. `None` leaves it to Windows, and silence is an empty path.
fn file(dir: &Path, c: &Choice, e: SoundEvent, set: SoundSet) -> Option<PathBuf> {
    let set = match c {
        Choice::Silent => return Some(PathBuf::new()),
        Choice::Own(f) if dir.join(f).is_file() => return Some(dir.join(f)),
        // It was made on another PC, or is gone.
        Choice::Own(_) => set,
        Choice::Set(s) => *s,
    };
    // Somebody may be about to play the same one that is written here.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let wav = set.wav(e)?;
    let path = dir.join(format!("{}-{}.wav", set.key(), e.key()));
    if std::fs::read(&path).ok().as_deref() != Some(&*wav) {
        let _ = std::fs::create_dir_all(dir);
        if smooth_core::store::write_atomic(&path, &wav).is_err() && !path.is_file() {
            return None;
        }
        let _ = grant_windows_audio_read(&path, false);
    }
    Some(path)
}

fn targets(dir: &Path, s: &Sounds, quiet: bool) -> Vec<RegTarget> {
    let mut all = vec![];
    for e in SoundEvent::ALL {
        let Some(f) = file(dir, &s.now(e, quiet), e, s.set) else { continue };
        let now = RegValue::String(f.to_string_lossy().into_owned());
        all.extend(e.places().map(|key| RegTarget { key, name: String::new(), now: now.clone() }));
    }
    if !all.is_empty() {
        all.push(RegTarget { key: r"AppEvents\Schemes".into(), name: String::new(), now: RegValue::String(".Modified".into()) });
    }
    all
}

/// Let Windows play these from now on. What is left to Windows gets back what it had.
pub fn apply(s: &Sounds, quiet: bool) {
    let d = dir();
    ensure_default_dir_readable_once(&d);
    if match_win::keep_part(Part::Sounds, &targets(&d, s, quiet)) {
        notify_sound_change();
    }
}

static NEXT: Mutex<Option<(Sounds, bool)>> = Mutex::new(None);
/// The same without waiting for it. Only the last one counts.
pub fn apply_soon(s: Sounds, quiet: bool) {
    static WORK: Mutex<()> = Mutex::new(());
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = Some((s, quiet));
    util::thread("sounds", || {
        let _one = WORK.lock().unwrap_or_else(|e| e.into_inner());
        let next = NEXT.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((s, quiet)) = next {
            apply(&s, quiet);
        }
    });
}
/// Smoove ends, so nobody is there any more to end the silence of "Do not disturb".
pub fn leave(s: &Sounds) {
    *NEXT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if match_win::mend_part(Part::Sounds, &targets(&dir(), s, false)) {
        notify_sound_change();
    }
}

/// Play it once, the way it is set.
pub fn play(s: Sounds, e: SoundEvent) {
    util::thread("sound", move || {
        let theirs = || match_win::before(Part::Sounds, &e.places().next()?, "");
        let path = match file(&dir(), &s.of(e), e, s.set) {
            Some(p) => p.to_string_lossy().into_owned(),
            None => match theirs() {
                Some(RegValue::String(p) | RegValue::ExpandString(p)) => util::expand_env(&p),
                _ => String::new(),
            },
        };
        unsafe {
            // Nothing stops what still plays.
            let p = HSTRING::from(path.as_str());
            let p = if path.is_empty() { PCWSTR::null() } else { PCWSTR(p.as_ptr()) };
            let _ = PlaySoundW(p, None, SND_FILENAME | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
        }
    });
}

/// No notification should take longer. What rings may.
const SHORT: Duration = Duration::from_secs(8);
const LONG: Duration = Duration::from_secs(30);
/// Make a sound out of a file of the user, whatever Windows can read, and say what it is called now.
pub fn take_in(from: &Path, e: SoundEvent) -> Option<String> {
    let meta = std::fs::metadata(from).ok()?;
    let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let most = if e.lasts() { LONG } else { SHORT };
    let text = format!("{}|{}|{time}|{}", from.display(), meta.len(), most.as_secs());
    let mark = text.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let name = own_file(&from.to_string_lossy(), mark);
    let (dir, from) = (dir(), from.to_path_buf());
    if dir.join(&name).is_file() {
        return Some(name);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let part = format!("{mark:08x}.part");
    // Windows does not know how long some are, and then cannot cut them either.
    let made = convert(&from, &dir, &part, Some(most)).or_else(|e| if from.metadata().is_ok_and(|m| m.len() < 2 << 20) { convert(&from, &dir, &part, None) } else { Err(e) });
    let fine = made.is_ok() && std::fs::metadata(dir.join(&part)).is_ok_and(|m| m.len() > 1000) && std::fs::rename(dir.join(&part), dir.join(&name)).is_ok();
    if fine {
        ensure_dir_readable(&dir);
        let _ = grant_windows_audio_read(&dir.join(&name), false);
    } else {
        let _ = std::fs::remove_file(dir.join(&part));
    }
    fine.then_some(name)
}
fn convert(from: &Path, dir: &Path, name: &str, most: Option<Duration>) -> Result<()> {
    let src = StorageFile::GetFileFromPathAsync(&HSTRING::from(from))?.join()?;
    let to = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir))?.join()?.CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::ReplaceExisting)?.join()?;
    let job = MediaTranscoder::new()?;
    let long = src.Properties()?.GetMusicPropertiesAsync()?.join()?.Duration()?.Duration;
    if let Some(most) = most.map(|m| TimeSpan { Duration: m.as_nanos() as i64 / 100 }).filter(|m| long == 0 || long > m.Duration) {
        job.SetTrimStopTime(most)?;
    }
    let ready = job.PrepareFileTranscodeAsync(&src, &to, &MediaEncodingProfile::CreateWav(AudioEncodingQuality::Medium)?)?.join()?;
    if !ready.CanTranscode()? {
        return Err(Error::empty());
    }
    ready.TranscodeAsync()?.join()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("smoove-sounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn only_what_is_chosen_is_written() {
        let d = home("targets");
        let mut s = Sounds::default();
        assert!(targets(&d, &s, false).is_empty());
        // Nobody has chosen anything, but does not want to be disturbed.
        let t = targets(&d, &s, true);
        let scheme = t.iter().find(|x| x.key == r"AppEvents\Schemes").expect("sets modified scheme");
        assert_eq!(scheme.now, RegValue::String(".Modified".into()));
        let events: Vec<_> = t.iter().filter(|x| x.key != r"AppEvents\Schemes").collect();
        assert_eq!(events.len(), 9);
        assert!(events.iter().all(|t| t.now == RegValue::String(String::new())));
        s.set = SoundSet::Calm;
        s.choose(SoundEvent::Error, Some(Choice::Set(SoundSet::Windows)));
        s.choose(SoundEvent::Mail, Some(Choice::Own("own-00000001-gone.wav".into())));
        let t = targets(&d, &s, false);
        assert!(!t.iter().any(|t| t.key.contains("SystemHand")));
        let mail = t.iter().find(|t| t.key.contains("Notification.Mail")).unwrap();
        assert_eq!(mail.now, RegValue::String(d.join("calm-mail.wav").to_string_lossy().into_owned()), "a lost file falls back to the set");
        assert_eq!(std::fs::read(d.join("calm-mail.wav")).unwrap(), &*SoundSet::Calm.wav(SoundEvent::Mail).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn sounds_folder_grants_appcontainer_and_local_service_read() {
        use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, GetExplicitEntriesFromAclW};
        let d = home("acl");
        let wav = d.join("test.wav");
        std::fs::write(&wav, &*SoundSet::Calm.wav(SoundEvent::Notification).unwrap()).unwrap();
        ensure_dir_readable(&d);
        let has_sids = |p: &Path| {
            let mut found = Vec::new();
            unsafe {
                let mut dacl: *mut ACL = std::ptr::null_mut();
                let mut sd = PSECURITY_DESCRIPTOR::default();
                let ph = HSTRING::from(p.as_os_str());
                if GetNamedSecurityInfoW(&ph, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, Some(&mut dacl), None, &mut sd).is_ok() && !dacl.is_null() {
                    let mut count = 0u32;
                    let mut list: *mut EXPLICIT_ACCESS_W = std::ptr::null_mut();
                    if GetExplicitEntriesFromAclW(dacl, &mut count, &mut list).is_ok() && !list.is_null() {
                        for entry in std::slice::from_raw_parts(list, count as usize) {
                            if entry.Trustee.TrusteeForm == TRUSTEE_IS_SID {
                                let mut s = PWSTR::null();
                                if ConvertSidToStringSidW(PSID(entry.Trustee.ptstrName.0 as *mut _), &mut s).is_ok() && !s.0.is_null() {
                                    found.push(s.to_string().unwrap_or_default());
                                    let _ = LocalFree(Some(HLOCAL(s.0 as *mut _)));
                                }
                            }
                        }
                        let _ = LocalFree(Some(HLOCAL(list as *mut _)));
                    }
                }
                if !sd.0.is_null() {
                    let _ = LocalFree(Some(HLOCAL(sd.0)));
                }
            }
            found
        };
        for target in [d.as_path(), wav.as_path()] {
            let sids = has_sids(target);
            for need in ["S-1-15-2-1", "S-1-15-2-2", "S-1-5-19"] {
                assert!(sids.iter().any(|s| s == need), "missing {need} on {target:?}: {sids:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_sound_of_the_user_becomes_a_short_wav() {
        let d = home("own");
        let from = d.join("My long ring.wav");
        // More than eight seconds of it (repeated until > 10s so trimming to 8s is exercised).
        let one = SoundSet::Calm.wav(SoundEvent::Call).unwrap();
        let mut long = one.to_vec();
        for _ in 0..3 {
            long.extend_from_slice(&one[44..]);
        }
        let n = long.len() as u32;
        long[4..8].copy_from_slice(&(n - 8).to_le_bytes());
        long[40..44].copy_from_slice(&(n - 44).to_le_bytes());
        std::fs::write(&from, long).unwrap();
        let out = d.clone();
        let made = std::thread::spawn(move || convert(&from, &out, "x.part", Some(SHORT))).join().unwrap();
        assert!(made.is_ok(), "{made:?}");
        let w = std::fs::read(d.join("x.part")).unwrap();
        // Windows leaves some room before it.
        let fmt = w.windows(4).position(|x| x == b"fmt ").unwrap();
        let rate = u32::from_le_bytes(w[fmt + 16..fmt + 20].try_into().unwrap());
        let seconds = w.len() as f32 / rate as f32;
        assert!(&w[..4] == b"RIFF" && (7.5..8.6).contains(&seconds), "{seconds}");
        std::fs::write(d.join("text.mp3"), "no sound at all").unwrap();
        assert!(convert(&d.join("text.mp3"), &d, "y.part", Some(SHORT)).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
