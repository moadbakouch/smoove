//! Pure parsing, filtering, and command-expansion logic for Windows static Shell context-menu
//! verbs and "Open with" application lists.
//!
//! Keeping all string/command logic here lets unit tests exercise every edge case without
//! touching the Windows registry.

/// A third-party Windows Shell context menu action discovered from static registry verbs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellVerb {
    pub label: String,
    pub command: String,
    pub icon_path: Option<String>,
}

/// An installed application registered to open a given file type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWithApp {
    pub name: String,
    pub command: String,
    pub icon_path: String,
}

/// Clean a Windows menu verb label: strip single mnemonic `&` prefixes while preserving `&&` as `&`.
pub fn clean_verb_label(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                chars.next();
                out.push('&');
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Return true for built-in Windows shell verb keys that duplicate Smoove's own actions or noise.
pub fn is_builtin_verb_key(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();
    matches!(
        k.as_str(),
        "" | "open"
            | "opennew"
            | "opennewwindow"
            | "opennewprocess"
            | "opennewtab"
            | "openas"
            | "explore"
            | "find"
            | "cut"
            | "copy"
            | "paste"
            | "rename"
            | "delete"
            | "properties"
            | "print"
            | "printto"
            | "runas"
            | "runasuser"
            | "pintohome"
            | "pintostartscreen"
            | "taskbarpin"
            | "taskbarunpin"
            | "cmd"
            | "powershell"
            | "windows.powershell"
            | "windows.modernshare"
            | "windows.copyaspath"
            | "windows.share"
            | "manage"
            | "mount"
            | "eject"
            | "preview"
            | "edit"
            | "play"
            | "addtoplaylist"
    ) || k.starts_with("windows.")
}

/// Extract the raw executable or icon file path from a registry `Icon` value (stripping `,index` and quotes),
/// falling back to the executable path inside `command`.
pub fn extract_icon_path(icon_raw: Option<&str>, command: &str) -> Option<String> {
    if let Some(raw) = icon_raw.map(str::trim).filter(|s| !s.is_empty()) {
        let stripped = strip_icon_index(raw);
        if !stripped.is_empty() && !stripped.starts_with('@') {
            return Some(stripped);
        }
    }
    parse_command_exe(command)
}

fn strip_icon_index(raw: &str) -> String {
    let s = raw.trim();
    let without_idx = if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            &rest[..end]
        } else {
            rest
        }
    } else if let Some(comma) = s.rfind(',') {
        let after = s[comma + 1..].trim();
        if !after.is_empty() && after.chars().all(|c| c.is_ascii_digit() || c == '-') {
            &s[..comma]
        } else {
            s
        }
    } else {
        s
    };
    without_idx.trim().trim_matches('"').to_string()
}

/// Parse the executable path from a Windows Shell command line template (e.g. `"C:\App\code.exe" "%1"`).
pub fn parse_command_exe(command: &str) -> Option<String> {
    let s = command.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')?;
        let exe = rest[..end].trim();
        return (!exe.is_empty()).then(|| exe.to_string());
    }
    // Unquoted path: handle `.exe` with spaces like `C:\Program Files\App\tool.exe %1`
    let lower = s.to_ascii_lowercase();
    for ext in [".exe", ".com", ".bat", ".cmd", ".msc"] {
        if let Some(idx) = lower.find(ext) {
            let end = idx + ext.len();
            if end == s.len() || s.as_bytes()[end].is_ascii_whitespace() {
                return Some(s[..end].trim().to_string());
            }
        }
    }
    let tok = s.split_whitespace().next()?;
    (!tok.is_empty()).then(|| tok.to_string())
}

/// Expand a Windows Shell command template (`%1`, `%L`, `%V`, `%W`, `%*`) into `(executable, arguments)`
/// for direct `ShellExecuteW` invocation without spawning a console shell.
pub fn expand_command(template: &str, target_path: &str) -> Option<(String, String)> {
    let s = template.trim();
    if s.is_empty() {
        return None;
    }
    let (exe, raw_args) = if let Some(rest) = s.strip_prefix('"') {
        let end = rest.find('"')?;
        (rest[..end].trim().to_string(), rest[end + 1..].trim())
    } else {
        let exe = parse_command_exe(s)?;
        let tail = s.get(exe.len()..).unwrap_or("").trim();
        (exe, tail)
    };
    if exe.is_empty() {
        return None;
    }
    let mut args = String::with_capacity(raw_args.len() + target_path.len() + 8);
    let mut substituted = false;
    let bytes = raw_args.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if matches!(next, b'1' | b'L' | b'l' | b'V' | b'v' | b'W' | b'w' | b'*') {
                // Only add quotes if the template itself didn't already wrap the placeholder in quotes.
                let prev_quote = i > 0 && bytes[i - 1] == b'"';
                let next_quote = i + 2 < bytes.len() && bytes[i + 2] == b'"';
                if prev_quote && next_quote {
                    args.push_str(target_path);
                } else {
                    args.push('"');
                    args.push_str(target_path);
                    args.push('"');
                }
                substituted = true;
                i += 2;
                continue;
            }
        }
        let ch = raw_args[i..].chars().next()?;
        args.push(ch);
        i += ch.len_utf8();
    }
    if !substituted && !target_path.is_empty() {
        if !args.is_empty() {
            args.push(' ');
        }
        args.push('"');
        args.push_str(target_path);
        args.push('"');
    }
    Some((exe, args))
}

/// True when `path` is a Windows executable, shortcut, or script that supports "Run as administrator".
pub fn is_runnable_as_admin(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".exe", ".lnk", ".bat", ".cmd", ".msi", ".ps1"].iter().any(|e| lower.ends_with(e))
}

/// True when `path` is a Windows `.lnk` shortcut file.
pub fn is_shortcut(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".lnk")
}

/// Deduplicate verbs case-insensitively by label, keeping order and capping at `max`.
pub fn dedup_verbs(verbs: Vec<ShellVerb>, max: usize) -> Vec<ShellVerb> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(verbs.len().min(max));
    for v in verbs {
        let key = v.label.to_ascii_lowercase();
        if !key.is_empty() && seen.insert(key) {
            out.push(v);
            if out.len() >= max {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_mnemonics_and_preserves_literal_ampersand() {
        assert_eq!(clean_verb_label("Open w&ith Code"), "Open with Code");
        assert_eq!(clean_verb_label("Build && &Run"), "Build & Run");
        assert_eq!(clean_verb_label("  &7-Zip  "), "7-Zip");
    }

    #[test]
    fn filters_builtin_duplicates_but_keeps_third_party() {
        assert!(is_builtin_verb_key("open"));
        assert!(is_builtin_verb_key("Windows.PowerShell"));
        assert!(is_builtin_verb_key("runas"));
        assert!(!is_builtin_verb_key("VSCode"));
        assert!(!is_builtin_verb_key("git_gui"));
        assert!(!is_builtin_verb_key("7-Zip"));
    }

    #[test]
    fn extracts_icon_paths_with_and_without_indices() {
        assert_eq!(extract_icon_path(Some(r#""C:\Users\App\Code.exe",0"#), ""), Some(r"C:\Users\App\Code.exe".into()));
        assert_eq!(extract_icon_path(Some(r"C:\Tools\npp.exe,-101"), ""), Some(r"C:\Tools\npp.exe".into()));
        assert_eq!(extract_icon_path(None, r#""C:\Program Files\VLC\vlc.exe" "%1""#), Some(r"C:\Program Files\VLC\vlc.exe".into()));
    }

    #[test]
    fn expands_command_templates_cleanly() {
        let (exe, args) = expand_command(r#""C:\Program Files\Microsoft VS Code\Code.exe" "%V""#, r"C:\My Projects\App").unwrap();
        assert_eq!(exe, r"C:\Program Files\Microsoft VS Code\Code.exe");
        assert_eq!(args, r#""C:\My Projects\App""#);

        let (exe2, args2) = expand_command(r"C:\Program Files\Notepad++\notepad++.exe %1", r"C:\a b.txt").unwrap();
        assert_eq!(exe2, r"C:\Program Files\Notepad++\notepad++.exe");
        assert_eq!(args2, r#""C:\a b.txt""#);

        let (exe3, args3) = expand_command(r#""C:\Tools\git-bash.exe" "--cd=%v""#, r"C:\repo").unwrap();
        assert_eq!(exe3, r"C:\Tools\git-bash.exe");
        assert!(args3.contains(r"C:\repo"));
    }

    #[test]
    fn detects_admin_runnable_and_shortcuts() {
        assert!(is_runnable_as_admin(r"C:\Users\Desktop\Discord.lnk"));
        assert!(is_runnable_as_admin(r"C:\Tools\app.EXE"));
        assert!(!is_runnable_as_admin(r"C:\Docs\notes.txt"));
        assert!(is_shortcut(r"C:\Users\Desktop\Brave.LNK"));
    }
}
