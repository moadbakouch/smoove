//! What a notification says and shows, taken from its original text (XML).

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

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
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
