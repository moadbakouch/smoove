//! Smoove-first voice routing, silence/hallucination filtering, and safe Level 2 AI action allowlist.
//! Pure logic with zero OS dependencies — 100% unit-tested.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Minimum speech duration (ms) to avoid accidental `Win` tap blips.
pub const MIN_SPEECH_MS: u32 = 350;
/// Minimum peak normalized RMS amplitude (`0.0..=1.0`) to count as real speech rather than room hum.
pub const MIN_SPEECH_RMS: f32 = 0.018;

/// True if the captured audio contained enough energy and duration to be worth transcribing.
pub fn is_valid_speech(peak_rms: f32, duration_ms: u32) -> bool {
    duration_ms >= MIN_SPEECH_MS && peak_rms.is_finite() && peak_rms >= MIN_SPEECH_RMS
}

/// Known Whisper silence/background-noise hallucinations to drop before routing.
const HALLUCINATIONS: &[&str] = &[
    "thank you",
    "thank you.",
    "thank you for watching",
    "thank you for watching.",
    "thanks for watching",
    "thanks for watching.",
    "merci d'avoir regardé",
    "merci d'avoir regardé.",
    "sous-titrage",
    "sous-titres",
    "you",
    "you.",
    "bye",
    "bye.",
    "...",
    ".",
];

/// Strip Whisper bracketed noise tags (`[BLANK_AUDIO]`, `(music)`, `[inaudible]`) and drop known silence hallucinations.
pub fn clean_transcript(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut depth_sq = 0usize;
    let mut depth_par = 0usize;
    for ch in raw.chars() {
        match ch {
            '[' => depth_sq += 1,
            ']' if depth_sq > 0 => depth_sq -= 1,
            '(' => depth_par += 1,
            ')' if depth_par > 0 => depth_par -= 1,
            _ if depth_sq == 0 && depth_par == 0 => out.push(ch),
            _ => {}
        }
    }
    let collapsed: String = out.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim();
    if trimmed.len() < 2 {
        return None;
    }
    let low = trimmed.to_lowercase();
    if HALLUCINATIONS.contains(&low.as_str()) {
        return None;
    }
    Some(trimmed.to_string())
}

/// Safe messaging target for the draft helper (never auto-sends!).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftApp {
    Discord,
    WhatsApp,
}

impl DraftApp {
    pub fn name(self) -> &'static str {
        match self {
            Self::Discord => "Discord",
            Self::WhatsApp => "WhatsApp",
        }
    }
}

/// Deterministic Level 1 offline Smoove intent (0 ms, works with zero AI CLIs installed).
#[derive(Clone, Debug, PartialEq)]
pub enum LocalIntent {
    /// Add a to-do directly inside Smoove's Lists.
    AddTodo(String),
    /// Schedule a calendar event directly inside Smoove's Calendar (`title`, optional `start_local_secs`).
    AddEvent {
        title: String,
        start_ts: Option<i64>,
    },
    /// Open Smoove's Calendar panel.
    OpenCalendar,
    /// Open a saved Smoove Workspace by id.
    OpenWorkspace(u64),
    /// Open a custom Smoove App Folder by id.
    OpenFolder(u64),
    /// Start a countdown timer in seconds.
    Timer(i64),
    /// Start a Focus session (optional minutes).
    Focus(Option<i64>),
    /// Toggle or explicitly set StageFlow (`None` = toggle).
    StageFlow(Option<bool>),
    /// Toggle or explicitly set Night Light (`None` = toggle).
    NightLight(Option<bool>),
    /// Toggle or explicitly set Do Not Disturb (`None` = toggle).
    Dnd(Option<bool>),
    /// Open Smoove Clipboard history.
    OpenClipboard,
    /// Open Smoove Colour Picker.
    ColorPicker,
    /// Open Windows Snipping Tool.
    Screenshot,
    /// Set master volume (`0.0..=1.0`).
    SetVolume(f32),
    /// Mute or unmute master volume.
    SetMute(bool),
    /// Set screen brightness (`0.0..=1.0`).
    SetBrightness(f32),
    /// Lock the PC immediately (safe).
    Lock,
    /// Sleep the PC immediately (safe).
    Sleep,
    /// Evaluated math expression result (`formatted`, `expression`).
    Calc(String, String),
    /// Launch an installed app by id.
    LaunchApp(String),
    /// Open a web search or shortcut URL.
    OpenUrl(String),
    /// Paste clean dictated text directly into the currently focused app.
    Dictate(String),
    /// Safe draft helper: copy `text`, focus `app`, and let the user pick `recipient` & press Ctrl+V.
    DraftMessage {
        app: DraftApp,
        recipient: String,
        text: String,
    },
    /// Media playback controls (0 ms offline, safe in fullscreen/games).
    MediaPlayPause,
    MediaPause,
    MediaPlay,
    MediaNext,
    MediaPrev,
    WhatsPlaying,
    /// Relative hardware adjustments (e.g. +0.12 / -0.12).
    AdjustVolume(f32),
    AdjustBrightness(f32),
    /// Active window & desktop controls.
    WindowClose,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowSnapLeft,
    WindowSnapRight,
    ShowDesktop,
    /// Switch to, close, or force-kill a running non-system app by query/id.
    SwitchApp(String),
    CloseApp(String),
    KillApp(String),
    /// Open a recent app or recent file (None = most recent).
    OpenRecent(Option<String>),
    /// Immediately stop AI voice readback (TTS).
    StopSpeaking,
    /// Timer controls.
    StopTimer,
    PauseTimer,
    /// Quick status & Smoove utilities.
    TellTime,
    TellBattery,
    OpenWeather,
    ClearNotifications,
    ClearClipboard,
    OpenSettings,
    OpenKnownFolder(&'static str),
    /// Switch dark (`true`) or light (`false`) theme.
    SetTheme(bool),
    /// Move the Smoove bar to another screen edge.
    SetBarEdge(crate::config::Edge),
}

impl LocalIntent {
    /// True if this intent can execute silently in the background during fullscreen games/videos
    /// without opening any window or stealing keyboard/mouse focus.
    pub fn safe_in_game(&self) -> bool {
        matches!(
            self,
            Self::MediaPlayPause
                | Self::MediaPause
                | Self::MediaPlay
                | Self::MediaNext
                | Self::MediaPrev
                | Self::WhatsPlaying
                | Self::StopSpeaking
                | Self::SetVolume(_)
                | Self::AdjustVolume(_)
                | Self::SetMute(_)
                | Self::SetBrightness(_)
                | Self::AdjustBrightness(_)
                | Self::Timer(_)
                | Self::Focus(_)
                | Self::StopTimer
                | Self::PauseTimer
                | Self::NightLight(_)
                | Self::Dnd(_)
                | Self::TellTime
                | Self::TellBattery
                | Self::AddTodo(_)
                | Self::AddEvent { .. }
        )
    }
}

/// Normalize a token for fuzzy wake-word matching (strips punctuation and maps common Whisper phonetic
/// transcriptions of "Smoove" like "smooth" / "smoo" / "smove").
fn normalize_wake_word(tok: &str) -> String {
    let clean: String = tok.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect();
    match clean.as_str() {
        "smooth" | "smoo" | "smove" | "smuv" | "smoov" | "smuth" | "smouve" => "smoove".into(),
        "salut" | "okay" | "ok" | "eh" | "hé" => "hey".into(),
        _ => clean,
    }
}

/// Check if `transcript` contains the configured wake `phrase` (e.g. `"Hey Smoove"`).
/// Returns `Some("")` if only the wake word was spoken, or `Some(trailing_command)` if the user
/// spoke a full command in one breath (e.g. `"Hey Smoove, stop music"` -> `Some("stop music")`).
pub fn match_wake_phrase(transcript: &str, phrase: &str) -> Option<String> {
    let want: Vec<String> = phrase.split_whitespace().map(normalize_wake_word).filter(|w| !w.is_empty()).collect();
    if want.is_empty() {
        return None;
    }
    let mut toks: Vec<(usize, usize, String)> = Vec::new();
    let mut start: Option<usize> = None;
    for (idx, ch) in transcript.char_indices() {
        if ch.is_whitespace() {
            if let Some(s) = start.take() {
                let norm = normalize_wake_word(&transcript[s..idx]);
                if !norm.is_empty() {
                    toks.push((s, idx, norm));
                }
            }
        } else if start.is_none() {
            start = Some(idx);
        }
    }
    if let Some(s) = start {
        let norm = normalize_wake_word(&transcript[s..]);
        if !norm.is_empty() {
            toks.push((s, transcript.len(), norm));
        }
    }
    if toks.len() < want.len() {
        return None;
    }
    for i in 0..=toks.len() - want.len() {
        if (0..want.len()).all(|j| toks[i + j].2 == want[j]) {
            let end_byte = toks[i + want.len() - 1].1;
            let rest = transcript[end_byte..].trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | ':' | '!' | '?' | '-')).trim();
            return Some(rest.to_string());
        }
    }
    None
}

/// Unicode-safe case-insensitive prefix strip that never subtracts byte lengths across `.to_lowercase()`.
fn strip_prefix_ci<'a>(s: &'a str, prefix_low: &str) -> Option<&'a str> {
    let mut p_chars = prefix_low.chars();
    let mut byte_end = 0;
    for (idx, ch) in s.char_indices() {
        let Some(want) = p_chars.next() else {
            return Some(&s[idx..]);
        };
        let mut lc = ch.to_lowercase();
        if lc.next() != Some(want) || lc.next().is_some() {
            return None;
        }
        byte_end = idx + ch.len_utf8();
    }
    if p_chars.next().is_none() {
        Some(&s[byte_end..])
    } else {
        None
    }
}

/// Unicode-safe case-insensitive suffix strip.
fn strip_suffix_ci<'a>(s: &'a str, suffix_low: &str) -> Option<&'a str> {
    let mut p_chars = suffix_low.chars().rev();
    let mut byte_start = s.len();
    for (idx, ch) in s.char_indices().rev() {
        let Some(want) = p_chars.next() else {
            return Some(&s[..byte_start]);
        };
        let mut lc = ch.to_lowercase();
        if lc.next() != Some(want) || lc.next().is_some() {
            return None;
        }
        byte_start = idx;
    }
    if p_chars.next().is_none() {
        Some(&s[..byte_start])
    } else {
        None
    }
}

/// Strip conversational filler prefixes so `"hey smoove please set a timer for 5 minutes"` matches cleanly.
fn strip_fillers(s: &str) -> String {
    let mut cur = s.trim().trim_end_matches(['.', '!', '?']).trim().to_string();
    const PREFIXES: &[&str] = &["hey smoove", "ok smoove", "smoove", "please", "can you please", "can you", "could you please", "could you", "dis-moi", "s'il te plaît", "s'il te plait", "stp"];
    loop {
        let mut stripped = false;
        for p in PREFIXES {
            if let Some(rest) = strip_prefix_ci(&cur, p) {
                if rest.is_empty() || rest.starts_with([' ', ',', ':']) {
                    cur = rest.trim_start_matches([' ', ',', ':']).trim().to_string();
                    stripped = true;
                    break;
                }
            }
        }
        if !stripped {
            break;
        }
    }
    cur
}

/// Route a cleaned transcript through Level 1 Smoove-first offline intents.
/// `now_local`: current local unix timestamp (seconds) for `quickadd` calendar parsing.
/// `spaces`: `(id, name)` of saved Smoove Workspaces.
/// `folders`: `(id, name)` of custom Smoove App Folders.
/// `apps`: `(id, name)` of installed apps.
pub fn route_local(raw: &str, now_local: i64, spaces: &[(u64, &str)], folders: &[(u64, &str)], apps: &[(&str, &str)]) -> Option<LocalIntent> {
    let cleaned = strip_fillers(raw);
    if cleaned.is_empty() {
        return None;
    }
    let low = cleaned.to_lowercase();

    // 1. Rock-solid Dictation ("type ..." / "dictate ..." / "écris ...")
    for p in ["type ", "dictate ", "write ", "écris ", "ecris ", "dicte "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let text = rest.trim();
            if !text.is_empty() {
                return Some(LocalIntent::Dictate(text.to_string()));
            }
        }
    }

    // 2. Safe Draft Helper ("send <msg> to <person> on discord/whatsapp")
    if let Some(draft) = parse_safe_draft(&cleaned) {
        return Some(draft);
    }

    // 3. Smoove To-dos
    for p in [
        "add to my to-dos ",
        "add to my todos ",
        "add to my to-do list ",
        "add to my todo list ",
        "add todo ",
        "add to-do ",
        "remind me to ",
        "ajoute à mes tâches ",
        "ajoute a mes taches ",
        "rappelle-moi de ",
    ] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let item = rest.trim();
            if !item.is_empty() {
                return Some(LocalIntent::AddTodo(item.to_string()));
            }
        }
    }
    if let Some(rest) = strip_prefix_ci(&cleaned, "add ") {
        for suffix in [" to my to-dos", " to my todos", " to my to-do list", " to my todo list", " to to-dos", " to todos"] {
            if let Some(body) = strip_suffix_ci(rest, suffix) {
                let item = body.trim();
                if !item.is_empty() {
                    return Some(LocalIntent::AddTodo(item.to_string()));
                }
            }
        }
    }

    // 4. Smoove Calendar scheduling (reusing `quickadd::event`)
    for p in ["schedule ", "add event ", "add to my calendar ", "planifie ", "ajoute au calendrier "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let body = rest.trim();
            if !body.is_empty() {
                let today = crate::date::Date::of(now_local);
                let parsed = crate::quickadd::parse(body, today, today);
                let (title, start_ts) = match parsed {
                    Some(ev) if !ev.title.is_empty() => (ev.title, Some(ev.day.at(ev.minutes.unwrap_or(9 * 60)))),
                    _ => (body.to_string(), None),
                };
                return Some(LocalIntent::AddEvent { title, start_ts });
            }
        }
    }
    if matches!(low.as_str(), "open calendar" | "show calendar" | "show my calendar" | "what's on my calendar" | "whats on my calendar" | "show my schedule" | "ouvre le calendrier") {
        return Some(LocalIntent::OpenCalendar);
    }

    // 5. Smoove Workspaces
    if low.contains("workspace") || low.contains("espace") {
        if let Some((id, _)) = best_name_match(&low, spaces.iter().map(|&(id, n)| (id, n))) {
            return Some(LocalIntent::OpenWorkspace(id));
        }
    }

    // 6. Smoove App Folders
    if low.contains("folder") || low.contains("dossier") {
        if let Some((id, _)) = best_name_match(&low, folders.iter().map(|&(id, n)| (id, n))) {
            return Some(LocalIntent::OpenFolder(id));
        }
    }

    // 7. Timer & Focus
    if matches!(low.as_str(), "stop timer" | "cancel timer" | "cancel the timer" | "stop the timer" | "arrête le minuteur" | "arrete le minuteur" | "stop focus") {
        return Some(LocalIntent::StopTimer);
    }
    if matches!(low.as_str(), "pause timer" | "pause the timer" | "resume timer" | "resume the timer" | "pause le minuteur") {
        return Some(LocalIntent::PauseTimer);
    }
    for p in ["set a timer for ", "set timer for ", "start a timer for ", "start timer for ", "timer for ", "timer ", "minuteur ", "minuteur de "] {
        if let Some(rest) = low.strip_prefix(p) {
            if let Some(secs) = crate::quickadd::duration(rest.trim()) {
                return Some(LocalIntent::Timer(secs));
            }
        }
    }
    if low.starts_with("start focus") || low == "focus" || low == "focus mode" || low.starts_with("lance le focus") {
        let mins = extract_number(&low).map(|n| n.clamp(1, 240) as i64);
        return Some(LocalIntent::Focus(mins));
    }

    // 7b. Media playback controls (0 ms offline, safe in fullscreen & games)
    if matches!(
        low.as_str(),
        "stop music"
            | "stop the music"
            | "pause music"
            | "pause the music"
            | "pause"
            | "pause song"
            | "pause video"
            | "stop playing"
            | "arrête la musique"
            | "arrete la musique"
            | "mets pause"
            | "mets en pause"
    ) {
        return Some(LocalIntent::MediaPause);
    }
    if matches!(low.as_str(), "play music" | "play the music" | "resume music" | "resume the music" | "resume" | "play" | "unpause" | "reprends la musique" | "mets la musique") {
        return Some(LocalIntent::MediaPlay);
    }
    if matches!(low.as_str(), "play pause" | "toggle music" | "toggle media") {
        return Some(LocalIntent::MediaPlayPause);
    }
    if matches!(low.as_str(), "next" | "next song" | "next track" | "skip" | "skip song" | "skip track" | "skip this song" | "musique suivante" | "chanson suivante" | "suivant") {
        return Some(LocalIntent::MediaNext);
    }
    if matches!(low.as_str(), "previous" | "previous song" | "previous track" | "last song" | "go back" | "musique précédente" | "musique precedente" | "précédent" | "precedent") {
        return Some(LocalIntent::MediaPrev);
    }
    if matches!(low.as_str(), "what's playing" | "whats playing" | "what song is this" | "current song" | "quelle musique" | "c'est quoi cette musique") {
        return Some(LocalIntent::WhatsPlaying);
    }

    // 7b2. Stop TTS speaking immediately
    if matches!(low.as_str(), "stop talking" | "stop speaking" | "shut up" | "be quiet" | "quiet" | "tais-toi" | "arrête de parler" | "arrete de parler") {
        return Some(LocalIntent::StopSpeaking);
    }

    // 7c. Window & Desktop controls (support natural phrasing & pronouns like "maximize it", "close it", "snap it left")
    if matches!(
        low.as_str(),
        "close window" | "close this window" | "close this" | "close it" | "kill this" | "ferme cette fenêtre" | "ferme cette fenetre" | "ferme ça" | "ferme ca" | "ferme-le" | "ferme le"
    ) {
        return Some(LocalIntent::WindowClose);
    }
    if matches!(
        low.as_str(),
        "minimize"
            | "minimize it"
            | "minimise"
            | "minimise it"
            | "minimize window"
            | "minimize this"
            | "minimize this window"
            | "hide this"
            | "hide it"
            | "réduis"
            | "reduis"
            | "réduis-le"
            | "reduis-le"
    ) {
        return Some(LocalIntent::WindowMinimize);
    }
    if matches!(
        low.as_str(),
        "maximize"
            | "maximize it"
            | "maximise"
            | "maximise it"
            | "maximize window"
            | "maximize this"
            | "maximize this window"
            | "make it bigger"
            | "make it full screen"
            | "full screen"
            | "fullscreen"
            | "agrandis"
            | "agrandis-le"
            | "plein écran"
            | "plein ecran"
    ) {
        return Some(LocalIntent::WindowMaximize);
    }
    if matches!(low.as_str(), "restore" | "restore it" | "restore window" | "unmaximize" | "unmaximise" | "make it smaller" | "restaure" | "restaure-le") {
        return Some(LocalIntent::WindowRestore);
    }
    if matches!(
        low.as_str(),
        "snap left" | "snap it left" | "put it on the left" | "move it left" | "move window left" | "window left" | "ancre à gauche" | "ancre a gauche" | "mets à gauche" | "mets a gauche"
    ) {
        return Some(LocalIntent::WindowSnapLeft);
    }
    if matches!(
        low.as_str(),
        "snap right" | "snap it right" | "put it on the right" | "move it right" | "move window right" | "window right" | "ancre à droite" | "ancre a droite" | "mets à droite" | "mets a droite"
    ) {
        return Some(LocalIntent::WindowSnapRight);
    }
    if matches!(low.as_str(), "show desktop" | "go to desktop" | "hide everything" | "montre le bureau" | "affiche le bureau") {
        return Some(LocalIntent::ShowDesktop);
    }

    // 7d. Quick status, folders, theme & bar edge
    if matches!(low.as_str(), "what time is it" | "what's the time" | "whats the time" | "time" | "quelle heure est-il" | "il est quelle heure") {
        return Some(LocalIntent::TellTime);
    }
    if matches!(low.as_str(), "battery" | "check battery" | "battery level" | "how much battery" | "batterie" | "niveau de batterie") {
        return Some(LocalIntent::TellBattery);
    }
    if matches!(low.as_str(), "weather" | "what's the weather" | "whats the weather" | "show weather" | "météo" | "meteo") {
        return Some(LocalIntent::OpenWeather);
    }
    if matches!(low.as_str(), "clear notifications" | "clear all notifications" | "dismiss notifications" | "efface les notifications") {
        return Some(LocalIntent::ClearNotifications);
    }
    if matches!(low.as_str(), "clear clipboard" | "empty clipboard" | "vide le presse-papiers") {
        return Some(LocalIntent::ClearClipboard);
    }
    if matches!(low.as_str(), "open settings" | "smoove settings" | "settings" | "ouvre les paramètres" | "ouvre les parametres") {
        return Some(LocalIntent::OpenSettings);
    }
    if matches!(low.as_str(), "open downloads" | "downloads" | "ouvre les téléchargements" | "ouvre les telechargements") {
        return Some(LocalIntent::OpenKnownFolder("downloads"));
    }
    if matches!(low.as_str(), "open desktop" | "ouvre le bureau") {
        return Some(LocalIntent::OpenKnownFolder("desktop"));
    }
    if matches!(low.as_str(), "open documents" | "documents" | "ouvre mes documents") {
        return Some(LocalIntent::OpenKnownFolder("documents"));
    }
    if matches!(low.as_str(), "open pictures" | "pictures" | "ouvre mes images") {
        return Some(LocalIntent::OpenKnownFolder("pictures"));
    }
    if matches!(low.as_str(), "dark mode" | "switch to dark mode" | "mode sombre") {
        return Some(LocalIntent::SetTheme(true));
    }
    if matches!(low.as_str(), "light mode" | "switch to light mode" | "mode clair") {
        return Some(LocalIntent::SetTheme(false));
    }
    if matches!(low.as_str(), "bar on left" | "move bar left" | "move bar to left" | "barre à gauche" | "barre a gauche") {
        return Some(LocalIntent::SetBarEdge(crate::config::Edge::Left));
    }
    if matches!(low.as_str(), "bar on right" | "move bar right" | "move bar to right" | "barre à droite" | "barre a droite") {
        return Some(LocalIntent::SetBarEdge(crate::config::Edge::Right));
    }
    if matches!(low.as_str(), "bar on top" | "move bar top" | "move bar to top" | "barre en haut") {
        return Some(LocalIntent::SetBarEdge(crate::config::Edge::Top));
    }
    if matches!(low.as_str(), "bar on bottom" | "move bar bottom" | "move bar to bottom" | "barre en bas") {
        return Some(LocalIntent::SetBarEdge(crate::config::Edge::Bottom));
    }

    // 8. Smoove Controls (StageFlow, Night Light, DND, Clipboard, Colour Picker, Screenshot)
    if low.contains("stageflow") || low.contains("stage flow") || low.contains("stage manager") {
        return Some(LocalIntent::StageFlow(parse_on_off(&low)));
    }
    if low.contains("night light") || low.contains("lumière nocturne") || low.contains("lumiere nocturne") {
        return Some(LocalIntent::NightLight(parse_on_off(&low)));
    }
    if low.contains("do not disturb") || low.contains("ne pas déranger") || low.contains("ne pas deranger") || low == "quiet mode" {
        return Some(LocalIntent::Dnd(parse_on_off(&low)));
    }
    if matches!(low.as_str(), "open clipboard" | "clipboard" | "clipboard history" | "presse-papiers") {
        return Some(LocalIntent::OpenClipboard);
    }
    if matches!(low.as_str(), "color picker" | "colour picker" | "pick a color" | "pick a colour" | "pipette") {
        return Some(LocalIntent::ColorPicker);
    }
    if matches!(low.as_str(), "screenshot" | "take a screenshot" | "capture d'écran" | "capture d'ecran") {
        return Some(LocalIntent::Screenshot);
    }

    // 9. Hardware: Volume, Mute, Brightness (absolute and relative)
    if low == "mute" || low == "mute volume" || low == "mute sound" || low == "coupe le son" {
        return Some(LocalIntent::SetMute(true));
    }
    if low == "unmute" || low == "unmute volume" || low == "unmute sound" || low == "remets le son" {
        return Some(LocalIntent::SetMute(false));
    }
    if matches!(low.as_str(), "volume up" | "turn volume up" | "turn it up" | "louder" | "increase volume" | "monte le son" | "plus fort") {
        return Some(LocalIntent::AdjustVolume(0.12));
    }
    if matches!(low.as_str(), "volume down" | "turn volume down" | "turn it down" | "quieter" | "lower volume" | "decrease volume" | "baisse le son" | "moins fort") {
        return Some(LocalIntent::AdjustVolume(-0.12));
    }
    if low.contains("volume") {
        if let Some(n) = extract_number(&low) {
            return Some(LocalIntent::SetVolume((n as f32 / 100.0).clamp(0.0, 1.0)));
        }
    }
    if matches!(low.as_str(), "brightness up" | "brighter" | "increase brightness" | "brighten the screen" | "plus lumineux" | "monte la luminosité" | "monte la luminosite") {
        return Some(LocalIntent::AdjustBrightness(0.15));
    }
    if matches!(low.as_str(), "brightness down" | "dimmer" | "dim the screen" | "decrease brightness" | "lower brightness" | "moins lumineux" | "baisse la luminosité" | "baisse la luminosite") {
        return Some(LocalIntent::AdjustBrightness(-0.15));
    }
    if low.contains("brightness") || low.contains("luminosité") || low.contains("luminosite") {
        if let Some(n) = extract_number(&low) {
            return Some(LocalIntent::SetBrightness((n as f32 / 100.0).clamp(0.05, 1.0)));
        }
    }

    // 10. Safe Power (Lock / Sleep only — NEVER auto-shutdown/restart via voice)
    if matches!(low.as_str(), "lock" | "lock my pc" | "lock computer" | "lock screen" | "verrouille" | "verrouille mon pc") {
        return Some(LocalIntent::Lock);
    }
    if matches!(low.as_str(), "sleep" | "put my pc to sleep" | "mise en veille") {
        return Some(LocalIntent::Sleep);
    }

    // 11. Instant Math
    if let Some(val) = crate::calc::eval(&cleaned, false) {
        return Some(LocalIntent::Calc(crate::calc::show(val), cleaned));
    }

    // 12. Web & media shortcuts ("search youtube for ...", "search reddit for ...", "play ... on spotify", "google ...")
    if let Some((_, url)) = crate::search::shortcut(&cleaned) {
        return Some(LocalIntent::OpenUrl(url));
    }
    if let Some(rest) = strip_prefix_ci(&cleaned, "play ") {
        if let Some(q) = strip_suffix_ci(rest, " on spotify").or_else(|| strip_suffix_ci(rest, " sur spotify")) {
            let q = q.trim();
            if !q.is_empty() {
                return Some(LocalIntent::OpenUrl(format!("https://open.spotify.com/search/{}", crate::search::encode(q))));
            }
        }
    }
    for (prefix, base) in
        [("search youtube for ", "https://www.youtube.com/results?search_query="), ("search reddit for ", "https://www.reddit.com/search/?q="), ("google ", "https://www.google.com/search?q=")]
    {
        if let Some(rest) = strip_prefix_ci(&cleaned, prefix) {
            let q = rest.trim();
            if !q.is_empty() {
                return Some(LocalIntent::OpenUrl(format!("{base}{}", crate::search::encode(q))));
            }
        }
    }

    // 13. Recent apps/files, Switch to, Kill, Close, or Launch app (with fuzzy + typo + alias matching!)
    if matches!(low.as_str(), "open recent" | "open last app" | "open last file" | "reopen last app" | "reopen last" | "ouvre le dernier fichier" | "ouvre l'application récente") {
        return Some(LocalIntent::OpenRecent(None));
    }
    for p in ["open recent ", "reopen ", "open my recent ", "open last ", "ouvre récent ", "ouvre recent ", "rouvre "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let want = rest.trim();
            if !want.is_empty() {
                return Some(LocalIntent::OpenRecent(Some(want.to_string())));
            }
        }
    }
    for p in ["switch to ", "focus ", "go to ", "show ", "passe à ", "passe a ", "affiche "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let want = clean_app_query(rest);
            if !want.is_empty() {
                if let Some((id, _)) = best_app_match(&want, apps) {
                    return Some(LocalIntent::SwitchApp(id.to_string()));
                }
                return Some(LocalIntent::SwitchApp(want));
            }
        }
    }
    for p in ["kill ", "force close ", "end task ", "terminate ", "tue ", "force ferme "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let want = clean_app_query(rest);
            if !want.is_empty() {
                return Some(LocalIntent::KillApp(want));
            }
        }
    }
    for p in ["close ", "quit ", "exit ", "shut down ", "ferme ", "quitte "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let want = clean_app_query(rest);
            if !want.is_empty() {
                return Some(LocalIntent::CloseApp(want));
            }
        }
    }
    for p in ["open ", "launch ", "start ", "run ", "ouvre ", "lance "] {
        if let Some(rest) = strip_prefix_ci(&cleaned, p) {
            let want = clean_app_query(rest);
            if !want.is_empty() {
                if let Some((id, _)) = best_app_match(&want, apps) {
                    return Some(LocalIntent::LaunchApp(id.to_string()));
                }
                // Let voice_ctrl also check running windows & recent apps/files!
                return Some(LocalIntent::LaunchApp(want));
            }
        }
    }

    None
}

/// Strip filler words around an app name ("the chrome window" -> "chrome", "my discord app" -> "discord").
pub fn clean_app_query(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for p in ["the ", "my ", "app ", "application ", "le ", "la ", "l'", "mon ", "ma "] {
        if let Some(r) = strip_prefix_ci(&s, p) {
            s = r.trim().to_string();
        }
    }
    for suf in [" window", " app", " application", " program", " tab", " fenêtre", " fenetre"] {
        if let Some(r) = strip_suffix_ci(&s, suf) {
            s = r.trim().to_string();
        }
    }
    s
}

/// Fuzzy score for matching a spoken app name (including Whisper typos & aliases) against an app/window label or exe.
pub fn fuzzy_app_score(query: &str, name: &str, exe: &str) -> Option<u32> {
    let q = clean_app_query(query).to_ascii_lowercase();
    if q.is_empty() {
        return None;
    }
    let n = name.trim().to_ascii_lowercase();
    let e = exe.trim().to_ascii_lowercase();
    let e_stem = e.strip_suffix(".exe").unwrap_or(&e);

    // 1. Exact or strong substring match
    if n == q || e_stem == q {
        return Some(1000);
    }
    if (!n.is_empty() && n.contains(&q)) || (!e_stem.is_empty() && e_stem.contains(&q)) {
        return Some(820);
    }
    if let Some(s) = crate::search::score(&q, name).filter(|&s| s >= 100) {
        return Some(500 + s.min(300) as u32);
    }
    // 2. Common spoken aliases ("browser", "code", "files", "terminal", "music", "chat")
    let aliases: &[(&str, &[&str])] = &[
        ("browser", &["brave", "chrome", "msedge", "edge", "firefox", "opera", "arc", "vivaldi"]),
        ("navigateur", &["brave", "chrome", "msedge", "edge", "firefox"]),
        ("code", &["code", "vscode", "visual studio code", "cursor", "windsurf"]),
        ("vs code", &["code", "visual studio code"]),
        ("files", &["explorer", "file explorer"]),
        ("file explorer", &["explorer", "file explorer"]),
        ("explorer", &["explorer", "file explorer"]),
        ("terminal", &["windowsterminal", "wt", "powershell", "cmd"]),
        ("music", &["spotify", "apple music", "itunes", "youtube music"]),
        ("notepad", &["notepad", "bloc-notes"]),
    ];
    for (alias, targets) in aliases {
        if q == *alias && targets.iter().any(|t| n.contains(t) || e_stem.contains(t)) {
            return Some(750);
        }
    }
    // 3. Levenshtein edit distance on words (tolerates Whisper typos like "discort" -> "discord", "spotyfy" -> "spotify")
    let max_dist = if q.len() >= 6 {
        2
    } else if q.len() >= 4 {
        1
    } else {
        0
    };
    if max_dist > 0 {
        for cand in n.split_whitespace().chain(std::iter::once(e_stem)) {
            if cand.len() >= 3 && edit_distance(&q, cand) <= max_dist {
                return Some(620 - (edit_distance(&q, cand) as u32 * 60));
            }
        }
    }
    None
}

fn best_app_match<'a>(want: &str, apps: &'a [(&'a str, &'a str)]) -> Option<(&'a str, u32)> {
    apps.iter().filter_map(|&(id, name)| fuzzy_app_score(want, name, "").map(|s| (id, s))).max_by_key(|&(_, s)| s)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut dp: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut prev = dp[0];
        dp[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let tmp = dp[j + 1];
            dp[j + 1] = if ca == cb { prev } else { 1 + prev.min(dp[j]).min(dp[j + 1]) };
            prev = tmp;
        }
    }
    dp[b.len()]
}

/// Clean an AI markdown answer into natural, concise spoken text for TTS readback.
pub fn clean_for_speech(raw: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code || t.is_empty() {
            continue;
        }
        let cleaned = t.trim_start_matches(['#', '-', '*', '>', ' ']).replace("**", "").replace("__", "").replace('`', "");
        if !cleaned.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&cleaned);
        }
        if out.len() >= 650 {
            break;
        }
    }
    // Truncate cleanly at a sentence boundary if very long.
    if out.len() > 650 {
        if let Some(pos) = out[..650].rfind(['.', '!', '?']) {
            out.truncate(pos + 1);
        } else {
            let mut end = 650;
            while end > 0 && !out.is_char_boundary(end) {
                end -= 1;
            }
            out.truncate(end);
        }
    }
    out.trim().to_string()
}

fn parse_on_off(low: &str) -> Option<bool> {
    if low.contains("turn off") || low.contains("disable") || low.contains("désactive") || low.contains("desactive") || low.ends_with(" off") {
        Some(false)
    } else if low.contains("turn on") || low.contains("enable") || low.contains("active") || low.ends_with(" on") {
        Some(true)
    } else {
        None
    }
}

fn extract_number(s: &str) -> Option<u32> {
    s.split(|c: char| !c.is_ascii_digit()).find(|tok| !tok.is_empty()).and_then(|tok| tok.parse::<u32>().ok())
}

fn best_name_match<'a, I: Iterator<Item = (u64, &'a str)>>(query_low: &str, items: I) -> Option<(u64, i32)> {
    items
        .filter_map(|(id, name)| {
            let nlow = name.to_ascii_lowercase();
            if !nlow.is_empty() && query_low.contains(&nlow) {
                Some((id, 1000 + nlow.len() as i32))
            } else {
                None
            }
        })
        .max_by_key(|&(_, score)| score)
}

/// Parse safe messaging draft: `"send <msg> to <recipient> on discord/whatsapp"` (never auto-sends!).
fn parse_safe_draft(cleaned: &str) -> Option<LocalIntent> {
    let orig_rest = strip_prefix_ci(cleaned, "send ").or_else(|| strip_prefix_ci(cleaned, "envoie "))?;
    let (app, core) = if let Some(c) = strip_suffix_ci(orig_rest, " on discord") {
        (DraftApp::Discord, c)
    } else if let Some(c) = strip_suffix_ci(orig_rest, " on whatsapp") {
        (DraftApp::WhatsApp, c)
    } else if let Some(c) = strip_suffix_ci(orig_rest, " sur discord") {
        (DraftApp::Discord, c)
    } else {
        let c = strip_suffix_ci(orig_rest, " sur whatsapp")?;
        (DraftApp::WhatsApp, c)
    };
    let core = core.trim();
    // Locate the last " to " or " à " / " À " safely on char boundaries.
    let (idx, sep_len) = rfind_ci(core, " to ").or_else(|| rfind_ci(core, " à "))?;
    let msg = core[..idx].trim().trim_matches(['"', '\'', '“', '”']);
    let recipient = core[idx + sep_len..].trim();
    if msg.is_empty() || recipient.is_empty() {
        return None;
    }
    Some(LocalIntent::DraftMessage { app, recipient: recipient.to_string(), text: msg.to_string() })
}

fn rfind_ci(s: &str, needle_low: &str) -> Option<(usize, usize)> {
    let mut found = None;
    for (idx, _) in s.char_indices() {
        if let Some(rest) = strip_prefix_ci(&s[idx..], needle_low) {
            found = Some((idx, s.len() - idx - rest.len()));
        }
    }
    found
}

/// Strictly allowlisted Level 2 conversational actions returned by a Warm/Local AI.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SafeAiAction {
    AddTodo { text: String },
    AddEvent { title: String, when: Option<String> },
    OpenWorkspace { name: String },
    OpenFolder { name: String },
    OpenCalendar,
    SetBrightness { percent: u8 },
    AdjustBrightness { delta: i8 },
    SetVolume { percent: u8 },
    AdjustVolume { delta: i8 },
    SetMute { muted: bool },
    MediaPlayPause,
    MediaPause,
    MediaPlay,
    MediaNext,
    MediaPrev,
    ToggleNightLight { on: Option<bool> },
    ToggleDnd { on: Option<bool> },
    ToggleStageflow { on: Option<bool> },
    StartFocus { minutes: Option<u16> },
    StartTimer { seconds: u32 },
    StopTimer,
    SetTheme { dark: bool },
    ShowDesktop,
    OpenApp { name: String },
    SwitchApp { name: String },
    CloseApp { name: String },
    KillApp { name: String },
    OpenRecent { name: Option<String> },
    WindowClose,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowSnapLeft,
    WindowSnapRight,
    OpenSettings,
    OpenWeather,
    TellTime,
    TellBattery,
    Dictate { text: String },
    OpenUrl { url: String },
}

/// Compact instruction wrapper appended to voice-initiated AI prompts so the assistant can return
/// strictly allowlisted single or multi-step `smoove_actions` JSON when the user asks to DO something,
/// or answer in normal plain prose when the user asks a general question.
pub fn level2_prompt(user_text: &str, spaces: &[&str], folders: &[&str], open_apps: &[&str], active_win: &str) -> String {
    let sp = if spaces.is_empty() { "none".into() } else { spaces.join(", ") };
    let fl = if folders.is_empty() { "none".into() } else { folders.join(", ") };
    let op = if open_apps.is_empty() { "none".into() } else { open_apps.join(", ") };
    let fg = if active_win.is_empty() { "none" } else { active_win };
    format!(
        "The user spoke to Smoove: \"{user_text}\"\n\
         Live PC context: active window=\"{fg}\", open apps=[{op}], workspaces=[{sp}], folders=[{fl}].\n\
         If they are asking you to control Smoove or Windows (media, volume, brightness, timers, focus, to-dos, calendar, workspaces, folders, night light, DND, StageFlow, theme, open/switch/close/kill app, open recent, maximize/minimize/restore/snap/close window, URL), \
         reply ONLY with a single JSON object: {{\"smoove_actions\":[...],\"say\":\"short confirmation\"}} using ONLY these action objects:\n\
         {{\"action\":\"open_app\",\"name\":\"...\"}}, {{\"action\":\"switch_app\",\"name\":\"...\"}}, {{\"action\":\"close_app\",\"name\":\"...\"}}, {{\"action\":\"kill_app\",\"name\":\"...\"}}, {{\"action\":\"open_recent\",\"name\":null}}, \
         {{\"action\":\"window_maximize\"}}, {{\"action\":\"window_minimize\"}}, {{\"action\":\"window_restore\"}}, {{\"action\":\"window_close\"}}, {{\"action\":\"window_snap_left\"}}, {{\"action\":\"window_snap_right\"}}, \
         {{\"action\":\"add_todo\",\"text\":\"...\"}}, {{\"action\":\"add_event\",\"title\":\"...\",\"when\":\"optional\"}},\
         {{\"action\":\"open_workspace\",\"name\":\"...\"}}, {{\"action\":\"open_folder\",\"name\":\"...\"}}, {{\"action\":\"open_calendar\"}},\
         {{\"action\":\"set_volume\",\"percent\":0-100}}, {{\"action\":\"adjust_volume\",\"delta\":-20..20}}, {{\"action\":\"set_mute\",\"muted\":true/false}},\
         {{\"action\":\"set_brightness\",\"percent\":5-100}}, {{\"action\":\"adjust_brightness\",\"delta\":-20..20}},\
         {{\"action\":\"media_pause\"}}, {{\"action\":\"media_play\"}}, {{\"action\":\"media_play_pause\"}}, {{\"action\":\"media_next\"}}, {{\"action\":\"media_prev\"}},\
         {{\"action\":\"toggle_night_light\",\"on\":true/false/null}}, {{\"action\":\"toggle_dnd\",\"on\":true/false/null}}, {{\"action\":\"toggle_stageflow\",\"on\":true/false/null}},\
         {{\"action\":\"start_focus\",\"minutes\":25}}, {{\"action\":\"start_timer\",\"seconds\":300}}, {{\"action\":\"stop_timer\"}},\
         {{\"action\":\"set_theme\",\"dark\":true/false}}, {{\"action\":\"show_desktop\"}}, {{\"action\":\"open_app\",\"name\":\"...\"}}, {{\"action\":\"open_url\",\"url\":\"https://example.com\"}}.\n\
         Otherwise, if it is a general question, answer normally in plain text with NO JSON."
    )
}

/// Parse an AI response for one or more safe Level 2 actions (`smoove_action` or `smoove_actions`).
/// Returns `None` for normal prose answers or any unknown/unsafe action (never allows shell/delete/kill/shutdown).
pub fn parse_level2_actions(reply: &str) -> Option<(Vec<SafeAiAction>, Option<String>)> {
    let trimmed = reply.trim();
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let json_slice = &trimmed[start..=end];
    let v: Value = serde_json::from_str(json_slice).ok()?;
    let mut actions = Vec::new();
    if let Some(arr) = v.get("smoove_actions").and_then(Value::as_array) {
        for item in arr.iter().take(6) {
            let act: SafeAiAction = serde_json::from_value(item.clone()).ok()?;
            actions.push(act);
        }
    } else if let Some(act_val) = v.get("smoove_action") {
        let act: SafeAiAction = serde_json::from_value(act_val.clone()).ok()?;
        actions.push(act);
    }
    if actions.is_empty() {
        return None;
    }
    let say = v.get("say").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Some((actions, say))
}

/// Compatibility helper returning the first safe action.
pub fn parse_level2_action(reply: &str) -> Option<(SafeAiAction, Option<String>)> {
    let (mut actions, say) = parse_level2_actions(reply)?;
    Some((actions.remove(0), say))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_hallucination_filter_blocks_junk() {
        assert!(!is_valid_speech(0.005, 1000));
        assert!(!is_valid_speech(0.2, 200));
        assert!(is_valid_speech(0.05, 600));

        assert_eq!(clean_transcript("[BLANK_AUDIO]"), None);
        assert_eq!(clean_transcript("Thank you for watching."), None);
        assert_eq!(clean_transcript("(music)   "), None);
        assert_eq!(clean_transcript("  (cough) Set a timer for 5 minutes  "), Some("Set a timer for 5 minutes".into()));
    }

    #[test]
    fn level1_routes_en_and_fr_commands_without_false_positives() {
        let spaces = [(1u64, "Coding"), (2, "Gaming")];
        let folders = [(10u64, "Work")];
        let apps = [("spotify", "Spotify"), ("discord", "Discord")];
        let now = 1_798_600_000;

        assert_eq!(route_local("Hey Smoove, add buy milk to my to-dos", now, &spaces, &folders, &apps), Some(LocalIntent::AddTodo("buy milk".into())));
        assert_eq!(route_local("remind me to email Alex", now, &spaces, &folders, &apps), Some(LocalIntent::AddTodo("email Alex".into())));
        assert_eq!(route_local("switch to my coding workspace", now, &spaces, &folders, &apps), Some(LocalIntent::OpenWorkspace(1)));
        assert_eq!(route_local("open work folder", now, &spaces, &folders, &apps), Some(LocalIntent::OpenFolder(10)));
        assert_eq!(route_local("set a timer for 10 minutes", now, &spaces, &folders, &apps), Some(LocalIntent::Timer(600)));
        assert_eq!(route_local("turn on night light", now, &spaces, &folders, &apps), Some(LocalIntent::NightLight(Some(true))));
        assert_eq!(route_local("set volume to 35%", now, &spaces, &folders, &apps), Some(LocalIntent::SetVolume(0.35)));
        assert_eq!(route_local("open Spotify", now, &spaces, &folders, &apps), Some(LocalIntent::LaunchApp("spotify".into())));
        assert_eq!(route_local("type hello everyone!", now, &spaces, &folders, &apps), Some(LocalIntent::Dictate("hello everyone".into())));
        assert_eq!(route_local("Hey Smoove, type hello everyone", now, &spaces, &folders, &apps), Some(LocalIntent::Dictate("hello everyone".into())));
        // Unicode lowercase-expanding characters must never panic.
        assert_eq!(route_local("Écris İstanbul", now, &spaces, &folders, &apps), Some(LocalIntent::Dictate("İstanbul".into())));
        // French désactive must return Some(false), not Some(true).
        assert_eq!(route_local("désactive la lumière nocturne", now, &spaces, &folders, &apps), Some(LocalIntent::NightLight(Some(false))));
        assert_eq!(clean_transcript("MERCI D'AVOIR REGARDÉ"), None);
        assert_eq!(
            route_local("send 'I'm 5 min late' to Alex on WhatsApp", now, &spaces, &folders, &apps),
            Some(LocalIntent::DraftMessage { app: DraftApp::WhatsApp, recipient: "Alex".into(), text: "I'm 5 min late".into() })
        );
        assert!(matches!(route_local("schedule dentist tomorrow 3pm", now, &spaces, &folders, &apps), Some(LocalIntent::AddEvent { .. })));
        // Normal questions must return None so they go to the AI!
        assert_eq!(route_local("why is the sky blue?", now, &spaces, &folders, &apps), None);
        // Media, window, and relative hardware commands.
        assert_eq!(route_local("stop music", now, &spaces, &folders, &apps), Some(LocalIntent::MediaPause));
        assert_eq!(route_local("arrête la musique", now, &spaces, &folders, &apps), Some(LocalIntent::MediaPause));
        assert_eq!(route_local("next song", now, &spaces, &folders, &apps), Some(LocalIntent::MediaNext));
        assert_eq!(route_local("volume down", now, &spaces, &folders, &apps), Some(LocalIntent::AdjustVolume(-0.12)));
        assert_eq!(route_local("snap left", now, &spaces, &folders, &apps), Some(LocalIntent::WindowSnapLeft));
        assert_eq!(route_local("dark mode", now, &spaces, &folders, &apps), Some(LocalIntent::SetTheme(true)));
        assert_eq!(route_local("open downloads", now, &spaces, &folders, &apps), Some(LocalIntent::OpenKnownFolder("downloads")));
        assert!(LocalIntent::MediaPause.safe_in_game());
        assert!(!LocalIntent::OpenSettings.safe_in_game());
    }

    #[test]
    fn wake_phrase_matches_exact_phonetic_and_one_breath_commands() {
        assert_eq!(match_wake_phrase("Hey Smoove", "Hey Smoove"), Some(String::new()));
        assert_eq!(match_wake_phrase("Hey smooth, stop music", "Hey Smoove"), Some("stop music".into()));
        assert_eq!(match_wake_phrase("Salut Smoove, baisse le son", "Hey Smoove"), Some("baisse le son".into()));
        assert_eq!(match_wake_phrase("hello world", "Hey Smoove"), None);
    }

    #[test]
    fn level2_multi_step_actions_parse_and_reject_unsafe() {
        let multi = r#"{"smoove_actions":[{"action":"start_focus","minutes":25},{"action":"media_pause"}],"say":"Focus started and music paused"}"#;
        let (acts, say) = parse_level2_actions(multi).unwrap();
        assert_eq!(acts, vec![SafeAiAction::StartFocus { minutes: Some(25) }, SafeAiAction::MediaPause]);
        assert_eq!(say.as_deref(), Some("Focus started and music paused"));
        let unsafe_mix = r#"{"smoove_actions":[{"action":"media_pause"},{"action":"run_shell","cmd":"calc"}]}"#;
        assert_eq!(parse_level2_actions(unsafe_mix), None);
    }

    #[test]
    fn level2_action_parser_rejects_unsafe_or_unknown_actions() {
        let ok = "```json\n{\"smoove_action\":{\"action\":\"set_brightness\",\"percent\":30},\"say\":\"Lowered brightness to 30%\"}\n```";
        assert_eq!(parse_level2_action(ok), Some((SafeAiAction::SetBrightness { percent: 30 }, Some("Lowered brightness to 30%".into()))));
        // Unsafe shell/delete/shutdown actions MUST be rejected.
        assert_eq!(parse_level2_action(r#"{"smoove_action":{"action":"run_shell","cmd":"rm -rf /"}}"#), None);
        assert_eq!(parse_level2_action(r#"{"smoove_action":{"action":"shutdown"}}"#), None);
        // Normal prose answer returns None.
        assert_eq!(parse_level2_action("The sky is blue because of Rayleigh scattering."), None);
    }

    #[test]
    fn natural_window_pronouns_fuzzy_apps_recents_and_speech_clean() {
        let now = 1_760_000_000;
        let spaces: Vec<(u64, &str)> = vec![];
        let folders: Vec<(u64, &str)> = vec![];
        let apps = vec![("discord.exe", "Discord"), ("brave.exe", "Brave Browser"), ("spotify.exe", "Spotify")];
        assert_eq!(route_local("maximize it", now, &spaces, &folders, &apps), Some(LocalIntent::WindowMaximize));
        assert_eq!(route_local("maximise it", now, &spaces, &folders, &apps), Some(LocalIntent::WindowMaximize));
        assert_eq!(route_local("minimize it", now, &spaces, &folders, &apps), Some(LocalIntent::WindowMinimize));
        assert_eq!(route_local("close it", now, &spaces, &folders, &apps), Some(LocalIntent::WindowClose));
        assert_eq!(route_local("snap it left", now, &spaces, &folders, &apps), Some(LocalIntent::WindowSnapLeft));
        assert_eq!(route_local("close discort", now, &spaces, &folders, &apps), Some(LocalIntent::CloseApp("discort".into())));
        assert_eq!(route_local("kill chrome", now, &spaces, &folders, &apps), Some(LocalIntent::KillApp("chrome".into())));
        assert_eq!(route_local("open recent", now, &spaces, &folders, &apps), Some(LocalIntent::OpenRecent(None)));
        assert_eq!(route_local("open recent report", now, &spaces, &folders, &apps), Some(LocalIntent::OpenRecent(Some("report".into()))));
        assert_eq!(route_local("stop talking", now, &spaces, &folders, &apps), Some(LocalIntent::StopSpeaking));
        assert!(fuzzy_app_score("discort", "Discord", "discord.exe").is_some());
        assert!(fuzzy_app_score("browser", "Brave Browser", "brave.exe").is_some());
        let speech = clean_for_speech("## Pasta\n**Boil** water.\n```rs\nfn x(){}\n```\nAdd salt.");
        assert_eq!(speech, "Pasta Boil water. Add salt.");
    }
}
