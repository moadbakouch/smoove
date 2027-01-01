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
    /// Position in `SoundEvent::ALL` (matches `sounds.adp` index).
    pub const fn idx(self) -> u8 {
        match self {
            Self::Notification => 0,
            Self::Message => 1,
            Self::Mail => 2,
            Self::Reminder => 3,
            Self::Alarm => 4,
            Self::Call => 5,
            Self::Info => 6,
            Self::Warning => 7,
            Self::Error => 8,
            Self::Question => 9,
            Self::DeviceIn => 10,
            Self::DeviceOut => 11,
            Self::DeviceFailed => 12,
            Self::BatteryLow => 13,
            Self::BatteryEmpty => 14,
            Self::Admin => 15,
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
    Zen,
    Dreamy,
    Glass,
    Crystal,
    Minimal,
    Clean,
    Organic,
    Studio,
    Modern,
    Ocean,
    Oxygen,
    Yaru,
    Deepin,
    Tactile,
    Mechanical,
    Cinematic,
    #[serde(rename = "scifi")]
    SciFi,
    Arcade,
    Bright,
}
impl SoundSet {
    pub const ALL: [SoundSet; 22] = [
        Self::Windows,
        Self::Smoove,
        Self::Calm,
        Self::Zen,
        Self::Dreamy,
        Self::Glass,
        Self::Crystal,
        Self::Minimal,
        Self::Clean,
        Self::Organic,
        Self::Studio,
        Self::Modern,
        Self::Ocean,
        Self::Oxygen,
        Self::Yaru,
        Self::Deepin,
        Self::Tactile,
        Self::Mechanical,
        Self::Cinematic,
        Self::SciFi,
        Self::Arcade,
        Self::Bright,
    ];
    pub const fn key(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Smoove => "smoove",
            Self::Calm => "calm",
            Self::Zen => "zen",
            Self::Dreamy => "dreamy",
            Self::Glass => "glass",
            Self::Crystal => "crystal",
            Self::Minimal => "minimal",
            Self::Clean => "clean",
            Self::Organic => "organic",
            Self::Studio => "studio",
            Self::Modern => "modern",
            Self::Ocean => "ocean",
            Self::Oxygen => "oxygen",
            Self::Yaru => "yaru",
            Self::Deepin => "deepin",
            Self::Tactile => "tactile",
            Self::Mechanical => "mechanical",
            Self::Cinematic => "cinematic",
            Self::SciFi => "scifi",
            Self::Arcade => "arcade",
            Self::Bright => "bright",
        }
    }
    const fn pack_idx(self) -> Option<u8> {
        Some(match self {
            Self::Windows | Self::Smoove => return None,
            Self::Calm => 0,
            Self::Zen => 1,
            Self::Dreamy => 2,
            Self::Glass => 3,
            Self::Crystal => 4,
            Self::Minimal => 5,
            Self::Clean => 6,
            Self::Organic => 7,
            Self::Studio => 8,
            Self::Modern => 9,
            Self::Ocean => 10,
            Self::Oxygen => 11,
            Self::Yaru => 12,
            Self::Deepin => 13,
            Self::Tactile => 14,
            Self::Mechanical => 15,
            Self::Cinematic => 16,
            Self::SciFi => 17,
            Self::Arcade => 18,
            Self::Bright => 19,
        })
    }
    /// The sound itself, a WAV file. Nothing for what Windows has of its own.
    pub fn wav(self, e: SoundEvent) -> Option<Cow<'static, [u8]>> {
        match self {
            Self::Windows => None,
            Self::Smoove => Some(Cow::Owned(chime(e))),
            _ => decode_pack_wav(self.pack_idx()?, e.idx()).map(Cow::Owned),
        }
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

const PACK_DATA: &[u8] = include_bytes!("../assets/sounds.adp");

const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494,
    544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487,
    12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

fn decode_pack_wav(pack_id: u8, event_id: u8) -> Option<Vec<u8>> {
    let b = PACK_DATA;
    if b.len() < 8 || &b[..4] != b"SMAD" {
        return None;
    }
    let count = u16::from_le_bytes([b[6], b[7]]) as usize;
    let payload_base = 8 + count * 16;
    if b.len() < payload_base {
        return None;
    }
    for i in 0..count {
        let e = &b[8 + i * 16..8 + (i + 1) * 16];
        if e[0] == pack_id && e[1] == event_id {
            let rate = u16::from_le_bytes([e[2], e[3]]) as u32;
            let samples = u32::from_le_bytes([e[4], e[5], e[6], e[7]]) as usize;
            let off = u32::from_le_bytes([e[8], e[9], e[10], e[11]]) as usize;
            let len = u32::from_le_bytes([e[12], e[13], e[14], e[15]]) as usize;
            let chunk = b.get(payload_base + off..payload_base + off + len)?;
            return Some(encode_wav_pcm16(&ima_decode(chunk, samples), rate));
        }
    }
    None
}

fn ima_decode(chunk: &[u8], samples: usize) -> Vec<i16> {
    if chunk.len() < 4 || samples == 0 {
        return Vec::new();
    }
    let mut pred = i16::from_le_bytes([chunk[0], chunk[1]]) as i32;
    let mut index = (chunk[2] as i32).clamp(0, 88);
    let mut out = Vec::with_capacity(samples);
    out.push(pred as i16);
    for &byte in &chunk[4..] {
        for shift in [0, 4] {
            if out.len() >= samples {
                break;
            }
            let code = ((byte >> shift) & 0x0F) as usize;
            let step = IMA_STEP_TABLE[index as usize];
            let mut diff = step >> 3;
            if code & 4 != 0 {
                diff += step;
            }
            if code & 2 != 0 {
                diff += step >> 1;
            }
            if code & 1 != 0 {
                diff += step >> 2;
            }
            if code & 8 != 0 {
                pred -= diff;
            } else {
                pred += diff;
            }
            pred = pred.clamp(-32768, 32767);
            index = (index + IMA_INDEX_TABLE[code]).clamp(0, 88);
            out.push(pred as i16);
        }
    }
    out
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
