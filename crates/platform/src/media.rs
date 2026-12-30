//! What is playing, from whichever app or browser plays it.
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::Instant;
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;
type Song = (String, String, Option<Arc<Pixels>>);

#[derive(Clone, Debug)]
pub struct Track {
    pub app: String,
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
    /// How many allowed apps offer something to play.
    pub sources: usize,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (&self.app, &self.title, &self.artist, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek, self.sources)
                == (&o.app, &o.title, &o.artist, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek, o.sources)
            && (self.now() - o.now()).abs() < 1.5
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaState {
    pub track: Option<Track>,
    pub sources: Vec<String>,
    pub controls: Vec<MediaControls>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaControls {
    pub app: String,
    pub playing: bool,
    pub can_toggle: bool,
    pub can_next: bool,
    pub can_prev: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Toggle,
    Next,
    Prev,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    Changed,
    /// Title or cover changed.
    Song,
    Toggle,
    Next,
    Prev,
    Seek(f64),
    Other,
    Ignore(Vec<String>),
    ForApp(String, Transport),
}

const TICKS: f64 = 1e7;

fn cover(r: &IRandomAccessStreamReference) -> Option<Pixels> {
    let s = r.OpenReadAsync().ok()?.join().ok()?;
    let n = s.Size().ok()?;
    if n == 0 || n > 20_000_000 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    rd.LoadAsync(n as u32).ok()?.join().ok()?;
    let mut b = vec![0u8; n as usize];
    rd.ReadBytes(&mut b).ok()?;
    image::decode(&b, 400).ok()
}

struct Watch {
    id: String,
    session: Session,
    tokens: [i64; 3],
    song: Song,
    loaded: bool,
}
impl Watch {
    fn new(session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = |c: Cmd| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(c.clone());
                Ok(())
            }
        };
        let (a, b, c) = (send(Cmd::Song), send(Cmd::Changed), send(Cmd::Changed));
        let tokens = [
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| a()))?,
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| b()))?,
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| c()))?,
        ];
        let id = session_id(&session);
        Ok(Watch { id, session, tokens, song: Default::default(), loaded: false })
    }
    fn has_title(&self) -> bool {
        !self.song.0.is_empty()
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn session_id(s: &Session) -> String {
    s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default()
}
fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

fn fetch_song(s: &Session, prev: &Song) -> Song {
    let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|a| a.join()) else {
        return prev.clone();
    };
    let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
    let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
    let new = p.Thumbnail().ok().and_then(|t| cover(&t));
    // Keep the same picture object when nothing changed, so nothing is redrawn.
    if prev.0 == title && prev.1 == artist && prev.2.as_deref() == new.as_ref() {
        return prev.clone();
    }
    (title, artist, new.map(Arc::new))
}

fn read(s: &Session, song: &Song, sources: usize) -> Result<Track> {
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let start = t.StartTime()?.Duration as f64 / TICKS;
    let end = t.EndTime()?.Duration as f64 / TICKS - start;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        app: s.SourceAppUserModelId()?.to_string(),
        title: song.0.clone(),
        artist: song.1.clone(),
        cover: song.2.clone(),
        playing,
        position: ((t.Position()?.Duration as f64 / TICKS - start) + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
        sources,
    })
}

fn read_controls(s: &Session) -> Result<MediaControls> {
    let info = s.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    Ok(MediaControls {
        app: session_id(s),
        playing,
        can_toggle: controls.IsPlayPauseToggleEnabled()? || if playing { controls.IsPauseEnabled()? } else { controls.IsPlayEnabled()? },
        can_next: controls.IsNextEnabled()?,
        can_prev: controls.IsPreviousEnabled()?,
    })
}

pub fn start(post: Post<MediaState>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        // Every session is watched, or a browser that starts while a player is paused would go unnoticed.
        let mut watches: Vec<Watch> = vec![];
        let mut ignored: Vec<String> = vec![];
        let mut picked: Option<Session> = None;
        let mut last = MediaState::default();
        let mut cmd = Cmd::Sessions;
        loop {
            if let Cmd::Ignore(list) = &cmd {
                ignored.clone_from(list);
            }
            let all: Vec<Session> = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
            watches.retain(|w| all.contains(&w.session));
            let mut added = false;
            for s in &all {
                if !watches.iter().any(|w| w.session == *s) {
                    if let Ok(w) = Watch::new(s.clone(), &own) {
                        watches.push(w);
                        added = true;
                    }
                }
            }

            let mut sources: Vec<String> = watches.iter().map(|w| w.id.clone()).filter(|id| !id.is_empty()).collect();
            sources.sort_by_key(|s| s.to_lowercase());
            sources.dedup_by(|a, b| a.eq_ignore_ascii_case(b));

            let refresh_all = added || matches!(cmd, Cmd::Sessions | Cmd::Song | Cmd::Ignore(_));
            for w in &mut watches {
                if !smooth_core::anticheat::media_blocked(&w.id, &ignored) && (refresh_all || !w.loaded) {
                    w.song = fetch_song(&w.session, &w.song);
                    w.loaded = true;
                }
            }

            let allowed: Vec<usize> = watches.iter().enumerate().filter(|(_, w)| !smooth_core::anticheat::media_blocked(&w.id, &ignored)).map(|(i, _)| i).collect();
            let current = m.GetCurrentSession().ok();

            if cmd == Cmd::Other && allowed.len() > 1 {
                let titled: Vec<usize> = allowed.iter().copied().filter(|&i| watches[i].has_title()).collect();
                let pool = if titled.len() > 1 { &titled } else { &allowed };
                if pool.len() > 1 {
                    let cur = picked.as_ref().or(current.as_ref()).and_then(|p| pool.iter().position(|&i| watches[i].session == *p)).unwrap_or(0);
                    picked = Some(watches[pool[(cur + 1) % pool.len()]].session.clone());
                }
            }
            if let Some(p) = &picked {
                if !allowed.iter().any(|&i| watches[i].session == *p) {
                    picked = None;
                }
            }

            // One that is playing, then the one picked by the user, then the one Windows prefers, then any with a title.
            let playing_allowed: Vec<usize> = allowed.iter().copied().filter(|&i| is_playing(&watches[i].session)).collect();
            let chosen: Option<usize> = if !playing_allowed.is_empty() {
                picked
                    .as_ref()
                    .and_then(|p| playing_allowed.iter().copied().find(|&i| watches[i].session == *p))
                    .or_else(|| current.as_ref().and_then(|c| playing_allowed.iter().copied().find(|&i| watches[i].session == *c && watches[i].has_title())))
                    .or_else(|| playing_allowed.iter().copied().find(|&i| watches[i].has_title()))
                    .or_else(|| playing_allowed.first().copied())
            } else {
                picked
                    .as_ref()
                    .and_then(|p| allowed.iter().copied().find(|&i| watches[i].session == *p && watches[i].has_title()))
                    .or_else(|| current.as_ref().and_then(|c| allowed.iter().copied().find(|&i| watches[i].session == *c && watches[i].has_title())))
                    .or_else(|| allowed.iter().copied().find(|&i| watches[i].has_title()))
                    .or_else(|| allowed.first().copied())
            };

            let target = match &cmd {
                Cmd::ForApp(app, _) => allowed.iter().copied().find(|&i| watches[i].id.eq_ignore_ascii_case(app)),
                _ => chosen,
            };
            if let Some(i) = target {
                let s = &watches[i].session;
                let _ = match &cmd {
                    Cmd::Toggle | Cmd::ForApp(_, Transport::Toggle) => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Cmd::Next | Cmd::ForApp(_, Transport::Next) => s.TrySkipNextAsync().map(|_| ()),
                    Cmd::Prev | Cmd::ForApp(_, Transport::Prev) => s.TrySkipPreviousAsync().map(|_| ()),
                    Cmd::Seek(t) => {
                        let start = s.GetTimelineProperties().and_then(|tl| tl.StartTime()).map_or(0i64, |st| st.Duration);
                        s.TryChangePlaybackPositionAsync(start.saturating_add((*t * TICKS) as i64)).map(|_| ())
                    }
                    _ => Ok(()),
                };
            }

            let usable = allowed.iter().filter(|&&i| watches[i].has_title()).count().max(usize::from(chosen.is_some()));
            let track = chosen.and_then(|i| read(&watches[i].session, &watches[i].song, usable).ok()).filter(|t| !t.title.is_empty());
            let controls = allowed.iter().filter_map(|&i| read_controls(&watches[i].session).ok()).collect();

            let now = MediaState { track, sources, controls };
            if now != last {
                last = now.clone();
                post(now);
            }
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
            // Players announce every change several times over.
            while cmd == Cmd::Changed {
                match rx.try_recv() {
                    Ok(c) => cmd = c,
                    Err(_) => break,
                }
            }
        }
    });
    tx
}
