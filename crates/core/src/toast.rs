//! What a notification says and shows, taken from its original text (XML).
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// How a toast body or action button is activated by Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActivationType {
    #[default]
    Foreground,
    Background,
    Protocol,
    System,
}
impl ActivationType {
    pub fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("background") {
            Self::Background
        } else if s.eq_ignore_ascii_case("protocol") {
            Self::Protocol
        } else if s.eq_ignore_ascii_case("system") {
            Self::System
        } else {
            Self::Foreground
        }
    }
}

/// Visual emphasis hint on a Windows toast button (`hint-buttonStyle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ButtonStyle {
    #[default]
    Normal,
    Success,
    Critical,
}
impl ButtonStyle {
    fn parse(s: &str) -> Self {
        if s.eq_ignore_ascii_case("success") {
            Self::Success
        } else if s.eq_ignore_ascii_case("critical") {
            Self::Critical
        } else {
            Self::Normal
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectionOption {
    pub id: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ToastInput {
    Text {
        id: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        placeholder: String,
        #[serde(default)]
        default: String,
    },
    Selection {
        id: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        default: String,
        #[serde(default)]
        options: Vec<SelectionOption>,
    },
}
impl ToastInput {
    pub fn id(&self) -> &str {
        match self {
            Self::Text { id, .. } | Self::Selection { id, .. } => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToastAction {
    pub content: String,
    pub arguments: String,
    #[serde(default)]
    pub activation: ActivationType,
    /// Input id this button is attached to (`hint-inputId`, e.g. WhatsApp quick-reply Send).
    #[serde(default)]
    pub input_id: Option<String>,
    /// True when `placement="contextMenu"`.
    #[serde(default)]
    pub context_menu: bool,
    #[serde(default)]
    pub style: ButtonStyle,
    #[serde(default)]
    pub tooltip: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToastProgress {
    #[serde(default)]
    pub title: String,
    /// `None` means indeterminate progress.
    pub value: Option<f32>,
    #[serde(default)]
    pub value_text: String,
    #[serde(default)]
    pub status: String,
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// Complete structured representation of a Windows `ToastGeneric` XML payload.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParsedToast {
    pub title: String,
    pub body: String,
    pub attribution: String,
    pub face: Option<Face>,
    pub hero: Option<String>,
    pub link: Option<String>,
    pub launch: String,
    pub launch_type: ActivationType,
    pub progress: Option<ToastProgress>,
    pub inputs: Vec<ToastInput>,
    pub actions: Vec<ToastAction>,
}

/// Parse a Windows toast XML payload (optionally substituting `{key}` data bindings from `NotificationData`).
pub fn parse(xml: &str, data: Option<&BTreeMap<String, String>>) -> ParsedToast {
    let mut out = ParsedToast::default();

    // <toast launch="..." activationType="...">
    if let Some(i) = find_tag(xml, "toast") {
        let after = &xml[i + 6..];
        if let Some(end) = end_of_tag(after) {
            let tag = &after[..end];
            if tag.is_empty() || tag.starts_with(char::is_whitespace) {
                out.launch_type = attr(tag, "activationType").map_or(ActivationType::Foreground, |s| ActivationType::parse(&s));
                if let Some(l) = attr(tag, "launch") {
                    out.launch = l;
                }
                if out.launch_type == ActivationType::Protocol && is_link(&out.launch) {
                    out.link = Some(out.launch.clone());
                }
            }
        }
    }

    // Visual section (text, images, progress)
    let visual = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    let mut texts = vec![];
    let mut rest = visual;
    while let Some(i) = find_tag(rest, "text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let raw = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        let words = resolve_data(&raw, data).replace("\r\n", "\n");
        rest = &after[n..];
        if words.is_empty() {
            continue;
        }
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("attribution")) {
            if out.attribution.is_empty() {
                out.attribution = words;
            }
        } else {
            texts.push(words);
        }
    }
    if !texts.is_empty() {
        out.title = texts.remove(0);
        out.body = texts.join("\n");
    }

    // Images in visual section: appLogoOverride -> face, hero / inline -> hero
    let mut inline_img = None;
    let mut rest = visual;
    while let Some(i) = find_tag(rest, "image") {
        rest = &rest[i + 6..];
        let Some(end) = end_of_tag(rest) else { break };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        let Some(path) = attr(tag, "src").and_then(|s| file(&s)) else { continue };
        match attr(tag, "placement").as_deref() {
            Some(p) if p.eq_ignore_ascii_case("appLogoOverride") => {
                if out.face.is_none() {
                    out.face = Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
                }
            }
            Some(p) if p.eq_ignore_ascii_case("hero") && out.hero.is_none() => {
                out.hero = Some(path);
            }
            None if inline_img.is_none() => {
                inline_img = Some(path);
            }
            _ => {}
        }
    }
    if out.hero.is_none() {
        out.hero = inline_img;
    }

    // Progress bar inside visual section
    if let Some(i) = find_tag(visual, "progress") {
        let after = &visual[i + 9..];
        if let Some(end) = end_of_tag(after) {
            let tag = &after[..end];
            let title = attr(tag, "title").map(|s| resolve_data(&s, data)).unwrap_or_default();
            let status = attr(tag, "status").map(|s| resolve_data(&s, data)).unwrap_or_default();
            let value_text = attr(tag, "valueStringOverride").map(|s| resolve_data(&s, data)).unwrap_or_default();
            let raw_val = attr(tag, "value").map(|s| resolve_data(&s, data)).unwrap_or_default();
            let value = if raw_val.eq_ignore_ascii_case("indeterminate") { None } else { raw_val.trim().parse::<f32>().ok().map(|v| v.clamp(0.0, 1.0)) };
            if value.is_some() || raw_val.eq_ignore_ascii_case("indeterminate") || !status.is_empty() || !title.is_empty() {
                out.progress = Some(ToastProgress { title, value, value_text, status });
            }
        }
    }

    // Actions section (<input> and <action>)
    if let Some(a_start) = find_tag(xml, "actions") {
        let after_open = &xml[a_start + 8..];
        if let Some(open_end) = end_of_tag(after_open) {
            let body = &after_open[open_end + 1..];
            let actions_xml = &body[..body.find("</actions").unwrap_or(body.len())];

            // Parse <input> elements
            let mut rest = actions_xml;
            while let Some(i) = find_tag(rest, "input") {
                rest = &rest[i + 6..];
                let Some(end) = end_of_tag(rest) else { break };
                let tag = &rest[..end];
                let self_closing = tag.trim_end().ends_with('/');
                let after = &rest[end + 1..];
                let (inner, next) = if self_closing {
                    ("", after)
                } else if let Some(close) = after.find("</input") {
                    (&after[..close], &after[close + 7..])
                } else {
                    ("", after)
                };
                rest = next;

                let Some(id) = attr(tag, "id").filter(|s| !s.is_empty()) else { continue };
                let kind = attr(tag, "type").unwrap_or_else(|| "text".into());
                let title = attr(tag, "title").unwrap_or_default();
                let default = attr(tag, "defaultInput").unwrap_or_default();
                if kind.eq_ignore_ascii_case("selection") {
                    let mut options = vec![];
                    let mut srest = inner;
                    while let Some(si) = find_tag(srest, "selection") {
                        srest = &srest[si + 10..];
                        let Some(send) = end_of_tag(srest) else { break };
                        let stag = &srest[..send];
                        srest = &srest[send + 1..];
                        if let (Some(sid), Some(content)) = (attr(stag, "id"), attr(stag, "content")) {
                            if !sid.is_empty() && !content.is_empty() {
                                options.push(SelectionOption { id: sid, content });
                            }
                        }
                    }
                    if !options.is_empty() {
                        out.inputs.push(ToastInput::Selection { id, title, default, options });
                    }
                } else if kind.eq_ignore_ascii_case("text") {
                    let placeholder = attr(tag, "placeHolderContent").or_else(|| attr(tag, "placeholderContent")).unwrap_or_default();
                    out.inputs.push(ToastInput::Text { id, title, placeholder, default });
                }
            }

            // Parse <action> elements
            let mut rest = actions_xml;
            while let Some(i) = find_tag(rest, "action") {
                rest = &rest[i + 7..];
                let Some(end) = end_of_tag(rest) else { break };
                let tag = &rest[..end];
                rest = &rest[end + 1..];

                let activation = attr(tag, "activationType").map_or(ActivationType::Foreground, |s| ActivationType::parse(&s));
                let arguments = attr(tag, "arguments").unwrap_or_default();
                let mut content = attr(tag, "content").unwrap_or_default();
                if content.is_empty() && activation == ActivationType::System {
                    if arguments.eq_ignore_ascii_case("snooze") {
                        content = "Snooze".into();
                    } else if arguments.eq_ignore_ascii_case("dismiss") {
                        content = "Dismiss".into();
                    }
                }
                let input_id = attr(tag, "hint-inputId").filter(|s| !s.is_empty());
                if content.is_empty() && input_id.is_none() {
                    continue;
                }
                let context_menu = attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("contextMenu"));
                let style = attr(tag, "hint-buttonStyle").map_or(ButtonStyle::Normal, |s| ButtonStyle::parse(&s));
                let tooltip = attr(tag, "hint-toolTip").unwrap_or_default();
                out.actions.push(ToastAction { content, arguments, activation, input_id, context_menu, style, tooltip });
            }
        }
    }

    out
}

fn resolve_data(s: &str, data: Option<&BTreeMap<String, String>>) -> String {
    let Some(map) = data else { return s.to_string() };
    if let Some(key) = s.trim().strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
        if let Some(val) = map.get(key) {
            return val.clone();
        }
    }
    s.to_string()
}

/// Find the start index of `<name` followed by whitespace, `>`, or `/`.
fn find_tag(hay: &str, name: &str) -> Option<usize> {
    let needle = format!("<{name}");
    let mut at = 0;
    while let Some(rel) = hay[at..].find(&needle) {
        let i = at + rel;
        let next = hay[i + needle.len()..].chars().next();
        if matches!(next, Some(c) if c.is_whitespace() || c == '>' || c == '/') {
            return Some(i);
        }
        at = i + needle.len();
    }
    None
}

/// Extract `ToastActivatorCLSID` for `app_id` from a packaged app's `AppxManifest.xml`.
pub fn parse_manifest_toast_clsid(manifest_xml: &str, app_id: &str) -> Option<String> {
    let mut rest = manifest_xml;
    let mut fallback = None;
    while let Some(i) = find_tag(rest, "Application") {
        let after = &rest[i + 12..];
        let Some(open_end) = end_of_tag(after) else { break };
        let app_tag = &after[..open_end];
        let body = &after[open_end + 1..];
        let end_idx = body.find("</Application").unwrap_or(body.len());
        let app_body = &body[..end_idx];
        rest = &body[end_idx..];

        let id_matches = attr(app_tag, "Id").is_some_and(|id| id.eq_ignore_ascii_case(app_id));
        if let Some(clsid) = find_toast_clsid_in(app_body) {
            if id_matches {
                return Some(clsid);
            }
            if fallback.is_none() {
                fallback = Some(clsid);
            }
        }
    }
    fallback.or_else(|| find_toast_clsid_in(manifest_xml))
}

fn find_toast_clsid_in(xml: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(i) = rest.find("ToastNotificationActivation") {
        let before = &rest[..i];
        let ok_prefix = before.ends_with('<') || before.ends_with(':');
        let after = &rest[i + "ToastNotificationActivation".len()..];
        rest = after;
        if !ok_prefix {
            continue;
        }
        let Some(end) = end_of_tag(after) else { break };
        let tag = &after[..end];
        if let Some(clsid) = attr(tag, "ToastActivatorCLSID") {
            let trimmed = clsid.trim().trim_matches(|c| c == '{' || c == '}');
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// The words in it, one entry for each piece of text that is not empty.
pub fn lines(xml: &str) -> Vec<String> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let words = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        rest = &after[n..];
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            out.push(words.replace("\r\n", "\n"));
        }
    }
    out
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
/// Prefers `appLogoOverride`, falling back to a `hero` image (such as a screenshot preview) when absent.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    let mut hero = None;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..end_of_tag(rest)?];
        let Some(place) = attr(tag, "placement") else { continue };
        if place.eq_ignore_ascii_case("appLogoOverride") {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
        if hero.is_none() && place.eq_ignore_ascii_case("hero") {
            if let Some(path) = attr(tag, "src").and_then(|s| file(&s)) {
                hero = Some(Face { path, round: false });
            }
        }
    }
    hero
}

/// Whether a top-level window is Windows' native bottom-right toast banner host (`ShellExperienceHost` `CoreWindow`),
/// matched by class, host executable and geometry so it works in every Windows language without touching other shell flyouts.
pub fn is_native_toast_window(class: &str, exe: &str, title: &str, width: i32, height: i32, screen_height: i32) -> bool {
    if class != "Windows.UI.Core.CoreWindow" || width <= 100 {
        return false;
    }
    let base = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    if !base.eq_ignore_ascii_case("shellexperiencehost.exe") {
        return false;
    }
    if screen_height > 0 && height >= (screen_height * 85) / 100 {
        return false;
    }
    let t = title.trim().to_ascii_lowercase();
    !matches!(t.as_str(), "windows shell experience host" | "action center" | "notification center" | "control center" | "quick settings")
}

/// Whether a notification sender belongs to Windows Snipping Tool / screen capture.
pub fn is_snipping_aumid(aumid: &str) -> bool {
    let low = aumid.trim().to_ascii_lowercase();
    if low.starts_with("microsoft.screensketch") || low.starts_with("microsoft.windows.shell.screenclipping") || low.starts_with("windows.systemtoast.screencapture") {
        return true;
    }
    let base = low.rsplit(['\\', '/']).next().unwrap_or(&low);
    let stem = base.strip_suffix(".exe").unwrap_or(base);
    stem.starts_with("snippingtool") || stem.starts_with("screensketch")
}

/// Deduplicates a balloon/Phone-Link echo of the same text within a short window,
/// without swallowing two genuinely distinct notifications (different non-zero IDs) from the same app.
pub fn suppress_duplicate_toast(last_id: u32, last_aumid: &str, last_text: &str, id: u32, aumid: &str, text: &str, within_window: bool) -> bool {
    if !within_window || last_text != text {
        return false;
    }
    if id != 0 && id == last_id {
        return true;
    }
    id == 0 || last_id == 0 || !aumid.eq_ignore_ascii_case(last_aumid)
}

/// Where a click on it leads, if that is an address anybody can open. Everything else in `launch` is
/// for the program that sent it.
pub fn link(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<toast")? + 6..];
    let tag = &rest[..end_of_tag(rest)?];
    if !tag.starts_with(char::is_whitespace) || !attr(tag, "activationType")?.eq_ignore_ascii_case("protocol") {
        return None;
    }
    attr(tag, "launch").filter(|l| is_link(l))
}

/// Public safety check for protocol URIs in toast launch/action arguments.
pub fn is_safe_link(s: &str) -> bool {
    is_link(s)
}

/// `ms-settings:…`, `https://…`, or safe app deep links, never files, shell commands, scripts,
/// SMB/search handlers, Office/installer launchers, or control characters.
fn is_link(s: &str) -> bool {
    if s.is_empty() || s.trim() != s || s.chars().any(char::is_control) {
        return false;
    }
    let Some((scheme, rest)) = s.split_once(':') else { return false };
    // One letter is a drive.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    if !named {
        return false;
    }
    const BLOCKED: &[&str] = &[
        "file",
        "shell",
        "search",
        "search-ms",
        "ms-msdt",
        "ms-appinstaller",
        "ms-officecmd",
        "ms-cxh",
        "ms-cxh-full",
        "ms-word",
        "ms-excel",
        "ms-powerpoint",
        "ms-visio",
        "ms-project",
        "ms-publisher",
        "ms-access",
        "ms-spd",
        "ms-infopath",
        "ms-hta",
        "mshta",
        "mhtml",
        "mk",
        "res",
        "its",
        "javascript",
        "vbscript",
        "jscript",
        "data",
        "blob",
        "about",
        "view-source",
        "filesystem",
        "smb",
        "cifs",
        "dav",
        "webdav",
        "ldap",
        "ldaps",
        "ftp",
        "ftps",
        "sftp",
        "telnet",
        "rlogin",
        "ssh",
        "rdp",
        "ms-rd",
        "vnc",
        "cmd",
        "powershell",
        "wscript",
        "cscript",
        "rundll32",
    ];
    if BLOCKED.iter().any(|n| scheme.eq_ignore_ascii_case(n)) {
        return false;
    }
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        return rest.starts_with("//") && rest.len() > 2;
    }
    true
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let i = at + tag[at..].find(name)?;
        at = i + name.len();
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = &v[1..];
        return Some(plain(&v[..v.find(q)?]));
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x).iter().all(|l| l == "&"), "{x}");
        }
    }
    #[test]
    fn parses_whatsapp_inline_reply_and_context_menu() {
        let xml = r#"<toast launch="action=Click&amp;key=msg%3A123"><visual><binding template="ToastGeneric"><text>Group Chat</text><text>Alice: Hello!</text><text placement="attribution">WhatsApp</text><image src="C:\Temp\avatar.png" placement="appLogoOverride" hint-crop="circle"/></binding></visual><actions><input id="quickReplyInputBoxId" type="text" placeHolderContent="Type a reply" /><action content="Send" arguments="action=Reply&amp;key=msg%3A123" activationType="background" hint-inputId="quickReplyInputBoxId" /><action content="Mute chat for 8 hours" arguments="action=Mute" activationType="background" placement="contextMenu" /></actions></toast>"#;
        let p = parse(xml, None);
        assert_eq!(p.title, "Group Chat");
        assert_eq!(p.body, "Alice: Hello!");
        assert_eq!(p.attribution, "WhatsApp");
        assert_eq!(p.launch, "action=Click&key=msg%3A123");
        assert_eq!(p.launch_type, ActivationType::Foreground);
        assert_eq!(p.link, None);
        assert_eq!(p.face, Some(Face { path: r"C:\Temp\avatar.png".into(), round: true }));
        assert_eq!(p.inputs, vec![ToastInput::Text { id: "quickReplyInputBoxId".into(), title: String::new(), placeholder: "Type a reply".into(), default: String::new() }]);
        assert_eq!(p.actions.len(), 2);
        assert_eq!(p.actions[0].content, "Send");
        assert_eq!(p.actions[0].arguments, "action=Reply&key=msg%3A123");
        assert_eq!(p.actions[0].activation, ActivationType::Background);
        assert_eq!(p.actions[0].input_id.as_deref(), Some("quickReplyInputBoxId"));
        assert!(!p.actions[0].context_menu);
        assert_eq!(p.actions[1].content, "Mute chat for 8 hours");
        assert!(p.actions[1].context_menu);
    }
    #[test]
    fn parses_buttons_selection_progress_and_hero() {
        let xml = r#"<toast launch="nvidiaapp://route/#rewards" activationType="protocol"><visual><binding template="ToastGeneric"><text>Update</text><text>Downloading...</text><image placement="hero" src="file:///C:/Temp/preview.png"/><progress title="Download" value="{pct}" valueStringOverride="{pctText}" status="{status}"/></binding></visual><actions><input id="snoozeTime" type="selection" defaultInput="15"><selection id="5" content="5 min"/><selection id="15" content="15 min"/></input><action activationType="system" arguments="snooze" hint-inputId="snoozeTime" content=""/><action content="View" arguments="nvidiaapp://route/#rewards" activationType="protocol" hint-buttonStyle="Success"/><action content="Cancel" arguments="cancel" hint-buttonStyle="Critical"/></actions></toast>"#;
        let data = BTreeMap::from([("pct".into(), "0.65".into()), ("pctText".into(), "65%".into()), ("status".into(), "Almost done".into())]);
        let p = parse(xml, Some(&data));
        assert_eq!(p.link.as_deref(), Some("nvidiaapp://route/#rewards"));
        assert_eq!(p.hero.as_deref(), Some(r"C:\Temp\preview.png"));
        let prog = p.progress.unwrap();
        assert_eq!(prog.title, "Download");
        assert_eq!(prog.value, Some(0.65));
        assert_eq!(prog.value_text, "65%");
        assert_eq!(prog.status, "Almost done");
        assert_eq!(p.inputs.len(), 1);
        match &p.inputs[0] {
            ToastInput::Selection { id, default, options, .. } => {
                assert_eq!(id, "snoozeTime");
                assert_eq!(default, "15");
                assert_eq!(options.len(), 2);
            }
            _ => panic!("expected selection"),
        }
        assert_eq!(p.actions.len(), 3);
        assert_eq!(p.actions[0].content, "Snooze");
        assert_eq!(p.actions[0].activation, ActivationType::System);
        assert_eq!(p.actions[1].style, ButtonStyle::Success);
        assert_eq!(p.actions[2].style, ButtonStyle::Critical);
    }
    #[test]
    fn parses_manifest_toast_clsid() {
        let xml = r#"<Package><Applications><Application Id="App" Executable="WhatsApp.Root.exe"><Extensions><desktop:Extension Category="windows.toastNotificationActivation"><desktop:ToastNotificationActivation ToastActivatorCLSID="bebd6a5e-1b14-4a57-a195-c772d28b6d15" /></desktop:Extension></Extensions></Application></Applications></Package>"#;
        assert_eq!(parse_manifest_toast_clsid(xml, "App").as_deref(), Some("bebd6a5e-1b14-4a57-a195-c772d28b6d15"));
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\shot.png"/></toast>"#), f(r"C:\shot.png", false));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
    }

    #[test]
    fn identifies_native_toast_windows_in_any_language() {
        let host = r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe";
        assert!(is_native_toast_window("Windows.UI.Core.CoreWindow", host, "New notification", 396, 0, 1080));
        assert!(is_native_toast_window("Windows.UI.Core.CoreWindow", host, "Nowe powiadomienie", 396, 148, 1080));
        // The 1x1 sentinel and full-height shell flyouts must never be hidden.
        assert!(!is_native_toast_window("Windows.UI.Core.CoreWindow", host, "Windows Shell Experience Host", 1, 1, 1080));
        assert!(!is_native_toast_window("Windows.UI.Core.CoreWindow", host, "Action center", 396, 980, 1080));
        assert!(!is_native_toast_window("Windows.UI.Core.CoreWindow", host, "New notification", 396, 1000, 1080));
        // Other UWP processes are untouched.
        assert!(!is_native_toast_window("Windows.UI.Core.CoreWindow", r"C:\Windows\SystemApps\StartMenuExperienceHost\StartMenuExperienceHost.exe", "Start", 500, 500, 1080));
        assert!(!is_native_toast_window("ApplicationFrameWindow", host, "New notification", 396, 140, 1080));
    }

    #[test]
    fn identifies_snipping_aumids() {
        assert!(is_snipping_aumid("Microsoft.ScreenSketch_8wekyb3d8bbwe!App"));
        assert!(is_snipping_aumid("Windows.SystemToast.ScreenCapture"));
        assert!(is_snipping_aumid(r"C:\Program Files\WindowsApps\SnippingTool.exe"));
        assert!(!is_snipping_aumid("Discord"));
    }

    #[test]
    fn dedup_keeps_distinct_same_app_notifications() {
        // Two screenshots in a row have identical text but distinct Windows notification IDs: both must show.
        assert!(!suppress_duplicate_toast(10, "Microsoft.ScreenSketch_8wekyb3d8bbwe!App", "Screenshot copied", 11, "Microsoft.ScreenSketch_8wekyb3d8bbwe!App", "Screenshot copied", true));
        // Same notification ID repeated is suppressed.
        assert!(suppress_duplicate_toast(10, "Microsoft.ScreenSketch_8wekyb3d8bbwe!App", "Screenshot copied", 10, "Microsoft.ScreenSketch_8wekyb3d8bbwe!App", "Screenshot copied", true));
        // Tray balloon (id 0) echoed as Windows toast (id 12) is suppressed.
        assert!(suppress_duplicate_toast(0, "Discord", "Hi", 12, "Discord", "Hi", true));
        // Phone Link + desktop app duplicate (different AUMID) is suppressed.
        assert!(suppress_duplicate_toast(10, "Discord", "Hi", 12, "Microsoft.YourPhone_8wekyb3d8bbwe!App", "Hi", true));
        // Outside window is never suppressed.
        assert!(!suppress_duplicate_toast(0, "Discord", "Hi", 12, "Discord", "Hi", false));
    }
    #[test]
    fn finds_where_a_click_leads() {
        let to = |l: &str| Some(l.to_string());
        assert_eq!(link(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), to("ms-settings:printers"));
        assert_eq!(link("<?xml version='1.0'?><toast launch='https://example.com/?a=1&amp;b=>' scenario='reminder' activationType = 'Protocol'/>"), to("https://example.com/?a=1&b=>"));
        for x in [
            "",
            "<toast",
            "<toast>",
            "<toasts activationType=\"protocol\" launch=\"a-b:c\"/>",
            // Only the program itself knows what this means.
            r#"<toast launch="ms-settings:printers"/>"#,
            r#"<toast activationType="foreground" launch="ms-settings:printers"/>"#,
            r#"<toast activationType="protocol"/>"#,
            // A button leads somewhere else than the notification.
            r#"<toast><actions><action activationType="protocol" launch="ms-settings:printers"/></actions></toast>"#,
            // Nothing that would start a program or open a file.
            r#"<toast activationType="protocol" launch=""/>"#,
            r#"<toast activationType="protocol" launch="calc.exe"/>"#,
            r#"<toast activationType="protocol" launch="C:\Windows\notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="\\server\a.exe"/>"#,
            r#"<toast activationType="protocol" launch="File:///C:/Windows/notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="shell:AppsFolder\x"/>"#,
            r#"<toast activationType="protocol" launch="ms-msdt:/id PCWDiagnostic"/>"#,
            r#"<toast activationType="protocol" launch="search-ms:query=x&amp;crumb=location:\\evil\share"/>"#,
            r#"<toast activationType="protocol" launch="ms-appinstaller:?source=https://evil.example/a.msix"/>"#,
            r#"<toast activationType="protocol" launch="javascript:alert(1)"/>"#,
            r#"<toast activationType="protocol" launch="smb://evil/share"/>"#,
            r#"<toast activationType="protocol" launch="ms-word:ofe|u|https://evil.example/doc.docx"/>"#,
            r#"<toast activationType="protocol" launch="https:no-slashes"/>"#,
            "<toast activationType=\"protocol\" launch=\"https://example.com/\r\nfoo\"/>",
            r#"<toast activationType="protocol" launch=" ms-settings:printers"/>"#,
            r#"<toast activationType="protocol" launch="1a:b"/>"#,
        ] {
            assert_eq!(link(x), None, "{x}");
        }
        // Safe app deep links and settings pages still work.
        assert_eq!(link(r#"<toast activationType="protocol" launch="discord://channels/1/2"/>"#), to("discord://channels/1/2"));
        assert_eq!(link(r#"<toast activationType="protocol" launch="mailto:hi@example.com"/>"#), to("mailto:hi@example.com"));
    }
    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
}
