//! Clips that the Game Bar saves. It draws its message about them itself and sends no notification, so the
//! folder they go to is all there is to hear from.
use crate::util::take;
use crate::Post;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{FOLDERID_AppCaptures, SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};

/// How long a file has to rest before it counts as finished.
const REST: Duration = Duration::from_millis(300);

/// Where the Game Bar puts them, whether that is there yet or not.
pub fn folder() -> Option<PathBuf> {
    unsafe { SHGetKnownFolderPath(&FOLDERID_AppCaptures, KF_FLAG_DONT_VERIFY, None).ok().map(take).filter(|p| !p.is_empty()).map(PathBuf::from) }
}

struct Changes(HANDLE);
impl Changes {
    fn of(dir: &Path) -> Option<Changes> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir.as_os_str()), false, what) }.ok()?;
        (!h.is_invalid()).then_some(Changes(h))
    }
    /// `None` when there is nothing left to listen to.
    fn wait(&self, longest: Option<Duration>) -> Option<()> {
        unsafe {
            match WaitForSingleObject(self.0, longest.map_or(INFINITE, |t| t.as_millis() as u32)) {
                WAIT_OBJECT_0 => FindNextChangeNotification(self.0).ok(),
                WAIT_TIMEOUT => Some(()),
                _ => None,
            }
        }
    }
}
impl Drop for Changes {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}

/// A film that is there but may still be written.
struct Coming {
    path: PathBuf,
    size: u64,
    since: Instant,
}
impl Coming {
    /// Nobody writes to it any more. Others can go on reading it meanwhile.
    fn done(&mut self) -> bool {
        let size = self.path.metadata().map_or(0, |m| m.len());
        let free = size > 0 && OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(&self.path).is_ok();
        let same = std::mem::replace(&mut self.size, size) == size;
        free && same
    }
}

/// Made just now. A copy is new here, but what is in it is older; that shows only once it is whole.
fn fresh(m: &std::fs::Metadata) -> Option<SystemTime> {
    let (made, written) = (m.created().ok()?, m.modified().ok()?);
    (written + Duration::from_secs(5) >= made).then_some(made)
}

struct Films {
    /// When the newest one known was made. A film that only got another name is no newer than that.
    newest: SystemTime,
    coming: Vec<Coming>,
}
impl Films {
    fn look(&mut self, dir: &Path) {
        let mut newest = self.newest;
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = f.path();
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
                continue;
            }
            let Some(made) = f.metadata().ok().as_ref().and_then(fresh) else { continue };
            if made > self.newest {
                newest = newest.max(made);
                self.coming.push(Coming { path, size: 0, since: Instant::now() });
            }
        }
        self.newest = newest;
    }
    fn finished(&mut self) -> Vec<PathBuf> {
        let mut out = vec![];
        self.coming.retain_mut(|c| {
            let done = c.done();
            if done && c.path.metadata().ok().as_ref().and_then(fresh).is_some() {
                out.push(c.path.clone());
            }
            !done && c.path.exists()
        });
        out
    }
    /// When to look again: soon for a clip, now and then for a long recording.
    fn next(&self) -> Option<Duration> {
        self.coming.iter().map(|c| (c.since.elapsed() / 8).clamp(REST, Duration::from_secs(3))).min()
    }
}

/// Reports every film that is finished in this folder from now on; sleeps in between.
pub fn watch(dir: PathBuf, post: Post<PathBuf>) {
    crate::util::thread("captures", move || {
        let mut films = Films { newest: SystemTime::now(), coming: vec![] };
        loop {
            // Before the first clip the folder is not there, and the one around it tells when it comes.
            let there = dir.is_dir();
            let Some(changes) = Changes::of(if there { &dir } else { dir.parent().unwrap_or(&dir) }) else { return };
            while there == dir.is_dir() {
                films.look(&dir);
                films.finished().into_iter().for_each(|p| post(p));
                if changes.wait(films.next()).is_none() {
                    // The folder went away. Not again at once, should the one around it fail as well.
                    std::thread::sleep(Duration::from_secs(2));
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc::channel;
    #[test]
    fn a_film_is_told_once_and_only_when_it_is_finished() {
        let around = std::env::temp_dir().join(format!("smoove-captures-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&around);
        std::fs::create_dir_all(&around).unwrap();
        let old = around.join("old.mp4");
        std::fs::write(&old, b"old").unwrap();
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - Duration::from_secs(900)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let dir = around.join("Captures");
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        watch(dir.clone(), std::sync::Arc::new(move |p| drop(tx.lock().unwrap().send(p))));
        std::thread::sleep(Duration::from_millis(200));
        let (soon, never) = (Duration::from_secs(5), Duration::from_millis(900));

        // The folder comes with the first one.
        std::fs::create_dir(&dir).unwrap();
        let first = dir.join("Game 2026-12-28 02-09-24.mp4");
        std::fs::write(&first, b"film").unwrap();
        assert_eq!(rx.recv_timeout(soon).unwrap(), first);

        // Another name, a picture and an old film are nothing new.
        std::fs::rename(&first, dir.join("best.mp4")).unwrap();
        std::fs::write(dir.join("shot.png"), b"png").unwrap();
        std::fs::copy(&old, dir.join("copied.mp4")).unwrap();
        assert!(rx.recv_timeout(never).is_err());

        // A long recording counts when it ends.
        let long = dir.join("long.mp4");
        let mut f = std::fs::File::create(&long).unwrap();
        f.write_all(b"beginning").unwrap();
        assert!(rx.recv_timeout(never).is_err());
        f.write_all(b"end").unwrap();
        drop(f);
        assert_eq!(rx.recv_timeout(soon).unwrap(), long);
        assert!(rx.recv_timeout(never).is_err());
        let _ = std::fs::remove_dir_all(&around);
    }
}
