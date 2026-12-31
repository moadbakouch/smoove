//! Voice assistant controller, Level 1/2 smart routing executor, replace-in-place progress/toggle
//! notifications, periodic 2–3 hour hidden-feature tips, and one-time bar customizer prompt.
use crate::app::{App, Tick};
use crate::jobs::Msg;
use crate::state::*;
use crate::views::topic;
use crate::voice_engine;
use smooth_core::config::{Theme, VoiceTrigger};
use smooth_core::i18n::tr;
use smooth_core::voice::{is_valid_speech, level2_prompt, match_wake_phrase, route_local, LocalIntent, SafeAiAction};
use smooth_platform as os;
use smooth_platform::{audio, keys, media, notify, power, wins};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Periodic hidden-feature & shortcut tips shown every 2.5 hours (never in games or DND).
pub struct HiddenTip {
    pub title: &'static str,
    pub body: &'static str,
    pub page: Page,
}

/// True when Voice Assistant & Agentic AI are unlocked (owner dev build via `owner.key` or `SMOOVE_VOICE_DEV=1`).
/// Public release builds show a clean "Coming soon" card while keeping AI text search and AI limits active.
pub fn voice_unlocked(st: &State) -> bool {
    st.inbox.mine || std::env::var_os("SMOOVE_VOICE_DEV").is_some()
}

pub const HIDDEN_TIPS: &[HiddenTip] = &[
    HiddenTip { title: "Tip: Instant File Preview", body: "Tap Space on any file in File Explorer or Desktop to preview images, PDFs, videos, and code.", page: Page::Keys },
    HiddenTip { title: "Tip: StageFlow Focus Mode", body: "Press Ctrl+Alt+S anytime to organize open apps into clean side stages without touching Win+Tab.", page: Page::Windows },
    HiddenTip { title: "Tip: Power Shortcuts Are Ready", body: "Try Win+X for the power menu, Win+R for Run, Win+. for Emoji, and right-click the empty desktop.", page: Page::Keys },
    HiddenTip { title: "Tip: Left & Right Vertical Bar", body: "Move Smoove to the Left, Right, Top, or Bottom edge and tune its distance from the screen edge.", page: Page::Bar },
    HiddenTip { title: "Tip: End Heavy Apps in One Click", body: "Click the CPU, Memory, or Network pill on your bar to see top apps and end stuck tasks cleanly.", page: Page::Bar },
];

/// Every 2.5 hours (within the requested 2–3 hour window).
pub const HIDDEN_TIP_INTERVAL: Duration = Duration::from_secs(2 * 3600 + 30 * 60);

impl App {
    /// Push a replace-in-place Smoove self-notification (never stacks duplicates when toggled rapidly).
    pub fn notify_self(&mut self, key: &'static str, title: impl Into<String>, body: impl Into<String>, secs: u64, to: To, progress: Option<f32>) {
        let note = notify::Note { app: smooth_core::APP.into(), title: title.into(), body: body.into(), ..Default::default() };
        let until = Instant::now() + Duration::from_secs(secs.max(2));
        self.st.push_toast_keyed(key, progress, note, until, to);
        self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
        self.later(Tick::Pill, secs.max(2) * 1000);
    }

    /// Show a one-time contextual tip the first time the user tries a feature (dormant until used).
    pub fn maybe_first_use_guide(&mut self, id: &str, title: &'static str, body: &'static str) {
        if self.st.playing || self.quiet() || !self.covered.is_empty() || self.run.trial || self.run.hands_off || self.st.cfg.alerts.place == smooth_core::config::AlertPlace::Off {
            return;
        }
        if self.memory.seen_guides.iter().any(|s| s == id) {
            return;
        }
        self.memory.seen_guides.push(id.to_string());
        let _ = smooth_core::store::save(&crate::update::memory_file(), &self.memory);
        self.notify_self("smoove-guide", tr(title), tr(body), 8, To::SelfToggle, None);
    }

    /// Schedule the next periodic 2–3 hour hidden-feature tip.
    pub fn schedule_hidden_tip(&mut self) {
        if !self.st.cfg.general.tips_enabled {
            self.st.next_tip_at = None;
            self.cancel(Tick::HiddenTip);
            return;
        }
        let when = Instant::now() + HIDDEN_TIP_INTERVAL;
        self.st.next_tip_at = Some(when);
        self.later(Tick::HiddenTip, HIDDEN_TIP_INTERVAL.as_millis() as u64);
    }

    pub fn fire_hidden_tip(&mut self) {
        if !self.st.cfg.general.tips_enabled {
            return;
        }
        self.schedule_hidden_tip();
        if self.st.playing
            || self.quiet()
            || !self.covered.is_empty()
            || self.run.trial
            || self.run.hands_off
            || self.st.cfg.alerts.place == smooth_core::config::AlertPlace::Off
            || !self.st.cfg.general.welcomed
        {
            return;
        }
        let idx = self.st.tip_idx % HIDDEN_TIPS.len();
        self.st.tip_idx = (idx + 1) % HIDDEN_TIPS.len();
        let tip = &HIDDEN_TIPS[idx];
        self.notify_self("smoove-tip", tr(tip.title), tr(tip.body), 12, To::Tip(idx), None);
    }

    pub fn open_hidden_tip(&mut self, idx: usize) {
        let page = HIDDEN_TIPS.get(idx).map(|t| t.page).unwrap_or(Page::Keys);
        self.st.toasts.retain(|t| t.replace_key != Some("smoove-tip"));
        self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
        self.act(Act::Open(What::Settings(page)), self.keyboard());
    }

    pub fn disable_hidden_tips(&mut self) {
        self.st.cfg.general.tips_enabled = false;
        self.st.next_tip_at = None;
        self.cancel(Tick::HiddenTip);
        self.st.toasts.retain(|t| t.replace_key != Some("smoove-tip"));
        self.unsaved.config = true;
        self.later(Tick::Save, 500);
        self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
    }

    /// One-time "What do you want on your bar?" prompt for upgrading users, with a 5-second guard
    /// on "Choose now" so users never accidentally overwrite their existing bar layout.
    pub fn maybe_show_bar_prompt(&mut self) {
        if !self.st.cfg.general.welcomed || self.st.playing || self.quiet() || self.run.trial || self.run.hands_off || self.st.cfg.alerts.place == smooth_core::config::AlertPlace::Off {
            return;
        }
        if self.memory.bar_prompted {
            return;
        }
        self.memory.bar_prompted = true;
        let _ = smooth_core::store::save(&crate::update::memory_file(), &self.memory);
        self.st.bar_prompt_until = Some(Instant::now() + Duration::from_secs(5));
        self.notify_self("smoove-bar-prompt", tr("What do you want on your bar?"), tr("You can keep your current bar or pick your pills live."), 30, To::BarPrompt, None);
        self.later(Tick::BarPrompt, 1000);
    }

    pub fn tick_bar_prompt(&mut self) {
        let Some(until) = self.st.bar_prompt_until else { return };
        if Instant::now() < until {
            self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
            self.later(Tick::BarPrompt, 1000);
        } else {
            self.st.bar_prompt_until = None;
            self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
        }
    }

    pub fn bar_prompt_keep(&mut self) {
        self.st.bar_prompt_until = None;
        self.st.toasts.retain(|t| t.replace_key != Some("smoove-bar-prompt"));
        self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
    }

    pub fn bar_prompt_choose(&mut self) {
        if self.st.bar_prompt_until.is_some_and(|u| Instant::now() < u) {
            // Still in the 5-second safety countdown; ignore accidental click.
            return;
        }
        self.st.bar_prompt_until = None;
        self.st.toasts.retain(|t| t.replace_key != Some("smoove-bar-prompt"));
        self.dirty |= topic::NOTES | topic::PILL | topic::VIEW;
        // Open Welcome step 2 ("What do you want on your bar?") live customizer.
        self.act(Act::Open(What::Welcome(2)), self.keyboard());
    }

    /// Sync voice hotkey atomics with current config and game state.
    pub fn sync_voice_keys(&self) {
        if !voice_unlocked(&self.st) {
            keys::VOICE_WIN.store(false, Relaxed);
            keys::VOICE_ALT_SPACE.store(false, Relaxed);
            return;
        }
        let active = self.st.cfg.voice.enabled && !self.st.playing && !self.run.trial;
        let win_on = active && matches!(self.st.cfg.voice.trigger, VoiceTrigger::WinHold | VoiceTrigger::WinLatch | VoiceTrigger::Both);
        let alt_on = active && self.st.cfg.voice.alt_space;
        keys::VOICE_WIN.store(win_on, Relaxed);
        keys::VOICE_ALT_SPACE.store(alt_on, Relaxed);
    }

    /// Refresh cached audio input/output devices and local Whisper disk status on a background thread.
    pub fn voice_refresh_status(&mut self) {
        if !voice_unlocked(&self.st) {
            return;
        }
        self.st.voice_ready = voice_engine::is_ready(self.st.cfg.voice.model);
        self.st.tts_ready = voice_engine::tts_ready();
        self.st.voice_disk_bytes = voice_engine::voice_disk_bytes();
        self.st.voice_warm = voice_engine::is_warm_whisper_running();
        let link = self.link.clone();
        os::util::thread("voice-devs", move || {
            let (inputs, outputs) = os::voice::list_audio_devices();
            link.send(Msg::VoiceDevices(inputs, outputs));
        });
    }

    /// Handle keyboard hook voice events.
    pub fn on_voice_key(&mut self, k: keys::Key) {
        if !voice_unlocked(&self.st) {
            return;
        }
        match k {
            keys::Key::VoiceDown => {
                if !self.st.cfg.voice.enabled || self.st.playing {
                    return;
                }
                if self.st.voice_phase.listening() {
                    self.voice_stop_and_transcribe();
                } else {
                    let latched = self.st.cfg.voice.trigger == VoiceTrigger::WinLatch;
                    self.voice_start(latched);
                }
            }
            keys::Key::VoiceUp => {
                if let VoicePhase::Listening { latched } = self.st.voice_phase {
                    let held_ms = self.st.voice_started.map(|t| t.elapsed().as_millis()).unwrap_or(0);
                    match self.st.cfg.voice.trigger {
                        VoiceTrigger::WinHold => self.voice_stop_and_transcribe(),
                        VoiceTrigger::WinLatch => {
                            // Stay listening hands-free until silence or tap.
                            if !latched {
                                self.st.voice_phase = VoicePhase::Listening { latched: true };
                                self.dirty |= topic::VIEW | topic::SEARCH;
                            }
                        }
                        VoiceTrigger::Both => {
                            // Quick hold-and-release (< 550 ms after trigger) latches into hands-free mode;
                            // long hold-to-speak sends immediately on release!
                            if held_ms < 550 {
                                self.st.voice_phase = VoicePhase::Listening { latched: true };
                                self.st.voice_silent_since = None;
                                self.dirty |= topic::VIEW | topic::SEARCH;
                            } else {
                                self.voice_stop_and_transcribe();
                            }
                        }
                    }
                }
            }
            keys::Key::VoiceCancel => {
                if self.st.voice_phase.active() {
                    self.voice_cancel();
                }
            }
            keys::Key::VoiceToggle => {
                if !self.st.cfg.voice.enabled || self.st.playing {
                    return;
                }
                if self.st.voice_phase.listening() {
                    self.voice_stop_and_transcribe();
                } else {
                    self.voice_start(true);
                }
            }
            _ => {}
        }
    }

    /// Start or stop the low-CPU offline wake-word listener based on config and game state.
    /// Uses WASAPI Shared Mode so it keeps working even while Discord, games, or browsers use the mic.
    pub fn sync_wake_listener(&mut self) {
        if !voice_unlocked(&self.st) {
            self.voice_wake = None;
            return;
        }
        let allow_now = !self.st.playing || self.st.cfg.voice.wake_in_fullscreen;
        let want = self.st.cfg.voice.enabled && self.st.cfg.voice.wake_word && self.st.voice_ready && !self.st.voice_phase.active() && allow_now && !self.run.trial && !self.run.hands_off;
        if want {
            if self.voice_wake.is_none() {
                let link = self.link.clone();
                let on_speech = Arc::new(move |samples: Vec<i16>| link.send(Msg::VoiceWakeChunk(samples)));
                self.voice_wake = Some(os::voice::WakeListener::start(self.st.cfg.voice.input_device.clone(), on_speech));
            }
        } else {
            self.voice_wake = None;
        }
    }

    pub fn on_voice_wake_chunk(&mut self, samples: Vec<i16>) {
        if self.voice_wake_busy || self.st.voice_phase.active() || !self.st.cfg.voice.enabled || !self.st.cfg.voice.wake_word {
            return;
        }
        self.voice_wake_busy = true;
        let model = self.st.cfg.voice.model;
        let lang = self.st.cfg.voice.language;
        let warm = self.st.cfg.search.warm || self.st.cfg.voice.wake_word;
        let phrase = self.st.cfg.voice.wake_phrase.clone();
        let link = self.link.clone();
        let prompt = self.voice_whisper_prompt();
        os::util::thread("voice-wake-stt", move || {
            let wav = os::voice::encode_wav_16k_mono(&samples);
            let matched =
                voice_engine::transcribe(&wav, model, lang, warm, &prompt).ok().and_then(|raw| smooth_core::voice::clean_transcript(&raw)).and_then(|clean| match_wake_phrase(&clean, &phrase));
            link.send(Msg::VoiceWakeResult(matched));
        });
    }

    pub fn on_voice_wake_result(&mut self, matched: Option<String>) {
        self.voice_wake_busy = false;
        let Some(trailing) = matched else { return };
        if !self.st.cfg.voice.enabled || !self.st.cfg.voice.wake_word || self.st.voice_phase.active() {
            return;
        }
        if trailing.is_empty() {
            // Wake word alone ("Hey Smoove") -> open hands-free listening (headless if fullscreen/game).
            self.voice_start(true);
        } else {
            // One-breath command ("Hey Smoove, stop music") -> execute immediately!
            if self.st.cfg.voice.chime && !self.st.cfg.alerts.do_not_disturb && !self.st.sound.muted {
                os::voice::play_chime(true, self.st.cfg.voice.output_device.clone());
            }
            self.execute_voice_transcript(trailing);
        }
    }

    pub fn voice_start(&mut self, latched: bool) {
        if !voice_unlocked(&self.st) {
            return;
        }
        if self.st.playing && !self.st.cfg.voice.wake_in_fullscreen {
            return;
        }
        if !self.st.cfg.voice.enabled {
            self.notify_self("voice-setup", tr("Voice is off"), tr("Turn on Local Voice in Settings → AI."), 6, To::VoiceSetup, None);
            return;
        }
        if !voice_engine::is_ready(self.st.cfg.voice.model) {
            self.st.voice_ready = false;
            self.notify_self("voice-setup", tr("Voice model needed"), tr("Download the local voice model in Settings → AI."), 7, To::VoiceSetup, None);
            return;
        }

        // Stop any active TTS playback before listening, and remember the active non-Smoove window
        // so commands like "maximize it", "close it", "snap it left" always target the right window!
        self.tts_stop();
        let fg = wins::foreground();
        self.voice_target_hwnd = if fg != 0 && !self.screens.iter().any(|s| s.input == fg || s.show == fg) { fg } else { self.st.active };

        // Pause wake listener while actively recording so only one WASAPI capture runs.
        self.voice_wake = None;
        self.voice_recorder = None;
        self.voice_duck = None;

        self.voice_seq = self.voice_seq.wrapping_add(1);
        let seq = self.voice_seq;

        if self.st.cfg.voice.duck_media {
            self.voice_duck = Some(os::voice::MediaDuckGuard::start(self.st.cfg.voice.output_device.clone()));
        }
        if self.st.cfg.voice.chime && !self.st.cfg.alerts.do_not_disturb && !self.st.sound.muted {
            os::voice::play_chime(true, self.st.cfg.voice.output_device.clone());
        }

        let link_lvl = self.link.clone();
        let link_err = self.link.clone();
        let on_level = Arc::new(move |lvl: f32| link_lvl.send(Msg::VoiceLevel(seq, lvl)));
        let on_error = Arc::new(move |err: String| link_err.send(Msg::VoiceError(seq, err)));
        self.voice_recorder = Some(os::voice::Recorder::start(self.st.cfg.voice.input_device.clone(), on_level, on_error));

        self.st.voice_phase = VoicePhase::Listening { latched };
        self.st.voice_level = 0.0;
        self.st.voice_text.clear();
        self.st.voice_started = Some(Instant::now());
        self.st.voice_silent_since = None;
        self.st.voice_until = None;
        self.voice_last_frame = Some(Instant::now());
        keys::VOICE_ACTIVE.store(true, Relaxed);

        self.maybe_first_use_guide("voice", "Local Voice Assistant", "Hold Win to speak, or hold briefly & release for hands-free. Press Esc anytime to cancel.");

        // If AI Chat is already open, glow around AI Chat instead of opening the standalone voice pill.
        // In fullscreen apps/games, stay 100% headless on fullscreen monitors (never overlay over a game!).
        let ai_chat_open = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Start && self.st.chatting);
        if !ai_chat_open {
            let target_mon = self.keyboard().monitor;
            let blocked = self.st.playing || self.called.is_some() || self.played.contains(&target_mon) || self.covered.contains(&target_mon);
            let show_mon = if !blocked {
                Some(target_mon)
            } else {
                // On multi-monitor setups, optionally show on a free non-fullscreen monitor; on single fullscreen monitor stay headless!
                self.st.screens.iter().map(|s| s.monitor).find(|m| !self.played.contains(m) && !self.covered.contains(m))
            };
            if let Some(mon) = show_mon {
                self.open_soft(What::Voice, mon, smooth_core::Rect::default());
            }
        }
        self.dirty |= topic::VIEW | topic::SEARCH;
        self.later(Tick::VoiceFrame, 16);
    }

    pub fn voice_stop_and_transcribe(&mut self) {
        let Some(rec) = self.voice_recorder.take() else {
            self.voice_cancel();
            return;
        };
        // Restore background media smoothly immediately on stop.
        self.voice_duck = None;
        if self.st.cfg.voice.chime && !self.st.cfg.alerts.do_not_disturb && !self.st.sound.muted {
            os::voice::play_chime(false, self.st.cfg.voice.output_device.clone());
        }

        let captured = rec.stop();
        if !is_valid_speech(captured.peak_rms, captured.duration_ms) {
            self.voice_cancel();
            return;
        }

        self.st.voice_phase = VoicePhase::Thinking;
        self.st.voice_level = 0.0;
        self.dirty |= topic::VIEW | topic::SEARCH;
        self.later(Tick::VoiceFrame, 16);

        let seq = self.voice_seq;
        let model = self.st.cfg.voice.model;
        let lang = self.st.cfg.voice.language;
        let warm = self.st.cfg.search.warm;
        let link = self.link.clone();
        let prompt = self.voice_whisper_prompt();
        os::util::thread("voice-stt", move || {
            let wav = os::voice::encode_wav_16k_mono(&captured.samples);
            let res = voice_engine::transcribe(&wav, model, lang, warm, &prompt);
            link.send(Msg::VoiceTranscribed(seq, res));
        });
    }

    pub fn voice_cancel(&mut self) {
        self.voice_seq = self.voice_seq.wrapping_add(1);
        self.voice_recorder = None;
        self.voice_duck = None;
        self.st.voice_phase = VoicePhase::Idle;
        self.st.voice_level = 0.0;
        self.st.voice_text.clear();
        self.st.voice_started = None;
        self.st.voice_silent_since = None;
        self.st.voice_until = None;
        self.voice_last_frame = None;
        keys::VOICE_ACTIVE.store(false, Relaxed);
        self.cancel(Tick::VoiceFrame);
        if self.shown.panel.as_ref().is_some_and(|p| p.what == What::Voice) {
            self.shown.panel = None;
            self.soft = false;
            if self.st.cfg.bar.stage.enabled {
                self.stage_sync_strips();
            }
        }
        self.sync_wake_listener();
        self.dirty |= topic::VIEW | topic::SEARCH;
    }

    /// Wall-clock `dt`-driven animation tick (smooth on 60–360 Hz, 0% CPU when idle).
    pub fn voice_tick(&mut self) {
        if !self.st.voice_phase.active() {
            self.voice_last_frame = None;
            return;
        }
        let now = Instant::now();
        let dt = self.voice_last_frame.map(|t| now.saturating_duration_since(t).as_secs_f32().clamp(0.0, 0.05)).unwrap_or(0.016);
        self.voice_last_frame = Some(now);

        let speed = match self.st.voice_phase {
            VoicePhase::Listening { .. } => 1.8 + self.st.voice_level * 2.2,
            VoicePhase::Thinking => 3.4,
            _ => 0.8,
        };
        self.st.voice_glow = (self.st.voice_glow + dt * speed) % std::f32::consts::TAU;

        // Hands-free latched mode: auto-send after 1.3 s of trailing silence (once >= 0.7 s elapsed).
        if let VoicePhase::Listening { latched: true } = self.st.voice_phase {
            if self.st.cfg.voice.auto_send {
                let elapsed = self.st.voice_started.map(|t| t.elapsed()).unwrap_or_default();
                if elapsed >= Duration::from_millis(700) {
                    if self.st.voice_level < 0.06 {
                        let since = *self.st.voice_silent_since.get_or_insert(now);
                        if now.saturating_duration_since(since) >= Duration::from_millis(1300) {
                            self.voice_stop_and_transcribe();
                            return;
                        }
                    } else {
                        self.st.voice_silent_since = None;
                    }
                }
            }
        }

        if let Some(until) = self.st.voice_until {
            if now >= until {
                self.voice_cancel();
                return;
            }
        }

        self.dirty |= topic::VIEW | topic::SEARCH;
        self.later(Tick::VoiceFrame, 16);
    }

    pub fn on_voice_level(&mut self, seq: u64, level: f32) {
        if seq != self.voice_seq || !self.st.voice_phase.listening() {
            return;
        }
        // Smooth attack/decay for fluid waveform motion.
        let alpha = if level > self.st.voice_level { 0.45 } else { 0.22 };
        self.st.voice_level = self.st.voice_level + (level - self.st.voice_level) * alpha;
    }

    pub fn on_voice_error(&mut self, seq: u64, err: String) {
        if seq != self.voice_seq {
            return;
        }
        if err == "__MAX_SAMPLES__" {
            self.voice_stop_and_transcribe();
            return;
        }
        self.voice_recorder = None;
        self.voice_duck = None;
        keys::VOICE_ACTIVE.store(false, Relaxed);
        self.st.voice_phase = VoicePhase::Error(err.clone());
        self.st.voice_text = err;
        self.st.voice_until = Some(Instant::now() + Duration::from_secs(3));
        self.dirty |= topic::VIEW | topic::SEARCH;
        self.later(Tick::VoiceFrame, 16);
    }

    pub fn on_voice_transcribed(&mut self, seq: u64, res: Result<String, String>) {
        if seq != self.voice_seq {
            return;
        }
        self.st.voice_warm = voice_engine::is_warm_whisper_running();
        match res {
            Ok(raw) => {
                let Some(text) = smooth_core::voice::clean_transcript(&raw) else {
                    self.voice_cancel();
                    return;
                };
                self.st.voice_text = text.clone();
                self.execute_voice_transcript(text);
            }
            Err(e) => {
                self.st.voice_phase = VoicePhase::Error(e.clone());
                self.st.voice_text = e;
                self.st.voice_until = Some(Instant::now() + Duration::from_secs(3));
                self.dirty |= topic::VIEW | topic::SEARCH;
            }
        }
    }

    /// Two-tier Smoove-first voice router:
    /// Level 1 (0 ms offline): Smoove Calendar, To-dos, Workspaces, Folders, Timers, StageFlow,
    /// system controls, math, apps, web, dictation, and safe WhatsApp/Discord draft helper.
    /// Level 2 (fallback): sends directly to configured Warm/Cloud/Local AI in Search.
    fn execute_voice_transcript(&mut self, text: String) {
        let at = self.keyboard();
        if self.st.cfg.voice.smart_actions {
            let spaces: Vec<(u64, &str)> = self.st.spaces.iter().map(|s| (s.id, s.name.as_str())).collect();
            let folders: Vec<(u64, &str)> = self.st.folders.iter().map(|f| (f.id, f.name.as_str())).collect();
            let apps: Vec<(&str, &str)> = self.st.apps.iter().map(|a| (a.id.as_str(), a.name.as_str())).collect();

            if let Some(intent) = route_local(&text, self.st.now, &spaces, &folders, &apps) {
                self.voice_cancel();
                self.run_local_intent(intent, at);
                return;
            }
        }

        // Fallback: hand off cleanly to Smoove Agentic AI Assistant (or Search).
        // Never steal focus out of a fullscreen game for non-action chat fallbacks!
        let in_game = self.st.playing;
        let in_ai_chat = self.shown.panel.as_ref().is_some_and(|p| p.what == What::Start && self.st.chatting);
        self.voice_cancel();
        if in_game && !in_ai_chat {
            return;
        }
        if self.st.answers_usually().is_some() {
            if self.st.cfg.voice.smart_actions && !in_ai_chat {
                let sp: Vec<&str> = self.st.spaces.iter().map(|s| s.name.as_str()).collect();
                let fl: Vec<&str> = self.st.folders.iter().map(|f| f.name.as_str()).collect();
                let mut open_apps: Vec<String> = Vec::new();
                for w in &self.st.wins {
                    let name =
                        self.st.owner.get(&w.hwnd).and_then(|id| self.st.apps.iter().find(|a| &a.id == id).map(|a| a.name.clone())).unwrap_or_else(|| w.exe.trim_end_matches(".exe").to_string());
                    if !name.is_empty() && !open_apps.iter().any(|x| x.eq_ignore_ascii_case(&name)) {
                        open_apps.push(name);
                    }
                    if open_apps.len() >= 12 {
                        break;
                    }
                }
                let open_refs: Vec<&str> = open_apps.iter().map(String::as_str).collect();
                let active_win = self.st.wins.iter().find(|w| w.hwnd == self.voice_target_hwnd || w.hwnd == self.st.active).map(|w| w.title.as_str()).unwrap_or("");
                let prompt = level2_prompt(&text, &sp, &fl, &open_refs, active_win);
                self.voice_display_prompt = Some(text);
                self.act(Act::AskUsual(prompt), at);
                self.voice_ai_ask_id = Some(self.asked);
            } else {
                self.voice_display_prompt = Some(text.clone());
                self.act(Act::AskUsual(text), at);
                self.voice_ai_ask_id = Some(self.asked);
            }
        } else {
            self.st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(&text));
            self.act(Act::Open(What::Start), at);
            self.refresh_search();
        }
    }

    /// Execute strictly allowlisted Level 2 agentic AI actions returned from `parse_level2_actions`.
    pub fn run_level2_actions(&mut self, actions: Vec<SafeAiAction>, say: Option<String>) {
        let at = self.keyboard();
        for act in actions {
            match act {
                SafeAiAction::AddTodo { text } => self.run_local_intent(LocalIntent::AddTodo(text), at),
                SafeAiAction::AddEvent { title, when } => {
                    let body = match when {
                        Some(w) if !w.trim().is_empty() => format!("{title} {w}"),
                        _ => title.clone(),
                    };
                    let today = smooth_core::date::Date::of(self.st.now);
                    let parsed = smooth_core::quickadd::parse(&body, today, today);
                    let (t, ts) = match parsed {
                        Some(ev) if !ev.title.is_empty() => (ev.title, Some(ev.day.at(ev.minutes.unwrap_or(9 * 60)))),
                        _ => (title, None),
                    };
                    self.run_local_intent(LocalIntent::AddEvent { title: t, start_ts: ts }, at);
                }
                SafeAiAction::OpenWorkspace { name } => {
                    let low = name.to_lowercase();
                    if let Some(id) = self.st.spaces.iter().find(|s| s.name.to_lowercase().contains(&low)).map(|s| s.id) {
                        self.run_local_intent(LocalIntent::OpenWorkspace(id), at);
                    }
                }
                SafeAiAction::OpenFolder { name } => {
                    let low = name.to_lowercase();
                    if let Some(id) = self.st.folders.iter().find(|f| f.name.to_lowercase().contains(&low)).map(|f| f.id) {
                        self.run_local_intent(LocalIntent::OpenFolder(id), at);
                    }
                }
                SafeAiAction::OpenCalendar => self.run_local_intent(LocalIntent::OpenCalendar, at),
                SafeAiAction::SetBrightness { percent } => self.run_local_intent(LocalIntent::SetBrightness((percent as f32 / 100.0).clamp(0.05, 1.0)), at),
                SafeAiAction::AdjustBrightness { delta } => self.run_local_intent(LocalIntent::AdjustBrightness((delta as f32 / 100.0).clamp(-0.5, 0.5)), at),
                SafeAiAction::SetVolume { percent } => self.run_local_intent(LocalIntent::SetVolume((percent as f32 / 100.0).clamp(0.0, 1.0)), at),
                SafeAiAction::AdjustVolume { delta } => self.run_local_intent(LocalIntent::AdjustVolume((delta as f32 / 100.0).clamp(-0.5, 0.5)), at),
                SafeAiAction::SetMute { muted } => self.run_local_intent(LocalIntent::SetMute(muted), at),
                SafeAiAction::MediaPlayPause => self.run_local_intent(LocalIntent::MediaPlayPause, at),
                SafeAiAction::MediaPause => self.run_local_intent(LocalIntent::MediaPause, at),
                SafeAiAction::MediaPlay => self.run_local_intent(LocalIntent::MediaPlay, at),
                SafeAiAction::MediaNext => self.run_local_intent(LocalIntent::MediaNext, at),
                SafeAiAction::MediaPrev => self.run_local_intent(LocalIntent::MediaPrev, at),
                SafeAiAction::ToggleNightLight { on } => self.run_local_intent(LocalIntent::NightLight(on), at),
                SafeAiAction::ToggleDnd { on } => self.run_local_intent(LocalIntent::Dnd(on), at),
                SafeAiAction::ToggleStageflow { on } => self.run_local_intent(LocalIntent::StageFlow(on), at),
                SafeAiAction::StartFocus { minutes } => self.run_local_intent(LocalIntent::Focus(minutes.map(|m| m as i64)), at),
                SafeAiAction::StartTimer { seconds } => self.run_local_intent(LocalIntent::Timer(seconds.clamp(1, 86400) as i64), at),
                SafeAiAction::StopTimer => self.run_local_intent(LocalIntent::StopTimer, at),
                SafeAiAction::SetTheme { dark } => self.run_local_intent(LocalIntent::SetTheme(dark), at),
                SafeAiAction::ShowDesktop => self.run_local_intent(LocalIntent::ShowDesktop, at),
                SafeAiAction::OpenApp { name } => self.run_local_intent(LocalIntent::LaunchApp(name), at),
                SafeAiAction::SwitchApp { name } => self.run_local_intent(LocalIntent::SwitchApp(name), at),
                SafeAiAction::CloseApp { name } => self.run_local_intent(LocalIntent::CloseApp(name), at),
                SafeAiAction::KillApp { name } => self.run_local_intent(LocalIntent::KillApp(name), at),
                SafeAiAction::OpenRecent { name } => self.run_local_intent(LocalIntent::OpenRecent(name), at),
                SafeAiAction::WindowClose => self.run_local_intent(LocalIntent::WindowClose, at),
                SafeAiAction::WindowMinimize => self.run_local_intent(LocalIntent::WindowMinimize, at),
                SafeAiAction::WindowMaximize => self.run_local_intent(LocalIntent::WindowMaximize, at),
                SafeAiAction::WindowRestore => self.run_local_intent(LocalIntent::WindowRestore, at),
                SafeAiAction::WindowSnapLeft => self.run_local_intent(LocalIntent::WindowSnapLeft, at),
                SafeAiAction::WindowSnapRight => self.run_local_intent(LocalIntent::WindowSnapRight, at),
                SafeAiAction::OpenSettings => self.run_local_intent(LocalIntent::OpenSettings, at),
                SafeAiAction::OpenWeather => self.run_local_intent(LocalIntent::OpenWeather, at),
                SafeAiAction::TellTime => self.run_local_intent(LocalIntent::TellTime, at),
                SafeAiAction::TellBattery => self.run_local_intent(LocalIntent::TellBattery, at),
                SafeAiAction::Dictate { text } => self.run_local_intent(LocalIntent::Dictate(text), at),
                SafeAiAction::OpenUrl { url } if url.starts_with("https://") => self.run_local_intent(LocalIntent::OpenUrl(url), at),
                SafeAiAction::OpenUrl { .. } => {}
            }
        }
        if let Some(msg) = say {
            if !msg.trim().is_empty() {
                self.notify_self("voice-act", tr("Local Voice"), msg.clone(), 5, To::SelfToggle, None);
                if self.st.cfg.voice.read_answers {
                    self.tts_speak_text(&msg);
                }
            }
        }
    }

    fn run_local_intent(&mut self, intent: LocalIntent, at: crate::acts::At) {
        if self.st.playing && !intent.safe_in_game() {
            return;
        }
        match intent {
            LocalIntent::Dictate(body) => {
                os::keys::type_unicode(&body);
                self.notify_self("voice-act", tr("Dictated"), body, 4, To::SelfToggle, None);
            }
            LocalIntent::DraftMessage { app, recipient, text } => {
                self.copy(&text);
                let (needle, app_title) = match app {
                    smooth_core::voice::DraftApp::Discord => ("discord", "Discord"),
                    smooth_core::voice::DraftApp::WhatsApp => ("whatsapp", "WhatsApp"),
                };
                // Launch or focus Discord / WhatsApp safely (never auto-sends).
                let target_id = self.st.apps.iter().find(|a| a.name.to_lowercase().contains(needle)).map(|a| a.id.clone());
                if let Some(id) = target_id {
                    self.act(Act::Launch(id), at);
                }
                let body = format!("{recipient}: \"{text}\" — {} {app_title}", tr("copied, press Ctrl+V in"));
                self.notify_self("voice-act", tr("Draft ready"), body, 8, To::SelfToggle, None);
            }
            LocalIntent::AddTodo(item) => {
                self.st.todos.push(smooth_core::store::Todo { text: item.clone(), done: false, day: smooth_core::date::Date::of(self.st.now) });
                self.todos_changed();
                self.dirty |= topic::LISTS;
                self.st.voice_undo = Some(VoiceUndo::RemoveLastTodo);
                self.notify_self("voice-act", tr("Added to To-dos"), item, 7, To::VoiceUndo, None);
            }
            LocalIntent::AddEvent { title, start_ts } => {
                let start = start_ts.unwrap_or_else(|| self.st.now + 3600);
                self.st.own.push(smooth_core::store::OwnEvent { title: title.clone(), start });
                self.events_changed();
                self.dirty |= topic::AGENDA;
                self.st.voice_undo = Some(VoiceUndo::RemoveLastEvent);
                self.notify_self("voice-act", tr("Added to Calendar"), title, 7, To::VoiceUndo, None);
            }
            LocalIntent::OpenCalendar => self.act(Act::Open(What::Calendar), at),
            LocalIntent::OpenWorkspace(id) => self.act(Act::SpaceOpen(id), at),
            LocalIntent::OpenFolder(id) => self.act(Act::Open(What::FolderMenu(id)), at),
            LocalIntent::Timer(secs) => {
                self.act(Act::Timer(secs), at);
                self.st.voice_undo = Some(VoiceUndo::StopTimer);
                self.notify_self("voice-act", tr("Timer started"), smooth_core::date::span(secs), 6, To::VoiceUndo, None);
            }
            LocalIntent::Focus(mins) => {
                if let Some(m) = mins {
                    self.timer(m * 60, true);
                } else {
                    self.act(Act::Focus, at);
                }
                self.st.voice_undo = Some(VoiceUndo::StopTimer);
                let shown = mins.unwrap_or(self.st.cfg.home.focus_minutes);
                self.notify_self("voice-act", tr("Focus started"), format!("{shown} min"), 6, To::VoiceUndo, None);
            }
            LocalIntent::StageFlow(target) => {
                let cur = self.st.cfg.bar.stage.enabled;
                if target.is_none_or(|t| t != cur) {
                    self.act(Act::StageToggle, at);
                    self.st.voice_undo = Some(VoiceUndo::ToggleStage);
                    let msg = if !cur { tr("StageFlow is on") } else { tr("StageFlow is off") };
                    self.notify_self("voice-act", msg, "", 5, To::VoiceUndo, None);
                }
            }
            LocalIntent::NightLight(target) => {
                let cur = self.st.night_light;
                if target.is_none_or(|t| t != cur) {
                    self.act(Act::NightLight, at);
                    self.st.voice_undo = Some(VoiceUndo::ToggleNightLight);
                    let msg = if !cur { tr("Night light on") } else { tr("Night light off") };
                    self.notify_self("voice-act", msg, "", 4, To::VoiceUndo, None);
                }
            }
            LocalIntent::Dnd(target) => {
                let cur = self.st.cfg.alerts.do_not_disturb;
                let next = target.unwrap_or(!cur);
                if next != cur {
                    self.st.cfg.alerts.do_not_disturb = next;
                    self.unsaved.config = true;
                    self.later(Tick::Save, 500);
                    self.dirty |= topic::NOTES | topic::VIEW;
                    self.st.voice_undo = Some(VoiceUndo::ToggleDnd);
                    let msg = if next { tr("Do not disturb on") } else { tr("Do not disturb off") };
                    self.notify_self("voice-act", msg, "", 4, To::VoiceUndo, None);
                }
            }
            LocalIntent::OpenClipboard => self.act(Act::Open(What::Clips), at),
            LocalIntent::ColorPicker => self.act(Act::ColorPicker, at),
            LocalIntent::Screenshot => self.act(Act::Open(What::Shot), at),
            LocalIntent::SetMute(muted) => {
                if self.st.sound.muted != muted {
                    self.act(Act::Mute, at);
                }
            }
            LocalIntent::SetVolume(level) => {
                let prev = self.st.sound.volume;
                let clamped = level.clamp(0.0, 1.0);
                let _ = self.to.audio.send(audio::Cmd::Volume(clamped));
                self.st.voice_undo = Some(VoiceUndo::RestoreVolume(prev));
                self.notify_self("voice-act", tr("Volume"), format!("{}%", (clamped * 100.0).round() as u32), 5, To::VoiceUndo, None);
            }
            LocalIntent::SetBrightness(level) => {
                let clamped = level.clamp(0.0, 1.0);
                if let Some(s) = self.st.screens.first() {
                    let _ = self.to.light.send(power::Cmd::Set(s.monitor, clamped));
                    self.notify_self("voice-act", tr("Brightness"), format!("{}%", (clamped * 100.0).round() as u32), 4, To::SelfToggle, None);
                }
            }
            LocalIntent::Lock => self.act(Act::Session(Session::Lock), at),
            LocalIntent::Sleep => self.act(Act::Session(Session::Sleep), at),
            LocalIntent::Calc(ans, expr) => {
                self.copy(&ans);
                self.notify_self("voice-act", format!("{expr} = {ans}"), tr("Copied to clipboard"), 7, To::SelfToggle, None);
            }
            LocalIntent::LaunchApp(query) => {
                if self.voice_open_anything(&query, at) {
                    return;
                }
                self.notify_self("voice-act", tr("App not found"), query, 4, To::SelfToggle, None);
            }
            LocalIntent::OpenUrl(url) => {
                self.act(Act::Url(url), at);
            }
            LocalIntent::MediaPlayPause => {
                if self.st.track.is_some() {
                    let _ = self.to.media.send(media::Cmd::Toggle);
                } else {
                    os::keys::send_media_key(0xB3); // VK_MEDIA_PLAY_PAUSE (works on VLC, mpv, browsers, all 3rd-party players)
                }
            }
            LocalIntent::MediaPause => {
                if self.st.track.as_ref().is_some_and(|m| m.playing) {
                    let _ = self.to.media.send(media::Cmd::Toggle);
                } else {
                    os::keys::send_media_key(0xB3); // VK_MEDIA_PLAY_PAUSE for 3rd-party players without SMTC
                }
            }
            LocalIntent::MediaPlay => {
                if self.st.track.as_ref().is_some_and(|m| !m.playing) {
                    let _ = self.to.media.send(media::Cmd::Toggle);
                } else if self.st.track.is_none() {
                    os::keys::send_media_key(0xB3);
                }
            }
            LocalIntent::MediaNext => {
                if self.st.track.is_some() {
                    let _ = self.to.media.send(media::Cmd::Next);
                } else {
                    os::keys::send_media_key(0xB0); // VK_MEDIA_NEXT_TRACK
                }
            }
            LocalIntent::MediaPrev => {
                if self.st.track.is_some() {
                    let _ = self.to.media.send(media::Cmd::Prev);
                } else {
                    os::keys::send_media_key(0xB1); // VK_MEDIA_PREV_TRACK
                }
            }
            LocalIntent::WhatsPlaying => {
                let info = self.st.track.as_ref().map(|m| if m.artist.is_empty() { m.title.clone() } else { format!("{} — {}", m.title, m.artist) }).unwrap_or_else(|| tr("Nothing playing").into());
                self.notify_self("voice-act", tr("Now playing"), info, 5, To::SelfToggle, None);
            }
            LocalIntent::AdjustVolume(delta) => {
                let prev = self.st.sound.volume;
                let next = (prev + delta).clamp(0.0, 1.0);
                let _ = self.to.audio.send(audio::Cmd::Volume(next));
                self.st.voice_undo = Some(VoiceUndo::RestoreVolume(prev));
                self.notify_self("voice-act", tr("Volume"), format!("{}%", (next * 100.0).round() as u32), 4, To::VoiceUndo, None);
            }
            LocalIntent::AdjustBrightness(delta) => {
                if let Some(s) = self.st.screens.first() {
                    let next = (s.level + delta).clamp(0.05, 1.0);
                    let _ = self.to.light.send(power::Cmd::Set(s.monitor, next));
                    self.notify_self("voice-act", tr("Brightness"), format!("{}%", (next * 100.0).round() as u32), 4, To::SelfToggle, None);
                }
            }
            LocalIntent::WindowClose => {
                if let Some(fg) = self.voice_active_target() {
                    wins::close(fg);
                    self.notify_self("voice-act", tr("Closed window"), "", 3, To::SelfToggle, None);
                }
            }
            LocalIntent::WindowMinimize => {
                if let Some(fg) = self.voice_active_target() {
                    wins::minimize(fg);
                }
            }
            LocalIntent::WindowMaximize => {
                if let Some(fg) = self.voice_active_target() {
                    wins::command(fg, wins::Command::Maximize);
                }
            }
            LocalIntent::WindowRestore => {
                if let Some(fg) = self.voice_active_target() {
                    wins::command(fg, wins::Command::Restore);
                }
            }
            LocalIntent::WindowSnapLeft => {
                if let Some(fg) = self.voice_active_target() {
                    let mon = wins::monitor_of(fg);
                    if let Some(w) = wins::work_area(mon) {
                        let _ = wins::place_visible_rect(fg, smooth_core::rect(w.x, w.y, (w.w * 0.5).floor(), w.h), false);
                    }
                }
            }
            LocalIntent::WindowSnapRight => {
                if let Some(fg) = self.voice_active_target() {
                    let mon = wins::monitor_of(fg);
                    if let Some(w) = wins::work_area(mon) {
                        let half = (w.w * 0.5).floor();
                        let _ = wins::place_visible_rect(fg, smooth_core::rect(w.x + half, w.y, w.w - half, w.h), false);
                    }
                }
            }
            LocalIntent::ShowDesktop => self.act(Act::ShowDesktop, at),
            LocalIntent::StopSpeaking => self.tts_stop(),
            LocalIntent::SwitchApp(query) => {
                if let Some(id) = self.voice_resolve_running_app_id(&query) {
                    self.show(&id);
                } else if let Some(hwnd) = self.voice_match_windows(&query).first().copied() {
                    wins::activate(hwnd);
                } else if let Some(id) = self.voice_resolve_installed_app_id(&query) {
                    self.act(Act::Launch(id), at);
                } else {
                    self.notify_self("voice-act", tr("App not found"), query, 4, To::SelfToggle, None);
                }
            }
            LocalIntent::CloseApp(query) => {
                let hwnds = self.voice_match_windows(&query);
                if hwnds.is_empty() {
                    self.notify_self("voice-act", tr("Not open"), query, 4, To::SelfToggle, None);
                } else {
                    for h in &hwnds {
                        wins::close(*h);
                    }
                    self.notify_self("voice-act", tr("Closed"), query, 4, To::SelfToggle, None);
                }
            }
            LocalIntent::KillApp(query) => {
                let hwnds = self.voice_match_windows(&query);
                let mut pids: Vec<u32> = hwnds.iter().map(|&h| wins::pid_of(h)).filter(|&p| p != 0 && !wins::is_shell(p)).collect();
                pids.sort_unstable();
                pids.dedup();
                if pids.is_empty() {
                    self.notify_self("voice-act", tr("Not open"), query, 4, To::SelfToggle, None);
                } else {
                    for p in pids {
                        self.act(Act::EndProcess(p), at);
                    }
                    self.notify_self("voice-act", tr("Ended task"), query, 4, To::SelfToggle, None);
                }
            }
            LocalIntent::OpenRecent(query) => {
                let hit = match query.as_deref() {
                    None => self.st.recent.first().cloned(),
                    Some(q) => self
                        .st
                        .recent
                        .iter()
                        .filter_map(|(name, path)| smooth_core::voice::fuzzy_app_score(q, name, path).map(|s| ((name.clone(), path.clone()), s)))
                        .max_by_key(|&(_, s)| s)
                        .map(|(x, _)| x),
                };
                if let Some((name, path)) = hit {
                    self.act(Act::Url(path), at);
                    self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
                } else if let Some(q) = query {
                    if let Some(id) = self.voice_resolve_installed_app_id(&q) {
                        self.act(Act::Launch(id), at);
                    } else {
                        self.notify_self("voice-act", tr("Nothing recent found"), q, 4, To::SelfToggle, None);
                    }
                } else {
                    self.notify_self("voice-act", tr("Nothing recent found"), "", 4, To::SelfToggle, None);
                }
            }
            LocalIntent::StopTimer => self.act(Act::TimerStop, at),
            LocalIntent::PauseTimer => self.act(Act::TimerPause, at),
            LocalIntent::TellTime => {
                let h = (self.st.now / 3600).rem_euclid(24);
                let m = (self.st.now / 60).rem_euclid(60);
                self.notify_self("voice-act", tr("Time"), format!("{h:02}:{m:02}"), 4, To::SelfToggle, None);
            }
            LocalIntent::TellBattery => {
                let msg = self.st.battery.as_ref().map(|b| format!("{}%{}", b.percent, if b.plugged { " · Plugged in" } else { "" })).unwrap_or_else(|| tr("No battery").into());
                self.notify_self("voice-act", tr("Battery"), msg, 5, To::SelfToggle, None);
            }
            LocalIntent::OpenWeather => self.act(Act::Open(What::Weather), at),
            LocalIntent::ClearNotifications => self.act(Act::NotesClear, at),
            LocalIntent::ClearClipboard => self.act(Act::StashClear, at),
            LocalIntent::OpenSettings => self.act(Act::Open(What::Settings(Page::General)), at),
            LocalIntent::OpenKnownFolder(kind) => {
                if let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) {
                    let sub = match kind {
                        "downloads" => "Downloads",
                        "desktop" => "Desktop",
                        "documents" => "Documents",
                        "pictures" => "Pictures",
                        _ => "",
                    };
                    let p = home.join(sub);
                    if p.is_dir() {
                        os::util::open(&p.to_string_lossy());
                    }
                }
            }
            LocalIntent::SetTheme(dark) => {
                self.set(move |c| c.look.theme = if dark { Theme::Dark } else { Theme::Light });
            }
            LocalIntent::SetBarEdge(edge) => {
                self.set(move |c| c.bar.edge = edge);
            }
        }
    }

    pub fn voice_undo(&mut self) {
        let Some(undo) = self.st.voice_undo.take() else { return };
        let at = self.keyboard();
        match undo {
            VoiceUndo::RemoveLastTodo => {
                self.st.todos.pop();
                self.todos_changed();
                self.dirty |= topic::LISTS;
            }
            VoiceUndo::RemoveLastEvent => {
                self.st.own.pop();
                self.events_changed();
                self.dirty |= topic::AGENDA;
            }
            VoiceUndo::ToggleNightLight => self.act(Act::NightLight, at),
            VoiceUndo::ToggleDnd => {
                self.st.cfg.alerts.do_not_disturb = !self.st.cfg.alerts.do_not_disturb;
                self.unsaved.config = true;
                self.later(Tick::Save, 500);
                self.dirty |= topic::NOTES | topic::VIEW;
            }
            VoiceUndo::ToggleStage => self.act(Act::StageToggle, at),
            VoiceUndo::StopTimer => self.act(Act::TimerStop, at),
            VoiceUndo::RestoreVolume(v) => {
                let _ = self.to.audio.send(audio::Cmd::Volume(v));
            }
        }
        self.notify_self("voice-act", tr("Undone"), "", 3, To::SelfToggle, None);
    }

    pub fn voice_start_download(&mut self) {
        if self.st.voice_download.active {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.voice_dl_cancel = Some(Arc::clone(&cancel));
        self.st.voice_download = VoiceDownload { active: true, pct: 0.02, detail: tr("Starting local voice download…").into(), error: None };
        self.notify_self("voice-dl", tr("Local Voice"), tr("Downloading model…"), 120, To::SelfToggle, Some(0.02));
        self.dirty |= topic::VIEW;

        let model = self.st.cfg.voice.model;
        let link = self.link.clone();
        os::util::thread("voice-dl", move || {
            let link_p = link.clone();
            let res = voice_engine::download_voice_assets(model, cancel, move |pct, detail| {
                link_p.send(Msg::VoiceDownloadProgress(pct, detail));
            });
            link.send(Msg::VoiceDownloadDone(res));
        });
    }

    pub fn voice_cancel_download(&mut self) {
        if let Some(c) = self.voice_dl_cancel.take() {
            c.store(true, Relaxed);
        }
        self.st.voice_download.active = false;
        self.st.voice_download.detail.clear();
        self.notify_self("voice-dl", tr("Local Voice"), tr("Download cancelled"), 4, To::SelfToggle, None);
        self.dirty |= topic::VIEW;
    }

    pub fn on_voice_download_progress(&mut self, pct: f32, detail: String) {
        if self.voice_dl_cancel.is_none() {
            return;
        }
        self.st.voice_download.active = true;
        self.st.voice_download.pct = pct.clamp(0.0, 1.0);
        self.st.voice_download.detail = detail.clone();
        self.notify_self("voice-dl", tr("Local Voice"), detail, 120, To::SelfToggle, Some(pct));
        self.dirty |= topic::VIEW;
    }

    pub fn on_voice_download_done(&mut self, res: Result<(), String>) {
        let was_cancelled = self.voice_dl_cancel.take().is_none_or(|c| c.load(Relaxed));
        self.st.voice_download.active = false;
        self.st.voice_ready = voice_engine::is_ready(self.st.cfg.voice.model);
        self.st.voice_disk_bytes = voice_engine::voice_disk_bytes();
        match res {
            Ok(()) => {
                self.st.voice_download.pct = 1.0;
                self.st.voice_download.detail = tr("Local voice is ready").into();
                self.st.voice_download.error = None;
                self.st.cfg.voice.enabled = true;
                self.unsaved.config = true;
                self.later(Tick::Save, 500);
                self.sync_keys();
                self.sync_wake_listener();
                self.notify_self("voice-dl", tr("Local Voice is ready"), tr("Hold Win anytime to speak."), 6, To::SelfToggle, None);
            }
            Err(e) if was_cancelled || e == "Cancelled" => {
                self.st.voice_download.error = None;
                self.st.voice_download.detail.clear();
            }
            Err(e) => {
                self.st.voice_download.error = Some(e.clone());
                self.notify_self("voice-dl", tr("Local Voice download failed"), e, 7, To::SelfToggle, None);
            }
        }
        self.dirty |= topic::VIEW;
    }

    pub fn voice_delete_data(&mut self) {
        if let Some(c) = self.voice_dl_cancel.take() {
            c.store(true, Relaxed);
        }
        self.st.voice_download.active = false;
        self.voice_cancel();
        let _ = voice_engine::delete_voice_data();
        self.st.voice_ready = voice_engine::is_ready(self.st.cfg.voice.model);
        self.st.voice_disk_bytes = voice_engine::voice_disk_bytes();
        self.st.voice_warm = voice_engine::is_warm_whisper_running();
        self.st.cfg.voice.enabled = false;
        self.unsaved.config = true;
        self.later(Tick::Save, 500);
        self.sync_keys();
        self.sync_wake_listener();
        self.notify_self("voice-dl", tr("Local Voice data deleted"), "", 4, To::SelfToggle, None);
        self.dirty |= topic::VIEW;
    }

    /// Build a compact vocabulary prompt for Whisper seeded with wake phrase, Smoove terms, and open apps.
    fn voice_whisper_prompt(&self) -> String {
        let mut terms: Vec<String> = vec![self.st.cfg.voice.wake_phrase.clone(), "Smoove".into(), "StageFlow".into()];
        for w in &self.st.wins {
            let name = self.st.owner.get(&w.hwnd).and_then(|id| self.st.apps.iter().find(|a| &a.id == id).map(|a| a.name.clone())).unwrap_or_else(|| w.exe.trim_end_matches(".exe").to_string());
            if !name.is_empty() && !terms.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
                terms.push(name);
            }
            if terms.len() >= 18 {
                break;
            }
        }
        terms.join(", ")
    }

    /// Resolve the active non-Smoove target window (captured before voice opened, falling back to foreground / `st.active`).
    fn voice_active_target(&self) -> Option<isize> {
        let is_own = |h: isize| h == 0 || self.screens.iter().any(|s| s.input == h || s.show == h);
        if !is_own(self.voice_target_hwnd) && wins::exists(self.voice_target_hwnd) {
            return Some(self.voice_target_hwnd);
        }
        let fg = wins::foreground();
        if !is_own(fg) && wins::exists(fg) {
            return Some(fg);
        }
        if !is_own(self.st.active) && wins::exists(self.st.active) {
            return Some(self.st.active);
        }
        None
    }

    /// Match all currently running windows against a spoken app query (handles owner app name, exe, title, typos & aliases).
    fn voice_match_windows(&self, query: &str) -> Vec<isize> {
        let mut scored: Vec<(isize, u32)> = Vec::new();
        for w in &self.st.wins {
            let owner_name = self.st.owner.get(&w.hwnd).map(|id| self.st.app_name(id)).unwrap_or_default();
            let s1 = smooth_core::voice::fuzzy_app_score(query, &owner_name, &w.exe);
            let s2 = smooth_core::voice::fuzzy_app_score(query, &w.title, &w.exe);
            let best = s1.into_iter().chain(s2).max();
            if let Some(sc) = best {
                scored.push((w.hwnd, sc));
            }
        }
        let Some(top) = scored.iter().map(|&(_, s)| s).max() else { return vec![] };
        scored.into_iter().filter(|&(_, s)| s + 120 >= top).map(|(h, _)| h).collect()
    }

    fn voice_resolve_running_app_id(&self, query: &str) -> Option<String> {
        let mut best: Option<(String, u32)> = None;
        for w in &self.st.wins {
            if let Some(id) = self.st.owner.get(&w.hwnd) {
                let name = self.st.app_name(id);
                if let Some(sc) = smooth_core::voice::fuzzy_app_score(query, &name, &w.exe) {
                    if best.as_ref().is_none_or(|(_, b)| sc > *b) {
                        best = Some((id.clone(), sc));
                    }
                }
            }
        }
        best.map(|(id, _)| id)
    }

    fn voice_resolve_installed_app_id(&self, query: &str) -> Option<String> {
        self.st.apps.iter().filter_map(|a| smooth_core::voice::fuzzy_app_score(query, &a.name, &a.id).map(|s| (a.id.clone(), s))).max_by_key(|&(_, s)| s).map(|(id, _)| id)
    }

    // --- Speaking (TTS) download & playback ---

    pub fn tts_start_download(&mut self) {
        if self.st.tts_download.active {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.tts_dl_cancel = Some(cancel.clone());
        self.st.tts_download = VoiceDownload { active: true, pct: 0.02, detail: tr("Starting download…").into(), error: None };
        self.dirty |= topic::VIEW;
        let link = self.link.clone();
        os::util::thread("tts-dl", move || {
            let link_p = link.clone();
            let res = voice_engine::download_tts_assets(cancel, move |pct, detail| {
                link_p.send(Msg::TtsDownloadProgress(pct, detail));
            });
            link.send(Msg::TtsDownloadDone(res));
        });
    }

    pub fn tts_cancel_download(&mut self) {
        if let Some(c) = self.tts_dl_cancel.take() {
            c.store(true, Relaxed);
        }
        self.st.tts_download.active = false;
        self.st.tts_download.detail.clear();
        self.dirty |= topic::VIEW;
    }

    pub fn on_tts_download_progress(&mut self, pct: f32, detail: String) {
        if !self.st.tts_download.active {
            return;
        }
        self.st.tts_download.pct = pct.clamp(0.0, 1.0);
        self.st.tts_download.detail = detail;
        self.dirty |= topic::VIEW;
    }

    pub fn on_tts_download_done(&mut self, res: Result<(), String>) {
        let was_cancelled = self.tts_dl_cancel.take().is_some_and(|c| c.load(Relaxed));
        self.st.tts_download.active = false;
        self.st.tts_ready = voice_engine::tts_ready();
        self.st.voice_disk_bytes = voice_engine::voice_disk_bytes();
        match res {
            Ok(()) => {
                self.st.tts_download.pct = 1.0;
                self.st.tts_download.detail = tr("Offline speaking voice is ready").into();
                self.st.tts_download.error = None;
                self.notify_self("tts-dl", tr("Offline speaking voice is ready"), "", 5, To::SelfToggle, None);
            }
            Err(e) if was_cancelled || e == "Cancelled" => {
                self.st.tts_download.error = None;
                self.st.tts_download.detail.clear();
            }
            Err(e) => {
                self.st.tts_download.error = Some(e.clone());
                self.notify_self("tts-dl", tr("Speaking voice download failed"), e, 6, To::SelfToggle, None);
            }
        }
        self.dirty |= topic::VIEW;
    }

    pub fn tts_delete_data(&mut self) {
        self.tts_stop();
        if let Some(c) = self.tts_dl_cancel.take() {
            c.store(true, Relaxed);
        }
        self.st.tts_download.active = false;
        let _ = voice_engine::delete_tts_assets();
        self.st.tts_ready = voice_engine::tts_ready();
        self.st.voice_disk_bytes = voice_engine::voice_disk_bytes();
        self.dirty |= topic::VIEW;
    }

    pub fn tts_stop(&mut self) {
        if let Some(h) = self.tts_handle.take() {
            h.stop();
        }
        if self.st.tts_speaking {
            self.st.tts_speaking = false;
            self.dirty |= topic::VIEW;
        }
    }

    /// Search EVERY app/game/shortcut/window/recent/built-in source Smoove knows and open/focus the best match.
    fn voice_open_anything(&mut self, query: &str, at: crate::acts::At) -> bool {
        // 1. Direct app id (from Start Menu)
        if self.st.apps.iter().any(|a| a.id == query) {
            let name = self.st.app_name(query);
            if !self.windows_of(query).is_empty() {
                self.show(query);
            } else {
                self.act(Act::Launch(query.to_string()), at);
            }
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        // 2. Currently running app / window (focus immediately)
        if let Some(id) = self.voice_resolve_running_app_id(query) {
            let name = self.st.app_name(&id);
            self.show(&id);
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        if let Some(hwnd) = self.voice_match_windows(query).first().copied() {
            wins::activate(hwnd);
            self.notify_self("voice-act", tr("Opening"), query, 4, To::SelfToggle, None);
            return true;
        }
        // 3. Installed Start Menu apps (`st.apps`)
        if let Some(id) = self.voice_resolve_installed_app_id(query) {
            let name = self.st.app_name(&id);
            self.act(Act::Launch(id), at);
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        // 4. Desktop & Start Menu shortcuts (`st.shortcuts`)
        if let Some((name, file)) = self
            .st
            .shortcuts
            .iter()
            .filter_map(|s| {
                let stem = std::path::Path::new(&s.file).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_else(|| s.id.clone());
                smooth_core::voice::fuzzy_app_score(query, &stem, &s.program).map(|sc| ((stem, s.file.clone()), sc))
            })
            .max_by_key(|&(_, sc)| sc)
            .map(|(x, _)| x)
        {
            self.act(Act::Url(file), at);
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        // 5. Indexed games & programs (`st.folder_index`: Steam, Epic, Riot, folders)
        if let Some((name, path)) = self
            .st
            .folder_index
            .iter()
            .filter_map(|e| smooth_core::voice::fuzzy_app_score(query, &e.name, &e.path).map(|sc| ((e.name.clone(), e.path.clone()), sc)))
            .max_by_key(|&(_, sc)| sc)
            .map(|(x, _)| x)
        {
            self.act(Act::Url(path), at);
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        // 6. User App Folder items (`st.folders`)
        let mut folder_hit: Option<(String, String, u32)> = None;
        for f in &self.st.folders {
            for item in &f.items {
                if let Some(sc) = smooth_core::voice::fuzzy_app_score(query, &item.name, &item.target) {
                    if folder_hit.as_ref().is_none_or(|h| sc > h.2) {
                        folder_hit = Some((item.name.clone(), item.target.clone(), sc));
                    }
                }
            }
        }
        if let Some((name, target, _)) = folder_hit {
            if self.st.apps.iter().any(|a| a.id == target) {
                self.act(Act::Launch(target), at);
            } else {
                self.act(Act::Url(target), at);
            }
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        // 7. Built-in Windows tools & common shell commands
        let low = smooth_core::voice::clean_app_query(query).to_ascii_lowercase();
        let builtin = match low.as_str() {
            "notepad" | "bloc-notes" => Some(("Notepad", "notepad.exe")),
            "calculator" | "calc" | "calculatrice" => Some(("Calculator", "calc.exe")),
            "paint" | "mspaint" => Some(("Paint", "mspaint.exe")),
            "task manager" | "taskmgr" | "gestionnaire des tâches" => Some(("Task Manager", "taskmgr.exe")),
            "explorer" | "file explorer" | "files" | "explorateur" => Some(("File Explorer", "explorer.exe")),
            "terminal" | "windows terminal" | "wt" => Some(("Terminal", "wt.exe")),
            "powershell" => Some(("PowerShell", "powershell.exe")),
            "cmd" | "command prompt" => Some(("Command Prompt", "cmd.exe")),
            "control panel" => Some(("Control Panel", "control.exe")),
            "windows settings" => Some(("Settings", "ms-settings:")),
            _ => None,
        };
        if let Some((name, cmd)) = builtin {
            self.act(Act::Url(cmd.into()), at);
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        // 8. Recent files & apps (`st.recent`)
        if let Some((name, path)) =
            self.st.recent.iter().filter_map(|(n, p)| smooth_core::voice::fuzzy_app_score(query, n, p).map(|s| ((n.clone(), p.clone()), s))).max_by_key(|&(_, s)| s).map(|(x, _)| x)
        {
            self.act(Act::Url(path), at);
            self.notify_self("voice-act", tr("Opening"), name, 4, To::SelfToggle, None);
            return true;
        }
        false
    }

    pub fn tts_speak_text(&mut self, text: &str) {
        self.tts_speak_text_inner(text, false);
    }

    pub fn tts_speak_text_force(&mut self, text: &str) {
        self.tts_speak_text_inner(text, true);
    }

    fn tts_speak_text_inner(&mut self, text: &str, force: bool) {
        if !voice_unlocked(&self.st) {
            return;
        }
        let text = text.trim();
        if text.is_empty() || (!force && (self.st.sound.muted || self.st.cfg.alerts.do_not_disturb)) {
            return;
        }
        self.tts_stop();
        self.st.tts_speaking = true;
        self.dirty |= topic::VIEW;

        let out_dev = self.st.cfg.voice.output_device.clone();
        let duck = self.st.cfg.voice.duck_media;
        let link = self.link.clone();
        let use_piper = self.st.cfg.voice.tts_backend == smooth_core::config::TtsBackend::Piper && voice_engine::tts_ready();
        if use_piper {
            let owned = text.to_string();
            let stop_flag = Arc::new(AtomicBool::new(false));
            self.tts_handle = Some(os::voice::TtsHandle::from_stop(stop_flag.clone()));
            os::util::thread("voice-tts-piper", move || {
                let wav = voice_engine::synthesize_piper(&owned).ok();
                if stop_flag.load(Relaxed) {
                    link.send(Msg::TtsDone);
                    return;
                }
                if let Some(bytes) = wav {
                    os::voice::play_wav_bytes_with_stop(bytes, out_dev, duck, stop_flag, move || link.send(Msg::TtsDone));
                } else {
                    os::voice::speak_windows_with_stop(owned, out_dev, duck, stop_flag, move || link.send(Msg::TtsDone));
                }
            });
        } else {
            self.tts_handle = Some(os::voice::speak_windows(text.to_string(), out_dev, duck, move || link.send(Msg::TtsDone)));
        }
    }
}
