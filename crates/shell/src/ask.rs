//! Talking to an AI from the search: any question with Shift+Enter, or `/ai` and a question.
use crate::app::{App, Tick};
use crate::jobs;
use crate::state::*;
use crate::views::topic;
use smooth_core::ask::{self, Heard, Named, Stage, Turn, Who, Why};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_platform::child::Leash;
use smooth_platform::util;

static NEXT_CHAT_SESSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Chat {
    pub fn new(who: Who) -> Chat {
        let session_id = NEXT_CHAT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Chat { id: 0, session_id, tool: who.tool, model: who.model, turns: vec![], stage: Asked::Ready }
    }
    /// Another question. Returns everything the tool has to be told.
    fn begin(&mut self, question: &str) -> jobs::Question {
        self.rest();
        let before = self.turns.clone();
        self.turns.push(Turn { question: question.into(), answer: String::new() });
        self.stage = Asked::Busy(Stage::Starting);
        jobs::Question { tool: self.tool, model: self.model.clone(), before, text: question.into(), fast: true, idle: smooth_core::config::LocalIdle::Short, warm: false, chat_id: self.session_id }
    }
    /// What has come so far. When it is over, returns what there is to say about it.
    fn hear(&mut self, h: Heard) -> Option<String> {
        let t = self.turns.last_mut()?;
        t.answer = ask::plain(&h.text);
        match h.end {
            None => {
                self.stage = Asked::Busy(h.stage);
                None
            }
            Some(Ok(())) => {
                self.stage = Asked::Ready;
                Some(t.answer.clone())
            }
            Some(Err(why)) => {
                // Half an answer is not one.
                t.answer.clear();
                let said = crate::views::start::trouble(&self.who(), &why).0;
                self.stage = Asked::Failed(why);
                Some(said)
            }
        }
    }
    /// Take back the question that is being answered.
    fn take_back(&mut self) -> Option<String> {
        if !self.stage.busy() {
            return None;
        }
        self.stage = Asked::Ready;
        self.turns.pop().map(|t| t.question)
    }
    /// What was not answered is not part of the talk.
    fn rest(&mut self) {
        if self.stage != Asked::Ready {
            self.turns.pop();
            self.stage = Asked::Ready;
        }
    }
}

impl App {
    /// The first question of a talk, or an empty one to only get ready.
    pub fn ask_new(&mut self, who: Who, question: &str) {
        self.ask_drop();
        self.st.chat = Some(Chat::new(who));
        self.ask_view(AskView::Talk);
        self.ask(question, false);
    }
    /// The same with the usual one, or the user says who that is.
    pub fn ask_usual(&mut self, question: &str) {
        if let Some(w) = self.st.answers_usually() {
            self.ask_new(w, question);
        } else {
            self.ask_drop();
            self.st.drafts.insert(Field::Search, TextBox::new(question));
            self.ask_view(AskView::Who);
            jobs::ai_tools(&self.link, &self.st.cfg.search.places);
        }
    }
    /// Shift + Enter: what was typed goes to an AI, or to the web where Enter asks already.
    pub fn other_enter(&mut self) {
        let text = self.st.draft(Field::Search).trim().to_string();
        if self.is_command(&text) {
            // A command means the same with both keys.
            if let Some(h) = self.st.results.get(self.st.selected).cloned() {
                self.act(h.act, self.keyboard());
                self.search_used();
            }
        } else if self.st.enter_asks() && !text.is_empty() {
            self.act(Act::Url(self.st.cfg.search.engine.url(&text)), self.keyboard());
            self.search_used();
        } else {
            self.ask_usual(&text);
        }
    }
    fn is_command(&self, text: &str) -> bool {
        ask::command(text, &self.st.ai, &self.st.models).is_some() || !ask::commands(text, &self.st.ai, &self.st.models).is_empty()
    }
    /// From now on this one answers, beginning with what stands in the field.
    pub fn ask_choose(&mut self, who: Who) {
        self.set(|c| {
            c.search.ai = Some(who.tool);
            if !who.model.is_empty() {
                c.search.models.insert(who.tool, who.model.clone());
            } else {
                c.search.models.remove(&who.tool);
            }
        });
        if self.st.chatting && self.st.ask_view == AskView::Who {
            let q = self.st.draft(Field::Search).trim().to_string();
            self.ask_new(who, &q);
        }
    }
    /// Somebody else can answer than a moment ago.
    pub fn others_answer(&mut self) {
        let st = &mut self.st;
        if st.chatting && st.ask_view == AskView::Who {
            st.selected = 0;
        } else if !st.chatting && !st.draft(Field::Search).trim().is_empty() {
            let was = st.results.get(st.selected).cloned();
            st.results = crate::search::refresh(st, st.draft(Field::Search), &st.results);
            crate::search::stay(st, was);
        }
        self.dirty |= topic::VIEW | topic::SEARCH;
    }
    fn ask_view(&mut self, v: AskView) {
        (self.st.chatting, self.st.ask_view, self.st.selected) = (true, v, 0);
        self.set_field(Some(Field::Search));
        self.dirty |= topic::EDIT | topic::VIEW;
    }
    /// How many can be gone through with the arrow keys now.
    pub fn ask_rows(&self) -> usize {
        match self.st.ask_view {
            AskView::Talk => 0,
            AskView::Who => {
                let n = self.st.answerers().len();
                if n == 0 {
                    3
                } else {
                    n
                }
            }
            AskView::Past => crate::views::start::past(&self.st).len(),
        }
    }
    /// Enter while the search shows a chat, or what belongs to it.
    pub fn ask_enter(&mut self, text: &str) {
        match self.st.ask_view {
            AskView::Talk => self.ask_next(text),
            AskView::Who => {
                let clis = self.st.answerers();
                if clis.is_empty() {
                    if let Some(&t) = [ask::Tool::Codex, ask::Tool::Claude, ask::Tool::Gemini].get(self.st.selected) {
                        self.act(Act::AskInstall(t), self.keyboard());
                    }
                } else if let Some(w) = clis.get(self.st.selected).cloned() {
                    self.ask_choose(w);
                }
            }
            AskView::Past => {
                let id = crate::views::start::past(&self.st).get(self.st.selected).map(|t| t.id);
                if let Some(id) = id {
                    self.ask_talk(id);
                }
            }
        }
    }
    /// What was asked before.
    pub fn ask_past(&mut self) {
        self.ask_drop();
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.ask_view(AskView::Past);
    }
    /// Go on with one of them.
    pub fn ask_talk(&mut self, id: u64) {
        let Some(t) = self.st.talks.get(id).cloned() else { return };
        self.ask_drop();
        let session_id = NEXT_CHAT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.st.chat = Some(Chat { id, session_id, tool: t.tool, model: t.model, turns: t.turns, stage: Asked::Ready });
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.ask_view(AskView::Talk);
    }
    pub fn ask_pin(&mut self, id: u64) {
        self.st.talks.pin(id);
        self.talks_changed();
    }
    pub fn ask_forget(&mut self, id: u64) {
        self.st.talks.all.retain(|t| t.id != id);
        if let Some(c) = self.st.chat.as_mut().filter(|c| c.id == id) {
            c.id = 0;
            if !self.st.chatting || self.st.ask_view != AskView::Talk {
                (self.st.chat, self.st.last_answer) = (None, false);
            }
        }
        self.st.selected = self.st.selected.min(self.ask_rows().saturating_sub(1));
        self.talks_changed();
    }
    pub fn ask_forget_all(&mut self, sure: bool) {
        self.st.talks_doomed = !sure && !self.st.talks_doomed;
        if sure {
            self.ask_drop();
            self.st.chat = None;
            self.st.talks.all.clear();
            self.st.selected = 0;
            self.talks_changed();
        }
        self.dirty |= topic::VIEW;
    }
    fn talks_changed(&mut self) {
        self.unsaved.talks = true;
        self.later(Tick::Save, 500);
        self.dirty |= topic::VIEW | topic::SEARCH;
    }
    /// Another question that has nothing to do with the last ones.
    pub fn ask_fresh(&mut self) {
        jobs::ai_warm_sleep(&self.link, false);
        if let Some(w) = self.st.chat.as_ref().map(Chat::who) {
            self.ask_new(w, "");
        }
    }
    pub fn ask_look(&mut self) {
        self.st.ai_looked = true;
        self.dirty |= topic::VIEW;
        jobs::ai_tools_fresh(&self.link, &self.st.cfg.search.places);
        jobs::ai_models(&self.link);
    }
    /// What was typed below an answer.
    pub fn ask_next(&mut self, text: &str) {
        let thinking = self.st.chat.as_ref().is_none_or(|c| c.stage.busy());
        if text.is_empty() && self.st.chat.as_ref().is_some_and(|c| c.stage == Asked::Failed(Why::Terms)) {
            return self.ask_again();
        }
        if text.is_empty() || thinking {
            return;
        }
        match ask::command(text, &self.st.ai, &self.st.models) {
            // Somebody else, or something new.
            Some((Named::One(w), q)) => {
                let w = if w.model.is_empty() { self.st.with_model(w.tool) } else { w };
                self.ask_new(w, &q);
            }
            Some((Named::Usual, q)) => self.ask_usual(&q),
            // The search shows which ones there are.
            None if !self.is_command(text) => self.ask(text, false),
            _ => {
                self.ask_drop();
                self.edited(Field::Search);
                self.dirty |= topic::EDIT | topic::VIEW;
            }
        }
    }
    fn ask(&mut self, question: &str, anyway: bool) {
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.set_field(Some(Field::Search));
        self.dirty |= topic::EDIT | topic::VIEW;
        let Some(c) = self.st.chat.as_mut().filter(|_| !question.is_empty()) else { return };
        let q = c.begin(question);
        self.st.ask_mark = None;
        if let Some(clean) = self.voice_display_prompt.take() {
            if let Some(last) = c.turns.last_mut() {
                last.question = clean;
            }
        }
        self.asked += 1;
        // Once for each of them, and not again for one that has answered before.
        let (tool, name) = (c.tool, format!("{:?}", c.tool));
        if !tool.local() && !self.memory.told_ai.contains(&name) && !self.st.talks.all.iter().any(|t| t.tool == tool) {
            if !anyway {
                c.stage = Asked::Failed(Why::Terms);
                return;
            }
            self.memory.told_ai.push(name);
            let _ = smooth_core::store::save(&crate::update::memory_file(), &self.memory);
        }
        // Never block AI questions upfront on Windows NCSI (`st.net.online`), which falsely reports
        // offline on VPNs, Cloudflare WARP, Pi-hole, or privacy/debloat scripts with active probing off.
        let Some(leash) = Leash::new() else {
            c.stage = Asked::Failed(Why::Other(String::new()));
            return;
        };
        self.ai_manually_unloaded = false;
        self.asking = Some(leash.clone());
        jobs::ask(&self.link, leash, self.asked, jobs::Question { fast: self.st.cfg.search.fast, idle: self.st.cfg.search.local_idle, warm: self.st.cfg.search.warm, ..q });
    }
    pub fn answered(&mut self, id: u64, h: Heard) {
        let seen = self.panel() == Some(&What::Start) && self.st.chatting && self.st.ask_view == AskView::Talk;
        let is_voice_agent = self.voice_ai_ask_id == Some(id);
        let Some(c) = self.st.chat.as_mut().filter(|c| id == self.asked && c.stage.busy()) else { return };
        let mut level2_exec: Option<(Vec<smooth_core::voice::SafeAiAction>, Option<String>)> = None;
        let mut speak_answer: Option<String> = None;
        if let Some(said) = c.hear(h) {
            self.asking = None;
            if is_voice_agent {
                self.voice_ai_ask_id = None;
                if c.stage == Asked::Ready {
                    if let Some((acts, say)) = smooth_core::voice::parse_level2_actions(&said) {
                        if let Some(last) = c.turns.last_mut() {
                            last.answer = say.clone().unwrap_or_else(|| tr("Done").into());
                        }
                        level2_exec = Some((acts, say));
                    } else {
                        // General question answered by AI — prepare to show & read aloud!
                        speak_answer = Some(said.clone());
                    }
                }
            }
            if c.stage == Asked::Ready && self.st.cfg.search.talks {
                c.id = self.st.talks.keep(c.id, &c.who(), util::now(), &c.turns);
                self.talks_changed();
            }
            if level2_exec.is_none() {
                if seen {
                    crate::uia::announce(self, &said);
                } else {
                    self.unseen = true;
                }
            }
        }
        if let Some((acts, say)) = level2_exec {
            if self.panel() == Some(&What::Start) && !seen {
                self.close(false);
            }
            self.run_level2_actions(acts, say);
        } else if let Some(answer) = speak_answer {
            // Show the AI answer panel when not in a fullscreen game, and read it aloud if enabled!
            if !self.st.playing && self.panel() != Some(&What::Start) {
                self.open(What::Start, None, None);
            }
            if self.st.cfg.voice.read_answers {
                let spoken = smooth_core::voice::clean_for_speech(&answer);
                if !spoken.is_empty() {
                    self.tts_speak_text(&spoken);
                }
            }
        }
        self.dirty |= topic::VIEW;
    }
    /// End the tool that is answering, and nothing else.
    fn ask_cut(&mut self) -> bool {
        let Some(leash) = self.asking.take() else { return false };
        leash.cut();
        true
    }
    /// The question is in the field again, to be changed or asked once more.
    pub fn ask_stop(&mut self) {
        if !self.ask_cut() {
            return;
        }
        if let Some(c) = &mut self.st.chat {
            if let Some(q) = c.take_back() {
                self.st.drafts.insert(Field::Search, TextBox::new(&q));
            }
        }
        self.dirty |= topic::EDIT | topic::VIEW;
    }
    /// The talk is over, for something else or for good. What was answered can be found again with `/ai`.
    pub fn ask_drop(&mut self) {
        self.ask_cut();
        (self.st.chatting, self.st.last_answer, self.unseen, self.talk_left) = (false, false, false, None);
        if let Some(c) = &mut self.st.chat {
            c.rest();
        }
    }
    pub fn ask_leave(&mut self) {
        // Whoever was only asked who is to answer has not lost the question.
        let keep = self.st.ask_view == AskView::Who;
        self.ask_drop();
        if !keep {
            self.st.drafts.insert(Field::Search, TextBox::default());
        }
        self.edited(Field::Search);
        self.dirty |= topic::EDIT | topic::VIEW;
    }
    pub fn ask_show(&mut self) {
        if self.st.chat.is_none() {
            return;
        }
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.ask_view(AskView::Talk);
    }
    pub fn ask_again(&mut self) {
        let q = self.st.chat.as_ref().filter(|c| matches!(c.stage, Asked::Failed(_))).and_then(|c| c.turns.last()).map(|t| t.question.clone());
        if let Some(q) = q {
            // Windows may be wrong about the connection.
            self.ask(&q, true);
        }
    }
    /// What is marked in the answer, if anything is.
    pub fn ask_copy_marked(&mut self) {
        if let Some(t) = crate::views::start::marked(&self.st) {
            self.ask_copied(&t);
        }
    }
    /// The chat stays open: there may be more to copy.
    pub fn ask_copied(&mut self, t: &str) {
        if self.copy(t) {
            self.say(tr("Copied"), t);
        }
    }
    pub fn ask_mark_all(&mut self, t: Said) {
        if let Some(n) = crate::views::start::said(&self.st, t).map(|s| s.chars().count()) {
            self.ask_mark(Some((t, 0, n)));
        }
    }
    /// Only one thing is marked at a time, so that it is clear what Ctrl + C copies.
    pub fn ask_mark(&mut self, m: Option<(Said, usize, usize)>) {
        if m.is_some() {
            if let Some(t) = self.st.drafts.get_mut(&Field::Search) {
                t.place(t.caret, false);
            }
        }
        if self.st.ask_mark != m {
            self.st.ask_mark = m;
            self.dirty |= topic::EDIT;
        }
    }
    pub fn ask_copy(&mut self) {
        let Some(a) = self.st.chat.as_ref().and_then(|c| c.turns.iter().rev().find(|t| !t.answer.is_empty())).map(|t| t.answer.clone()) else { return };
        if self.copy(&a) {
            self.close(true);
            self.say(tr("Copied"), &a);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{Link, Msg};
    use smooth_core::ask::Tool;
    use std::time::{Duration, Instant};

    fn heard(text: &str, end: Option<Result<(), Why>>) -> Heard {
        let mut h = Heard::default();
        (h.text, h.end) = (text.into(), end);
        h
    }
    #[test]
    fn only_what_is_marked_is_copied() {
        use crate::views::start::{marked, said};
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        let mut c = Chat::new(Tool::Codex.into());
        c.begin("install npm");
        c.hear(heard("Type 😀:\n\nnpm install -g npm\n\nDone.", Some(Ok(()))));
        let t = Said { chat: c.session_id, turn: 0, question: false };
        st.chat = Some(c);
        assert_eq!(marked(&st), None);
        for (a, b) in [(9, 27), (27, 9)] {
            st.ask_mark = Some((t, a, b));
            assert_eq!(marked(&st).as_deref(), Some("npm install -g npm"));
        }
        st.ask_mark = Some((t, 4, 4));
        assert_eq!(marked(&st), None);
        // The text got shorter, or belongs to another talk.
        st.ask_mark = Some((t, 29, 900));
        assert_eq!(marked(&st).as_deref(), Some("Done."));
        st.ask_mark = Some((Said { chat: t.chat + 1, ..t }, 0, 5));
        assert_eq!(marked(&st), None);
        assert_eq!(said(&st, Said { turn: 1, ..t }), None);
        assert_eq!(said(&st, Said { question: true, ..t }).as_deref(), Some("install npm"));
    }
    #[test]
    fn a_talk_goes_on_and_can_be_stopped() {
        let mut c = Chat::new(Tool::Codex.into());
        assert!(c.begin("one").before.is_empty());
        assert_eq!(c.hear(heard("**A", None)), None);
        assert_eq!((c.turns[0].answer.as_str(), &c.stage), ("**A", &Asked::Busy(Stage::Starting)));
        assert_eq!(c.hear(heard("**A**nswer", Some(Ok(())))), Some("Answer".into()));
        assert!(c.begin("two").before.iter().any(|t| t.answer == "Answer"), "the next question knows what was said");
        c.hear(heard("half", None));
        assert_eq!(c.take_back(), Some("two".into()));
        assert_eq!((c.turns.len(), &c.stage), (1, &Asked::Ready));
        assert_eq!(c.take_back(), None, "an answer is not taken back");
        // It went wrong, and the same question once more.
        c.begin("three");
        assert!(c.hear(heard("half", Some(Err(Why::Limit)))).unwrap().contains("Codex"));
        assert!(c.turns[1].answer.is_empty() && c.stage == Asked::Failed(Why::Limit));
        c.begin("three");
        assert_eq!(c.turns.len(), 2, "the one that failed makes room");
        c.rest();
        assert_eq!((c.turns.len(), &c.stage), (1, &Asked::Ready));
    }
    #[test]
    fn a_talk_stays_with_its_model() {
        let mut c = Chat::new(Who::of(Tool::Ollama, "m:1b"));
        assert_eq!(c.begin("one").model, "m:1b");
        assert!(c.hear(heard("", Some(Err(Why::Gone)))).unwrap().contains("m:1b"));
        assert_eq!(c.begin("one").model, "m:1b", "and nobody takes its place");
    }
    /// With the account of whoever runs it: `cargo test -p smooth-shell real_tools -- --ignored --nocapture`.
    #[test]
    #[ignore = "asks the real tools"]
    fn real_tools() {
        let (link, rx) = Link::new(0);
        let wait = |id: u64, secs: u64| {
            let since = Instant::now();
            while let Ok(m) = rx.recv_timeout(Duration::from_secs(secs).saturating_sub(since.elapsed())) {
                if let Msg::Asked(n, h) = m {
                    assert_eq!(n, id, "nothing more is heard of a question that was stopped");
                    if h.end.is_some() {
                        return Some((h, since.elapsed()));
                    }
                }
            }
            None
        };
        let one = |tool: Tool, text: &str| Chat::new(tool.into()).begin(text);
        let mut c = Chat::new(Tool::Codex.into());
        for (i, q) in ["What is the capital of Morocco? One word.", "And how many people live there, roughly? One line."].iter().enumerate() {
            let q = c.begin(q);
            jobs::ask(&link, Leash::new().unwrap(), i as u64, q);
            let (h, t) = wait(i as u64, 60).expect("an answer");
            let said = c.hear(h);
            println!("{said:?} in {t:.1?}");
            assert_eq!(c.stage, Asked::Ready);
        }
        // Stopped in the middle.
        let leash = Leash::new().unwrap();
        jobs::ask(&link, leash.clone(), 7, one(Tool::Codex, "Write 400 words about the sea."));
        std::thread::sleep(Duration::from_millis(2500));
        leash.cut();
        assert!(wait(7, 8).is_none());
        jobs::ask(&link, Leash::new().unwrap(), 8, one(Tool::Claude, "Say hi."));
        println!("Claude -> {:?}", wait(8, 60));
        jobs::ask(&link, Leash::new().unwrap(), 9, one(Tool::Gemini, "What is \"2+2\"? One word."));
        println!("Gemini -> {:?}", wait(9, 90));
        // It is still throwing away its copy.
        std::thread::sleep(Duration::from_secs(5));
    }
}
