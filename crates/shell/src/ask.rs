//! Talking to an AI from the search: any question with Shift+Enter, or `/ai` and a question.
use crate::app::{App, Tick};
use crate::jobs;
use crate::state::*;
use crate::views::topic;
use smooth_core::ask::{self, Heard, Tool, Turn, Why};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_platform::child::Leash;
use smooth_platform::util;

impl Chat {
    pub fn new(tool: Tool) -> Chat {
        Chat { id: 0, tool, turns: vec![], stage: Asked::Ready }
    }
    /// Another question. Returns everything the tool has to be told.
    fn begin(&mut self, question: &str) -> jobs::Question {
        self.rest();
        let before = self.turns.clone();
        self.turns.push(Turn { question: question.into(), answer: String::new() });
        self.stage = Asked::Thinking;
        jobs::Question { tool: self.tool, model: String::new(), before, text: question.into() }
    }
    /// What has come so far. When it is over, returns what there is to say about it.
    fn hear(&mut self, h: Heard) -> Option<String> {
        let t = self.turns.last_mut()?;
        t.answer = ask::plain(&h.text);
        match h.end? {
            Ok(()) => {
                self.stage = Asked::Ready;
                Some(t.answer.clone())
            }
            Err(why) => {
                // Half an answer is not one.
                t.answer.clear();
                let said = crate::views::start::trouble(self.tool, &why).0;
                self.stage = Asked::Failed(why);
                Some(said)
            }
        }
    }
    /// Take back the question that is being answered.
    fn take_back(&mut self) -> Option<String> {
        if self.stage != Asked::Thinking {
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
    pub fn ask_new(&mut self, tool: Tool, question: &str) {
        self.ask_drop();
        self.st.chat = Some(Chat::new(tool));
        self.ask_view(AskView::Talk);
        self.ask(question, false);
    }
    /// The same with the usual one, or the user says who that is.
    pub fn ask_usual(&mut self, question: &str) {
        match self.st.answers_usually() {
            Some(t) => self.ask_new(t, question),
            None => {
                self.ask_drop();
                self.st.drafts.insert(Field::Search, TextBox::new(question));
                self.ask_view(AskView::Who);
                jobs::ai_tools(&self.link);
            }
        }
    }
    /// What was typed in the search is a question, whatever else it may find.
    pub fn ask_typed(&mut self) {
        let text = self.st.draft(Field::Search).trim().to_string();
        match ask::command(&text, &self.st.ai) {
            Some((Some(t), q)) => self.ask_new(t, &q),
            Some((None, q)) => self.ask_usual(&q),
            None => self.ask_usual(&text),
        }
    }
    /// From now on this one answers, beginning with what stands in the field.
    pub fn ask_choose(&mut self, tool: Tool) {
        self.set(|c| c.search.ai = Some(tool));
        if self.st.chatting && self.st.ask_view == AskView::Who {
            let q = self.st.draft(Field::Search).trim().to_string();
            self.ask_new(tool, &q);
        }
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
            AskView::Who => self.st.ai.len(),
            AskView::Past => crate::views::start::past(&self.st).len(),
        }
    }
    /// Enter while the search shows a chat, or what belongs to it.
    pub fn ask_enter(&mut self, text: &str) {
        match self.st.ask_view {
            AskView::Talk => self.ask_next(text),
            AskView::Who => {
                if let Some(t) = self.st.ai.get(self.st.selected).copied() {
                    self.ask_choose(t);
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
        self.st.chat = Some(Chat { id, tool: t.tool, turns: t.turns, stage: Asked::Ready });
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.ask_view(AskView::Talk);
    }
    pub fn ask_forget(&mut self, id: u64) {
        self.st.talks.all.retain(|t| t.id != id);
        if let Some(c) = self.st.chat.as_mut().filter(|c| c.id == id) {
            c.id = 0;
            if !self.st.chatting || self.st.ask_view != AskView::Talk {
                self.st.chat = None;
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
        if let Some(t) = self.st.chat.as_ref().map(|c| c.tool) {
            self.ask_new(t, "");
        }
    }
    pub fn ask_look(&mut self) {
        jobs::ai_tools(&self.link);
        jobs::ai_models(&self.link);
    }
    /// What was typed below an answer.
    pub fn ask_next(&mut self, text: &str) {
        let thinking = self.st.chat.as_ref().is_none_or(|c| c.stage == Asked::Thinking);
        if text.is_empty() || thinking {
            return;
        }
        match ask::command(text, &self.st.ai) {
            // Somebody else, or something new.
            Some((Some(tool), q)) => self.ask_new(tool, &q),
            Some((None, q)) => self.ask_usual(&q),
            None => self.ask(text, false),
        }
    }
    fn ask(&mut self, question: &str, anyway: bool) {
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.set_field(Some(Field::Search));
        self.dirty |= topic::EDIT | topic::VIEW;
        let Some(c) = self.st.chat.as_mut().filter(|_| !question.is_empty()) else { return };
        let mut q = c.begin(question);
        q.model = self.st.cfg.search.models.get(&c.tool).cloned().unwrap_or_default();
        self.asked += 1;
        // The tools would try for half a minute. One on this computer needs no connection.
        if !self.st.net.online && !anyway && !c.tool.local() {
            c.stage = Asked::Failed(Why::Offline);
            return;
        }
        let Some(leash) = Leash::new() else {
            c.stage = Asked::Failed(Why::Other(String::new()));
            return;
        };
        self.asking = Some(leash.clone());
        jobs::ask(&self.link, leash, self.asked, q);
    }
    pub fn answered(&mut self, id: u64, h: Heard) {
        let Some(c) = self.st.chat.as_mut().filter(|c| id == self.asked && c.stage == Asked::Thinking) else { return };
        if let Some(said) = c.hear(h) {
            self.asking = None;
            if c.stage == Asked::Ready && self.st.cfg.search.talks {
                c.id = self.st.talks.keep(c.id, c.tool, util::now(), &c.turns);
                self.talks_changed();
            }
            crate::uia::announce(self, &said);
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
    /// The search closes or shows something else. What was answered can be found again with `/ai`.
    pub fn ask_drop(&mut self) {
        self.ask_cut();
        self.st.chatting = false;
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
    use std::time::{Duration, Instant};

    fn heard(text: &str, end: Option<Result<(), Why>>) -> Heard {
        let mut h = Heard::default();
        (h.text, h.end) = (text.into(), end);
        h
    }
    #[test]
    fn a_talk_goes_on_and_can_be_stopped() {
        let mut c = Chat::new(Tool::Codex);
        assert!(c.begin("one").before.is_empty());
        assert_eq!(c.hear(heard("**A", None)), None);
        assert_eq!((c.turns[0].answer.as_str(), &c.stage), ("**A", &Asked::Thinking));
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
        let one = |tool: Tool, text: &str| Chat::new(tool).begin(text);
        let mut c = Chat::new(Tool::Codex);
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
