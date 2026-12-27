//! Talking to an AI from the search: `/ai` and a question.
use crate::app::App;
use crate::jobs;
use crate::state::*;
use crate::views::topic;
use smooth_core::ask::{self, Heard, Tool, Turn, Why};
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_platform::child::Leash;

impl Chat {
    pub fn new(tool: Tool) -> Chat {
        Chat { tool, turns: vec![], stage: Asked::Ready }
    }
    /// Another question. Returns everything the tool has to be told.
    fn begin(&mut self, question: &str) -> String {
        self.rest();
        let prompt = ask::prompt(&self.turns, question);
        self.turns.push(Turn { question: question.into(), answer: String::new() });
        self.stage = Asked::Thinking;
        prompt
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
        self.st.chatting = true;
        self.ask(question, false);
    }
    /// What was typed below an answer.
    pub fn ask_next(&mut self, text: &str) {
        let thinking = self.st.chat.as_ref().is_none_or(|c| c.stage == Asked::Thinking);
        if text.is_empty() || thinking {
            return;
        }
        match ask::command(text, self.st.cfg.search.ai, &self.st.ai) {
            // Somebody else, or something new.
            Some((tool, q)) => self.ask_new(tool, &q),
            None => self.ask(text, false),
        }
    }
    fn ask(&mut self, question: &str, anyway: bool) {
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.set_field(Some(Field::Search));
        self.dirty |= topic::EDIT | topic::VIEW;
        let Some(c) = self.st.chat.as_mut().filter(|_| !question.is_empty()) else { return };
        let prompt = c.begin(question);
        self.asked += 1;
        // The tools would try for half a minute.
        if !self.st.net.online && !anyway {
            c.stage = Asked::Failed(Why::Offline);
            return;
        }
        let Some(leash) = Leash::new() else {
            c.stage = Asked::Failed(Why::Other(String::new()));
            return;
        };
        self.asking = Some(leash.clone());
        jobs::ask(&self.link, leash, self.asked, c.tool, prompt);
    }
    pub fn answered(&mut self, id: u64, h: Heard) {
        let Some(c) = self.st.chat.as_mut().filter(|c| id == self.asked && c.stage == Asked::Thinking) else { return };
        if let Some(said) = c.hear(h) {
            self.asking = None;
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
        self.ask_drop();
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.edited(Field::Search);
        self.dirty |= topic::EDIT | topic::VIEW;
    }
    pub fn ask_show(&mut self) {
        self.st.chatting = self.st.chat.is_some();
        self.st.drafts.insert(Field::Search, TextBox::default());
        self.dirty |= topic::EDIT | topic::VIEW;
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
        assert!(!c.begin("one").contains("so far"));
        assert_eq!(c.hear(heard("**A", None)), None);
        assert_eq!((c.turns[0].answer.as_str(), &c.stage), ("**A", &Asked::Thinking));
        assert_eq!(c.hear(heard("**A**nswer", Some(Ok(())))), Some("Answer".into()));
        assert!(c.begin("two").contains("Answer"), "the next question knows what was said");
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
        let mut c = Chat::new(Tool::Codex);
        for (i, q) in ["What is the capital of Morocco? One word.", "And how many people live there, roughly? One line."].iter().enumerate() {
            let prompt = c.begin(q);
            jobs::ask(&link, Leash::new().unwrap(), i as u64, c.tool, prompt);
            let (h, t) = wait(i as u64, 60).expect("an answer");
            let said = c.hear(h);
            println!("{q} -> {said:?} in {t:.1?}");
            assert_eq!(c.stage, Asked::Ready);
        }
        // Stopped in the middle.
        let leash = Leash::new().unwrap();
        jobs::ask(&link, leash.clone(), 7, Tool::Codex, ask::prompt(&[], "Write 400 words about the sea."));
        std::thread::sleep(Duration::from_millis(2500));
        leash.cut();
        assert!(wait(7, 8).is_none());
        jobs::ask(&link, Leash::new().unwrap(), 8, Tool::Claude, ask::prompt(&[], "Say hi."));
        println!("Claude -> {:?}", wait(8, 60));
    }
}
