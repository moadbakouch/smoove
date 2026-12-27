//! `/ai` in the search: which tool is asked, what it is told, and what it answers.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A command line tool that answers with the account the user already has in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Codex,
    Claude,
}
impl Tool {
    pub const ALL: [Tool; 2] = [Tool::Codex, Tool::Claude];
    pub fn name(self) -> &'static str {
        match self {
            Tool::Codex => "Codex",
            Tool::Claude => "Claude",
        }
    }
    /// Its program without the extension, which is also its command in the search.
    pub fn program(self) -> &'static str {
        match self {
            Tool::Codex => "codex",
            Tool::Claude => "claude",
        }
    }
    /// How to ask one question that comes through the standard input. It gets no way to read files, to run anything
    /// or to reach other services, and leaves no session behind. What a version does not know under `features` it
    /// passes over.
    pub fn args(self) -> Vec<String> {
        const OFF: [&str; 18] = [
            "shell_tool",
            "unified_exec",
            "code_mode_host",
            "view_image",
            "apps",
            "plugins",
            "hooks",
            "image_generation",
            "computer_use",
            "browser_use",
            "in_app_browser",
            "multi_agent",
            "goals",
            "tool_suggest",
            "shell_snapshot",
            "sleep_tool",
            "memories",
            // Something that keeps running for other windows of Codex must not be started, and then stopped, from here.
            "daemon_auto_start",
        ];
        let mut v: Vec<String> = match self {
            Tool::Codex => vec!["exec", "--json", "--ephemeral", "--skip-git-repo-check", "--ignore-user-config", "--ignore-rules", "-s", "read-only"],
            Tool::Claude => {
                vec![
                    "-p",
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                    "--no-session-persistence",
                    "--strict-mcp-config",
                    "--disable-slash-commands",
                    "--setting-sources",
                    "",
                    "--tools",
                    "",
                ]
            }
        }
        .into_iter()
        .map(String::from)
        .collect();
        if self == Tool::Codex {
            for f in OFF {
                v.extend(["-c".into(), format!("features.{f}=false")]);
            }
            v.extend(["-c", "web_search=cached", "-c", "model_reasoning_effort=low", "-"].map(String::from));
        }
        v
    }
    /// How to sign in, in a terminal.
    pub fn login(self) -> &'static str {
        match self {
            Tool::Codex => "login",
            Tool::Claude => "auth login",
        }
    }
}

/// Who `/ai` asks: the one that was chosen, or else what there is.
pub fn usual(chosen: Tool, have: &[Tool]) -> Option<Tool> {
    have.iter().find(|t| **t == chosen).or(have.first()).copied()
}

/// `/ai why is the sky blue`, `/codex …` and `/claude …`. The question is empty until there is one. `None` for
/// everything else, and for a tool that is not on this computer.
pub fn command(query: &str, chosen: Tool, have: &[Tool]) -> Option<(Tool, String)> {
    let q = query.trim_start();
    // Some keyboards write a wide slash.
    let q = q.strip_prefix(['/', '／'])?;
    let (key, rest) = q.split_once(char::is_whitespace).unwrap_or((q, ""));
    let key = key.to_lowercase();
    let tool = if key == "ai" { usual(chosen, have)? } else { *have.iter().find(|t| t.program() == key)? };
    let rest = rest.trim();
    let bare = [('"', '"'), ('“', '”'), ('„', '”')].iter().find_map(|(a, b)| rest.strip_prefix(*a)?.strip_suffix(*b)).filter(|r| !r.contains('"'));
    Some((tool, bare.unwrap_or(rest).trim().to_string()))
}
/// The commands that begin like this, for as long as only the command is being typed.
pub fn commands(query: &str, chosen: Tool, have: &[Tool]) -> Vec<(&'static str, Tool)> {
    let Some(q) = query.trim_start().strip_prefix(['/', '／']) else { return vec![] };
    let q = q.to_lowercase();
    let all = usual(chosen, have).map(|t| ("ai", t)).into_iter().chain(have.iter().map(|t| (t.program(), *t)));
    all.filter(|(k, _)| k.starts_with(&q)).collect()
}

/// A question and what came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub question: String,
    pub answer: String,
}

const HOW: &str = "You answer in a small search box on a Windows computer. Be brief and direct: a few sentences or a short list, more only if the question needs it. \
Write plain text without Markdown. Answer in the language of the question. You cannot see files or the screen and cannot change anything on this computer, so do not offer to.";
/// How much of what was said before goes along, in characters.
const MEMORY: usize = 12_000;

/// Everything the tool is told: how to answer, what was said before, and the question.
pub fn prompt(before: &[Turn], question: &str) -> String {
    let mut kept = vec![];
    let mut room = MEMORY;
    for t in before.iter().rev().filter(|t| !t.answer.is_empty()) {
        let s = format!("User: {}\nYou: {}\n", t.question, t.answer);
        let n = s.chars().count();
        if n > room {
            break;
        }
        room -= n;
        kept.push(s);
    }
    kept.reverse();
    let said = if kept.is_empty() { String::new() } else { format!("\n\nThe conversation so far:\n{}", kept.concat()) };
    format!("{HOW}{said}\n\nThe question:\n{question}\n")
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    SignedOut,
    Limit,
    Offline,
    /// It took too long.
    Late,
    /// In the words of the tool, or empty.
    Other(String),
}
impl Why {
    pub fn of(said: &str) -> Why {
        let s = said.to_lowercase();
        let any = |v: &[&str]| v.iter().any(|x| s.contains(x));
        // First, because an expired login can speak of a limit too.
        if any(&["authenticat", "auth login", "/login", "codex login", "not logged in", "unauthorized", "401", "sign in again", "log in again"]) {
            Why::SignedOut
        } else if any(&["usage limit", "rate limit", "hit your limit", "limit reached", "quota", "429", "too many requests"]) {
            Why::Limit
        } else if any(&["error sending request", "dns", "network", "connection", "offline", "enotfound", "econn", "stream disconnected", "timed out"]) {
            Why::Offline
        } else {
            let line = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            Why::Other(line.chars().take(300).collect())
        }
    }
}

/// What has been heard of an answer so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub text: String,
    /// It is over, well or not.
    pub end: Option<Result<(), Why>>,
    /// The last thing it complained about.
    trouble: String,
}
impl Heard {
    /// One line of what the tool writes; `true` when it told something new.
    pub fn line(&mut self, tool: Tool, line: &str) -> bool {
        let Ok(v) = serde_json::from_str::<Value>(line) else { return false };
        let s = |p: &str| v.pointer(p).and_then(Value::as_str);
        match (tool, s("/type")) {
            (Tool::Codex, Some("item.completed")) if s("/item/type") == Some("agent_message") => {
                // It may say what it is about to do first; the last message is the answer.
                self.text = s("/item/text").unwrap_or("").to_string();
            }
            (Tool::Codex, Some("turn.completed")) => self.end = Some(self.good()),
            (Tool::Codex, Some("turn.failed")) => self.end = Some(Err(Why::of(s("/error/message").unwrap_or("")))),
            (Tool::Codex, Some("error")) => {
                self.trouble = s("/message").unwrap_or("").to_string();
                // It would go on trying for minutes. One lost connection is nothing, several in a row are.
                let again = self.trouble.strip_prefix("Reconnecting... ").and_then(|t| t.chars().next()?.to_digit(10));
                if again.is_some_and(|n| n >= 3) {
                    self.end = Some(Err(Why::Offline));
                }
            }
            (Tool::Claude, Some("stream_event")) if s("/event/delta/type") == Some("text_delta") => {
                self.text += s("/event/delta/text").unwrap_or("");
            }
            (Tool::Claude, Some("result")) => {
                let said = s("/result").unwrap_or("");
                if v.get("is_error").and_then(Value::as_bool) == Some(true) {
                    self.end = Some(Err(Why::of(said)));
                } else {
                    if !said.is_empty() {
                        self.text = said.to_string();
                    }
                    self.end = Some(self.good());
                }
            }
            _ => return false,
        }
        true
    }
    /// It has stopped talking. `complaint` is what it wrote besides.
    pub fn over(&mut self, complaint: &str) {
        if self.end.is_none() {
            let last = complaint.lines().rev().find(|l| l.trim_start().to_lowercase().starts_with("error")).or(complaint.lines().last()).unwrap_or("");
            self.end = Some(Err(Why::of(if self.trouble.is_empty() { last } else { &self.trouble })));
        }
    }
    fn good(&self) -> Result<(), Why> {
        if self.text.trim().is_empty() {
            Err(Why::Other(String::new()))
        } else {
            Ok(())
        }
    }
}

/// An answer without the marks of Markdown, which some models write no matter what they are told. Code stays as it is.
pub fn plain(text: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut code = false;
    for line in text.trim().lines() {
        if line.trim_start().starts_with("```") {
            code ^= true;
            continue;
        }
        if code {
            out.push(line.to_string());
            continue;
        }
        let body = line.trim_start();
        let pad = &line[..line.len() - body.len()];
        let hashes = body.chars().take_while(|c| *c == '#').count();
        let (mark, body) = if (1..=6).contains(&hashes) && body[hashes..].starts_with(' ') {
            ("", body[hashes..].trim_start())
        } else if let Some(b) = body.strip_prefix("- ").or(body.strip_prefix("* ")) {
            ("• ", b)
        } else {
            ("", body)
        };
        out.push(format!("{pad}{mark}{}", unpaired(&unpaired(body, "**"), "`")));
    }
    out.join("\n").trim().to_string()
}
/// Without the pairs of `mark` that hold a word. Those inside a word, as in `2**3`, mean something else.
fn unpaired(s: &str, mark: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(mark) {
        let after = &rest[i + mark.len()..];
        let free = !rest[..i].chars().next_back().or(out.chars().next_back()).is_some_and(char::is_alphanumeric);
        let end = after.find(mark).filter(|e| free && *e > 0 && !after.starts_with(char::is_whitespace) && !after[..*e].ends_with(char::is_whitespace));
        out += &rest[..i];
        match end {
            Some(e) => {
                out += &after[..e];
                rest = &after[e + mark.len()..];
            }
            None => {
                out += mark;
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::Tool::*;
    use super::*;

    #[test]
    fn commands_are_told_from_searches() {
        let both = [Codex, Claude];
        let c = |q: &str| command(q, Codex, &both);
        assert_eq!(c("/ai why is the sky blue"), Some((Codex, "why is the sky blue".into())));
        assert_eq!(c("  /AI \"text\" "), Some((Codex, "text".into())), "the quotes only hold the question");
        assert_eq!(c("/ai what is \"this\""), Some((Codex, "what is \"this\"".into())));
        assert_eq!(c("/ai \"a\" or \"b\""), Some((Codex, "\"a\" or \"b\"".into())));
        assert_eq!(c("／ai hi"), Some((Codex, "hi".into())));
        assert_eq!(c("/claude hi"), Some((Claude, "hi".into())));
        assert_eq!(c("/ai"), Some((Codex, String::new())));
        for q in ["ai hi", "/aid hi", "/", "", "/gemini hi", "a /ai b"] {
            assert_eq!(c(q), None, "{q}");
        }
        assert_eq!(command("/ai hi", Claude, &both), Some((Claude, "hi".into())));
        assert_eq!(command("/ai hi", Claude, &[Codex]), Some((Codex, "hi".into())), "what there is");
        assert_eq!(command("/claude hi", Codex, &[Codex]), None);
        assert_eq!(command("/ai hi", Codex, &[]), None);
        let k = |q: &str| commands(q, Codex, &both).iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(k("/"), ["ai", "codex", "claude"]);
        assert_eq!(k("/c"), ["codex", "claude"]);
        assert!(k("c").is_empty() && k("/ai x").is_empty());
    }
    #[test]
    fn it_can_only_answer() {
        let a = Codex.args();
        assert!(a.windows(2).any(|w| w == ["-s", "read-only"]));
        for f in ["shell_tool", "unified_exec", "code_mode_host", "daemon_auto_start", "apps"] {
            assert!(a.contains(&format!("features.{f}=false")), "{f}");
        }
        assert!(Claude.args().windows(2).any(|w| w == ["--tools", ""]));
        for t in Tool::ALL {
            assert!(!t.args().iter().any(|a| a.contains("dangerous") || a.contains('"')));
        }
    }
    #[test]
    fn a_follow_up_knows_what_was_said() {
        let t = |q: &str, a: &str| Turn { question: q.into(), answer: a.into() };
        assert!(!prompt(&[], "one").contains("conversation"));
        let p = prompt(&[t("capital of Morocco", "Rabat"), t("lost", "")], "how big is it");
        assert!(p.contains("Rabat") && !p.contains("lost") && p.trim_end().ends_with("how big is it"));
        let long = [t("old", &"x".repeat(MEMORY)), t("new", "y")];
        let p = prompt(&long, "q");
        assert!(p.contains("new") && !p.contains("old"));
    }
    #[test]
    fn codex_is_understood() {
        let mut h = Heard::default();
        assert!(!h.line(Codex, r#"{"type":"thread.started","thread_id":"1"}"#));
        assert!(!h.line(Codex, r#"{"type":"item.completed","item":{"id":"item_0","type":"error","message":"Code Mode is unavailable","severity":"warning"}}"#));
        assert!(!h.line(Codex, "not json"));
        assert!(h.line(Codex, r#"{"type":"item.completed","item":{"type":"agent_message","text":"I will look"}}"#));
        assert!(h.line(Codex, r#"{"type":"item.completed","item":{"type":"agent_message","text":"Rabat"}}"#));
        assert!(h.end.is_none());
        h.line(Codex, r#"{"type":"turn.completed","usage":{}}"#);
        assert_eq!((h.text.as_str(), h.end), ("Rabat", Some(Ok(()))));
        let mut h = Heard::default();
        h.line(Codex, r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit."}}"#);
        assert_eq!(h.end, Some(Err(Why::Limit)));
        let mut h = Heard::default();
        h.line(Codex, r#"{"type":"turn.completed"}"#);
        assert_eq!(h.end, Some(Err(Why::Other(String::new()))), "an answer without a word is none");
    }
    #[test]
    fn codex_without_a_connection_or_an_account() {
        let mut h = Heard::default();
        let again = |n: u8| format!(r#"{{"type":"error","message":"Reconnecting... {n}/5 (workspace routing discovery failed)"}}"#);
        h.line(Codex, &again(2));
        assert!(h.end.is_none(), "it may still work");
        h.line(Codex, &again(3));
        assert_eq!(h.end, Some(Err(Why::Offline)));
        let mut h = Heard::default();
        h.over("WARNING: the connection of helpers\nError: Not logged in. Run `codex login` or set CODEX_API_KEY.");
        assert_eq!(h.end, Some(Err(Why::SignedOut)));
        let mut h = Heard { end: Some(Ok(())), ..Default::default() };
        h.over("Error: x");
        assert_eq!(h.end, Some(Ok(())), "an answer stays one");
    }
    #[test]
    fn claude_is_understood() {
        let mut h = Heard::default();
        assert!(!h.line(Claude, r#"{"type":"system","subtype":"init"}"#));
        for t in ["Ra", "bat"] {
            assert!(h.line(Claude, &format!(r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{t}"}}}}}}"#)));
        }
        assert_eq!((h.text.as_str(), &h.end), ("Rabat", &None));
        h.line(Claude, r#"{"type":"result","subtype":"success","is_error":false,"result":"Rabat."}"#);
        assert_eq!((h.text.as_str(), h.end), ("Rabat.", Some(Ok(()))));
        let mut h = Heard::default();
        h.line(Claude, r#"{"type":"result","subtype":"success","is_error":true,"result":"Failed to authenticate: this login reached its time limit"}"#);
        assert_eq!(h.end, Some(Err(Why::SignedOut)));
    }
    #[test]
    fn what_went_wrong_has_a_name() {
        assert_eq!(Why::of("unexpected status 401 Unauthorized"), Why::SignedOut);
        assert_eq!(Why::of("Not logged in · Please run /login"), Why::SignedOut);
        assert_eq!(Why::of("Rate limit reached, try again in 2h"), Why::Limit);
        assert_eq!(Why::of("stream disconnected before completion: error sending request for url"), Why::Offline);
        assert_eq!(Why::of("\n  The model is busy.\nmore"), Why::Other("The model is busy.".into()));
    }
    #[test]
    fn answers_are_plain_text() {
        assert_eq!(plain("## Steps\n- Press **Win + Shift + S**\n* Run `cargo test`\n"), "Steps\n• Press Win + Shift + S\n• Run cargo test");
        assert_eq!(plain("2**3 and 4**5"), "2**3 and 4**5");
        assert_eq!(plain("a ** b ** c"), "a ** b ** c");
        assert_eq!(plain("```rust\nlet x = **y;\n# not a heading\n```\ndone"), "let x = **y;\n# not a heading\ndone");
        assert_eq!(plain("one ` two\n#tag **ż**ó"), "one ` two\n#tag żó");
        assert_eq!(plain("  \n"), "");
    }
}
