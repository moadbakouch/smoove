//! C2: *Run* (`Win + R`) history, command parsing, and suggestions.
use serde::{Deserialize, Serialize};

pub const MAX_HISTORY: usize = 50;

const BUILTINS: &[&str] = &[
    "cmd",
    "powershell",
    "wt",
    "notepad",
    "calc",
    "mspaint",
    "explorer",
    "taskmgr",
    "regedit",
    "control",
    "ms-settings:",
    "services.msc",
    "devmgmt.msc",
    "diskmgmt.msc",
    "eventvwr.msc",
    "ncpa.cpl",
    "appwiz.cpl",
    "winver",
    "resmon",
    "perfmon",
    "snippingtool",
    "mstsc",
    "cleanmgr",
    "shell:startup",
    "shell:AppsFolder",
    "%appdata%",
    "%localappdata%",
    "%temp%",
];

/// Local *Run* command history (`run.json`), cleared by *Delete what is saved*.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunHistory {
    pub items: Vec<String>,
}

impl RunHistory {
    pub fn record(&mut self, cmd: &str) {
        let cmd = cmd.trim();
        if cmd.is_empty() {
            return;
        }
        self.items.retain(|x| !x.eq_ignore_ascii_case(cmd));
        self.items.insert(0, cmd.to_string());
        self.items.truncate(MAX_HISTORY);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}

/// Suggestions matching `typed`, history first (prefix matches ahead of substring matches), then built-in commands.
pub fn suggest(typed: &str, history: &RunHistory, max: usize) -> Vec<String> {
    let q = typed.trim().to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        if out.len() < max && !out.iter().any(|x| x.eq_ignore_ascii_case(s)) {
            out.push(s.to_string());
        }
    };
    if q.is_empty() {
        for h in &history.items {
            push(h);
        }
        for b in BUILTINS {
            push(b);
        }
        return out;
    }
    for h in &history.items {
        if h.to_ascii_lowercase().starts_with(&q) {
            push(h);
        }
    }
    for b in BUILTINS {
        if b.to_ascii_lowercase().starts_with(&q) {
            push(b);
        }
    }
    for h in &history.items {
        if h.to_ascii_lowercase().contains(&q) {
            push(h);
        }
    }
    for b in BUILTINS {
        if b.to_ascii_lowercase().contains(&q) {
            push(b);
        }
    }
    out
}

/// Split a Run input line into `(program_or_target, arguments)`.
/// Handles quoted paths (`"C:\Program Files\App\app.exe" --flag`), URIs (`https://…`, `ms-settings:…`),
/// environment paths (`%appdata%`), and plain commands with arguments (`cmd /k dir`).
pub fn split_command(raw: &str) -> (String, String) {
    let s = raw.trim();
    if s.is_empty() {
        return (String::new(), String::new());
    }
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].trim().to_string(), rest[end + 1..].trim().to_string());
        }
        return (rest.trim().to_string(), String::new());
    }
    // URIs, UNC paths, or pure folder/file paths containing spaces without flags.
    let low = s.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("ms-settings:") || low.starts_with("shell:") || low.starts_with("mailto:") {
        return (s.to_string(), String::new());
    }
    if let Some((head, tail)) = s.split_once(char::is_whitespace) {
        (head.to_string(), tail.trim().to_string())
    } else {
        (s.to_string(), String::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_dedups_and_caps() {
        let mut h = RunHistory::default();
        for i in 0..60 {
            h.record(&format!("cmd{i}"));
        }
        assert_eq!(h.items.len(), MAX_HISTORY);
        h.record("CMD59");
        assert_eq!(h.items[0], "CMD59");
        assert_eq!(h.items.len(), MAX_HISTORY);
    }

    #[test]
    fn suggests_history_and_builtins() {
        let mut h = RunHistory::default();
        h.record("notepad C:\\notes.txt");
        let s = suggest("note", &h, 6);
        assert_eq!(s[0], "notepad C:\\notes.txt");
        assert!(s.iter().any(|x| x == "notepad"));
    }

    #[test]
    fn splits_quoted_uri_and_plain_commands() {
        assert_eq!(split_command(r#""C:\Program Files\App\a.exe" --fast"#), (r"C:\Program Files\App\a.exe".into(), "--fast".into()));
        assert_eq!(split_command("cmd /k echo hi"), ("cmd".into(), "/k echo hi".into()));
        assert_eq!(split_command("ms-settings:display"), ("ms-settings:display".into(), String::new()));
    }
}
