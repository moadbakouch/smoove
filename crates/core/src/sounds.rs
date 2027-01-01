//! The sounds that Windows plays, and what can be heard instead.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// What can be heard. Windows has several names for some of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoundEvent {
    Notification,
    Message,
    Mail,
    Reminder,
    Alarm,
    Call,
    Info,
    Warning,
    Error,
    Question,
    DeviceIn,
    DeviceOut,
    DeviceFailed,
    BatteryLow,
    BatteryEmpty,
    Admin,
}
impl SoundEvent {
    pub const ALL: [SoundEvent; 16] = [
        Self::Notification,
        Self::Message,
        Self::Mail,
        Self::Reminder,
        Self::Alarm,
        Self::Call,
        Self::Info,
        Self::Warning,
        Self::Error,
        Self::Question,
        Self::DeviceIn,
        Self::DeviceOut,
        Self::DeviceFailed,
        Self::BatteryLow,
        Self::BatteryEmpty,
        Self::Admin,
    ];
    pub const fn key(self) -> &'static str {
        match self {
            Self::Notification => "notification",
            Self::Message => "message",
            Self::Mail => "mail",
            Self::Reminder => "reminder",
            Self::Alarm => "alarm",
            Self::Call => "call",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
            Self::Question => "question",
            Self::DeviceIn => "device-in",
            Self::DeviceOut => "device-out",
            Self::DeviceFailed => "device-failed",
            Self::BatteryLow => "battery-low",
            Self::BatteryEmpty => "battery-empty",
            Self::Admin => "admin",
        }
    }
    /// How Windows calls it.
    pub const fn windows(self) -> &'static [&'static str] {
        match self {
            Self::Notification => &["Notification.Default", "Notification.Proximity"],
            Self::Message => &["Notification.IM", "Notification.SMS", "MessageNudge"],
            Self::Mail => &["Notification.Mail", "MailBeep", "FaxBeep"],
            Self::Reminder => &["Notification.Reminder"],
            Self::Alarm => &[
                "Notification.Looping.Alarm",
                "Notification.Looping.Alarm2",
                "Notification.Looping.Alarm3",
                "Notification.Looping.Alarm4",
                "Notification.Looping.Alarm5",
                "Notification.Looping.Alarm6",
                "Notification.Looping.Alarm7",
                "Notification.Looping.Alarm8",
                "Notification.Looping.Alarm9",
                "Notification.Looping.Alarm10",
            ],
            Self::Call => &[
                "Notification.Looping.Call",
                "Notification.Looping.Call2",
                "Notification.Looping.Call3",
                "Notification.Looping.Call4",
                "Notification.Looping.Call5",
                "Notification.Looping.Call6",
                "Notification.Looping.Call7",
                "Notification.Looping.Call8",
                "Notification.Looping.Call9",
                "Notification.Looping.Call10",
            ],
            Self::Info => &["SystemAsterisk", "SystemNotification", ".Default"],
            Self::Warning => &["SystemExclamation"],
            Self::Error => &["SystemHand"],
            Self::Question => &["SystemQuestion"],
            Self::DeviceIn => &["DeviceConnect"],
            Self::DeviceOut => &["DeviceDisconnect"],
            Self::DeviceFailed => &["DeviceFail"],
            Self::BatteryLow => &["LowBatteryAlarm"],
            Self::BatteryEmpty => &["CriticalBatteryAlarm"],
            Self::Admin => &["WindowsUAC"],
        }
    }
    /// Where Windows looks for the file.
    pub fn places(self) -> impl Iterator<Item = String> {
        self.windows().iter().map(|n| format!(r"AppEvents\Schemes\Apps\.Default\{n}\.Current"))
    }
    /// It comes with something that an app wants to tell. A call or an alarm is for now, and is heard all the same.
    pub const fn tells(self) -> bool {
        matches!(self, Self::Notification | Self::Message | Self::Mail | Self::Reminder)
    }
    /// Windows plays it again and again.
    pub const fn lasts(self) -> bool {
        matches!(self, Self::Alarm | Self::Call)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SoundSet {
    /// Whatever Windows plays.
    #[default]
    Windows,
    Smoove,
    Calm,
    Crystal,
    Minimal,
}
impl SoundSet {
    pub const ALL: [SoundSet; 5] = [Self::Windows, Self::Smoove, Self::Calm, Self::Crystal, Self::Minimal];
    pub const fn key(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Smoove => "smoove",
            Self::Calm => "calm",
            Self::Crystal => "crystal",
            Self::Minimal => "minimal",
        }
    }
    /// The sound itself, a WAV file. Nothing for what Windows has of its own.
    pub fn wav(self, e: SoundEvent) -> Option<Cow<'static, [u8]>> {
        Some(Cow::Borrowed(match self {
            Self::Windows => return None,
            Self::Smoove => return Some(Cow::Owned(chime(e))),
            Self::Calm => calm(e),
            Self::Crystal => crystal(e),
            Self::Minimal => minimal(e),
        }))
    }
}

/// What is heard for one of them, where it is not what the set has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Set(SoundSet),
    Silent,
    /// The name of a file among the sounds of Smoove, made from one of the user.
    Own(String),
}
impl Serialize for Choice {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(x) => s.serialize_str(x.key()),
            Self::Silent => s.serialize_str("silent"),
            Self::Own(f) => s.serialize_str(&format!("own:{f}")),
        }
    }
}
impl<'de> Deserialize<'de> for Choice {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if let Some(f) = s.strip_prefix("own:") {
            // Only ever a file next to the others.
            return if own_name(f).is_some() { Ok(Self::Own(f.into())) } else { Err(serde::de::Error::custom("not a sound")) };
        }
        if s == "silent" {
            return Ok(Self::Silent);
        }
        SoundSet::ALL.into_iter().find(|x| x.key() == s).map(Self::Set).ok_or_else(|| serde::de::Error::custom("not a sound"))
    }
}

/// What to call a sound that somebody has brought: `name` is its file, `mark` tells it from others with that name.
pub fn own_file(name: &str, mark: u32) -> String {
    let stem = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let stem = stem.rsplit_once('.').map_or(stem, |s| s.0);
    let clean: String = stem.chars().map(|c| if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_') { c } else { '_' }).take(40).collect();
    let clean = clean.trim();
    format!("own-{mark:08x}-{}.wav", if clean.is_empty() { "sound" } else { clean })
}
/// What its user called it.
pub fn own_name(file: &str) -> Option<&str> {
    let (mark, name) = file.strip_prefix("own-")?.strip_suffix(".wav")?.split_once('-')?;
    let fine = mark.len() == 8 && mark.bytes().all(|b| b.is_ascii_hexdigit()) && !name.is_empty() && !name.contains(['\\', '/', ':', '.']);
    fine.then_some(name)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sounds {
    pub set: SoundSet,
    /// Those that are not what the set has.
    pub own: BTreeMap<SoundEvent, Choice>,
    /// Do not disturb silences what apps want to tell as well, not only their banners.
    pub quiet: bool,
}
impl Default for Sounds {
    fn default() -> Self {
        Self { set: SoundSet::Windows, own: BTreeMap::new(), quiet: true }
    }
}
impl Sounds {
    pub fn of(&self, e: SoundEvent) -> Choice {
        self.own.get(&e).cloned().unwrap_or(Choice::Set(self.set))
    }
    /// What is heard right now. `quiet` while nobody wants to be disturbed.
    pub fn now(&self, e: SoundEvent, quiet: bool) -> Choice {
        if quiet && self.quiet && e.tells() {
            return Choice::Silent;
        }
        self.of(e)
    }
    /// Choosing what the set has anyway is no choice of its own, so that it follows the set.
    pub fn choose(&mut self, e: SoundEvent, c: Option<Choice>) {
        match c {
            Some(c) => _ = self.own.insert(e, c),
            None => _ = self.own.remove(&e),
        }
    }
}

fn calm(e: SoundEvent) -> &'static [u8] {
    match e {
        SoundEvent::Notification => include_bytes!("../assets/sounds/calm/notification.wav"),
        SoundEvent::Message => include_bytes!("../assets/sounds/calm/message.wav"),
        SoundEvent::Mail => include_bytes!("../assets/sounds/calm/mail.wav"),
        SoundEvent::Reminder => include_bytes!("../assets/sounds/calm/reminder.wav"),
        SoundEvent::Alarm => include_bytes!("../assets/sounds/calm/alarm.wav"),
        SoundEvent::Call => include_bytes!("../assets/sounds/calm/call.wav"),
        SoundEvent::Info => include_bytes!("../assets/sounds/calm/info.wav"),
        SoundEvent::Warning => include_bytes!("../assets/sounds/calm/warning.wav"),
        SoundEvent::Error => include_bytes!("../assets/sounds/calm/error.wav"),
        SoundEvent::Question => include_bytes!("../assets/sounds/calm/question.wav"),
        SoundEvent::DeviceIn => include_bytes!("../assets/sounds/calm/device-in.wav"),
        SoundEvent::DeviceOut => include_bytes!("../assets/sounds/calm/device-out.wav"),
        SoundEvent::DeviceFailed => include_bytes!("../assets/sounds/calm/device-failed.wav"),
        SoundEvent::BatteryLow => include_bytes!("../assets/sounds/calm/battery-low.wav"),
        SoundEvent::BatteryEmpty => include_bytes!("../assets/sounds/calm/battery-empty.wav"),
        SoundEvent::Admin => include_bytes!("../assets/sounds/calm/admin.wav"),
    }
}
fn crystal(e: SoundEvent) -> &'static [u8] {
    match e {
        SoundEvent::Notification => include_bytes!("../assets/sounds/crystal/notification.wav"),
        SoundEvent::Message => include_bytes!("../assets/sounds/crystal/message.wav"),
        SoundEvent::Mail => include_bytes!("../assets/sounds/crystal/mail.wav"),
        SoundEvent::Reminder => include_bytes!("../assets/sounds/crystal/reminder.wav"),
        SoundEvent::Alarm => include_bytes!("../assets/sounds/crystal/alarm.wav"),
        SoundEvent::Call => include_bytes!("../assets/sounds/crystal/call.wav"),
        SoundEvent::Info => include_bytes!("../assets/sounds/crystal/info.wav"),
        SoundEvent::Warning => include_bytes!("../assets/sounds/crystal/warning.wav"),
        SoundEvent::Error => include_bytes!("../assets/sounds/crystal/error.wav"),
        SoundEvent::Question => include_bytes!("../assets/sounds/crystal/question.wav"),
        SoundEvent::DeviceIn => include_bytes!("../assets/sounds/crystal/device-in.wav"),
        SoundEvent::DeviceOut => include_bytes!("../assets/sounds/crystal/device-out.wav"),
        SoundEvent::DeviceFailed => include_bytes!("../assets/sounds/crystal/device-failed.wav"),
        SoundEvent::BatteryLow => include_bytes!("../assets/sounds/crystal/battery-low.wav"),
        SoundEvent::BatteryEmpty => include_bytes!("../assets/sounds/crystal/battery-empty.wav"),
        SoundEvent::Admin => include_bytes!("../assets/sounds/crystal/admin.wav"),
    }
}
fn minimal(e: SoundEvent) -> &'static [u8] {
    match e {
        SoundEvent::Notification => include_bytes!("../assets/sounds/minimal/notification.wav"),
        SoundEvent::Message => include_bytes!("../assets/sounds/minimal/message.wav"),
        SoundEvent::Mail => include_bytes!("../assets/sounds/minimal/mail.wav"),
        SoundEvent::Reminder => include_bytes!("../assets/sounds/minimal/reminder.wav"),
        SoundEvent::Alarm => include_bytes!("../assets/sounds/minimal/alarm.wav"),
        SoundEvent::Call => include_bytes!("../assets/sounds/minimal/call.wav"),
        SoundEvent::Info => include_bytes!("../assets/sounds/minimal/info.wav"),
        SoundEvent::Warning => include_bytes!("../assets/sounds/minimal/warning.wav"),
        SoundEvent::Error => include_bytes!("../assets/sounds/minimal/error.wav"),
        SoundEvent::Question => include_bytes!("../assets/sounds/minimal/question.wav"),
        SoundEvent::DeviceIn => include_bytes!("../assets/sounds/minimal/device-in.wav"),
        SoundEvent::DeviceOut => include_bytes!("../assets/sounds/minimal/device-out.wav"),
        SoundEvent::DeviceFailed => include_bytes!("../assets/sounds/minimal/device-failed.wav"),
        SoundEvent::BatteryLow => include_bytes!("../assets/sounds/minimal/battery-low.wav"),
        SoundEvent::BatteryEmpty => include_bytes!("../assets/sounds/minimal/battery-empty.wav"),
        SoundEvent::Admin => include_bytes!("../assets/sounds/minimal/admin.wav"),
    }
}

/// A soft chime of glass, made from tones.
fn chime(event: SoundEvent) -> Vec<u8> {
    // When it begins, how high it is, and how long it takes.
    let notes: &[(f32, f32, f32)] = match event {
        SoundEvent::Notification => &[(0.0, 587.33, 0.14), (0.09, 880.0, 0.24)],
        SoundEvent::Message => &[(0.0, 783.99, 0.10), (0.07, 987.77, 0.20)],
        SoundEvent::Mail => &[(0.0, 587.33, 0.12), (0.09, 739.99, 0.12), (0.18, 880.0, 0.24)],
        SoundEvent::Reminder => &[(0.0, 880.0, 0.14), (0.16, 880.0, 0.24)],
        SoundEvent::Alarm => &[(0.0, 880.0, 0.14), (0.14, 1108.73, 0.14), (0.28, 880.0, 0.14), (0.42, 1108.73, 0.26)],
        SoundEvent::Call => &[(0.0, 587.33, 0.22), (0.18, 739.99, 0.22), (0.36, 880.0, 0.22), (0.54, 739.99, 0.34)],
        SoundEvent::Info => &[(0.0, 659.25, 0.18)],
        SoundEvent::Warning => &[(0.0, 523.25, 0.12), (0.11, 523.25, 0.18)],
        SoundEvent::Error => &[(0.0, 220.0, 0.18), (0.04, 196.0, 0.20)],
        SoundEvent::Question => &[(0.0, 440.0, 0.12), (0.09, 659.25, 0.18)],
        SoundEvent::DeviceIn => &[(0.0, 523.25, 0.10), (0.08, 783.99, 0.16)],
        SoundEvent::DeviceOut => &[(0.0, 659.25, 0.10), (0.08, 392.0, 0.18)],
        SoundEvent::DeviceFailed => &[(0.0, 392.0, 0.10), (0.10, 311.13, 0.12), (0.20, 246.94, 0.20)],
        SoundEvent::BatteryLow => &[(0.0, 659.25, 0.14), (0.14, 523.25, 0.24)],
        SoundEvent::BatteryEmpty => &[(0.0, 659.25, 0.14), (0.14, 523.25, 0.14), (0.28, 392.0, 0.28)],
        SoundEvent::Admin => &[(0.0, 493.88, 0.16), (0.12, 739.99, 0.24)],
    };
    let sr = 44_100u32;
    let rest = match event {
        SoundEvent::Alarm => 1.6,
        SoundEvent::Call => 2.6,
        _ => 0.25,
    };
    let total_sec = notes.iter().map(|(s, _, d)| s + d).fold(rest, f32::max);
    let len = (total_sec * sr as f32) as usize;
    let mut pcm = vec![0i16; len];
    for (i, sample) in pcm.iter_mut().enumerate() {
        let t = i as f32 / sr as f32;
        let mut acc = 0.0f32;
        for &(start, freq, dur) in notes {
            if t >= start && t < start + dur {
                let lt = t - start;
                // To nothing at its end, or it clicks.
                let env = (lt / 0.012).min(1.0) * (-lt * 6.0 / dur).exp() * ((start + dur - t) / 0.01).min(1.0);
                let w = std::f32::consts::TAU * freq * lt;
                acc += env * (w.sin() * 0.72 + (w * 2.0).sin() * 0.18 + (w * 3.0).sin() * 0.06);
            }
        }
        *sample = (acc.clamp(-1.0, 1.0) * 9_000.0) as i16;
    }
    encode_wav_pcm16(&pcm, sr)
}
fn encode_wav_pcm16(samples: &[i16], sr: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&(sr * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_set_has_every_sound() {
        for set in SoundSet::ALL {
            for e in SoundEvent::ALL {
                let Some(w) = set.wav(e) else {
                    assert_eq!(set, SoundSet::Windows);
                    continue;
                };
                let n = |at: usize| u32::from_le_bytes(w[at..at + 4].try_into().unwrap());
                assert!(&w[..4] == b"RIFF" && &w[8..16] == b"WAVEfmt " && &w[36..40] == b"data", "{set:?} {e:?}");
                assert_eq!((n(4) as usize + 8, n(40) as usize + 44), (w.len(), w.len()), "{set:?} {e:?}");
                let seconds = n(40) as f32 / n(28) as f32;
                assert!(seconds > 0.1 && seconds < if e.lasts() { 8.0 } else { 2.5 }, "{set:?} {e:?}: {seconds}");
                // Not louder than what Windows has, and it ends without a click.
                let s: Vec<i16> = w[44..].as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
                let top = s.iter().map(|x| x.unsigned_abs()).max().unwrap();
                assert!((2_000..=16_500).contains(&top), "{set:?} {e:?}: {top}");
                assert!(s.last().unwrap().abs() < 200, "{set:?} {e:?}");
            }
        }
    }
    #[test]
    fn no_name_of_windows_is_there_twice() {
        let mut seen = HashSet::new();
        assert!(SoundEvent::ALL.iter().flat_map(|e| e.places()).all(|p| seen.insert(p)));
        assert!(seen.contains(r"AppEvents\Schemes\Apps\.Default\.Default\.Current"));
    }
    #[test]
    fn choices_are_kept_as_plain_words() {
        let mut s = Sounds { set: SoundSet::Calm, ..Default::default() };
        s.choose(SoundEvent::Mail, Some(Choice::Silent));
        s.choose(SoundEvent::Error, Some(Choice::Set(SoundSet::Windows)));
        s.choose(SoundEvent::Call, Some(Choice::Own(own_file(r"C:\x\My ring: 2.mp3", 7))));
        let t = toml::to_string(&s).unwrap();
        assert!(t.contains("mail = \"silent\"") && t.contains("error = \"windows\"") && t.contains("call = \"own:own-00000007-My ring_ 2.wav\""), "{t}");
        assert_eq!(toml::from_str::<Sounds>(&t).unwrap(), s);
        for bad in ["own:..\\x.wav", "own:own-00000007-..\\x.wav", "own:own-00000007-C:x.wav", "loud"] {
            assert!(toml::Value::String(bad.into()).try_into::<Choice>().is_err(), "{bad}");
        }
    }
    #[test]
    fn quiet_silences_what_apps_tell_and_nothing_else() {
        let mut s = Sounds { set: SoundSet::Calm, ..Default::default() };
        assert_eq!(s.now(SoundEvent::Mail, true), Choice::Silent);
        assert_eq!(s.now(SoundEvent::Mail, false), Choice::Set(SoundSet::Calm));
        assert_eq!(s.now(SoundEvent::Alarm, true), Choice::Set(SoundSet::Calm));
        s.quiet = false;
        assert_eq!(s.now(SoundEvent::Mail, true), Choice::Set(SoundSet::Calm));
    }
}
