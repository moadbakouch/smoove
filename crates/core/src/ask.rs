//! `/ai` in the search: which tool is asked, what it is told, and what it answers.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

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
    /// The app of its maker with a window, which cannot answer here: its name, and how its folder begins in the place
    /// where Windows keeps the data of apps from its store.
    pub fn apps(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Tool::Codex => &[("Codex", "OpenAI.Codex_"), ("ChatGPT", "OpenAI.ChatGPT-Desktop_")],
            Tool::Claude => &[("Claude", "Claude_")],
            _ => &[],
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
    /// True when the CLI supports a persistent streaming stdin/stdout warm session (`Claude` and `Antigravity`).
    pub fn supports_warm(self) -> bool {
        matches!(self, Tool::Claude | Tool::Gemini)
    }
    /// Arguments for a persistent warm session that reads newline-delimited JSON turns from stdin.
    pub fn warm_args(self, model: Option<&str>) -> Vec<String> {
        let mut v: Vec<String> = match self {
            Tool::Claude => vec![
                "--input-format",
                "stream-json",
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
            ],
            Tool::Gemini => {
                vec!["--no-server", "--disable-slash-commands", "--input-format", "stream-json", "--output-format", "stream-json", "--settings", "antigravity.json", "--print-timeout", "140s"]
            }
            _ => return self.args(model),
        }
        .into_iter()
        .map(String::from)
        .collect();
        if let Some(m) = model {
            v.extend(["--model".into(), m.into()]);
        }
        v
    }
    /// Format one user turn for a persistent warm session.
    pub fn warm_input(self, prompt: &str) -> String {
        match self {
            Tool::Claude => format!("{}\n", json!({ "type": "user", "message": { "role": "user", "content": prompt } })),
            Tool::Gemini => self.input(prompt),
            _ => self.input(prompt),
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
    /// passes over. Without a `model` it takes its own.
    pub fn args(self, model: Option<&str>) -> Vec<String> {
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
            v.extend(["-c", "check_for_update_on_startup=false", "-c", "web_search=cached", "-c", "model_reasoning_effort=low", "-"].map(String::from));
        }
        if let Some(m) = model {
            // Behind the word that says what is to be done.
            let at = usize::from(self == Tool::Codex);
            v.splice(at..at, ["--model".to_string(), m.to_string()]);
        }
        v
    }
    /// The model of its maker that answers soonest. `kept`: what the tool has written down about the models it may use.
    pub fn quick(self, kept: &str) -> Option<String> {
        match self {
            Tool::Codex => {
                let v: Value = serde_json::from_str(kept).unwrap_or_default();
                let s = |m: &Value, k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let mut all: Vec<&Value> = v.get("models").and_then(Value::as_array).into_iter().flatten().filter(|m| s(m, "visibility") == "list").collect();
                all.sort_by_key(|m| m.get("priority").and_then(Value::as_i64).unwrap_or(i64::MAX));
                let found = ["luna", "mini", "nano"].iter().find_map(|w| all.iter().map(|m| s(m, "slug")).find(|n| n.split('-').any(|p| p == *w) && is_model(n)));
                Some(found.unwrap_or_else(|| "gpt-6-luna".into()))
            }
            // These names always mean the newest one of their kind.
            Tool::Claude => Some("haiku".into()),
            Tool::GeminiCli => Some("flash-lite".into()),
            Tool::Gemini => Some("gemini-helium-low".into()),
            Tool::Ollama | Tool::LmStudio => None,
        }
    }
    /// The one that was chosen last in the tool itself, for those that are asked without their settings. The others look it up
    /// themselves.
    pub fn own_model(self, settings: &str) -> Option<String> {
        let m = match self {
            Tool::Codex => settings.parse::<toml::Table>().ok()?.get("model")?.as_str()?.to_string(),
            Tool::Claude => serde_json::from_str::<Value>(settings).ok()?.get("model")?.as_str()?.to_string(),
            _ => return None,
        };
        Some(m).filter(|m| is_model(m))
    }
    /// Which tool a program is, by the name of its file. The apps with a window of Ollama and LM Studio count too.
    pub fn of_file(name: &str) -> Option<Tool> {
        let n = name.to_lowercase();
        let n = n.strip_suffix(".exe").or(n.strip_suffix(".cmd")).or(n.strip_suffix(".bat"))?;
        match n {
            "ollama app" => Some(Tool::Ollama),
            "lm studio" => Some(Tool::LmStudio),
            _ => Tool::ALL.into_iter().find(|t| t.program() == n),
        }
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
    /// A hidden PowerShell script that installs the official CLI silently and emits `@@SMOOVE:<pct>:<msg>`
    /// progress lines for the in-app installer UI. Returns `None` for desktop-only local model apps or legacy `GeminiCli`.
    pub fn install_ps(self) -> Option<&'static str> {
        match self {
            Tool::Claude => Some(concat!(
                "try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; ",
                "$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'Stop'; $env:CI = '1'; ",
                "Write-Output '@@SMOOVE:15:Downloading Claude Code installer...'; ",
                "$s = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 'https://claude.ai/install.ps1').Content; ",
                "if ($s -is [byte[]]) { $s = [Text.Encoding]::UTF8.GetString($s) }; ",
                "Write-Output '@@SMOOVE:30:Running Claude Code installer...'; ",
                "$ErrorActionPreference = 'Continue'; & ([ScriptBlock]::Create($s)); ",
                "Write-Output '@@SMOOVE:85:Verifying installation...'; ",
                "$p = [Environment]::ExpandEnvironmentVariables(([Environment]::GetEnvironmentVariable('Path','Machine')) + ';' + ([Environment]::GetEnvironmentVariable('Path','User'))); ",
                "$env:Path = $p + ';' + \"$env:USERPROFILE\\.local\\bin\"; ",
                "if (-not (Get-Command claude -ErrorAction SilentlyContinue)) { throw 'Claude Code installed, but claude.exe was not found in PATH.' }; ",
                "Write-Output '@@SMOOVE:100:Installed' } catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"
            )),
            Tool::Codex => Some(concat!(
                "try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; ",
                "$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'Continue'; $env:CI = '1'; ",
                "Write-Output '@@SMOOVE:15:Preparing OpenAI Codex CLI...'; ",
                "$ok = $false; ",
                "if (Get-Command npm -ErrorAction SilentlyContinue) { ",
                "$env:NPM_CONFIG_PREFIX = \"$env:APPDATA\\npm\"; New-Item -ItemType Directory -Force -Path $env:NPM_CONFIG_PREFIX | Out-Null; ",
                "Write-Output '@@SMOOVE:35:Installing via npm (user scope)...'; npm install -g @openai/codex --no-fund --no-audit --loglevel=error; ",
                "if ($LASTEXITCODE -eq 0) { $ok = $true } }; ",
                "if (-not $ok -and (Get-Command winget -ErrorAction SilentlyContinue)) { ",
                "Write-Output '@@SMOOVE:45:Installing via winget (user scope)...'; winget install -e --id OpenAI.Codex --scope user --accept-package-agreements --accept-source-agreements --disable-interactivity; ",
                "if ($LASTEXITCODE -eq 0) { $ok = $true } }; ",
                "if (-not $ok) { ",
                "Write-Output '@@SMOOVE:55:Downloading official Codex installer...'; ",
                "$ErrorActionPreference = 'Stop'; $s = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 'https://chatgpt.com/codex/install.ps1').Content; ",
                "if ($s -is [byte[]]) { $s = [Text.Encoding]::UTF8.GetString($s) }; ",
                "$ErrorActionPreference = 'Continue'; & ([ScriptBlock]::Create($s)) }; ",
                "Write-Output '@@SMOOVE:85:Verifying installation...'; ",
                "$p = [Environment]::ExpandEnvironmentVariables(([Environment]::GetEnvironmentVariable('Path','Machine')) + ';' + ([Environment]::GetEnvironmentVariable('Path','User'))); ",
                "$env:Path = $p + ';' + \"$env:APPDATA\\npm;$env:LOCALAPPDATA\\Microsoft\\WinGet\\Links;$env:LOCALAPPDATA\\Programs\\OpenAI\\Codex\\bin;$env:USERPROFILE\\.local\\bin\"; ",
                "if (-not (Get-Command codex -ErrorAction SilentlyContinue)) { throw 'Codex CLI installed, but codex was not found in PATH.' }; ",
                "Write-Output '@@SMOOVE:100:Installed' } catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"
            )),
            Tool::Gemini => Some(concat!(
                "try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; ",
                "$ProgressPreference = 'SilentlyContinue'; $ErrorActionPreference = 'Stop'; $env:CI = '1'; ",
                "Write-Output '@@SMOOVE:15:Downloading Antigravity CLI installer...'; ",
                "$s = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 60 'https://antigravity.google/cli/install.ps1').Content; ",
                "if ($s -is [byte[]]) { $s = [Text.Encoding]::UTF8.GetString($s) }; ",
                "Write-Output '@@SMOOVE:30:Running Antigravity CLI installer...'; ",
                "$ErrorActionPreference = 'Continue'; & ([ScriptBlock]::Create($s)); ",
                "Write-Output '@@SMOOVE:85:Verifying installation...'; ",
                "$p = [Environment]::ExpandEnvironmentVariables(([Environment]::GetEnvironmentVariable('Path','Machine')) + ';' + ([Environment]::GetEnvironmentVariable('Path','User'))); ",
                "$env:Path = $p + ';' + \"$env:LOCALAPPDATA\\agy\\bin\"; ",
                "if (-not (Get-Command agy -ErrorAction SilentlyContinue)) { throw 'Antigravity CLI installed, but agy.exe was not found in PATH.' }; ",
                "Write-Output '@@SMOOVE:100:Installed' } catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"
            )),
            Tool::GeminiCli | Tool::Ollama | Tool::LmStudio => None,
        }
    }
}

/// Live progress phase of an in-app CLI install or browser OAuth login.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupPhase {
    Downloading,
    Installing,
    Verifying,
    OpeningBrowser,
    WaitingSignIn,
    Done,
    Failed(String),
}

impl SetupPhase {
    pub fn busy(&self) -> bool {
        !matches!(self, Self::Done | Self::Failed(_))
    }
}

/// Parse an `@@SMOOVE:<pct>:<message>` line emitted by our hidden install scripts.
pub fn parse_install_progress(line: &str) -> Option<(SetupPhase, u8, String)> {
    let rest = line.trim().strip_prefix("@@SMOOVE:")?;
    let (pct_s, msg) = rest.split_once(':')?;
    let pct: u8 = pct_s.trim().parse().ok()?;
    let pct = pct.min(100);
    let msg = msg.trim().to_string();
    let phase = if pct >= 100 {
        SetupPhase::OpeningBrowser
    } else if pct >= 80 {
        SetupPhase::Verifying
    } else if pct >= 35 {
        SetupPhase::Installing
    } else {
        SetupPhase::Downloading
    };
    Some((phase, pct, msg))
}

/// Extract the first `https://` OAuth/login URL from a line of CLI output, stripping ANSI escapes and trailing punctuation.
pub fn extract_login_url(line: &str) -> Option<String> {
    let clean = strip_ansi(line);
    let mut rest = clean.as_str();
    let mut fallback: Option<String> = None;
    while let Some(start) = rest.find("https://") {
        let raw = &rest[start..];
        let end = raw.find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | ')' | ']' | '}' | '`')).unwrap_or(raw.len());
        let url = raw[..end].trim_end_matches(['.', ',', ';', ':']);
        if url.len() >= 16 && !url.ends_with("/install.ps1") {
            let low = url.to_ascii_lowercase();
            if low.contains("oauth")
                || low.contains("login")
                || low.contains("auth")
                || low.contains("device")
                || low.contains("signin")
                || low.contains("sign-in")
                || low.contains("accounts.google.com")
                || low.contains("authorize")
            {
                return Some(url.to_string());
            }
            if fallback.is_none() {
                fallback = Some(url.to_string());
            }
        }
        rest = &raw[end..];
    }
    fallback
}

/// Extract a one-time device login code (e.g. `ABCD-1234` or `WXYZ-9876`) from a line of CLI output.
pub fn extract_device_code(line: &str) -> Option<String> {
    let clean = strip_ansi(line);
    let low = clean.to_ascii_lowercase();
    if !low.contains("code") && !low.contains("enter") && !low.contains("device") {
        return None;
    }
    for tok in clean.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ':' | ',' | '.' | '(' | ')' | '[' | ']' | '`')) {
        if let Some((a, b)) = tok.split_once('-') {
            if (3..=5).contains(&a.len())
                && (3..=5).contains(&b.len())
                && a.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && b.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && tok.chars().any(|c| c.is_ascii_uppercase())
            {
                return Some(tok.to_string());
            }
        }
    }
    None
}

/// Strip ANSI CSI (`ESC [ ...`) and OSC (`ESC ] ... BEL` / `ESC \`) escape sequences so URL/code parsing never breaks.
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            match chars.peek() {
                Some(&'[') => {
                    chars.next();
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(&']') => {
                    chars.next();
                    let mut prev_esc = false;
                    for next in chars.by_ref() {
                        if next == '\x07' || (prev_esc && next == '\\') {
                            break;
                        }
                        prev_esc = next == '\x1b';
                    }
                }
                _ => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A name that can be handed to a program: nothing it could take for an option or a command.
fn is_model(m: &str) -> bool {
    m.len() < 100 && m.starts_with(|c: char| c.is_ascii_alphanumeric()) && m.chars().all(|c| c.is_ascii_alphanumeric() || "-._:/[]".contains(c))
}

/// What the programs on this computer have to offer.
pub type Models = BTreeMap<Tool, Vec<String>>;

/// Somebody who can answer: a tool, or one model of a program on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Who {
    pub tool: Tool,
    /// Empty: whichever the program has.
    pub model: String,
}
impl From<Tool> for Who {
    fn from(tool: Tool) -> Who {
        Who { tool, model: String::new() }
    }
}
impl Who {
    pub fn of(tool: Tool, model: &str) -> Who {
        Who { tool, model: model.into() }
    }
    /// What the user calls it: a model by its own name, without where it came from.
    pub fn name(&self) -> &str {
        if self.model.is_empty() {
            self.tool.name()
        } else {
            short(&self.model)
        }
    }
}
/// The name of a model without its folder and without what only says that it is the usual one.
fn short(model: &str) -> &str {
    let m = model.strip_suffix(":latest").unwrap_or(model);
    m.rsplit('/').next().filter(|m| !m.is_empty()).unwrap_or(model)
}
/// The way it can be typed as a command.
fn slug(name: &str) -> String {
    name.to_lowercase().chars().map(|c| if c == ':' || c == '/' || c.is_whitespace() { '-' } else { c }).collect()
}

/// Everybody who can answer here: the tools, and in place of a program on this computer each of its models, as soon as
/// they are known.
pub fn answerers(have: &[Tool], models: &Models) -> Vec<Who> {
    let mut out = vec![];
    for t in have {
        match models.get(t).filter(|m| t.local() && !m.is_empty()) {
            Some(all) => out.extend(all.iter().map(|m| Who::of(*t, m))),
            None => out.push((*t).into()),
        }
    }
    out
}
/// Each model with its command. The names of the tools are taken, and two models never share one.
pub fn model_keys(have: &[Tool], models: &Models) -> Vec<(String, Who)> {
    let all: Vec<Who> = answerers(have, models).into_iter().filter(|w| !w.model.is_empty()).collect();
    // From the shortest to the one that says everything.
    let ways = |w: &Who| {
        let whole = slug(w.model.strip_suffix(":latest").unwrap_or(&w.model));
        let base = slug(w.name());
        let tool = w.tool.program();
        [base.clone(), whole.clone(), format!("{base}-{tool}"), format!("{whole}-{tool}")]
    };
    let mut out: Vec<(String, Who)> = vec![];
    for (i, w) in all.iter().enumerate() {
        let free = |k: &String| {
            k != "ai" && !Tool::ALL.iter().any(|t| t.keys().contains(&k.as_str())) && !out.iter().any(|o| o.0 == *k) && !all.iter().enumerate().any(|(j, o)| j != i && slug(o.name()) == *k)
        };
        let ways = ways(w);
        let key = ways.iter().find(|k| free(k)).cloned().or_else(|| (2..).map(|n| format!("{}-{n}", ways[3])).find(|k| free(k)));
        out.extend(key.map(|k| (k, w.clone())));
    }
    out
}

/// Who is asked when nobody is named: the one that was chosen, or the only one there is. With several and none chosen
/// the user has to say.
pub fn usual(chosen: Option<Tool>, have: &[Tool]) -> Option<Tool> {
    chosen.filter(|t| have.contains(t)).or(if let [one] = have { Some(*one) } else { None })
}

/// Who a command names.
#[derive(Clone, Debug, PartialEq)]
pub enum Named {
    /// Nobody: the usual one.
    Usual,
    One(Who),
    /// It is the beginning of several, with their whole commands. The user says which.
    Several(Vec<(String, Who)>),
}

/// What is written behind the slash, and the question behind it.
fn split(query: &str) -> Option<(String, &str)> {
    let q = query.trim_start();
    // Some keyboards write a wide slash.
    let q = q.strip_prefix(['/', '／'])?;
    let (key, rest) = q.split_once(char::is_whitespace).unwrap_or((q, ""));
    Some((slug(key), rest.trim()))
}
/// `/ai why is the sky blue`, `/codex …`, `/gemma4 …` and so on. The question is empty until there is one, and without a
/// name it goes to the usual one. `None` for everything else, and for somebody who is not on this computer. The
/// beginning of a model's name is enough once a question follows.
pub fn command(query: &str, have: &[Tool], models: &Models) -> Option<(Named, String)> {
    let (key, rest) = split(query)?;
    let bare = [('"', '"'), ('“', '”'), ('„', '”')].iter().find_map(|(a, b)| rest.strip_prefix(*a)?.strip_suffix(*b)).filter(|r| !r.contains('"'));
    let who = if key == "ai" {
        Named::Usual
    } else if let Some(t) = have.iter().find(|t| t.keys().contains(&key.as_str())) {
        Named::One((*t).into())
    } else {
        let all = model_keys(have, models);
        if let Some((_, w)) = all.iter().find(|(k, _)| *k == key) {
            Named::One(w.clone())
        } else {
            let fit = |all: Vec<(String, Who)>| all.into_iter().filter(|(k, _)| k.starts_with(&key)).collect::<Vec<_>>();
            let fitting = fit(all);
            if key.is_empty() || rest.is_empty() || fitting.is_empty() {
                return None;
            }
            // It may have been meant for one of the tools as well.
            let mut v: Vec<(String, Who)> = have.iter().filter_map(|t| Some((t.keys().iter().find(|k| k.starts_with(&key))?.to_string(), Who::from(*t)))).collect();
            v.extend(fitting);
            if v.len() == 1 {
                Named::One(v.remove(0).1)
            } else {
                Named::Several(v)
            }
        }
    };
    Some((who, bare.unwrap_or(rest).trim().to_string()))
}
/// The commands that begin like this, for as long as only the command is being typed.
pub fn commands(query: &str, have: &[Tool], models: &Models) -> Vec<(String, Option<Who>)> {
    let Some(q) = query.trim_start().strip_prefix(['/', '／']).filter(|q| !q.contains(char::is_whitespace)) else { return vec![] };
    let q = slug(q);
    let mut out: Vec<(String, Option<Who>)> = vec![];
    if "ai".starts_with(&q) {
        out.push(("ai".into(), None));
    }
    for t in have {
        if let Some(k) = t.keys().iter().find(|k| k.starts_with(&q) && !out.iter().any(|o| o.0 == **k)) {
            out.push((k.to_string(), Some((*t).into())));
        }
    }
    out.extend(model_keys(have, models).into_iter().filter(|(k, _)| k.starts_with(&q)).map(|(k, w)| (k, Some(w))));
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
/// Metadata reported by Ollama (`/api/tags`) or LM Studio (`/api/v1/models`) for any installed local model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelMeta {
    pub name: String,
    /// On-disk weight size in bytes (0 if omitted by the server).
    pub size_bytes: u64,
    pub param_size: String,
    pub quant: String,
    /// True if LM Studio reported active `loaded_instances`.
    pub loaded: bool,
    /// Active LM Studio instance IDs (used to unload via `POST /api/v1/models/unload`).
    pub loaded_instances: Vec<String>,
}

/// Live measured memory of a currently loaded Ollama model (from `/api/ps`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveModelUsage {
    pub name: String,
    /// Total resident memory in bytes (VRAM + RAM).
    pub size_bytes: u64,
    /// Resident GPU VRAM in bytes.
    pub vram_bytes: u64,
}

/// Where a local model's idle memory footprint lives on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdlePlacement {
    Vram,
    Split,
    Ram,
}

/// Dynamic idle resource estimate (or exact live measurement when warm) for ANY local model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdleEstimate {
    pub min_bytes: u64,
    pub max_bytes: u64,
    pub placement: IdlePlacement,
    /// Populated with exact live `/api/ps` VRAM + RAM when the model is currently loaded.
    pub exact_vram: Option<u64>,
    pub exact_ram: Option<u64>,
    pub warm: bool,
}

/// The same for a model on this computer. Respects `idle` (`LocalIdle`) so the user can keep models warm for fast replies.
pub fn request(tool: Tool, model: &str, before: &[Turn], question: &str, idle: crate::config::LocalIdle) -> String {
    let mut said = vec![json!({ "role": "system", "content": HOW })];
    for t in recall(before, MEMORY / 2).iter().filter(|t| !t.answer.is_empty()) {
        said.push(json!({ "role": "user", "content": t.question }));
        said.push(json!({ "role": "assistant", "content": t.answer }));
    }
    said.push(json!({ "role": "user", "content": question }));
    let mut all = json!({ "model": model, "messages": said, "stream": true });
    match tool {
        Tool::Ollama => {
            all["keep_alive"] = idle.ollama_keep_alive();
            // Many models think at length first, and nobody sees that: a short question took a minute. Those that cannot think do not mind.
            all["think"] = json!(false);
        }
        _ => {
            if let Some(ttl) = idle.lm_studio_ttl() {
                all["ttl"] = json!(ttl);
            }
        }
    }
    all.to_string()
}

/// Request body telling Ollama to immediately unload `model` from VRAM/RAM (`keep_alive: 0`).
pub fn unload_request(model: &str) -> String {
    json!({ "model": model, "messages": [], "keep_alive": 0, "stream": false }).to_string()
}

/// Request body updating `keep_alive` on an Ollama model (or pre-warming it into VRAM) without generating tokens.
pub fn keep_alive_request(model: &str, idle: crate::config::LocalIdle) -> String {
    json!({ "model": model, "prompt": "", "keep_alive": idle.ollama_keep_alive(), "stream": false }).to_string()
}

/// Request body telling LM Studio (`/api/v1/models/unload`) to immediately unload a loaded model instance.
pub fn lm_studio_unload_request(instance_id: &str) -> String {
    json!({ "instance_id": instance_id }).to_string()
}

/// Parse rich model metadata (`name`, on-disk `size_bytes`, parameter size, quant, loaded flag)
/// from Ollama `/api/tags` or LM Studio `/api/v1/models`.
pub fn parse_model_meta(tool: Tool, said: &str) -> Vec<ModelMeta> {
    let Ok(v) = serde_json::from_str::<Value>(said) else { return vec![] };
    let list = |k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let s = |m: &Value, p: &str| m.pointer(p).and_then(Value::as_str).unwrap_or("").to_string();
    let u = |m: &Value, p: &str| m.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    match tool {
        Tool::Ollama => list("models")
            .into_iter()
            .filter(|m| m.get("remote_host").is_none() && m.get("remote_model").is_none())
            .filter_map(|m| {
                let name = m.get("name").and_then(Value::as_str)?.to_string();
                if name.is_empty() || name.to_lowercase().contains("embed") || name.ends_with("cloud") {
                    return None;
                }
                Some(ModelMeta { name, size_bytes: u(&m, "/size"), param_size: s(&m, "/details/parameter_size"), quant: s(&m, "/details/quantization_level"), loaded: false, loaded_instances: vec![] })
            })
            .collect(),
        Tool::LmStudio => {
            let mut out: Vec<ModelMeta> = list("models")
                .into_iter()
                .filter(|m| matches!(m.get("type").and_then(Value::as_str), Some("llm" | "vlm")))
                .filter_map(|m| {
                    let name = m.get("key").and_then(Value::as_str)?.to_string();
                    if name.is_empty() || name.to_lowercase().contains("embed") {
                        return None;
                    }
                    let size_bytes = u(&m, "/size_bytes").max(u(&m, "/size"));
                    let loaded_instances: Vec<String> = m
                        .get("loaded_instances")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|inst| inst.as_str().or_else(|| inst.get("id").or_else(|| inst.get("instance_id")).and_then(Value::as_str)).filter(|s| !s.is_empty()).map(String::from))
                                .collect()
                        })
                        .unwrap_or_default();
                    let loaded = !loaded_instances.is_empty() || m.get("loaded_instances").and_then(Value::as_array).is_some_and(|l| !l.is_empty());
                    Some(ModelMeta { name, size_bytes, param_size: s(&m, "/params_string"), quant: s(&m, "/quantization/name"), loaded, loaded_instances })
                })
                .collect();
            if out.is_empty() {
                out = list("data")
                    .into_iter()
                    .filter_map(|m| {
                        let name = m.get("id").and_then(Value::as_str)?.to_string();
                        if name.is_empty() || name.to_lowercase().contains("embed") {
                            return None;
                        }
                        Some(ModelMeta { name, size_bytes: u(&m, "/size_bytes"), param_size: String::new(), quant: String::new(), loaded: false, loaded_instances: vec![] })
                    })
                    .collect();
            }
            out
        }
        _ => vec![],
    }
}

/// Parse Ollama's live `/api/ps` response for exact resident VRAM and RAM of currently loaded models.
pub fn parse_ollama_ps(said: &str) -> Vec<LiveModelUsage> {
    let Ok(v) = serde_json::from_str::<Value>(said) else { return vec![] };
    v.get("models")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let name = m.get("name").or_else(|| m.get("model")).and_then(Value::as_str)?.to_string();
                    let size_bytes = m.get("size").and_then(Value::as_u64).unwrap_or(0);
                    let vram_bytes = m.get("size_vram").and_then(Value::as_u64).unwrap_or(0);
                    (!name.is_empty() && size_bytes > 0).then_some(LiveModelUsage { name, size_bytes, vram_bytes })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Fallback dynamic weight-size estimator from any model name/tag (e.g. `qwen3:8b`, `llama3.2:3b-q8_0`,
/// `deepseek-r1:14b`, `gemma-2-27b-it-Q4_K_M`, `phi-3.5-mini-3.8b`) when `size_bytes` is unavailable.
pub fn estimate_bytes_from_name(model_name: &str, param_hint: &str, quant_hint: &str) -> Option<u64> {
    let lower = format!("{} {}", model_name, param_hint).to_ascii_lowercase();
    let quant_src = format!("{} {}", model_name, quant_hint).to_ascii_lowercase();
    // Extract `<number>b` or MoE `<n>x<m>b` token (e.g., `8b`, `3.8b`, `0.5b`, `70b`, `e4b`, `8x7b`, `8x22b`).
    let mut params_b: Option<f64> = None;
    for tok in lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '.') {
        let t = tok.trim_start_matches('e');
        if let Some(num) = t.strip_suffix('b') {
            if let Some((n_s, m_s)) = num.split_once('x') {
                if let (Ok(n), Ok(m)) = (n_s.parse::<f64>(), m_s.parse::<f64>()) {
                    let est = n * m * 0.85; // Shared attention/embedding layers reduce raw N*M slightly (e.g. 8x7B ≈ 47B).
                    if (0.5..=2000.0).contains(&est) {
                        params_b = Some(est);
                        break;
                    }
                }
            } else if let Ok(v) = num.parse::<f64>() {
                if (0.1..=1000.0).contains(&v) {
                    params_b = Some(v);
                    break;
                }
            }
        }
    }
    let b = params_b?;
    // Bytes per parameter from quantization hint (defaults to standard 4-bit ~0.60 B/param).
    let bpp = if quant_src.contains("fp16") || quant_src.contains("f16") || quant_src.contains("bf16") {
        2.0
    } else if quant_src.contains("q8") || quant_src.contains("int8") {
        1.08
    } else if quant_src.contains("q6") {
        0.84
    } else if quant_src.contains("q5") {
        0.72
    } else if quant_src.contains("q3") {
        0.48
    } else if quant_src.contains("q2") {
        0.38
    } else {
        0.62
    };
    Some((b * 1_000_000_000.0 * bpp).round() as u64)
}

/// Compute exact live usage (if currently warm in `/api/ps`) or an accurate dynamic idle memory interval
/// `[weights×1.12 + 250 MB .. weights×1.35 + 600 MB]` classified against the PC's real GPU VRAM.
pub fn estimate_idle_usage(meta: Option<&ModelMeta>, model_name: &str, live: Option<&LiveModelUsage>, gpu_vram_bytes: u64) -> Option<IdleEstimate> {
    if let Some(l) = live {
        let vram = l.vram_bytes;
        let ram = l.size_bytes.saturating_sub(l.vram_bytes);
        let placement = if vram == 0 {
            IdlePlacement::Ram
        } else if ram > 256 * 1024 * 1024 {
            IdlePlacement::Split
        } else {
            IdlePlacement::Vram
        };
        return Some(IdleEstimate { min_bytes: l.size_bytes, max_bytes: l.size_bytes, placement, exact_vram: Some(vram), exact_ram: Some(ram), warm: true });
    }
    let disk = meta.map(|m| m.size_bytes).filter(|&b| b > 0).or_else(|| estimate_bytes_from_name(model_name, meta.map_or("", |m| m.param_size.as_str()), meta.map_or("", |m| m.quant.as_str())))?;
    const MB: f64 = 1024.0 * 1024.0;
    let min_bytes = ((disk as f64) * 1.12 + 250.0 * MB).round() as u64;
    let max_bytes = ((disk as f64) * 1.35 + 600.0 * MB).round() as u64;
    let placement = if gpu_vram_bytes < 1024 * 1024 * 1024 {
        IdlePlacement::Ram
    } else if (max_bytes as f64) <= (gpu_vram_bytes as f64) * 0.88 {
        IdlePlacement::Vram
    } else {
        IdlePlacement::Split
    };
    Some(IdleEstimate { min_bytes, max_bytes, placement, exact_vram: None, exact_ram: None, warm: meta.is_some_and(|m| m.loaded) })
}

/// Format an `IdleEstimate` into a crisp, honest human-readable readout (English or French).
pub fn format_idle_usage(est: &IdleEstimate, french: bool) -> String {
    let gb = |b: u64| {
        let g = b as f64 / (1024.0 * 1024.0 * 1024.0);
        let s = if g >= 10.0 { format!("{g:.0}") } else { format!("{g:.1}") };
        if french {
            format!("{} Go", s.replace('.', ","))
        } else {
            format!("{s} GB")
        }
    };
    if let (Some(vram), Some(ram)) = (est.exact_vram, est.exact_ram) {
        let tag = if french { "En mémoire :" } else { "Warm now:" };
        let idle = if french { "~0 % calcul au repos" } else { "~0% idle compute" };
        if vram > 0 && ram > 256 * 1024 * 1024 {
            return format!("{tag} {} VRAM + {} RAM · {idle}", gb(vram), gb(ram));
        } else if vram > 0 {
            return format!("{tag} {} VRAM · {idle}", gb(vram));
        } else {
            return format!("{tag} {} RAM · {idle}", gb(ram));
        }
    }
    let where_txt = match est.placement {
        IdlePlacement::Vram => "VRAM",
        IdlePlacement::Split => "VRAM + RAM",
        IdlePlacement::Ram => "RAM",
    };
    let idle = if french { "~0 % calcul au repos" } else { "~0% idle compute" };
    let prefix = if est.warm {
        if french {
            "En mémoire · "
        } else {
            "Warm · "
        }
    } else {
        ""
    };
    format!("{prefix}~{}–{} {where_txt} · {idle}", gb(est.min_bytes), gb(est.max_bytes))
}

/// Where Ollama listens, from the variable that can change it. Never another computer.
pub fn ollama_port(host: &str) -> u16 {
    let h = host.trim();
    let h = h.split_once("://").map_or(h, |x| x.1);
    let h = h.split_once('/').map_or(h, |x| x.0);
    let (name, port) = h.rsplit_once(':').unwrap_or((h, ""));
    match port.parse() {
        Ok(p) if p > 0 && matches!(name.to_ascii_lowercase().as_str(), "" | "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]" | "[::]") => p,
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
            all.retain(|m| matches!(m.get("type").and_then(Value::as_str), Some("llm" | "vlm")));
            // Those that are in memory already answer sooner.
            all.sort_by_key(|m| m.get("loaded_instances").and_then(Value::as_array).is_none_or(|l| l.is_empty()));
            let all: Vec<String> = all.iter().filter_map(|m| name(m, "key")).collect();
            if all.is_empty() {
                // `/api/v0/models` & `/v1/models` use `data`; skip embeddings and sort loaded first.
                let mut data = list("data");
                data.retain(|m| !matches!(m.get("type").and_then(Value::as_str), Some("embeddings" | "embedding")));
                data.sort_by_key(|m| m.get("state").and_then(Value::as_str) != Some("loaded"));
                return data.iter().filter_map(|m| name(m, "id")).collect();
            }
            all
        }
        _ => vec![],
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// Nothing is wrong: it goes to a company, and nobody has said yes to that yet.
    Terms,
    SignedOut,
    Limit,
    Offline,
    /// It took too long.
    Late,
    /// The program on this computer has no model yet.
    NoModel,
    /// It has some, but no longer the one that was asked.
    Gone,
    /// It is there, but does not answer other programs.
    Asleep,
    /// In the words of the tool, or empty.
    Other(String),
}
fn has_code_token(s: &str, code: &str) -> bool {
    let bytes = s.as_bytes();
    let cb = code.as_bytes();
    if cb.is_empty() || bytes.len() < cb.len() {
        return false;
    }
    for i in 0..=bytes.len() - cb.len() {
        if &bytes[i..i + cb.len()] == cb {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_digit();
            let after_ok = i + cb.len() == bytes.len() || !bytes[i + cb.len()].is_ascii_digit();
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

impl Why {
    pub fn of(said: &str) -> Why {
        let s = said.to_lowercase();
        let any = |v: &[&str]| v.iter().any(|x| s.contains(x));
        // First, because an expired login can speak of a limit too.
        if any(&[
            "authenticat",
            "auth login",
            "/login",
            "codex login",
            "claude login",
            "gemini login",
            "not logged in",
            "unauthorized",
            "invalid api key",
            "invalid_api_key",
            "sign in again",
            "log in again",
            "sign in to",
            "auth method",
            "agy login",
        ]) || has_code_token(&s, "401")
        {
            Why::SignedOut
        } else if any(&["usage limit", "rate limit", "hit your limit", "limit reached", "quota", "too many requests", "resource_exhausted"]) || has_code_token(&s, "429") {
            Why::Limit
        } else if any(&[
            "error sending request",
            "fetch failed",
            "eai_again",
            "etimedout",
            "enotfound",
            "econnrefused",
            "econnreset",
            "econnaborted",
            "net::err_",
            "dns",
            "network error",
            "connection refused",
            "connection reset",
            "connection timed out",
            "offline",
            "stream disconnected",
            "timed out",
        ]) {
            Why::Offline
        } else {
            let line = said
                .lines()
                .map(str::trim)
                .rev()
                .find(|l| {
                    let low = l.to_lowercase();
                    low.starts_with("error") || low.contains("error:") || low.contains("exception:") || low.contains("is not recognized")
                })
                .or_else(|| said.lines().map(str::trim).find(|l| !l.is_empty()))
                .unwrap_or("");
            Why::Other(line.chars().take(300).collect())
        }
    }
}

fn reached_out(tool: Option<&str>) -> Why {
    Why::Other(format!("It was stopped, because it used a tool: {}", tool.unwrap_or("?")))
}

/// What an AI is actively doing before its answer text appears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// Starting the local server or CLI process (e.g. launching `ollama serve`).
    #[default]
    Starting,
    /// Loading a local model into memory before streaming tokens.
    Loading,
    /// Connecting to a remote service or reconnecting.
    Connecting,
    /// Actively reasoning / thinking (`<think>`, `thinking`, `reasoning`).
    Reasoning,
    /// Searching the web before answering.
    Searching,
    /// Connected and waiting for the answer text to begin.
    Working,
}

/// What has been heard of an answer so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub text: String,
    /// What the AI is currently doing before answer text appears.
    pub stage: Stage,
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
    fn set_stage(&mut self, stage: Stage) -> bool {
        if self.stage == stage {
            false
        } else {
            self.stage = stage;
            true
        }
    }
    /// One line of what the tool writes; `true` when it told something new.
    pub fn line(&mut self, tool: Tool, line: &str) -> bool {
        if tool == Tool::LmStudio && line.strip_prefix("data:").is_some_and(|rest| rest.trim() == "[DONE]") {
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
            (Tool::Codex, Some("thread.started" | "turn.started")) => return self.set_stage(Stage::Working),
            (Tool::Codex, Some("item.started" | "item.updated" | "item.completed")) if s("/item/type") == Some("reasoning") => return self.set_stage(Stage::Reasoning),
            (Tool::Codex, Some("item.started" | "item.updated")) if s("/item/type") == Some("web_search") => return self.set_stage(Stage::Searching),
            (Tool::Codex, Some("item.completed")) if s("/item/type") == Some("agent_message") => {
                // It may say what it is about to do first; the last message is the answer.
                self.text = s("/item/text").unwrap_or("").to_string();
                self.stage = Stage::Working;
            }
            (Tool::Codex, Some("turn.completed")) => self.end = Some(self.good()),
            (Tool::Codex, Some("turn.failed")) => self.end = Some(Err(Why::of(s("/error/message").unwrap_or("")))),
            (Tool::Codex, Some("error")) => {
                self.trouble = s("/message").unwrap_or("").to_string();
                // It would go on trying for minutes. One lost connection is nothing, several in a row are.
                let again = self.trouble.strip_prefix("Reconnecting... ").and_then(|t| t.chars().next()?.to_digit(10));
                if again.is_some_and(|n| n >= 3) {
                    self.end = Some(Err(Why::Offline));
                } else if again.is_some() {
                    return self.set_stage(Stage::Connecting);
                }
            }
            (Tool::Claude, Some("system")) => return self.set_stage(Stage::Working),
            (Tool::Claude, Some("stream_event")) if s("/event/type") == Some("message_start") => return self.set_stage(Stage::Working),
            (Tool::Claude, Some("stream_event")) if s("/event/delta/type") == Some("thinking_delta") || s("/event/content_block/type") == Some("thinking") => {
                return self.set_stage(Stage::Reasoning);
            }
            (Tool::Claude, Some("stream_event")) if s("/event/delta/type") == Some("text_delta") => {
                self.text += s("/event/delta/text").unwrap_or("");
                self.stage = Stage::Working;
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
            (Tool::GeminiCli, Some("init")) => return self.set_stage(Stage::Connecting),
            (Tool::GeminiCli, Some("thought")) => return self.set_stage(Stage::Reasoning),
            (Tool::GeminiCli, Some("message")) if s("/role") == Some("assistant") => {
                self.text += s("/content").unwrap_or("");
                self.stage = Stage::Working;
            }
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
                self.set_stage(Stage::Connecting)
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
                    self.stage = Stage::Working;
                    true
                }
                (Some(kind), _) if kind.contains("thought") || kind.contains("think") || kind.contains("reason") => self.set_stage(Stage::Reasoning),
                (Some("tool"), Some("ACTIVE")) if s("/step_update/tool_name") == Some("search_web") => self.set_stage(Stage::Searching),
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
        let thinking = match tool {
            Tool::Ollama => s("/message/thinking").unwrap_or(""),
            _ => s("/choices/0/delta/reasoning_content").or(s("/choices/0/delta/reasoning")).unwrap_or(""),
        };
        let more = s(if tool == Tool::Ollama { "/message/content" } else { "/choices/0/delta/content" }).unwrap_or("");
        self.text += more;
        let in_think_tag = self.text.trim_start().starts_with("<think>") && !self.text.contains("</think>");
        let mut changed = false;
        if !thinking.is_empty() || in_think_tag {
            changed |= self.set_stage(Stage::Reasoning);
        } else if !more.is_empty() {
            self.stage = Stage::Working;
            changed = true;
        }
        if tool == Tool::Ollama && v.get("done").and_then(Value::as_bool) == Some(true) {
            self.end = Some(self.good());
            return true;
        }
        if tool == Tool::LmStudio && v.pointer("/choices/0/finish_reason").and_then(Value::as_str).is_some_and(|r| !r.is_empty()) {
            self.end = Some(self.good());
            return true;
        }
        changed
    }
    /// It has stopped talking. `complaint` is what it wrote besides.
    pub fn over(&mut self, complaint: &str) {
        if self.end.is_none() {
            self.end = Some(Err(Why::of(if self.trouble.is_empty() { complaint } else { &self.trouble })));
        }
    }
    fn good(&self) -> Result<(), Why> {
        if plain(&self.text).is_empty() {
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
    /// The model of it that answers, or empty.
    pub model: String,
    /// The last answer, in seconds since 1970.
    pub at: i64,
    /// Pinned conversations stay at the top and survive history trimming.
    #[serde(default)]
    pub pinned: bool,
    pub turns: Vec<Turn>,
}
impl Talk {
    pub fn who(&self) -> Who {
        Who::of(self.tool, &self.model)
    }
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
    pub fn keep(&mut self, id: u64, who: &Who, at: i64, turns: &[Turn]) -> u64 {
        let turns: Vec<Turn> = turns.iter().filter(|t| !t.answer.is_empty()).cloned().collect();
        if turns.is_empty() {
            return id;
        }
        let pinned = id != 0 && self.get(id).is_some_and(|t| t.pinned);
        let id = if id == 0 { self.all.iter().map(|t| t.id).max().unwrap_or(0) + 1 } else { id };
        self.all.retain(|t| t.id != id);
        let from = turns.len().saturating_sub(TURNS);
        self.all.insert(0, Talk { id, tool: who.tool, model: who.model.clone(), at, pinned, turns: turns[from..].to_vec() });
        self.trim();
        id
    }
    /// Toggle whether a conversation is pinned. Returns its new pinned state.
    pub fn pin(&mut self, id: u64) -> bool {
        let Some(t) = self.all.iter_mut().find(|t| t.id == id) else { return false };
        t.pinned = !t.pinned;
        t.pinned
    }
    /// Conversations in display order: pinned first, then newest.
    pub fn ordered(&self) -> Vec<&Talk> {
        let mut v: Vec<&Talk> = self.all.iter().collect();
        v.sort_by_key(|t| !t.pinned);
        v
    }
    pub fn trim(&mut self) {
        self.all.retain(|t| !t.turns.is_empty());
        let mut unpinned_count = 0usize;
        let mut unpinned_bytes = 0usize;
        let mut kept = Vec::with_capacity(self.all.len());
        let mut first_unpinned = true;
        for t in std::mem::take(&mut self.all) {
            if t.pinned {
                kept.push(t);
                continue;
            }
            let size: usize = t.turns.iter().map(|turn| turn.question.len() + turn.answer.len()).sum();
            // The newest unpinned conversation stays, however long it is.
            if first_unpinned || (unpinned_count < TALKS && unpinned_bytes + size <= TEXT) {
                first_unpinned = false;
                unpinned_count += 1;
                unpinned_bytes = unpinned_bytes.saturating_add(size);
                kept.push(t);
            }
        }
        self.all = kept;
    }
    pub fn get(&self, id: u64) -> Option<&Talk> {
        self.all.iter().find(|t| t.id == id)
    }
    /// Those in which all these words were said, pinned first, then those asked for first.
    pub fn find(&self, query: &str, most: usize) -> Vec<&Talk> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let ordered = self.ordered();
        if words.is_empty() {
            return ordered.into_iter().take(most).collect();
        }
        let has = |s: &str| {
            let s = s.to_lowercase();
            words.iter().all(|w| s.contains(w))
        };
        let (asked, rest): (Vec<&Talk>, Vec<&Talk>) = ordered.into_iter().partition(|t| t.turns.iter().any(|t| has(&t.question)));
        let mut out: Vec<&Talk> = asked.into_iter().chain(rest.into_iter().filter(|t| t.turns.iter().any(|t| has(&t.answer)))).collect();
        out.sort_by_key(|t| !t.pinned);
        out.into_iter().take(most).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::Tool::*;
    use super::*;

    #[test]
    fn commands_are_told_from_searches() {
        let both = [Codex, Claude];
        let none = Models::new();
        let c = |q: &str| command(q, &both, &none);
        let usual = |q: &str| Some((Named::Usual, q.to_string()));
        assert_eq!(c("/ai why is the sky blue"), usual("why is the sky blue"));
        assert_eq!(c("  /AI \"text\" "), usual("text"), "the quotes only hold the question");
        assert_eq!(c("/ai what is \"this\""), usual("what is \"this\""));
        assert_eq!(c("/ai \"a\" or \"b\""), usual("\"a\" or \"b\""));
        assert_eq!(c("／ai hi"), usual("hi"));
        assert_eq!(c("/claude hi"), Some((Named::One(Claude.into()), "hi".into())));
        assert_eq!(c("/ChatGPT hi"), Some((Named::One(Codex.into()), "hi".into())));
        assert_eq!(c("/ai"), usual(""));
        for q in ["ai hi", "/aid hi", "/", "/ hi", "", "/gemini hi", "a /ai b"] {
            assert_eq!(c(q), None, "{q}");
        }
        assert_eq!(command("/claude hi", &[Codex], &none), None);
        assert_eq!(command("/ai hi", &[], &none), usual("hi"), "so that it can be said how to get one");
        let k = |q: &str| commands(q, &both, &none).into_iter().map(|c| c.0).collect::<Vec<_>>();
        assert_eq!(k("/"), ["ai", "codex", "claude"]);
        assert_eq!(k("/c"), ["codex", "claude"]);
        assert_eq!(k("/ch"), ["chatgpt"]);
        assert!(k("c").is_empty() && k("/ai x").is_empty());
    }
    #[test]
    fn both_programs_of_google_can_be_reached() {
        let one = |q: &str, have: &[Tool]| match command(q, have, &Models::new()).unwrap().0 {
            Named::One(w) => w.tool,
            w => panic!("{w:?}"),
        };
        assert_eq!(one("/gemini hi", &[GeminiCli]), GeminiCli);
        assert_eq!(one("/gemini hi", &Tool::ALL), Gemini);
        assert_eq!(one("/gemini-cli hi", &Tool::ALL), GeminiCli);
        assert_eq!(one("/local hi", &Tool::ALL), Ollama);
        let all = commands("/", &Tool::ALL, &Models::new());
        let mut keys: Vec<_> = all.iter().map(|k| k.0.clone()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 7, "each has one of its own: {all:?}");
    }
    fn some_models() -> Models {
        let v = |m: &[&str]| m.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        Models::from([(Ollama, v(&["gemma4-e4b:latest", "qwen3:4b", "qwen3:8b", "hf.co/someone/Story:Q4_K_M", "claude:latest", "cosy"])), (LmStudio, v(&["cosy", "maker/tiny"]))])
    }
    #[test]
    fn every_model_has_a_command() {
        let (all, m) = (Tool::ALL, some_models());
        let keys: Vec<String> = model_keys(&all, &m).into_iter().map(|k| k.0).collect();
        assert_eq!(keys, ["gemma4-e4b", "qwen3-4b", "qwen3-8b", "story-q4_k_m", "claude-ollama", "cosy-ollama", "cosy-lms", "tiny"]);
        for (k, w) in model_keys(&all, &m) {
            assert_eq!(command(&format!("/{k} hi"), &all, &m), Some((Named::One(w.clone()), "hi".into())), "{k}");
            assert!(commands("/", &all, &m).contains(&(k, Some(w))));
        }
        assert!(model_keys(&[Codex], &m).is_empty(), "the program is gone, and its models with it");
        // Two of the same name, from two people.
        let m = Models::from([(Ollama, vec!["hf.co/a/x:latest".into(), "hf.co/b/x:latest".into(), "x".into()])]);
        assert_eq!(model_keys(&all, &m).into_iter().map(|k| k.0).collect::<Vec<_>>(), ["hf.co-a-x", "hf.co-b-x", "x-ollama"]);
    }
    #[test]
    fn the_beginning_of_a_model_is_enough() {
        let m = some_models();
        let c = |q: &str| command(q, &Tool::ALL, &m).map(|c| c.0);
        let gemma = Some(Named::One(Who::of(Ollama, "gemma4-e4b:latest")));
        assert_eq!(c("/gemma4 why is the sky blue"), gemma);
        assert_eq!(c("/GEMMA4-E4B hi"), gemma);
        assert_eq!(c("/gemma4"), None, "it may still become longer");
        assert_eq!(commands("/gemma4", &Tool::ALL, &m).len(), 1);
        assert_eq!(c("/qwen3:8b hi"), Some(Named::One(Who::of(Ollama, "qwen3:8b"))), "as Ollama writes it");
        let several = |q: &str| match c(q) {
            Some(Named::Several(v)) => v.into_iter().map(|w| w.0).collect::<Vec<_>>(),
            w => panic!("{w:?}"),
        };
        assert_eq!(several("/qwen3 hi"), ["qwen3-4b", "qwen3-8b"]);
        assert_eq!(several("/gem hi"), ["gemini", "gemini-cli", "gemma4-e4b"]);
        assert_eq!(c("/claude hi"), Some(Named::One(Claude.into())), "a tool wins over a model of that name");
        assert_eq!(c("/ollama hi"), Some(Named::One(Ollama.into())));
        assert_eq!(c("/cod hi"), None, "no model is called that");
    }
    #[test]
    fn everybody_who_answers_is_there_once() {
        let m = some_models();
        let names = |have: &[Tool]| answerers(have, &m).iter().map(|w| w.name().to_string()).collect::<Vec<_>>();
        assert_eq!(names(&[Codex, LmStudio]), ["Codex", "cosy", "tiny"]);
        assert_eq!(names(&[Codex]), ["Codex"]);
        assert_eq!(answerers(&[Ollama], &Models::from([(Ollama, vec![])])), [Who::from(Ollama)], "it is there, whatever it has");
        assert_eq!(Who::of(Ollama, "hf.co/someone/Story:Q4_K_M").name(), "Story:Q4_K_M");
        assert_eq!(Who::of(Ollama, "gemma4-e4b:latest").name(), "gemma4-e4b");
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
        let a = Codex.args(None);
        assert!(a.windows(2).any(|w| w == ["-s", "read-only"]));
        for f in ["shell_tool", "unified_exec", "code_mode_host", "daemon_auto_start", "apps"] {
            assert!(a.contains(&format!("features.{f}=false")), "{f}");
        }
        assert!(Claude.args(None).windows(2).any(|w| w == ["--tools", ""]));
        // What forbids it everything is written into a file, and it is told of that file.
        for t in [Gemini, GeminiCli] {
            assert!(t.args(Some("m")).contains(&t.rules().unwrap().0.to_string()) && t.rules().unwrap().1.contains("deny"));
        }
        let r: Value = serde_json::from_str(Gemini.rules().unwrap().1).unwrap();
        assert_eq!(r["permissions"]["deny"].as_array().unwrap().len(), 7);
        assert!(Gemini.args(None).contains(&"--no-server".into()));
        for t in Tool::ALL {
            assert!(!t.args(Some("m")).iter().any(|a| a.contains("dangerous") || a.contains('"')));
        }
    }
    #[test]
    fn the_quickest_answers_unless_it_is_switched_off() {
        let m = |slug: &str, v: &str, p: i64| json!({ "slug": slug, "visibility": v, "priority": p });
        let kept = |all: Vec<Value>| json!({ "models": all }).to_string();
        assert_eq!(Codex.quick(&kept(vec![m("gpt-8-luna", "hide", 1), m("gpt-6-luna", "list", 3), m("gpt-7-luna", "list", 2)])).unwrap(), "gpt-7-luna");
        assert_eq!(Codex.quick(&kept(vec![m("gemini-like", "list", 1), m("gpt-9-mini", "list", 2)])).unwrap(), "gpt-9-mini");
        for nothing in ["", "{", "[]", r#"{"models":3}"#, r#"{"models":[{"slug":"--luna","visibility":"list"}]}"#] {
            assert_eq!(Codex.quick(nothing).unwrap(), "gpt-6-luna");
        }
        assert_eq!((Claude.quick("").unwrap(), Ollama.quick("")), ("haiku".into(), None));
        assert_eq!(Codex.own_model("model = \"gpt-6-sol\"\n[x]\nmodel = \"no\"").unwrap(), "gpt-6-sol");
        assert_eq!(Claude.own_model(r#"{"model":"opus[1m]"}"#).unwrap(), "opus[1m]");
        for bad in [r#"{"model":"--tools"}"#, r#"{"model":"a & b"}"#, r#"{"model":""}"#, "{}", ""] {
            assert_eq!(Claude.own_model(bad), None);
        }
        let a = Codex.args(Some("x"));
        assert_eq!((&a[..3], a.last().unwrap().as_str()), (&["exec", "--model", "x"].map(String::from)[..], "-"));
        assert_eq!(Claude.args(Some("haiku"))[..3], ["--model", "haiku", "-p"]);
    }
    #[test]
    fn a_program_is_known_by_its_file() {
        for (n, t) in [("Claude.EXE", Some(Claude)), ("agy.cmd", Some(Gemini)), ("ollama app.exe", Some(Ollama)), ("LM Studio.exe", Some(LmStudio)), ("notepad.exe", None), ("claude", None)] {
            assert_eq!(Tool::of_file(n), t, "{n}");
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
        assert_eq!(h.stage, Stage::Starting);
        assert!(h.line(Codex, r#"{"type":"thread.started","thread_id":"1"}"#));
        assert_eq!(h.stage, Stage::Working);
        assert!(h.line(Codex, r#"{"type":"item.started","item":{"id":"r1","type":"reasoning"}}"#));
        assert_eq!(h.stage, Stage::Reasoning);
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
        assert!(h.line(Claude, r#"{"type":"system","subtype":"init"}"#));
        assert_eq!(h.stage, Stage::Working);
        assert!(h.line(Claude, r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}}"#));
        assert_eq!(h.stage, Stage::Reasoning);
        assert!(!h.line(Claude, r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"..."}}}"#));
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
        assert!(h.line(Gemini, r#"{"event":"init","conversation_id":"6-a","init":{"tools":["view_file"]}}"#));
        assert_eq!((h.session.as_deref(), h.stage), (Some("6-a"), Stage::Connecting));
        let say = |n: u8, t: &str| format!(r#"{{"event":"step_update","step_update":{{"step_index":{n},"state":"ACTIVE","step_type":"agent_response","text_delta":"{t}"}}}}"#);
        assert!(h.line(Gemini, &say(1, "I will look")));
        let tool = |name: &str, state: &str| format!(r#"{{"event":"step_update","step_update":{{"step_index":2,"state":"{state}","step_type":"tool","tool_name":"{name}"}}}}"#);
        assert!(h.line(Gemini, &tool("search_web", "ACTIVE")) && h.stage == Stage::Searching);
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
        assert!(h.line(Ollama, r#"{"message":{"role":"assistant","content":"","thinking":"hm"},"done":false}"#));
        assert_eq!(h.stage, Stage::Reasoning);
        assert!(!h.line(Ollama, r#"{"message":{"role":"assistant","content":"","thinking":"more"},"done":false}"#));
        assert!(h.line(Ollama, r#"{"message":{"role":"assistant","content":"Ra"},"done":false}"#));
        assert_eq!(h.stage, Stage::Working);
        h.line(Ollama, r#"{"message":{"content":"bat"},"done":true,"done_reason":"stop"}"#);
        assert_eq!((h.text.as_str(), h.end), ("Rabat", Some(Ok(()))));
        let mut h = Heard::default();
        h.line(Ollama, r#"{"error":"model 'x' not found"}"#);
        assert_eq!(h.end, Some(Err(Why::Other("model 'x' not found".into()))));
        let mut h = Heard::default();
        assert!(h.line(LmStudio, r#"data: {"choices":[{"delta":{"reasoning_content":"step 1"}}]}"#));
        assert_eq!(h.stage, Stage::Reasoning);
        h.line(LmStudio, r#"data: {"choices":[{"delta":{"role":"assistant"}}]}"#);
        h.line(LmStudio, r#"data: {"choices":[{"delta":{"content":"Rabat"}}]}"#);
        assert!(h.end.is_none());
        h.line(LmStudio, "data: [DONE]");
        assert_eq!((h.text.as_str(), h.end), ("Rabat", Some(Ok(()))));
        assert_eq!(plain("<think>\nhm</think>\n\n**Rabat**"), "Rabat");
        assert_eq!(plain("<think>still"), "");
        let t = [Turn { question: "a".into(), answer: "b".into() }, Turn { question: "lost".into(), answer: String::new() }];
        let r: Value = serde_json::from_str(&request(Ollama, "m", &t, "c", crate::config::LocalIdle::Short)).unwrap();
        assert_eq!(r["think"], json!(false));
        assert_eq!(r["keep_alive"], json!("2m"));
        let r_always: Value = serde_json::from_str(&request(Ollama, "m", &t, "c", crate::config::LocalIdle::Always)).unwrap();
        assert_eq!(r_always["keep_alive"], json!(-1));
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
        assert_eq!(k.keep(0, &Codex.into(), 1, &[t("lost", "")]), 0, "nothing was said");
        let a = k.keep(0, &Codex.into(), 1, &[t("the sky", "blue")]);
        let b = k.keep(0, &Claude.into(), 2, &[t("grass", "green, not blue")]);
        assert_eq!((a, b, k.all[0].id), (1, 2, 2));
        k.keep(a, &Codex.into(), 3, &[t("the sky", "blue"), t("why", "light")]);
        assert_eq!((k.all.len(), k.all[0].id, k.all[0].turns.len()), (2, a, 2), "the same one, on top again");
        assert_eq!(k.find("BLUE", 9).len(), 2);
        assert_eq!(k.find("grass", 9)[0].id, b);
        assert!(k.find("red", 9).is_empty());
        for n in 0..200 {
            k.keep(0, &Codex.into(), n, &[t("q", "a")]);
        }
        assert_eq!(k.all.len(), TALKS);
        k.keep(0, &Codex.into(), 9, &[t("q", &"x".repeat(TEXT * 2))]);
        assert_eq!(k.all.len(), 1, "a very long one leaves no room, but stays");
        let many: Vec<_> = (0..100).map(|n| t(&n.to_string(), "a")).collect();
        k.keep(0, &Codex.into(), 9, &many);
        assert_eq!((k.all[0].turns.len(), k.all[0].turns[TURNS - 1].question.as_str()), (TURNS, "99"));
        let later: Talks = serde_json::from_str(r#"{"all":[{"id":3,"tool":"somebody new","turns":[{"question":"q","answer":"a"}]}]}"#).unwrap();
        assert_eq!((later.all[0].tool, later.all[0].id, later.all[0].model.as_str()), (Codex, 3, ""));
        k.keep(0, &Who::of(Ollama, "m:1b"), 9, &[t("q", "a")]);
        let again: Talks = serde_json::from_str(&serde_json::to_string(&k).unwrap()).unwrap();
        assert_eq!(again.all[0].who(), Who::of(Ollama, "m:1b"));
    }

    #[test]
    fn pinned_talks_stay_first_and_survive_trimming() {
        let t = |q: &str, a: &str| Turn { question: q.into(), answer: a.into() };
        let mut k = Talks::default();
        let first = k.keep(0, &Codex.into(), 1, &[t("first question", "answer")]);
        let second = k.keep(0, &Claude.into(), 2, &[t("second question", "answer")]);
        assert!(k.pin(first));
        assert_eq!(k.ordered()[0].id, first);
        assert_eq!(k.ordered()[1].id, second);
        // Continuing a pinned conversation keeps it pinned.
        k.keep(first, &Codex.into(), 3, &[t("first question", "answer"), t("follow up", "more")]);
        assert!(k.get(first).unwrap().pinned);
        // Trimming drops old unpinned conversations while keeping pinned ones.
        for n in 0..(TALKS + 10) {
            k.keep(0, &Codex.into(), n as i64 + 10, &[t("noise", "ok")]);
        }
        assert!(k.get(first).is_some(), "pinned conversation survives trim");
        assert_eq!(k.ordered()[0].id, first);
        assert_eq!(k.find("", 4)[0].id, first);
        // Unpinning works cleanly.
        assert!(!k.pin(first));
        assert!(!k.get(first).unwrap().pinned);
    }

    #[test]
    fn dynamic_local_model_idle_estimator_covers_any_model_and_live_ps() {
        const GB: u64 = 1024 * 1024 * 1024;
        // 1. Parse Ollama /api/tags metadata + /api/ps live usage.
        let tags = r#"{"models":[{"name":"qwen3:8b","size":5368709120,"details":{"parameter_size":"8.2B","quantization_level":"Q4_K_M"}}]}"#;
        let meta = parse_model_meta(Ollama, tags);
        assert_eq!(meta.len(), 1);
        assert_eq!(meta[0].size_bytes, 5 * GB);

        // Cold estimate on a 12 GB GPU -> fits in VRAM, dynamic interval ~5.8-7.3 GB!
        let est = estimate_idle_usage(Some(&meta[0]), "qwen3:8b", None, 12 * GB).unwrap();
        assert_eq!(est.placement, IdlePlacement::Vram);
        assert!(!est.warm);
        assert!(est.min_bytes >= 5 * GB && est.max_bytes > est.min_bytes && est.max_bytes <= 8 * GB);
        assert!(format_idle_usage(&est, false).contains("VRAM"));

        // Same model on a 6 GB GPU -> Split VRAM + RAM!
        let split = estimate_idle_usage(Some(&meta[0]), "qwen3:8b", None, 6 * GB).unwrap();
        assert_eq!(split.placement, IdlePlacement::Split);

        // Same model with no dedicated GPU -> RAM only!
        let cpu = estimate_idle_usage(Some(&meta[0]), "qwen3:8b", None, 0).unwrap();
        assert_eq!(cpu.placement, IdlePlacement::Ram);

        // Live /api/ps measurement overrides estimate with exact resident VRAM + RAM!
        let ps = r#"{"models":[{"name":"qwen3:8b","size":6657199308,"size_vram":6227702579}]}"#;
        let live = parse_ollama_ps(ps);
        assert_eq!(live.len(), 1);
        let warm = estimate_idle_usage(Some(&meta[0]), "qwen3:8b", Some(&live[0]), 12 * GB).unwrap();
        assert!(warm.warm);
        assert_eq!(warm.exact_vram, Some(6227702579));
        assert!(format_idle_usage(&warm, false).starts_with("Warm now:"));

        // Fallback estimator from arbitrary unseen model name (no size_bytes).
        let big = estimate_idle_usage(None, "deepseek-r1:32b-q4_K_M", None, 24 * GB).unwrap();
        assert!(big.min_bytes > 20 * GB && big.max_bytes < 30 * GB);
        assert_eq!(big.placement, IdlePlacement::Split);

        // Unload payload zeroes keep_alive.
        let unl: Value = serde_json::from_str(&unload_request("qwen3:8b")).unwrap();
        assert_eq!(unl["keep_alive"], json!(0));

        // MoE `NxMB` model names estimate total parameters cleanly (`mixtral:8x7b` ≈ 47B @ Q4 -> ~32–40 GB).
        let moe = estimate_idle_usage(None, "mixtral:8x7b", None, 16 * GB).unwrap();
        assert!(moe.min_bytes > 28 * GB && moe.max_bytes < 48 * GB);
        assert_eq!(moe.placement, IdlePlacement::Split);

        // LM Studio loaded_instances & unload request parsing.
        let lms_json = r#"{"models":[{"type":"llm","key":"qwen3-8b","size_bytes":5000000000,"loaded_instances":[{"id":"inst-123"}]}]}"#;
        let lms_meta = parse_model_meta(Tool::LmStudio, lms_json);
        assert_eq!(lms_meta.len(), 1);
        assert!(lms_meta[0].loaded);
        assert_eq!(lms_meta[0].loaded_instances, vec!["inst-123"]);
        let lms_unl: Value = serde_json::from_str(&lm_studio_unload_request("inst-123")).unwrap();
        assert_eq!(lms_unl["instance_id"], json!("inst-123"));
    }

    #[test]
    fn install_ps_covers_cloud_clis_only() {
        for t in [Tool::Claude, Tool::Codex, Tool::Gemini] {
            let s = t.install_ps().expect("cloud CLI should have install script");
            assert!(s.contains("@@SMOOVE:15:"), "{t:?} missing download marker");
            assert!(s.contains("@@SMOOVE:100:"), "{t:?} missing completion marker");
        }
        assert!(Tool::GeminiCli.install_ps().is_none());
        assert!(Tool::Ollama.install_ps().is_none());
        assert!(Tool::LmStudio.install_ps().is_none());
    }

    #[test]
    fn setup_parsers_extract_progress_urls_and_codes() {
        assert_eq!(parse_install_progress("@@SMOOVE:15:Downloading Claude Code..."), Some((SetupPhase::Downloading, 15, "Downloading Claude Code...".into())));
        assert_eq!(parse_install_progress("@@SMOOVE:85:Verifying installation..."), Some((SetupPhase::Verifying, 85, "Verifying installation...".into())));
        assert_eq!(parse_install_progress("@@SMOOVE:100:Installed"), Some((SetupPhase::OpeningBrowser, 100, "Installed".into())));
        assert_eq!(parse_install_progress("plain output"), None);

        assert_eq!(extract_login_url("\x1b[36mOpen https://auth.openai.com/oauth/authorize?state=abc123.\x1b[0m"), Some("https://auth.openai.com/oauth/authorize?state=abc123".into()));
        assert_eq!(extract_login_url("https://claude.ai/install.ps1"), None);
        assert_eq!(extract_device_code("Enter one-time code: ABCD-1234 in your browser"), Some("ABCD-1234".into()));
        assert_eq!(extract_device_code("Connecting to server..."), None);
    }

    #[test]
    fn warm_args_and_input_for_claude_and_agy() {
        assert!(Tool::Claude.supports_warm());
        assert!(Tool::Gemini.supports_warm());
        assert!(!Tool::Codex.supports_warm());
        assert!(!Tool::Ollama.supports_warm());

        let c_args = Tool::Claude.warm_args(Some("haiku"));
        assert!(!c_args.contains(&"-p".to_string()), "warm Claude must not pass one-shot -p");
        assert!(c_args.contains(&"--input-format".to_string()));
        assert!(c_args.contains(&"haiku".to_string()));
        let c_in = Tool::Claude.warm_input("hello");
        assert!(c_in.ends_with('\n'));
        let cv: Value = serde_json::from_str(c_in.trim()).unwrap();
        assert_eq!(cv["type"], "user");
        assert_eq!(cv["message"]["content"], "hello");

        let g_args = Tool::Gemini.warm_args(Some("gemini-helium-low"));
        assert!(g_args.contains(&"--no-server".to_string()));
        assert!(g_args.contains(&"gemini-helium-low".to_string()));
        let g_in = Tool::Gemini.warm_input("hi");
        let gv: Value = serde_json::from_str(g_in.trim()).unwrap();
        assert_eq!(gv["event"], "user");
        assert_eq!(gv["message"]["content"], "hi");
    }
}
