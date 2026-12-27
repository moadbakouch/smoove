//! `/ai` in the search: which tool is asked, what it is told, and what it answers.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Somebody who answers: a command line tool with the account the user already has in it, or a program that runs models
/// on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Codex,
    Claude,
    /// Through the Antigravity CLI: that is where Google has moved everybody with an account of their own.
    Gemini,
    /// The older one, for companies and keys.
    GeminiCli,
    Ollama,
    LmStudio,
}
impl Tool {
    pub const ALL: [Tool; 6] = [Tool::Codex, Tool::Claude, Tool::Gemini, Tool::GeminiCli, Tool::Ollama, Tool::LmStudio];
    pub fn name(self) -> &'static str {
        match self {
            Tool::Codex => "Codex",
            Tool::Claude => "Claude",
            Tool::Gemini => "Gemini",
            Tool::GeminiCli => "Gemini CLI",
            Tool::Ollama => "Ollama",
            Tool::LmStudio => "LM Studio",
        }
    }
    /// The program that has to be there.
    pub fn product(self) -> &'static str {
        match self {
            Tool::Codex => "ChatGPT Codex",
            Tool::Claude => "Claude Code",
            Tool::Gemini => "Antigravity CLI",
            t => t.name(),
        }
    }
    /// Its file without the extension.
    pub fn program(self) -> &'static str {
        match self {
            Tool::Codex => "codex",
            Tool::Claude => "claude",
            Tool::Gemini => "agy",
            Tool::GeminiCli => "gemini",
            Tool::Ollama => "ollama",
            Tool::LmStudio => "lms",
        }
    }
    /// Its commands in the search, the usual one first.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Tool::Codex => &["codex", "chatgpt", "gpt"],
            Tool::Claude => &["claude"],
            Tool::Gemini => &["gemini", "antigravity", "agy"],
            // The plain one only where nobody else has it.
            Tool::GeminiCli => &["gemini-cli", "gemini"],
            Tool::Ollama => &["ollama", "local"],
            Tool::LmStudio => &["lmstudio", "lm-studio", "local"],
        }
    }
    /// It runs on this computer, and the question stays here.
    pub fn local(self) -> bool {
        matches!(self, Tool::Ollama | Tool::LmStudio)
    }
    /// Where to get it.
    pub fn site(self) -> &'static str {
        match self {
            Tool::Codex => "https://developers.openai.com/codex/cli",
            Tool::Claude => "https://claude.com/product/claude-code",
            Tool::Gemini => "https://antigravity.google/product/antigravity-cli",
            Tool::GeminiCli => "https://github.com/google-gemini/gemini-cli",
            Tool::Ollama => "https://ollama.com/download",
            Tool::LmStudio => "https://lmstudio.ai/download",
        }
    }
    /// What has to lie in the folder it is started in: the rules that take all its tools away.
    pub fn rules(self) -> Option<(&'static str, &'static str)> {
        match self {
            Tool::Gemini => {
                Some(("antigravity.json", r#"{"permissions":{"allow":[],"ask":[],"deny":["command(*)","read_file(*)","write_file(*)","read_url(*)","execute_url(*)","download_url(*)","mcp(*)"]}}"#))
            }
            Tool::GeminiCli => Some(("gemini.toml", "[[rule]]\ntoolName = \"*\"\ndecision = \"deny\"\npriority = 999\n")),
            _ => None,
        }
    }
    /// The question the way it wants to read it.
    pub fn input(self, prompt: &str) -> String {
        match self {
            Tool::Gemini => format!("{}\n", json!({ "event": "user", "message": { "content": prompt } })),
            _ => prompt.to_string(),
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
            // Without a server of its own it would share one with its other windows, and stopping a question would hurt them.
            Tool::Gemini => {
                vec!["--no-server", "--disable-slash-commands", "--input-format", "stream-json", "--output-format", "stream-json", "--settings", "antigravity.json", "--print-timeout", "140s"]
            }
            Tool::GeminiCli => vec!["--output-format", "stream-json", "--skip-trust", "--admin-policy", "gemini.toml"],
            Tool::Ollama | Tool::LmStudio => vec![],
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
            Tool::Gemini => "login",
            // It asks as soon as it is started.
            _ => "",
        }
    }
}

/// Who is asked when nobody is named: the one that was chosen, or the only one there is. With several and none chosen
/// the user has to say.
pub fn usual(chosen: Option<Tool>, have: &[Tool]) -> Option<Tool> {
    chosen.filter(|t| have.contains(t)).or(if let [one] = have { Some(*one) } else { None })
}

/// `/ai why is the sky blue`, `/codex …`, `/claude …` and so on. The question is empty until there is one, and without a
/// tool it goes to the usual one. `None` for everything else, and for a tool that is not on this computer.
pub fn command(query: &str, have: &[Tool]) -> Option<(Option<Tool>, String)> {
    let q = query.trim_start();
    // Some keyboards write a wide slash.
    let q = q.strip_prefix(['/', '／'])?;
    let (key, rest) = q.split_once(char::is_whitespace).unwrap_or((q, ""));
    let key = key.to_lowercase();
    let tool = if key == "ai" { None } else { Some(*have.iter().find(|t| t.keys().contains(&key.as_str()))?) };
    let rest = rest.trim();
    let bare = [('"', '"'), ('“', '”'), ('„', '”')].iter().find_map(|(a, b)| rest.strip_prefix(*a)?.strip_suffix(*b)).filter(|r| !r.contains('"'));
    Some((tool, bare.unwrap_or(rest).trim().to_string()))
}
/// The commands that begin like this, for as long as only the command is being typed.
pub fn commands(query: &str, have: &[Tool]) -> Vec<(&'static str, Option<Tool>)> {
    let Some(q) = query.trim_start().strip_prefix(['/', '／']) else { return vec![] };
    let q = q.to_lowercase();
    let mut out: Vec<(&'static str, Option<Tool>)> = vec![];
    if "ai".starts_with(&q) {
        out.push(("ai", None));
    }
    for t in have {
        if let Some(k) = t.keys().iter().find(|k| k.starts_with(&q) && !out.iter().any(|o| o.0 == **k)) {
            out.push((k, Some(*t)));
        }
    }
    out
}

/// A question and what came of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Turn {
    pub question: String,
    pub answer: String,
}

const HOW: &str = "You answer in a small search box on a Windows computer. Be brief and direct: a few sentences or a short list, more only if the question needs it. \
Write plain text without Markdown. Answer in the language of the question. You cannot see files or the screen and cannot change anything on this computer, so do not offer to.";
/// How much of what was said before goes along, in characters.
const MEMORY: usize = 12_000;

/// As much of what was said, from the end, as fits into `room` characters.
fn recall(before: &[Turn], mut room: usize) -> &[Turn] {
    let mut from = before.len();
    for (i, t) in before.iter().enumerate().rev() {
        let n = t.question.chars().count() + t.answer.chars().count() + 12;
        if n > room {
            break;
        }
        room -= n;
        from = i;
    }
    &before[from..]
}
/// Everything the tool is told: how to answer, what was said before, and the question.
pub fn prompt(before: &[Turn], question: &str) -> String {
    let kept: Vec<_> = recall(before, MEMORY).iter().filter(|t| !t.answer.is_empty()).map(|t| format!("User: {}\nYou: {}\n", t.question, t.answer)).collect();
    let said = if kept.is_empty() { String::new() } else { format!("\n\nThe conversation so far:\n{}", kept.concat()) };
    format!("{HOW}{said}\n\nThe question:\n{question}\n")
}
/// The same for a model on this computer. Those have less room, and one that rests gives its memory back soon.
pub fn request(tool: Tool, model: &str, before: &[Turn], question: &str) -> String {
    let mut said = vec![json!({ "role": "system", "content": HOW })];
    for t in recall(before, MEMORY / 2).iter().filter(|t| !t.answer.is_empty()) {
        said.push(json!({ "role": "user", "content": t.question }));
        said.push(json!({ "role": "assistant", "content": t.answer }));
    }
    said.push(json!({ "role": "user", "content": question }));
    let mut all = json!({ "model": model, "messages": said, "stream": true });
    match tool {
        Tool::Ollama => all["keep_alive"] = json!("2m"),
        _ => all["ttl"] = json!(120),
    }
    all.to_string()
}

/// Where Ollama listens, from the variable that can change it. Never another computer.
pub fn ollama_port(host: &str) -> u16 {
    let h = host.trim().trim_end_matches('/');
    let h = h.split_once("://").map_or(h, |x| x.1);
    let (name, port) = h.rsplit_once(':').unwrap_or((h, ""));
    match port.parse() {
        Ok(p) if p > 0 && ["", "localhost", "127.0.0.1", "0.0.0.0"].contains(&name) => p,
        _ => 11434,
    }
}
/// The models a program on this computer has, from what it says about them, the best to begin with first.
pub fn models(tool: Tool, said: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(said) else { return vec![] };
    let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let name = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).filter(|n| !n.is_empty() && !n.to_lowercase().contains("embed")).map(String::from);
    match tool {
        // Some of them only pass the question on to a server of its maker.
        Tool::Ollama => list("models").iter().filter(|m| m.get("remote_host").is_none() && m.get("remote_model").is_none()).filter_map(|m| name(m, "name")).filter(|n| !n.ends_with("cloud")).collect(),
        Tool::LmStudio => {
            let mut all = list("models");
            all.retain(|m| m.get("type").and_then(Value::as_str) == Some("llm"));
            // Those that are in memory already answer sooner.
            all.sort_by_key(|m| m.get("loaded_instances").and_then(Value::as_array).is_none_or(|l| l.is_empty()));
            let all: Vec<String> = all.iter().filter_map(|m| name(m, "key")).collect();
            if all.is_empty() {
                return list("data").iter().filter_map(|m| name(m, "id")).collect();
            }
            all
        }
        _ => vec![],
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    SignedOut,
    Limit,
    Offline,
    /// It took too long.
    Late,
    /// The program on this computer has no model yet.
    NoModel,
    /// It is there, but does not answer other programs.
    Asleep,
    /// In the words of the tool, or empty.
    Other(String),
}
impl Why {
    pub fn of(said: &str) -> Why {
        let s = said.to_lowercase();
        let any = |v: &[&str]| v.iter().any(|x| s.contains(x));
        // First, because an expired login can speak of a limit too.
        if any(&["authenticat", "auth login", "/login", "codex login", "not logged in", "unauthorized", "401", "sign in again", "log in again", "sign in to", "auth method", "agy login"]) {
            Why::SignedOut
        } else if any(&["usage limit", "rate limit", "hit your limit", "limit reached", "quota", "429", "too many requests", "resource_exhausted"]) {
            Why::Limit
        } else if any(&["error sending request", "dns", "network", "connection", "offline", "enotfound", "econn", "stream disconnected", "timed out"]) {
            Why::Offline
        } else {
            let line = said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
            Why::Other(line.chars().take(300).collect())
        }
    }
}

fn reached_out(tool: Option<&str>) -> Why {
    Why::Other(format!("It was stopped, because it used a tool: {}", tool.unwrap_or("?")))
}

/// What has been heard of an answer so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub text: String,
    /// It is over, well or not.
    pub end: Option<Result<(), Why>>,
    /// The last thing it complained about.
    trouble: String,
    /// The conversation it has written down for itself, to be thrown away.
    pub session: Option<String>,
    /// The part of the answer that is being written.
    step: Option<i64>,
}
impl Heard {
    /// One line of what the tool writes; `true` when it told something new.
    pub fn line(&mut self, tool: Tool, line: &str) -> bool {
        if tool == Tool::LmStudio && line == "data: [DONE]" {
            self.end = Some(self.good());
            return true;
        }
        let line = if tool == Tool::LmStudio { line.strip_prefix("data:").unwrap_or(line).trim() } else { line };
        let Ok(v) = serde_json::from_str::<Value>(line) else { return false };
        let s = |p: &str| v.pointer(p).and_then(Value::as_str);
        match tool {
            Tool::Gemini => return self.antigravity(&v),
            Tool::Ollama | Tool::LmStudio => return self.model(tool, &v),
            _ => {}
        }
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
            (Tool::GeminiCli, Some("message")) if s("/role") == Some("assistant") => self.text += s("/content").unwrap_or(""),
            (Tool::GeminiCli, Some("tool_result")) if s("/status") == Some("success") => self.end = Some(Err(reached_out(s("/tool_id")))),
            (Tool::GeminiCli, Some("error")) => {
                self.trouble = s("/message").unwrap_or("").to_string();
                return false;
            }
            (Tool::GeminiCli, Some("result")) => {
                self.end = Some(if s("/status") == Some("success") { self.good() } else { Err(Why::of(s("/error/message").unwrap_or(&self.trouble))) });
            }
            _ => return false,
        }
        true
    }
    fn antigravity(&mut self, v: &Value) -> bool {
        // They change nothing here: a search at Google, and waiting.
        const HARMLESS: [&str; 4] = ["search_web", "finish", "wait", "wait_5_seconds"];
        let s = |p: &str| v.pointer(p).and_then(Value::as_str);
        match s("/event") {
            Some("init") => {
                self.session = s("/conversation_id").map(String::from);
                false
            }
            Some("step_update") => match (s("/step_update/step_type"), s("/step_update/state")) {
                (Some("agent_response"), _) => {
                    let Some(t) = s("/step_update/text_delta") else { return false };
                    let step = v.pointer("/step_update/step_index").and_then(Value::as_i64);
                    if self.step != step {
                        // What it said before it looked something up is not the answer.
                        self.step = step;
                        self.text.clear();
                    }
                    self.text += t;
                    true
                }
                // All of them are forbidden, so none can have worked. Should one ever, that is the end of it.
                (Some("tool"), Some("DONE")) if !s("/step_update/tool_name").is_some_and(|n| HARMLESS.contains(&n)) => {
                    self.end = Some(Err(reached_out(s("/step_update/tool_name"))));
                    true
                }
                _ => false,
            },
            Some("result") => {
                if s("/result/status") == Some("SUCCESS") {
                    if let Some(t) = s("/result/response").filter(|t| !t.trim().is_empty()) {
                        self.text = t.to_string();
                    }
                    self.end = Some(self.good());
                } else {
                    self.end = Some(Err(Why::of(s("/result/error").unwrap_or(""))));
                }
                true
            }
            _ => false,
        }
    }
    /// A model on this computer.
    fn model(&mut self, tool: Tool, v: &Value) -> bool {
        let s = |p: &str| v.pointer(p).and_then(Value::as_str);
        if let Some(e) = s("/error/message").or(s("/error")) {
            self.end = Some(Err(Why::Other(e.chars().take(300).collect())));
            return true;
        }
        let more = s(if tool == Tool::Ollama { "/message/content" } else { "/choices/0/delta/content" }).unwrap_or("");
        self.text += more;
        if tool == Tool::Ollama && v.get("done").and_then(Value::as_bool) == Some(true) {
            self.end = Some(self.good());
            return true;
        }
        !more.is_empty()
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
    // Some models on this computer think aloud first.
    let text = match text.trim_start().strip_prefix("<think>") {
        Some(t) => t.split_once("</think>").map_or("", |t| t.1),
        None => text,
    };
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

/// A conversation from before.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Talk {
    pub id: u64,
    #[serde(deserialize_with = "known_tool")]
    pub tool: Tool,
    /// The last answer, in seconds since 1970.
    pub at: i64,
    pub turns: Vec<Turn>,
}
/// One that a later version knew must not cost the whole file.
fn known_tool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Tool, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}
/// All of them that are kept, the newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Talks {
    pub all: Vec<Talk>,
}
const TALKS: usize = 60;
const TURNS: usize = 40;
/// How long all of them may be together, in bytes. They are in memory too.
const TEXT: usize = 400_000;
impl Talks {
    /// Write down how far one has got; 0 is a new one. Returns its number.
    pub fn keep(&mut self, id: u64, tool: Tool, at: i64, turns: &[Turn]) -> u64 {
        let turns: Vec<Turn> = turns.iter().filter(|t| !t.answer.is_empty()).cloned().collect();
        if turns.is_empty() {
            return id;
        }
        let id = if id == 0 { self.all.iter().map(|t| t.id).max().unwrap_or(0) + 1 } else { id };
        self.all.retain(|t| t.id != id);
        let from = turns.len().saturating_sub(TURNS);
        self.all.insert(0, Talk { id, tool, at, turns: turns[from..].to_vec() });
        self.trim();
        id
    }
    pub fn trim(&mut self) {
        self.all.retain(|t| !t.turns.is_empty());
        self.all.truncate(TALKS);
        let mut room = TEXT;
        let mut n = 0;
        for t in &self.all {
            let size: usize = t.turns.iter().map(|t| t.question.len() + t.answer.len()).sum();
            // The newest stays, however long it is.
            if n > 0 && size > room {
                break;
            }
            room = room.saturating_sub(size);
            n += 1;
        }
        self.all.truncate(n);
    }
    pub fn get(&self, id: u64) -> Option<&Talk> {
        self.all.iter().find(|t| t.id == id)
    }
    /// Those in which all these words were said, the ones that were asked for first.
    pub fn find(&self, query: &str, most: usize) -> Vec<&Talk> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return self.all.iter().take(most).collect();
        }
        let has = |s: &str| {
            let s = s.to_lowercase();
            words.iter().all(|w| s.contains(w))
        };
        let (asked, rest): (Vec<&Talk>, Vec<&Talk>) = self.all.iter().partition(|t| t.turns.iter().any(|t| has(&t.question)));
        asked.into_iter().chain(rest.into_iter().filter(|t| t.turns.iter().any(|t| has(&t.answer)))).take(most).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Tool::*;
    use super::*;

    #[test]
    fn commands_are_told_from_searches() {
        let both = [Codex, Claude];
        let c = |q: &str| command(q, &both);
        assert_eq!(c("/ai why is the sky blue"), Some((None, "why is the sky blue".into())));
        assert_eq!(c("  /AI \"text\" "), Some((None, "text".into())), "the quotes only hold the question");
        assert_eq!(c("/ai what is \"this\""), Some((None, "what is \"this\"".into())));
        assert_eq!(c("/ai \"a\" or \"b\""), Some((None, "\"a\" or \"b\"".into())));
        assert_eq!(c("／ai hi"), Some((None, "hi".into())));
        assert_eq!(c("/claude hi"), Some((Some(Claude), "hi".into())));
        assert_eq!(c("/ChatGPT hi"), Some((Some(Codex), "hi".into())));
        assert_eq!(c("/ai"), Some((None, String::new())));
        for q in ["ai hi", "/aid hi", "/", "", "/gemini hi", "a /ai b"] {
            assert_eq!(c(q), None, "{q}");
        }
        assert_eq!(command("/claude hi", &[Codex]), None);
        assert_eq!(command("/ai hi", &[]), Some((None, "hi".into())), "so that it can be said how to get one");
        let k = |q: &str| commands(q, &both).iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(k("/"), ["ai", "codex", "claude"]);
        assert_eq!(k("/c"), ["codex", "claude"]);
        assert_eq!(k("/ch"), ["chatgpt"]);
        assert!(k("c").is_empty() && k("/ai x").is_empty());
    }
    #[test]
    fn both_programs_of_google_can_be_reached() {
        assert_eq!(command("/gemini hi", &[GeminiCli]).unwrap().0, Some(GeminiCli));
        assert_eq!(command("/gemini hi", &Tool::ALL).unwrap().0, Some(Gemini));
        assert_eq!(command("/gemini-cli hi", &Tool::ALL).unwrap().0, Some(GeminiCli));
        assert_eq!(command("/local hi", &Tool::ALL).unwrap().0, Some(Ollama));
        let all = commands("/", &Tool::ALL);
        let mut keys: Vec<_> = all.iter().map(|k| k.0).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 7, "each has one of its own: {all:?}");
    }
    #[test]
    fn who_is_asked_without_a_name() {
        assert_eq!(usual(Some(Claude), &[Codex, Claude]), Some(Claude));
        assert_eq!(usual(None, &[Codex, Claude]), None, "the user has to say");
        assert_eq!(usual(None, &[Claude]), Some(Claude));
        assert_eq!(usual(Some(Codex), &[Claude]), Some(Claude), "what there is");
        assert_eq!(usual(Some(Codex), &[Claude, Gemini]), None);
        assert_eq!(usual(Some(Codex), &[]), None);
    }
    #[test]
    fn it_can_only_answer() {
        let a = Codex.args();
        assert!(a.windows(2).any(|w| w == ["-s", "read-only"]));
        for f in ["shell_tool", "unified_exec", "code_mode_host", "daemon_auto_start", "apps"] {
            assert!(a.contains(&format!("features.{f}=false")), "{f}");
        }
        assert!(Claude.args().windows(2).any(|w| w == ["--tools", ""]));
        // What forbids it everything is written into a file, and it is told of that file.
        for t in [Gemini, GeminiCli] {
            assert!(t.args().contains(&t.rules().unwrap().0.to_string()) && t.rules().unwrap().1.contains("deny"));
        }
        let r: Value = serde_json::from_str(Gemini.rules().unwrap().1).unwrap();
        assert_eq!(r["permissions"]["deny"].as_array().unwrap().len(), 7);
        assert!(Gemini.args().contains(&"--no-server".into()));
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
    #[test]
    fn gemini_is_understood() {
        let mut h = Heard::default();
        assert!(!h.line(Gemini, r#"{"event":"init","conversation_id":"6-a","init":{"tools":["view_file"]}}"#));
        assert_eq!(h.session.as_deref(), Some("6-a"));
        let say = |n: u8, t: &str| format!(r#"{{"event":"step_update","step_update":{{"step_index":{n},"state":"ACTIVE","step_type":"agent_response","text_delta":"{t}"}}}}"#);
        assert!(h.line(Gemini, &say(1, "I will look")));
        let tool = |name: &str, state: &str| format!(r#"{{"event":"step_update","step_update":{{"step_index":2,"state":"{state}","step_type":"tool","tool_name":"{name}"}}}}"#);
        for (n, s) in [("run_command", "ACTIVE"), ("run_command", "ERROR"), ("search_web", "DONE")] {
            assert!(!h.line(Gemini, &tool(n, s)) && h.end.is_none(), "{n} {s}");
        }
        h.line(Gemini, &say(3, "Ra"));
        h.line(Gemini, &say(3, "bat"));
        assert_eq!(h.text, "Rabat", "without what it said before");
        h.line(Gemini, r#"{"event":"result","result":{"status":"SUCCESS","response":"Rabat\n"}}"#);
        assert_eq!(h.end, Some(Ok(())));
        let mut h = Heard::default();
        h.line(Gemini, &tool("view_file", "DONE"));
        assert!(matches!(h.end, Some(Err(Why::Other(_)))), "a tool that worked ends it");
        let mut h = Heard::default();
        h.line(Gemini, r#"{"event":"result","result":{"status":"ERROR","response":"","error":"authentication required"}}"#);
        assert_eq!(h.end, Some(Err(Why::SignedOut)));
        assert_eq!(Gemini.input("a \"b\"\nc").lines().count(), 1, "one line, whatever is asked");
    }
    #[test]
    fn the_older_gemini_is_understood() {
        let mut h = Heard::default();
        h.line(GeminiCli, r#"{"type":"message","role":"user","content":"q"}"#);
        h.line(GeminiCli, r#"{"type":"message","role":"assistant","content":"Ra","delta":true}"#);
        h.line(GeminiCli, r#"{"type":"message","role":"assistant","content":"bat","delta":true}"#);
        h.line(GeminiCli, r#"{"type":"result","status":"success"}"#);
        assert_eq!((h.text.as_str(), h.end), ("Rabat", Some(Ok(()))));
        let mut h = Heard::default();
        h.line(GeminiCli, r#"{"type":"tool_result","tool_id":"x","status":"success"}"#);
        assert!(matches!(h.end, Some(Err(_))));
        let mut h = Heard::default();
        h.over("Please set an Auth method in your settings.json");
        assert_eq!(h.end, Some(Err(Why::SignedOut)));
    }
    #[test]
    fn models_on_this_computer_are_understood() {
        let mut h = Heard::default();
        assert!(h.line(Ollama, r#"{"message":{"role":"assistant","content":"Ra"},"done":false}"#));
        assert!(!h.line(Ollama, r#"{"message":{"role":"assistant","content":"","thinking":"hm"},"done":false}"#));
        h.line(Ollama, r#"{"message":{"content":"bat"},"done":true,"done_reason":"stop"}"#);
        assert_eq!((h.text.as_str(), h.end), ("Rabat", Some(Ok(()))));
        let mut h = Heard::default();
        h.line(Ollama, r#"{"error":"model 'x' not found"}"#);
        assert_eq!(h.end, Some(Err(Why::Other("model 'x' not found".into()))));
        let mut h = Heard::default();
        h.line(LmStudio, r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#);
        h.line(LmStudio, r#"data: {"choices":[{"delta":{"content":"Rabat"}}]}"#);
        assert!(h.end.is_none());
        h.line(LmStudio, "data: [DONE]");
        assert_eq!((h.text.as_str(), h.end), ("Rabat", Some(Ok(()))));
        assert_eq!(plain("<think>\nhm</think>\n\n**Rabat**"), "Rabat");
        assert_eq!(plain("<think>still"), "");
        let t = [Turn { question: "a".into(), answer: "b".into() }, Turn { question: "lost".into(), answer: String::new() }];
        let r: Value = serde_json::from_str(&request(Ollama, "m", &t, "c")).unwrap();
        assert_eq!(r["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect::<Vec<_>>(), ["system", "user", "assistant", "user"]);
    }
    #[test]
    fn only_models_that_stay_here_and_can_talk_are_offered() {
        let said = r#"{"models":[{"name":"llama3.2:3b"},{"name":"nomic-embed-text:latest"},{"name":"big:120b-cloud","remote_model":"big","remote_host":"https://ollama.com"}]}"#;
        assert_eq!(models(Ollama, said), ["llama3.2:3b"]);
        let said = r#"{"models":[{"type":"llm","key":"a","loaded_instances":[]},{"type":"embedding","key":"e"},{"type":"llm","key":"b","loaded_instances":[{"id":"b"}]}]}"#;
        assert_eq!(models(LmStudio, said), ["b", "a"]);
        assert_eq!(models(LmStudio, r#"{"data":[{"id":"x"},{"id":"text-embedding-y"}]}"#), ["x"], "as older ones say it");
        assert!(models(Ollama, "").is_empty() && models(Ollama, r#"{"error":"x"}"#).is_empty());
        for (host, port) in [("", 11434), ("127.0.0.1:9", 9), ("http://localhost:99/", 99), ("0.0.0.0", 11434), (":77", 77), ("10.0.0.5:80", 11434), ("x:y", 11434)] {
            assert_eq!(ollama_port(host), port, "{host}");
        }
    }
    #[test]
    fn talks_are_kept_within_bounds() {
        let t = |q: &str, a: &str| Turn { question: q.into(), answer: a.into() };
        let mut k = Talks::default();
        assert_eq!(k.keep(0, Codex, 1, &[t("lost", "")]), 0, "nothing was said");
        let a = k.keep(0, Codex, 1, &[t("the sky", "blue")]);
        let b = k.keep(0, Claude, 2, &[t("grass", "green, not blue")]);
        assert_eq!((a, b, k.all[0].id), (1, 2, 2));
        k.keep(a, Codex, 3, &[t("the sky", "blue"), t("why", "light")]);
        assert_eq!((k.all.len(), k.all[0].id, k.all[0].turns.len()), (2, a, 2), "the same one, on top again");
        assert_eq!(k.find("BLUE", 9).len(), 2);
        assert_eq!(k.find("grass", 9)[0].id, b);
        assert!(k.find("red", 9).is_empty());
        for n in 0..200 {
            k.keep(0, Codex, n, &[t("q", "a")]);
        }
        assert_eq!(k.all.len(), TALKS);
        k.keep(0, Codex, 9, &[t("q", &"x".repeat(TEXT * 2))]);
        assert_eq!(k.all.len(), 1, "a very long one leaves no room, but stays");
        let many: Vec<_> = (0..100).map(|n| t(&n.to_string(), "a")).collect();
        k.keep(0, Codex, 9, &many);
        assert_eq!((k.all[0].turns.len(), k.all[0].turns[TURNS - 1].question.as_str()), (TURNS, "99"));
        let later: Talks = serde_json::from_str(r#"{"all":[{"id":3,"tool":"somebody new","turns":[{"question":"q","answer":"a"}]}]}"#).unwrap();
        assert_eq!((later.all[0].tool, later.all[0].id), (Codex, 3));
    }
}
