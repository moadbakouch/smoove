//! C4: *Smoove Preview* — hold-or-tap Spacebar file viewer state machine, text/code decoding,
//! syntax highlighting, Markdown layout, and bounds-checked ZIP listing.
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Threshold distinguishing a Spacebar tap (stays open) from a Spacebar hold (closes on release).
pub const HOLD_MS: u64 = 300;
/// Never intercept Space within 1 second of typing a letter/digit in Explorer (jump-to-name safety).
pub const TYPING_GRACE_MS: u64 = 1000;
/// Maximum bytes read from a text/code/markdown file (handles 500 MB logs in <2 ms).
pub const MAX_TEXT_BYTES: usize = 64 * 1024;

/// Hold-vs-tap state machine for Smoove Preview.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HoldState {
    #[default]
    Closed,
    /// Space is currently held down since `down_ms`.
    Holding { down_ms: u64 },
    /// Tapped open (stays open until Space/Esc/outside click).
    Tapped,
    /// Pinned open (stays open even on outside click; only Esc or Close button closes it).
    Pinned,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewAction {
    None,
    Open,
    Close,
}

impl HoldState {
    pub fn is_open(self) -> bool {
        !matches!(self, Self::Closed)
    }
    pub fn is_pinned(self) -> bool {
        matches!(self, Self::Pinned)
    }

    pub fn on_space_down(&mut self, now_ms: u64) -> PreviewAction {
        match *self {
            Self::Closed => {
                *self = Self::Holding { down_ms: now_ms };
                PreviewAction::Open
            }
            Self::Holding { .. } | Self::Pinned => PreviewAction::None, // key repeat while held, or pinned (Esc/Close only)
            Self::Tapped => {
                *self = Self::Closed;
                PreviewAction::Close
            }
        }
    }

    pub fn on_space_up(&mut self, now_ms: u64) -> PreviewAction {
        match *self {
            Self::Holding { down_ms } => {
                if now_ms.saturating_sub(down_ms) >= HOLD_MS {
                    *self = Self::Closed;
                    PreviewAction::Close
                } else {
                    *self = Self::Tapped;
                    PreviewAction::None
                }
            }
            _ => PreviewAction::None,
        }
    }

    pub fn on_outside_click(&mut self) -> PreviewAction {
        match *self {
            Self::Pinned | Self::Closed => PreviewAction::None,
            Self::Holding { .. } | Self::Tapped => {
                *self = Self::Closed;
                PreviewAction::Close
            }
        }
    }

    pub fn toggle_pin(&mut self) {
        *self = match *self {
            Self::Pinned => Self::Tapped,
            Self::Closed => Self::Closed,
            Self::Holding { .. } | Self::Tapped => Self::Pinned,
        };
    }

    pub fn close(&mut self) {
        *self = Self::Closed;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreviewKind {
    Image,
    Code,
    Markdown,
    Pdf,
    Audio,
    Video,
    Archive,
    Folder,
    Font,
    Office,
    Other,
}

pub fn classify_path(path: &Path, is_dir: bool) -> PreviewKind {
    if is_dir {
        return PreviewKind::Folder;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let low = name.to_ascii_lowercase();
        if matches!(low.as_str(), ".gitignore" | ".gitattributes" | ".editorconfig" | ".env" | "dockerfile" | "makefile" | "cmakelists.txt" | "cargo.lock") {
            return PreviewKind::Code;
        }
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "tif" | "tiff" | "heic" | "heif" | "avif" | "svg" | "dng" | "cr2" | "nef" | "arw" => PreviewKind::Image,
        "md" | "markdown" => PreviewKind::Markdown,
        "pdf" => PreviewKind::Pdf,
        "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" => PreviewKind::Audio,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "wmv" | "m4v" => PreviewKind::Video,
        "zip" | "jar" | "apk" | "epub" | "7z" | "rar" | "tar" | "gz" => PreviewKind::Archive,
        "ttf" | "otf" | "woff" | "woff2" | "ttc" => PreviewKind::Font,
        "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "odt" | "ods" | "odp" => PreviewKind::Office,
        "txt" | "log" | "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "json" | "toml" | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "c" | "cc" | "cpp" | "h" | "hpp" | "cs" | "go"
        | "java" | "kt" | "swift" | "sh" | "ps1" | "bat" | "cmd" | "ini" | "cfg" | "conf" | "sql" | "csv" | "env" | "gitignore" | "dockerfile" => PreviewKind::Code,
        _ => PreviewKind::Other,
    }
}

/// IPC payload returned by the isolated `--preview-worker` subprocess.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PreviewPayload {
    pub path: String,
    pub name: String,
    pub kind: PreviewKind,
    pub kind_label: String,
    pub size: u64,
    pub modified: i64,
    pub content: PreviewContent,
}

impl PreviewPayload {
    pub fn to_json(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }
    pub fn from_json(s: &str) -> Option<Self> {
        serde_json::from_str(s).ok()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PreviewContent {
    CloudOnly,
    Image { png_b64: String, w: u32, h: u32 },
    Pdf { png_b64: String, w: u32, h: u32, page: u32, total_pages: u32 },
    Text { text: String, ext: String, truncated: bool },
    Markdown { text: String, truncated: bool },
    Entries { items: Vec<ArchiveItem>, total_count: usize, total_bytes: u64 },
    Font { sample_name: String },
    Media { is_video: bool, thumb_b64: Option<String> },
    Thumb { thumb_b64: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveItem {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

/// Known third-party file managers supported by Spacebar Smoove Preview (matched by lowercase exe stem).
pub fn is_third_party_file_manager(exe_stem: &str) -> bool {
    matches!(
        exe_stem.to_ascii_lowercase().as_str(),
        "rustyfiles"
            | "files"
            | "onecommander"
            | "dopus"
            | "totalcmd"
            | "totalcmd64"
            | "xyplorer"
            | "freecommander"
            | "q-dir"
            | "everything"
            | "everything64"
            | "fpilot"
            | "explorer++"
            | "spacedrive"
            | "doublecmd"
            | "multicommander"
            | "tablacus"
            | "te64"
            | "te32"
            | "far"
            | "salamand"
            | "sigmafilemanager"
    )
}

/// Parse newline-separated or quoted file paths copied as text by a third-party file manager.
/// Ignores ordinary prose or empty strings so pressing Space in a search/rename box is never mistaken for a path.
pub fn parse_clipboard_paths(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let s = raw.trim().trim_matches('"').trim();
        if s.len() < 3 {
            continue;
        }
        let bytes = s.as_bytes();
        let is_drive = bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/');
        let is_unc = s.starts_with(r"\\") && s.len() > 4;
        if is_drive || is_unc {
            out.push(s.replace('/', "\\"));
        }
    }
    out
}

/// Format media milliseconds as `m:ss` or `h:mm:ss`.
pub fn format_media_time(ms: u64) -> String {
    let secs = ms / 1000;
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Auto-detect encoding (UTF-8 BOM, UTF-16 LE/BE BOM, UTF-8, Latin-1) and reject binary files with NULs.
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Some(String::from_utf8_lossy(&bytes[3..]).into_owned());
    }
    if bytes.starts_with(&[0xFF, 0xFE]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return Some(String::from_utf16_lossy(&u16s));
    }
    if bytes.starts_with(&[0xFE, 0xFF]) && bytes.len() >= 2 {
        let u16s: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return Some(String::from_utf16_lossy(&u16s));
    }
    // Reject binary files containing NUL bytes in the sampled window.
    if bytes.iter().take(4096).any(|&b| b == 0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => Some(s.to_string()),
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => std::str::from_utf8(&bytes[..e.valid_up_to()]).ok().map(str::to_string),
        Err(_) => Some(bytes.iter().map(|&b| b as char).collect()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStyle {
    Plain,
    Comment,
    Keyword,
    Heading,
    Bullet,
}

/// Classify a code line for accent-tinted rendering (fast, allocation-free).
pub fn classify_code_line(line: &str) -> LineStyle {
    let t = line.trim_start();
    if t.starts_with("//") || t.starts_with('#') || t.starts_with("--") || t.starts_with("/*") || t.starts_with('*') || t.starts_with(';') {
        return LineStyle::Comment;
    }
    let first = t.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').next().unwrap_or("");
    if matches!(
        first,
        "fn" | "pub"
            | "struct"
            | "enum"
            | "impl"
            | "trait"
            | "use"
            | "mod"
            | "let"
            | "const"
            | "async"
            | "await"
            | "def"
            | "class"
            | "import"
            | "from"
            | "return"
            | "function"
            | "export"
            | "interface"
            | "type"
            | "if"
            | "else"
            | "for"
            | "while"
            | "match"
            | "switch"
            | "case"
            | "package"
            | "func"
    ) {
        return LineStyle::Keyword;
    }
    LineStyle::Plain
}

/// Classify a Markdown line cleanly (strips remote image URLs so nothing is fetched from the web).
pub fn parse_markdown_line(line: &str) -> (LineStyle, String) {
    let t = line.trim_end();
    if let Some(rest) = t.strip_prefix("### ").or_else(|| t.strip_prefix("## ")).or_else(|| t.strip_prefix("# ")) {
        return (LineStyle::Heading, rest.trim().to_string());
    }
    let trimmed = t.trim_start();
    if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
        return (LineStyle::Bullet, format!("• {}", strip_md_inline(rest)));
    }
    (LineStyle::Plain, strip_md_inline(t))
}

fn strip_md_inline(s: &str) -> String {
    // Strip markdown images `![alt](url)` -> `[alt]` without ever loading remote URLs.
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'!' && bytes.get(i + 1) == Some(&b'[') {
            if let Some(close_b) = s[i + 2..].find(']') {
                let alt = &s[i + 2..i + 2 + close_b];
                let after = i + 2 + close_b + 1;
                if bytes.get(after) == Some(&b'(') {
                    if let Some(close_p) = s[after + 1..].find(')') {
                        if !alt.is_empty() {
                            out.push('[');
                            out.push_str(alt);
                            out.push(']');
                        }
                        i = after + 1 + close_p + 1;
                        continue;
                    }
                }
            }
        }
        let ch = s[i..].chars().next().unwrap_or(' ');
        if ch != '`' {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

/// Pure-Rust bounds-checked ZIP Central Directory reader (handles empty, truncated, and hostile files safely).
pub fn parse_zip_central_dir(data: &[u8], max_items: usize) -> Option<(Vec<ArchiveItem>, usize, u64)> {
    const EOCD_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06];
    const CD_SIG: [u8; 4] = [0x50, 0x4B, 0x01, 0x02];
    if data.len() < 22 {
        return None;
    }
    let search_start = data.len().saturating_sub(65_557);
    let eocd_pos = (search_start..=data.len() - 22).rev().find(|&i| data[i..i + 4] == EOCD_SIG)?;
    let total_entries = u16::from_le_bytes([data[eocd_pos + 10], data[eocd_pos + 11]]) as usize;
    let cd_size = u32::from_le_bytes([data[eocd_pos + 12], data[eocd_pos + 13], data[eocd_pos + 14], data[eocd_pos + 15]]) as usize;
    let cd_off = u32::from_le_bytes([data[eocd_pos + 16], data[eocd_pos + 17], data[eocd_pos + 18], data[eocd_pos + 19]]) as usize;
    let cd_end = cd_off.checked_add(cd_size)?.min(data.len());
    if cd_off > data.len() {
        return None;
    }
    let mut pos = cd_off;
    let mut items = Vec::new();
    let mut total_bytes = 0u64;
    let mut count = 0usize;
    while pos + 46 <= cd_end && count < total_entries.min(50_000) {
        if data[pos..pos + 4] != CD_SIG {
            break;
        }
        let uncomp = u32::from_le_bytes([data[pos + 24], data[pos + 25], data[pos + 26], data[pos + 27]]) as u64;
        let name_len = u16::from_le_bytes([data[pos + 28], data[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([data[pos + 30], data[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([data[pos + 32], data[pos + 33]]) as usize;
        let name_end = pos.checked_add(46)?.checked_add(name_len)?;
        if name_end > cd_end {
            break;
        }
        let name = String::from_utf8_lossy(&data[pos + 46..name_end]).into_owned();
        let is_dir = name.ends_with('/');
        total_bytes = total_bytes.saturating_add(uncomp);
        count += 1;
        if items.len() < max_items {
            items.push(ArchiveItem { name, size: uncomp, is_dir });
        }
        pos = name_end.checked_add(extra_len)?.checked_add(comment_len)?;
    }
    Some((items, count, total_bytes))
}

/// Minimal standard Base64 encoder/decoder for JSON-lines IPC between preview worker and shell.
pub fn b64_encode(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for c in input.chunks(3) {
        let b0 = c[0] as u32;
        let b1 = *c.get(1).unwrap_or(&0) as u32;
        let b2 = *c.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if c.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if c.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for c in bytes.as_chunks::<4>().0 {
        let a = val(c[0])?;
        let b = val(c[1])?;
        let pad2 = c[2] == b'=';
        let pad3 = c[3] == b'=';
        let d = if pad2 { 0 } else { val(c[2])? };
        let e = if pad3 { 0 } else { val(c[3])? };
        let n = (a << 18) | (b << 12) | (d << 6) | e;
        out.push(((n >> 16) & 0xFF) as u8);
        if !pad2 {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if !pad3 {
            out.push((n & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_and_tap_state_machine_works() {
        let mut s = HoldState::Closed;
        // Quick tap (< 300 ms): opens on down, stays open on up, closes on next Space.
        assert_eq!(s.on_space_down(1000), PreviewAction::Open);
        assert_eq!(s.on_space_down(1050), PreviewAction::None); // repeat ignored
        assert_eq!(s.on_space_up(1150), PreviewAction::None);
        assert!(s.is_open());
        assert_eq!(s.on_space_down(2000), PreviewAction::Close);
        assert!(!s.is_open());

        // Long hold (>= 300 ms): opens on down, closes immediately on up.
        assert_eq!(s.on_space_down(3000), PreviewAction::Open);
        assert_eq!(s.on_space_up(3400), PreviewAction::Close);
        assert!(!s.is_open());

        // Pinned stays open on outside click.
        assert_eq!(s.on_space_down(4000), PreviewAction::Open);
        assert_eq!(s.on_space_up(4100), PreviewAction::None);
        s.toggle_pin();
        assert!(s.is_pinned());
        assert_eq!(s.on_outside_click(), PreviewAction::None);
        assert!(s.is_open());
    }

    #[test]
    fn decodes_utf8_utf16_and_rejects_binary() {
        assert_eq!(decode_text(b"hello").as_deref(), Some("hello"));
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "hi".encode_utf16() {
            utf16.extend(u.to_le_bytes());
        }
        assert_eq!(decode_text(&utf16).as_deref(), Some("hi"));
        assert!(decode_text(&[0x89, 0x50, 0x4E, 0x47, 0x00, 0x00]).is_none());
    }

    #[test]
    fn zip_parser_handles_valid_and_corrupted_bytes() {
        assert!(parse_zip_central_dir(b"", 50).is_none());
        assert!(parse_zip_central_dir(&[0x50, 0x4B, 0x05, 0x06, 0xFF, 0xFF], 50).is_none());
        // Minimal valid ZIP with one entry "a.txt" (size 12).
        let mut z = Vec::new();
        let cd_off = 0u32;
        z.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        z.extend_from_slice(&[0u8; 20]);
        z.extend_from_slice(&12u32.to_le_bytes()); // uncompressed size
        z.extend_from_slice(&5u16.to_le_bytes()); // name len
        z.extend_from_slice(&0u16.to_le_bytes()); // extra
        z.extend_from_slice(&0u16.to_le_bytes()); // comment
        z.extend_from_slice(&[0u8; 12]);
        z.extend_from_slice(b"a.txt");
        let cd_size = z.len() as u32;
        z.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
        z.extend_from_slice(&[0u8; 6]);
        z.extend_from_slice(&1u16.to_le_bytes()); // entries on disk
        z.extend_from_slice(&1u16.to_le_bytes()); // total entries
        z.extend_from_slice(&cd_size.to_le_bytes());
        z.extend_from_slice(&cd_off.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        let (items, count, total) = parse_zip_central_dir(&z, 20).unwrap();
        assert_eq!((count, total, items[0].name.as_str()), (1, 12, "a.txt"));
        // Cut off at every byte: must never panic.
        for cut in 0..z.len() {
            let _ = parse_zip_central_dir(&z[..cut], 20);
        }
    }

    #[test]
    fn base64_round_trips() {
        for sample in [b"".as_slice(), b"a", b"ab", b"abc", b"Smoove Preview 1.0!"] {
            let enc = b64_encode(sample);
            assert_eq!(b64_decode(&enc).as_deref(), Some(sample));
        }
    }

    #[test]
    fn recognizes_third_party_file_managers_and_parses_paths() {
        assert!(is_third_party_file_manager("rustyfiles"));
        assert!(is_third_party_file_manager("RustyFiles"));
        assert!(is_third_party_file_manager("OneCommander"));
        assert!(is_third_party_file_manager("TOTALCMD64"));
        assert!(!is_third_party_file_manager("notepad"));
        assert!(!is_third_party_file_manager("chrome"));

        let parsed = parse_clipboard_paths("\"C:\\Videos\\clip 1.mp4\"\r\nD:\\Docs\\readme.md\r\nnot a path");
        assert_eq!(parsed, vec![r"C:\Videos\clip 1.mp4", r"D:\Docs\readme.md"]);
        assert!(parse_clipboard_paths("hello world").is_empty());

        assert_eq!(format_media_time(0), "0:00");
        assert_eq!(format_media_time(65_000), "1:05");
        assert_eq!(format_media_time(3_661_000), "1:01:01");
    }
}
