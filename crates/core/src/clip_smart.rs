//! Context-aware clipboard classification, multi-format transforms, and auto-formatting
//! for emails, URLs, colors, JSON/CSV/HTML/Markdown, lists, and code blocks.
use crate::color::Color;
use crate::i18n::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipContext {
    EmailMessage,
    EmailAddress,
    Url,
    Json,
    Html,
    Markdown,
    Color,
    Timestamp,
    Code,
    List,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmartAction {
    pub label: String,
    pub output: String,
    /// When true, route `output` as a prompt to the user's configured AI assistant instead of pasting directly.
    pub ask_ai: bool,
}

/// Detect the primary semantic context of copied text.
pub fn classify(text: &str) -> ClipContext {
    let t = text.trim();
    if t.is_empty() {
        return ClipContext::Plain;
    }
    if (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace) {
        return ClipContext::Url;
    }
    if t.len() == 7 && t.starts_with('#') && Color::parse(t).is_some() {
        return ClipContext::Color;
    }
    if is_single_email(t) {
        return ClipContext::EmailAddress;
    }
    if (t.starts_with('{') && t.ends_with('}') || t.starts_with('[') && t.ends_with(']')) && serde_json::from_str::<serde_json::Value>(t).is_ok() {
        return ClipContext::Json;
    }
    if t.len() == 10 && t.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(n) = t.parse::<i64>() {
            if (946_684_800..=4_102_444_800).contains(&n) {
                return ClipContext::Timestamp;
            }
        }
    }
    let low = t.to_ascii_lowercase();
    if (low.contains("from:") && low.contains("subject:"))
        || ((low.starts_with("hi ") || low.starts_with("hello ") || low.starts_with("dear "))
            && (low.contains("regards") || low.contains("thanks") || low.contains("sincerely") || low.contains("best,")))
    {
        return ClipContext::EmailMessage;
    }
    if (low.contains("<html") || low.contains("<div") || low.contains("<p>") || low.contains("<a href=")) && t.contains('>') {
        return ClipContext::Html;
    }
    if t.contains("```")
        || (t.lines().count() >= 2 && t.lines().all(|l| l.trim().is_empty() || l.starts_with("    ") || l.starts_with('\t') || l.contains("fn ") || l.contains("function ") || l.contains("const ")))
    {
        return ClipContext::Code;
    }
    if t.lines().filter(|l| is_bullet_line(l)).count() >= 2 {
        return ClipContext::List;
    }
    if t.lines().any(|l| l.starts_with("# ") || l.starts_with("## ")) || t.contains("**") {
        return ClipContext::Markdown;
    }
    ClipContext::Plain
}

fn is_single_email(t: &str) -> bool {
    !t.contains(char::is_whitespace) && t.matches('@').count() == 1 && t.split('@').nth(1).is_some_and(|d| d.contains('.') && d.len() >= 4)
}

fn is_bullet_line(l: &str) -> bool {
    let s = l.trim_start();
    s.starts_with("- ") || s.starts_with("* ") || s.starts_with("• ") || s.starts_with("· ")
}

/// Strip common tracking query parameters (`utm_*`, `fbclid`, `gclid`, `si`, `ref`).
pub fn strip_tracking_url(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else { return url.to_string() };
    let (query, frag) = match query.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (query, None),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let k = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !k.starts_with("utm_") && !matches!(k.as_str(), "fbclid" | "gclid" | "si" | "igsh" | "ref" | "ref_src" | "mc_cid" | "mc_eid")
        })
        .collect();
    let mut out = if kept.is_empty() { base.to_string() } else { format!("{base}?{}", kept.join("&")) };
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Auto-format copied text: normalizes messy lists (`•`/`*` -> `- `), dedents/fences code blocks,
/// and cleans redundant blank lines in Markdown.
pub fn auto_format(text: &str) -> String {
    match classify(text) {
        ClipContext::Json => serde_json::from_str::<serde_json::Value>(text.trim()).ok().and_then(|v| serde_json::to_string_pretty(&v).ok()).unwrap_or_else(|| text.to_string()),
        ClipContext::List => text
            .lines()
            .map(|l| {
                let s = l.trim_start();
                let body = s.strip_prefix("• ").or_else(|| s.strip_prefix("· ")).or_else(|| s.strip_prefix("* ")).or_else(|| s.strip_prefix("- "));
                match body {
                    Some(b) => format!("- {}", b.trim()),
                    None => l.trim_end().to_string(),
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
        ClipContext::Code => {
            let t = text.trim();
            if t.starts_with("```") {
                return t.to_string();
            }
            let min_indent = text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let dedented: Vec<&str> = text.lines().map(|l| if l.len() >= min_indent { &l[min_indent..] } else { l.trim_start() }).collect();
            format!("```\n{}\n```", dedented.join("\n").trim())
        }
        ClipContext::Html => strip_html_tags(text),
        _ => {
            let mut out = Vec::new();
            let mut blank = false;
            for line in text.lines() {
                let trimmed = line.trim_end();
                if trimmed.is_empty() {
                    if !blank {
                        out.push(String::new());
                        blank = true;
                    }
                } else {
                    out.push(trimmed.to_string());
                    blank = false;
                }
            }
            out.join("\n").trim().to_string()
        }
    }
}

pub fn strip_html_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Produce instant context-aware smart actions for a copied text snippet.
pub fn smart_actions(text: &str) -> Vec<SmartAction> {
    let t = text.trim();
    match classify(t) {
        ClipContext::EmailMessage => vec![
            SmartAction { label: tr("Reply: Got it").into(), output: "Thanks, got it!".into(), ask_ai: false },
            SmartAction { label: tr("Reply: Sounds good").into(), output: "Sounds good, let's do it.".into(), ask_ai: false },
            SmartAction { label: tr("Reply: Will follow up").into(), output: "Thanks for reaching out. I'll look into this and get back to you shortly.".into(), ask_ai: false },
            SmartAction { label: tr("Draft reply with AI").into(), output: format!("Write a concise, polite reply to this email:\n\n{t}"), ask_ai: true },
        ],
        ClipContext::Url => {
            let clean = strip_tracking_url(t);
            let host = clean.split_once("://").map_or(clean.as_str(), |x| x.1).split('/').next().unwrap_or("link").trim_start_matches("www.");
            let mut v = vec![SmartAction { label: tr("Markdown link").into(), output: format!("[{host}]({clean})"), ask_ai: false }];
            if clean != t {
                v.insert(0, SmartAction { label: tr("Clean URL").into(), output: clean, ask_ai: false });
            }
            v
        }
        ClipContext::Json => {
            let mut v = vec![];
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(t) {
                if let Ok(pretty) = serde_json::to_string_pretty(&val) {
                    v.push(SmartAction { label: tr("Pretty JSON").into(), output: pretty, ask_ai: false });
                }
                if let Ok(mini) = serde_json::to_string(&val) {
                    v.push(SmartAction { label: tr("Minify JSON").into(), output: mini, ask_ai: false });
                }
            }
            v
        }
        ClipContext::Color => {
            if let Some(c) = Color::parse(t) {
                let (r, g, b) = ((c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8);
                vec![SmartAction { label: tr("Copy RGB").into(), output: format!("rgb({r}, {g}, {b})"), ask_ai: false }]
            } else {
                vec![]
            }
        }
        ClipContext::Html => vec![SmartAction { label: tr("Plain text").into(), output: strip_html_tags(t), ask_ai: false }],
        ClipContext::List | ClipContext::Code | ClipContext::Markdown => vec![SmartAction { label: tr("Auto-format").into(), output: auto_format(t), ask_ai: false }],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_email_and_suggests_quick_replies() {
        let email = "Hi Alex,\nCan we move the review to 3pm?\nBest regards,\nSam";
        assert_eq!(classify(email), ClipContext::EmailMessage);
        let acts = smart_actions(email);
        assert!(acts.len() >= 4);
        assert!(acts.iter().any(|a| a.ask_ai));
    }

    #[test]
    fn strips_tracking_params_and_formats_lists_and_code() {
        assert_eq!(strip_tracking_url("https://example.com/post?id=7&utm_source=x&fbclid=123"), "https://example.com/post?id=7");
        assert_eq!(auto_format("• first\n* second\n· third"), "- first\n- second\n- third");
        assert!(auto_format("    fn main() {\n        println!(\"hi\");\n    }").starts_with("```\nfn main()"));
    }
}
