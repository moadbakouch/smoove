//! What people write about a bug, on its way to the one who can fix it, and what that one gets to see of it.
//! The other end is `service/reports`, which checks all of this again.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Where reports go. Empty in a copy that somebody built without one: then the form on GitHub is used.
pub const SERVICE: &str = "https://smoove-reports.lucidlucid.workers.dev";

pub const NAME: usize = 80;
pub const TEXT: usize = 8000;
const ABOUT: usize = 2000;
pub const FILES: usize = 3;
pub const FILE: u64 = 20 << 20;
/// Pictures, short films and logs: nothing that runs when it is opened.
pub const KINDS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "mp4", "webm", "txt", "log"];

/// Something to go along with a report.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub path: String,
    pub name: String,
    pub size: u64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unfit {
    Kind,
    Size,
    Empty,
    Many,
    Twice,
}
/// May this one come along too?
pub fn fits(have: &[Attachment], new: &Attachment) -> Result<(), Unfit> {
    let kind = new.name.rsplit_once('.').map(|x| x.1.to_lowercase());
    if !kind.is_some_and(|k| KINDS.contains(&k.as_str())) {
        Err(Unfit::Kind)
    } else if new.size == 0 {
        Err(Unfit::Empty)
    } else if new.size > FILE {
        Err(Unfit::Size)
    } else if have.iter().any(|a| a.path.eq_ignore_ascii_case(&new.path)) {
        Err(Unfit::Twice)
    } else if have.len() >= FILES {
        Err(Unfit::Many)
    } else {
        Ok(())
    }
}

/// A report as the service wants it.
pub fn letter(name: &str, text: &str, about: &[String], files: &[Attachment]) -> String {
    let cut = |s: &str, n: usize| s.trim().chars().take(n).collect::<String>();
    let files: Vec<_> = files.iter().map(|f| json!({ "name": cut(&f.name, 120), "size": f.size })).collect();
    json!({ "name": cut(name, NAME), "text": cut(text, TEXT), "about": cut(&about.join("\n"), ABOUT), "files": files }).to_string()
}
/// It has arrived: its number, and what is needed to send its files.
pub fn receipt(answer: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(answer).ok()?;
    let s = |k: &str| v[k].as_str().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())).map(str::to_string);
    Some((s("id")?, s("upload")?))
}

/// What somebody can quote to have a report deleted.
pub fn number(id: &str) -> String {
    let s: String = id.chars().take(8).collect();
    match s.get(..4).zip(s.get(4..)) {
        Some((a, b)) if s.len() == 8 => format!("{a}-{b}"),
        _ => s,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    /// Its place in the row; what is asked for next comes before it.
    pub n: u64,
    pub id: String,
    pub at: i64,
    pub name: String,
    pub text: String,
    pub about: String,
    pub seen: bool,
    pub files: Vec<File>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub name: String,
    pub size: u64,
    /// Sending it can have failed.
    pub arrived: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Batch {
    pub unseen: usize,
    pub reports: Vec<Report>,
}
/// As many as the service sends at once.
pub const PAGE: usize = 50;
pub fn batch(answer: &str) -> Option<Batch> {
    let mut b: Batch = serde_json::from_str(answer).ok()?;
    // The number becomes part of an address.
    b.reports.retain(|r| r.id.len() == 32 && r.id.bytes().all(|b| b.is_ascii_hexdigit()));
    Some(b)
}

/// A name from somebody else, for a file on this computer: no folders, no devices, and an ending from the list.
pub fn safe_name(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let (stem, kind) = plain.rsplit_once('.').unwrap_or((&plain, ""));
    let kind = kind.to_lowercase();
    let kind = if KINDS.contains(&kind.as_str()) { kind } else { "txt".into() };
    let stem: String = stem.trim_matches(|c: char| c == '.' || c.is_whitespace()).chars().take(80).collect();
    // `CON.png` and the like are devices, whatever comes after the point.
    let first = stem.split('.').next().unwrap_or("").trim().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT"));
    format!(
        "{}{stem}.{kind}",
        if stem.is_empty() {
            "report"
        } else if device {
            "_"
        } else {
            ""
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str, size: u64) -> Attachment {
        Attachment { path: format!(r"C:\x\{name}"), name: name.into(), size }
    }
    #[test]
    fn what_may_come_along() {
        let have = [file("a.png", 1), file("b.txt", 1)];
        assert_eq!(fits(&have, &file("c.PNG", FILE)), Ok(()));
        for (f, why) in [(file("c.exe", 1), Unfit::Kind), (file("png", 1), Unfit::Kind), (file("c.png", FILE + 1), Unfit::Size), (file("c.png", 0), Unfit::Empty), (file("A.PNG", 1), Unfit::Twice)] {
            assert_eq!(fits(&have, &f), Err(why), "{}", f.name);
        }
        assert_eq!(fits(&[file("a.png", 1), file("b.png", 1), file("c.png", 1)], &file("d.png", 1)), Err(Unfit::Many));
    }
    #[test]
    fn there_and_back() {
        let v: Value = serde_json::from_str(&letter(" Ada ", " It \"broke\"\n ", &["Smoove 0.5.0".into(), "Windows".into()], &[file("a.png", 5)])).unwrap();
        assert_eq!(v, json!({ "name": "Ada", "text": "It \"broke\"", "about": "Smoove 0.5.0\nWindows", "files": [{ "name": "a.png", "size": 5 }] }));
        assert_eq!(serde_json::from_str::<Value>(&letter("", &"ą".repeat(TEXT + 9), &[], &[])).unwrap()["text"].as_str().unwrap().chars().count(), TEXT);
        assert_eq!(receipt(r#"{"id":"ab12","upload":"cd"}"#), Some(("ab12".into(), "cd".into())));
        for bad in ["", "{}", r#"{"id":"../x","upload":"cd"}"#, r#"{"id":"","upload":"cd"}"#] {
            assert_eq!(receipt(bad), None);
        }
        let id = "a".repeat(32);
        let b = batch(&format!(
            r#"{{"unseen":1,"reports":[{{"n":3,"id":"{id}","at":5,"name":"Ada","text":"x","about":"","seen":false,"files":[{{"name":"a.png","size":5,"arrived":true}}]}},{{"id":"../../x"}}]}}"#
        ))
        .unwrap();
        assert_eq!((b.unseen, b.reports.len(), b.reports[0].files[0].arrived), (1, 1, true));
        assert!(batch("nothing").is_none());
    }
    #[test]
    fn names_of_strangers() {
        for (given, kept) in [
            ("a b.PNG", "a b.png"),
            ("..\\..\\x.png", "_.._x.png"),
            ("x.png.exe", "x.png.txt"),
            (".png", "report.png"),
            ("CON.png", "_CON.png"),
            ("com1.txt", "_com1.txt"),
            ("", "report.txt"),
            ("a\u{0}b.log", "a_b.log"),
        ] {
            assert_eq!(safe_name(given), kept);
        }
    }
}
