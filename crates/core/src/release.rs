//! New versions: what GitHub says about the newest one, and what is remembered from one run to the next.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Where releases come from.
pub const REPO: &str = "moadbakouch/smoove";
/// The file of a release that is the program.
const FILE: &str = "smoove.exe";
/// Soft patches: small fixes for a version that is out. They are no releases, but every one is on this list.
pub const PATCHES: &str = "https://github.com/moadbakouch/smoove/blob/main/SOFTPATCHES.md";
/// The branch with the newest of them, and what it is.
const PATCH_FILES: &str = "https://raw.githubusercontent.com/moadbakouch/smoove/softpatches/";
pub fn patch_note() -> String {
    format!("{PATCH_FILES}latest.json")
}
/// Which soft patch of its version is running; 0 for the version as it was released. Set while building.
pub fn own_patch() -> u32 {
    option_env!("SMOOVE_PATCH").and_then(|p| p.parse().ok()).unwrap_or(0)
}
/// `0.3.0`, or `0.3.0+2` with the second soft patch.
pub fn name(v: Version, patch: u32) -> String {
    if patch == 0 {
        v.to_string()
    } else {
        format!("{v}+{patch}")
    }
}
pub fn own_name() -> String {
    name(Version::own(), own_patch())
}

/// Nothing this program has a reason to be bigger than. Copies up to 1.4.0 stop at 64 MiB.
pub const LARGEST: u64 = 128 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);
impl Version {
    /// `0.2.0`, also with a `v` in front. A beta has more after that and is not for everybody, so it is none.
    pub fn parse(s: &str) -> Option<Version> {
        let mut n = s.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u32>().ok().filter(|_| p.bytes().all(|b| b.is_ascii_digit())));
        let v = Version(n.next()??, n.next()??, n.next()??);
        n.next().is_none().then_some(v)
    }
    /// Worth a word: from 0.3 to 0.4. Whatever only raises the last number comes and goes quietly.
    pub fn is_big_after(self, was: Version) -> bool {
        (self.0, self.1) > (was.0, was.1)
    }
    /// The one that is running.
    pub fn own() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_default()
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    Head(String),
    Item(String),
    Text(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    /// 0, unless it is a soft patch.
    pub patch: u32,
    pub notes: Vec<Note>,
    /// Where the program can be fetched, and the same for somebody who has signed in.
    pub url: String,
    pub api: String,
    pub size: u64,
    /// SHA-256 in small hexadecimal letters.
    pub sum: String,
    pub page: String,
}

/// The answer of `/repos/…/releases/latest`. A release that lacks anything needed to check the file is none.
pub fn read(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if ["draft", "prerelease"].iter().any(|k| v.get(k).and_then(Value::as_bool).unwrap_or(false)) {
        return None;
    }
    let file = v.get("assets")?.as_array()?.iter().find(|a| text(a, "name") == FILE)?;
    let digest = text(file, "digest").to_lowercase();
    let r = Release {
        version: Version::parse(&text(&v, "tag_name"))?,
        patch: 0,
        notes: notes(&text(&v, "body")),
        url: text(file, "browser_download_url"),
        api: text(file, "url"),
        size: file.get("size")?.as_u64()?,
        sum: digest.strip_prefix("sha256:")?.into(),
        page: text(&v, "html_url"),
    };
    let api_prefix = format!("https://api.github.com/repos/{REPO}/releases/assets/");
    let ours = safe_url(&r.url, &format!("https://github.com/{REPO}/releases/download/"))
        && safe_url(&r.api, &api_prefix)
        && r.api[api_prefix.len()..].bytes().all(|b| b.is_ascii_digit())
        && safe_url(&r.page, &format!("https://github.com/{REPO}/releases/"));
    (ours && whole(&r)).then_some(r)
}
/// A GitHub release URL that stays strictly under `prefix` without path traversal, userinfo, queries, or control chars.
fn safe_url(url: &str, prefix: &str) -> bool {
    let Some(rest) = url.strip_prefix(prefix) else { return false };
    !rest.is_empty() && !rest.contains("..") && !rest.chars().any(|c| c.is_control() || c.is_whitespace() || matches!(c, '@' | '?' | '#' | '\\'))
}
/// Can what arrives be checked?
fn whole(r: &Release) -> bool {
    r.sum.len() == 64 && r.sum.bytes().all(|b| b.is_ascii_hexdigit()) && (1..=LARGEST).contains(&r.size)
}
impl Release {
    /// What its `--version` says after the name of the program.
    pub fn name(&self) -> String {
        name(self.version, self.patch)
    }
}
/// The newest soft patch, from its `latest.json`, if it is one for exactly this version and newer than what is running.
/// Where the file is does not depend on what is written there.
pub fn read_patch(json: &str, own: Version, have: u32) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let version = Version::parse(v.get("version")?.as_str()?)?;
    let patch = u32::try_from(v.get("patch")?.as_u64()?).ok()?;
    let r = Release {
        version,
        patch,
        notes: vec![],
        url: format!("{PATCH_FILES}smoove-{version}-{patch}.exe"),
        api: String::new(),
        size: v.get("size")?.as_u64()?,
        sum: v.get("sha256")?.as_str()?.to_lowercase(),
        page: PATCHES.into(),
    };
    (version == own && patch > have && whole(&r)).then_some(r)
}

/// The Markdown of a release as plain lines.
fn notes(md: &str) -> Vec<Note> {
    let mut v: Vec<Note> = vec![];
    // Whether the next line still belongs to the last one.
    let mut on = false;
    for l in md.lines().map(str::trim) {
        if l.is_empty() || l.starts_with("<!--") {
            on = false;
        } else if l.starts_with('#') {
            v.push(Note::Head(plain(l.trim_start_matches('#'))));
            on = false;
        } else if let Some(t) = l.strip_prefix("- ").or(l.strip_prefix("* ")) {
            v.push(Note::Item(plain(t)));
            on = true;
        } else if let (true, Some(Note::Item(t) | Note::Text(t))) = (on, v.last_mut()) {
            *t = format!("{t} {}", plain(l));
        } else {
            v.push(Note::Text(plain(l)));
            on = true;
        }
    }
    v.retain(|n| !matches!(n, Note::Head(t) | Note::Item(t) | Note::Text(t) if t.is_empty()));
    v.truncate(60);
    v
}
/// Without the signs that make words bold, and with links reduced to their words.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let Some((b, c)) = rest[a..].find("](").and_then(|b| Some((a + b, a + b + rest[a + b..].find(')')?))) else { break };
        out += &rest[..a];
        out += &rest[a + 1..b];
        rest = &rest[c + 1..];
    }
    out += rest;
    out.replace(['*', '`'], "").trim().chars().take(400).collect()
}

/// The page on GitHub where a mistake can be reported, with the form filled in as far as we can.
/// `about`: what this copy runs on, a line each. Whoever reports sees all of it before it is sent.
pub fn report(about: &[String]) -> String {
    let form = ["What happened?", "What did you expect?", "How can it be made to happen again?"].map(|q| format!("**{q}**\n\n\n")).concat();
    let about: String = about.iter().map(|l| format!("- {l}\n")).collect();
    format!("https://github.com/{REPO}/issues/new?body={}", crate::search::encode(&format!("{form}---\n{about}")))
}
/// Where in the program it was, from the note a crash leaves behind: only the name of the file and the
/// line, because everything else in there may say something about the computer.
pub fn crash_place(note: &str, own: Version) -> Option<String> {
    let mut lines = note.lines();
    if lines.next()?.split(' ').nth(1).and_then(Version::parse) != Some(own) {
        return None;
    }
    let at = lines.find_map(|l| l.split_once("panicked at "))?.1.trim_end_matches(':');
    let place = at.rsplit(['\\', '/']).next()?;
    place.contains(".rs:").then(|| place.into())
}

/// Version whose post-update interactive feature tour is shown once after updating.
pub const TOUR_VERSION: Version = Version(2, 0, 0);

/// Kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The version that ran last.
    pub ran: String,
    /// The newest one the user was told about.
    pub told: String,
    /// One that did not start and was taken back.
    pub failed: String,
    /// The same one, for as long as it is the newest: it is not tried again without being asked.
    pub refused: String,
    /// When the last crash that was spoken about happened, in seconds since 1970.
    pub crash: i64,
    /// The newest version whose feature tour was already shown or skipped.
    pub toured: String,
    /// The pages of it that were seen, by their names.
    pub seen: Vec<String>,
    /// A small version that came by itself, for as long as nobody was told.
    pub news: String,
    /// A big version whose changes are still to be shown, also after another start.
    pub notes: String,
    /// The privacy text that was accepted, and when, in seconds since 1970.
    pub privacy: u32,
    pub privacy_at: i64,
    /// Whom something was asked, knowing that it goes there.
    pub told_ai: Vec<String>,
    /// True once the user has seen the one-time "What do you want on your bar?" prompt.
    pub bar_prompted: bool,
    /// First-use contextual guides already shown (e.g. "stageflow", "voice", "vertical-bar", "preview").
    pub seen_guides: Vec<String>,
    /// True once the v1.6.1 default `Hide::Covered` migration has run for existing users.
    pub migrated_hide_covered: bool,
    /// The version for which Smoove already offered the one-time startup Admin Helper prompt.
    pub admin_prompted: String,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Updated,
    Failed(String),
}
impl Memory {
    /// Called once at every start: is there something to say about the version now running?
    pub fn begin(&mut self, own: Version) -> Option<News> {
        let was = Version::parse(&std::mem::replace(&mut self.ran, own.to_string()));
        if was.is_some_and(|w| w != own) || !self.failed.is_empty() {
            let small = self.failed.is_empty() && was.is_some_and(|w| own > w && !own.is_big_after(w));
            self.news = if small { own.to_string() } else { String::new() };
            let big = self.failed.is_empty() && was.is_some_and(|w| own.is_big_after(w));
            self.notes = if big { own.to_string() } else { String::new() };
        }
        match std::mem::take(&mut self.failed) {
            f if !f.is_empty() => {
                self.refused = f.clone();
                // One that was never announced is not missed either.
                Version::parse(&f).is_some_and(|v| v.is_big_after(own)).then_some(News::Failed(f))
            }
            _ => was.filter(|w| own.is_big_after(*w)).map(|_| News::Updated),
        }
    }
    /// Whether somebody still has to hear that this small version is here.
    pub fn has_news(&self, own: Version) -> bool {
        self.news == own.to_string()
    }
    /// Whether what is new in this big version was not shown yet.
    pub fn has_notes(&self, own: Version) -> bool {
        self.notes == own.to_string()
    }
    /// True if Smoove has not yet offered the one-time Admin Helper prompt on this version.
    pub fn needs_admin_prompt(&self, own: Version) -> bool {
        self.admin_prompted != own.to_string()
    }
    /// Whether this version is still news. It is only once, and 0.4.1 is none after 0.4.0.
    pub fn tell(&mut self, v: Version) -> bool {
        let new = Version::parse(&self.told).is_none_or(|t| v.is_big_after(t));
        if new {
            self.told = v.to_string();
        }
        new
    }
    /// Whether the major-update feature tour should be opened for `own`.
    pub fn needs_tour(&self, own: Version) -> bool {
        own >= TOUR_VERSION && Version::parse(&self.toured).is_none_or(|t| t < TOUR_VERSION)
    }
    /// Record that the user has seen or skipped the tour for `own`.
    pub fn mark_toured(&mut self, own: Version) -> bool {
        let s = own.to_string();
        if self.toured != s {
            self.toured = s;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(change: impl Fn(&mut Value)) -> Option<Release> {
        let mut v = serde_json::json!({
            "tag_name": "v0.3.0", "draft": false, "prerelease": false, "html_url": "https://github.com/moadbakouch/smoove/releases/tag/v0.3.0",
            "body": "## New\r\n\r\n- **Updates** from the [program](https://x.y/z) itself,\r\n  with `notes`\r\n* Second\r\n\r\nThanks!\r\n",
            "assets": [{
                "name": "smoove.exe", "size": 3000000, "digest": "sha256:BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD",
                "url": "https://api.github.com/repos/moadbakouch/smoove/releases/assets/1",
                "browser_download_url": "https://github.com/moadbakouch/smoove/releases/download/v0.3.0/smoove.exe",
            }],
        });
        change(&mut v);
        read(&v.to_string())
    }

    #[test]
    fn versions() {
        let v = |s| Version::parse(s);
        assert_eq!(v("v0.2.10"), Some(Version(0, 2, 10)));
        assert!(v("0.2.10") > v("0.2.9") && v("1.0.0") > v("0.99.99"));
        for bad in ["", "v", "1.2", "1.2.3.4", "0.3.0-beta", "1.+2.3", "1.2.99999999999"] {
            assert_eq!(v(bad), None, "{bad}");
        }
        assert_eq!(Version::own().to_string(), env!("CARGO_PKG_VERSION"));
    }
    #[test]
    fn soft_patches() {
        let own = Version(0, 3, 1);
        let sum = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        let read = |version: &str, patch: Value, size: u64, sum: &str, have| read_patch(&serde_json::json!({ "version": version, "patch": patch, "size": size, "sha256": sum }).to_string(), own, have);
        let r = read("0.3.1", 2.into(), 4_000_000, sum, 1).unwrap();
        assert_eq!((r.name().as_str(), r.sum.as_str()), ("0.3.1+2", sum.to_lowercase().as_str()));
        assert_eq!(r.url, "https://raw.githubusercontent.com/moadbakouch/smoove/softpatches/smoove-0.3.1-2.exe");
        // For another version, one that is there already, and what cannot be checked.
        assert!(read("0.3.0", 2.into(), 1, sum, 0).is_none() && read("0.4.0", 2.into(), 1, sum, 0).is_none());
        assert!(read("0.3.1", 2.into(), 1, sum, 2).is_none() && read("0.3.1", 0.into(), 1, sum, 0).is_none());
        assert!(read("0.3.1", 2.into(), 0, sum, 0).is_none() && read("0.3.1", 2.into(), LARGEST + 1, sum, 0).is_none() && read("0.3.1", 2.into(), 1, "abc", 0).is_none());
        assert!(read("0.3.1", (-1).into(), 1, sum, 0).is_none() && read("0.3.1", "2".into(), 1, sum, 0).is_none() && read_patch("404: Not Found", own, 0).is_none());
        assert_eq!((name(own, 0), name(own, 3)), ("0.3.1".into(), "0.3.1+3".into()));
    }
    /// Nobody is told about a soft patch, but the next version is still news after one.
    #[test]
    fn soft_patches_are_quiet() {
        let mut m = Memory { ran: "0.3.1".into(), ..Default::default() };
        assert_eq!(m.begin(Version(0, 3, 1)), None);
        m.failed = "0.3.1+2".into();
        assert_eq!((m.begin(Version(0, 3, 1)), m.refused.as_str()), (None, "0.3.1+2"));
        assert_eq!(m.begin(Version(0, 4, 0)), Some(News::Updated));
    }
    #[test]
    fn a_release() {
        let r = answer(|_| {}).unwrap();
        assert_eq!((r.version, r.size), (Version(0, 3, 0), 3_000_000));
        assert!(r.sum.starts_with("ba7816bf"));
        assert_eq!(r.notes, [Note::Head("New".into()), Note::Item("Updates from the program itself, with notes".into()), Note::Item("Second".into()), Note::Text("Thanks!".into())]);
    }
    /// Whatever cannot be checked, or comes from somewhere else, is not offered.
    #[test]
    fn not_a_release() {
        assert_eq!(answer(|v| v["prerelease"] = true.into()), None);
        assert_eq!(answer(|v| v["assets"][0]["name"] = "smoove-arm64.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = Value::Null), None);
        assert_eq!(answer(|v| v["assets"][0]["digest"] = "sha256:12".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["size"] = (1u64 << 40).into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/fursonek/smooth/releases/download/v0.3.0/smoove.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/moadbakouch/smoove-shell/releases/download/v0.3.0/smoove.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "http://github.com/moadbakouch/smoove/releases/download/v0.3.0/smoove.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/moadbakouch/smoove/releases/download/v0.3.0/../../evil/smoove.exe".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["browser_download_url"] = "https://github.com/moadbakouch/smoove/releases/download/v0.3.0/smoove.exe?x=1".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["url"] = "https://api.github.com/repos/moadbakouch/smoove/releases/assets/1/../2".into()), None);
        assert_eq!(answer(|v| v["assets"][0]["url"] = "https://api.github.com/repos/moadbakouch/smoove/releases/assets/1?foo=bar".into()), None);
        assert_eq!(answer(|v| v["html_url"] = "https://github.com/moadbakouch/smoove/releases/tag/v0.3.0\r\n".into()), None);
        assert_eq!(read(r#"{"message": "Not Found"}"#), None);
    }
    #[test]
    fn a_report_says_nothing_private() {
        let own = Version(0, 2, 1);
        let note = "Smoove 0.2.1\npanicked at C:\\Users\\ada\\x\\crates\\shell\\src\\app.rs:12:3:\nno file C:\\Users\\ada\\list.txt\n   0: std::backtrace";
        assert_eq!(crash_place(note, own).as_deref(), Some("app.rs:12:3"));
        assert_eq!(crash_place(note, Version(0, 2, 2)), None);
        assert_eq!(crash_place("", own), None);
        let url = report(&["Smoove 0.2.1".into(), "2 screens & more".into()]);
        assert!(url.starts_with("https://github.com/moadbakouch/smoove/issues/new?body=") && !url.contains(['\n', ' ', '#']), "{url}");
        assert_eq!(url.matches('&').count(), 0);
    }
    #[test]
    fn told_once() {
        let mut m = Memory::default();
        assert!(m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 3, 0)) && !m.tell(Version(0, 2, 9)));
        // Small ones are no news, the next big one is, and so is one that comes with a small number at once.
        assert!(!m.tell(Version(0, 3, 1)) && !m.tell(Version(0, 3, 9)) && m.tell(Version(0, 4, 1)) && !m.tell(Version(0, 4, 2)) && m.tell(Version(1, 0, 0)));
    }
    #[test]
    fn after_an_update() {
        let mut m = Memory::default();
        // The very first start is no update.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        assert_eq!(m.begin(Version(0, 3, 0)), Some(News::Updated));
        assert_eq!(m.begin(Version(0, 3, 0)), None);
        // A small one comes quietly, and one that did not start leaves quietly.
        assert_eq!(m.begin(Version(0, 3, 1)), None);
        m.failed = "0.3.2".into();
        assert_eq!((m.begin(Version(0, 3, 1)), m.refused.as_str()), (None, "0.3.2"));
        // Back to an old one by hand.
        assert_eq!(m.begin(Version(0, 2, 0)), None);
        m.failed = "0.3.1".into();
        assert_eq!(m.begin(Version(0, 2, 0)), Some(News::Failed("0.3.1".into())));
        assert_eq!(m.refused, "0.3.1");
        assert_eq!(m.begin(Version(0, 2, 0)), None);
    }
    /// Small ones come while nobody is there. What they bring is said later, even after another start.
    #[test]
    fn small_ones_are_told_later() {
        let (old, own) = (Version(0, 6, 0), Version(0, 6, 3));
        let mut m = Memory { ran: "0.6.0".into(), ..Default::default() };
        assert!(m.begin(own).is_none() && m.has_news(own));
        assert!(m.begin(own).is_none() && m.has_news(own));
        m.news.clear();
        assert!(m.begin(own).is_none() && !m.has_news(own));
        // Not after the first start, a big one, a step back, or one that was taken back.
        assert!(Memory::default().begin(own).is_none());
        for (ran, failed, now) in [("", "", own), ("0.5.1", "", own), ("0.6.3", "", old), ("0.6.3", "0.6.3", old), ("0.6.0", "0.6.3", old)] {
            let mut m = Memory { ran: ran.into(), failed: failed.into(), news: "0.6.0".into(), ..Default::default() };
            m.begin(now);
            assert!(!m.has_news(now) || ran.is_empty(), "{ran} {failed}");
        }
    }
    #[test]
    fn the_tour_comes_once_with_its_version() {
        let own = TOUR_VERSION;
        let patch = Version(own.0, own.1, own.2 + 1);
        // Whoever has seen the one before sees this one too, and so does whoever never saw any.
        for toured in ["1.0.0", "0.7.0", ""] {
            let mut m = Memory { ran: "1.4.0".into(), toured: toured.into(), ..Default::default() };
            assert!(!m.needs_tour(Version(1, 4, 0)));
            assert_eq!(m.begin(own), Some(News::Updated));
            assert!(m.needs_tour(own));
            assert!(m.mark_toured(own));
            assert!(!m.needs_tour(own) && !m.needs_tour(patch));
            assert!(!m.mark_toured(own));
        }
    }
    #[test]
    fn a_big_version_shows_its_changes_even_after_a_restart() {
        let own = TOUR_VERSION;
        let patch = Version(own.0, own.1, own.2 + 1);
        let own_s = own.to_string();
        for ran in ["1.4.0", "1.0.0", "0.7.0"] {
            let mut m = Memory { ran: ran.into(), toured: "1.0.0".into(), ..Default::default() };
            assert_eq!(m.begin(own), Some(News::Updated));
            assert!(m.has_notes(own) && m.needs_tour(own));
            // The PC was turned off before anybody saw it.
            assert!(m.begin(own).is_none() && m.has_notes(own) && m.needs_tour(own));
            m.mark_toured(own);
            assert!(m.begin(own).is_none() && m.has_notes(own) && !m.needs_tour(own));
        }
        for (ran, now) in [("", own), (own_s.as_str(), patch), (own_s.as_str(), own)] {
            let mut m = Memory { ran: ran.into(), ..Default::default() };
            m.begin(now);
            assert!(!m.has_notes(now), "{ran}");
        }
    }
}
