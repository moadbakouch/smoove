//! Puts other sounds in the place of those of Windows, and plays them to somebody who chooses.
use crate::match_win;
use crate::util::{self, data_dir};
use smooth_core::match_win::{Part, RegTarget, RegValue};
use smooth_core::sounds::{own_file, Choice, SoundEvent, SoundSet, Sounds};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};
use windows::core::*;
use windows::Foundation::TimeSpan;
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT, SND_SYSTEM};

fn dir() -> PathBuf {
    data_dir().join("sounds")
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
    if std::fs::read(&path).ok().as_deref() != Some(&*wav) && smooth_core::store::write_atomic(&path, &wav).is_err() && !path.is_file() {
        return None;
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
    all
}

/// Let Windows play these from now on. What is left to Windows gets back what it had.
pub fn apply(s: &Sounds, quiet: bool) {
    match_win::keep_part(Part::Sounds, &targets(&dir(), s, quiet));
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
    match_win::mend_part(Part::Sounds, &targets(&dir(), s, false));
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
    if !fine {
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
        assert_eq!(t.len(), 7);
        assert!(t.iter().all(|t| t.now == RegValue::String(String::new())));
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
    fn a_sound_of_the_user_becomes_a_short_wav() {
        let d = home("own");
        let from = d.join("My long ring.wav");
        // Twelve seconds of it.
        let one = SoundSet::Calm.wav(SoundEvent::Call).unwrap();
        let mut long = one.to_vec();
        long.extend_from_slice(&one[44..]);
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
