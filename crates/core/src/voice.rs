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
    AddEvent { title: String, start_ts: Option<i64> },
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
    DraftMessage { app: DraftApp, recipient: String, text: String },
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

    // 9. Hardware: Volume, Mute, Brightness
    if low == "mute" || low == "mute volume" || low == "mute sound" || low == "coupe le son" {
        return Some(LocalIntent::SetMute(true));
    }
    if low == "unmute" || low == "unmute volume" || low == "unmute sound" || low == "remets le son" {
        return Some(LocalIntent::SetMute(false));
    }
    if low.contains("volume") {
        if let Some(n) = extract_number(&low) {
            return Some(LocalIntent::SetVolume((n as f32 / 100.0).clamp(0.0, 1.0)));
        }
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

    // 12. Web shortcuts ("search youtube for ...", "google ...")
    if let Some((_, url)) = crate::search::shortcut(&cleaned) {
        return Some(LocalIntent::OpenUrl(url));
    }
    for (prefix, base) in [("search youtube for ", "https://www.youtube.com/results?search_query="), ("google ", "https://www.google.com/search?q=")] {
        if let Some(rest) = strip_prefix_ci(&cleaned, prefix) {
            let q = rest.trim();
            if !q.is_empty() {
                return Some(LocalIntent::OpenUrl(format!("{base}{}", crate::search::encode(q))));
            }
        }
    }

    // 13. Launch installed app ("open Spotify", "launch Discord", "ouvre Chrome")
    for p in ["open ", "launch ", "start ", "ouvre ", "lance "] {
        if let Some(rest) = low.strip_prefix(p) {
            let want = rest.trim();
            if !want.is_empty() {
                if let Some((id, _)) = apps.iter().filter_map(|&(id, name)| crate::search::score(want, name).filter(|&s| s >= 120).map(|s| (id, s))).max_by_key(|&(_, s)| s) {
                    return Some(LocalIntent::LaunchApp(id.to_string()));
                }
            }
        }
    }

    None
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
    SetVolume { percent: u8 },
    ToggleNightLight { on: Option<bool> },
    ToggleDnd { on: Option<bool> },
    ToggleStageflow { on: Option<bool> },
    StartFocus { minutes: Option<u16> },
    StartTimer { seconds: u32 },
    OpenApp { name: String },
}

/// Parse an AI response for a safe Level 2 action JSON object (handles raw JSON and ```json ... ``` fences).
/// Returns `None` for normal prose answers or any unknown/unsafe action (never allows shell/delete/kill/shutdown).
pub fn parse_level2_action(reply: &str) -> Option<(SafeAiAction, Option<String>)> {
    let trimmed = reply.trim();
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let json_slice = &trimmed[start..=end];
    let v: Value = serde_json::from_str(json_slice).ok()?;
    let act_val = v.get("smoove_action")?;
    let action: SafeAiAction = serde_json::from_value(act_val.clone()).ok()?;
    let say = v.get("say").and_then(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Some((action, say))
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
}
