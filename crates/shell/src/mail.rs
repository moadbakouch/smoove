//! Reports about bugs: writing one, sending it, and reading them for whoever has the key.
use crate::app::{file, App, Tick};
use crate::jobs::{Link, Msg};
use crate::state::{Act, Field, Page, To, What};
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::{plural, tr};
use smooth_core::reports::{self, Attachment, Batch, Report, Unfit, SERVICE};
use smooth_platform::{secret, util, web};
use std::time::Duration;

/// How often somebody with the key hears about new ones.
const EVERY: u64 = 30 * 60 * 1000;
const ANSWER: usize = 4 << 20;

/// The report that is being written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub files: Vec<Attachment>,
    pub stage: Sending,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Sending {
    #[default]
    Writing,
    /// 0–1
    Going(f32),
    /// `false`: the words are there, but not every file. And the number of the report.
    Gone(bool, String),
    Failed(String),
}
/// What others have written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inbox {
    /// This computer has the key.
    pub mine: bool,
    pub all: Vec<Report>,
    pub unseen: usize,
    pub busy: bool,
    pub trouble: Option<String>,
    /// There are older ones.
    pub more: bool,
    pub open: Option<String>,
    /// Asked whether this one may go.
    pub asked: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Mail {
    Attached(Vec<Attachment>),
    Sent(f32),
    Done(Result<(bool, String), String>),
    /// `true`: older ones, for the end of the list.
    Batch(Result<Batch, String>, bool),
    Gone(String, Result<(), String>),
    Saved(Result<String, String>),
}

fn key_file() -> std::path::PathBuf {
    file("owner.key")
}
fn key() -> Option<String> {
    let k = String::from_utf8(secret::reveal(&std::fs::read(key_file()).ok()?).ok()?).ok()?;
    (k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())).then_some(k)
}
/// Make the key, unless there is one, and say what the service has to know: its SHA-256. The key itself is never shown.
pub fn make_key() -> Result<String, String> {
    if let Some(k) = key() {
        return Ok(util::sha256(k.as_bytes()));
    }
    if key_file().exists() {
        return Err(format!("{} cannot be read by this user", key_file().display()));
    }
    let k = secret::new_key().ok_or("Windows has no random numbers")?;
    let kept = secret::protect(k.as_bytes()).map_err(|e| e.message())?;
    smooth_core::store::write_atomic(&key_file(), &kept).map_err(|e| e.to_string())?;
    Ok(util::sha256(k.as_bytes()))
}

fn trouble(code: u32) -> String {
    match code {
        401 => tr("The key of this computer does not fit"),
        413 => tr("That is too much at once"),
        429 => tr("Too many reports for now. Please try again later."),
        507 => tr("There is no room for files right now. Please send it without them."),
        _ => return format!("{} ({code})", tr("The service did not take it")),
    }
    .into()
}
fn offline(e: smooth_platform::Error) -> String {
    format!("{} {}", tr("No connection to the service."), e.message())
}

fn send(link: &Link, letter: String, files: Vec<Attachment>) {
    let link = link.clone();
    util::thread("report", move || {
        let all = files.iter().map(|f| f.size).sum::<u64>().max(1) as f32;
        let write = || -> Result<(bool, String), String> {
            // Read before anything is sent: one that is gone by now should not cost the whole report.
            let read: Vec<_> = files.iter().map(|f| std::fs::read(&f.path).ok().filter(|b| b.len() as u64 == f.size)).collect();
            if let Some(i) = read.iter().position(|b| b.is_none()) {
                return Err(tr("{} has changed or is gone. Please add it again.").replace("{}", &files[i].name));
            }
            let (code, body) = web::send("POST", &format!("{SERVICE}/reports"), "Content-Type: application/json\r\n", letter.as_bytes(), ANSWER, |_| {}).map_err(offline)?;
            if code != 201 {
                return Err(trouble(code));
            }
            let Some((id, upload)) = reports::receipt(&String::from_utf8_lossy(&body)) else { return Err(trouble(code)) };
            let (mut whole, mut before) = (true, 0.0);
            for (n, b) in read.iter().flatten().enumerate() {
                let mut told = 0.0;
                let mut put = || {
                    web::send("PUT", &format!("{SERVICE}/reports/{id}/files/{n}"), &format!("X-Upload: {upload}\r\nContent-Type: application/octet-stream\r\n"), b, ANSWER, |s| {
                        let v = (before + s as f32) / all;
                        if v > told + 0.02 {
                            told = v;
                            link.send(Msg::Mail(Mail::Sent(v.min(1.0))));
                        }
                    })
                };
                whole &= matches!(put(), Ok((200, _)));
                before += b.len() as f32;
            }
            Ok((whole, reports::number(&id)))
        };
        link.send(Msg::Mail(Mail::Done(write())));
    });
}
/// Ask something only the owner may.
fn ask(method: &str, path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let key = key().ok_or_else(|| trouble(401))?;
    match web::send(method, &format!("{SERVICE}{path}"), &format!("Authorization: Bearer {key}\r\n"), &[], limit, |_| {}) {
        Ok((200, b)) => Ok(b),
        Ok((code, _)) => Err(trouble(code)),
        Err(e) => Err(offline(e)),
    }
}
fn look(link: &Link, before: Option<u64>) {
    let link = link.clone();
    util::thread("inbox", move || {
        let r = ask("GET", &before.map_or("/reports".into(), |n| format!("/reports?before={n}")), ANSWER);
        let r = r.and_then(|b| reports::batch(&String::from_utf8_lossy(&b)).ok_or_else(|| trouble(200)));
        link.send(Msg::Mail(Mail::Batch(r, before.is_some())));
    });
}

impl App {
    /// The page to write on, or the form on GitHub in a copy without a service.
    pub fn write_report(&mut self) {
        if matches!(self.st.report.stage, Sending::Gone(..)) {
            self.st.report = Draft::default();
            self.st.drafts.remove(&Field::ReportText);
        }
        if !self.st.drafts.contains_key(&Field::ReportName) {
            self.st.drafts.insert(Field::ReportName, TextBox::new(&self.st.cfg.general.name));
        }
        self.act(Act::Open(What::Settings(Page::Report)), self.keyboard());
        self.set_field(Some(Field::ReportText));
    }
    pub fn attach(&mut self) {
        let link = self.link.clone();
        util::thread("attach", move || {
            let v = crate::pick::several(tr("Pictures, videos and logs"), &reports::KINDS.iter().map(|k| format!("*.{k}")).collect::<Vec<_>>().join(";"));
            link.send(Msg::Mail(Mail::Attached(
                v.into_iter().map(|path| Attachment { name: path.rsplit('\\').next().unwrap_or("").into(), size: std::fs::metadata(&path).map_or(0, |m| m.len()), path }).collect(),
            )));
        });
    }
    pub fn detach(&mut self, i: usize) {
        if i < self.st.report.files.len() && !matches!(self.st.report.stage, Sending::Going(_)) {
            self.st.report.files.remove(i);
            self.dirty |= topic::VIEW;
        }
    }
    pub fn send_report(&mut self) {
        let text = self.st.draft(Field::ReportText).trim().to_string();
        if text.is_empty() || matches!(self.st.report.stage, Sending::Going(_) | Sending::Gone(..)) {
            return;
        }
        self.st.report.stage = Sending::Going(0.0);
        self.dirty |= topic::VIEW;
        let letter = reports::letter(self.st.draft(Field::ReportName), &text, &self.about_this(), &self.st.report.files);
        send(&self.link, letter, self.st.report.files.clone());
    }

    /// Whether there is a key, and what has come in.
    pub fn check_inbox(&mut self) {
        self.st.inbox.mine = !SERVICE.is_empty() && key().is_some();
        if self.st.inbox.mine {
            self.look_inbox(false);
            self.after(Tick::Inbox, EVERY);
        }
    }
    pub fn look_inbox(&mut self, older: bool) {
        let b = &mut self.st.inbox;
        if b.mine && !b.busy {
            b.busy = true;
            look(&self.link, older.then(|| b.all.last().map(|r| r.n)).flatten());
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_report(&mut self, id: String) {
        let b = &mut self.st.inbox;
        b.asked = None;
        if b.open.as_ref() == Some(&id) {
            b.open = None;
        } else {
            if let Some(r) = b.all.iter_mut().find(|r| r.id == id && !r.seen) {
                r.seen = true;
                b.unseen = b.unseen.saturating_sub(1);
                let path = format!("/reports/{id}/seen");
                util::thread("seen", move || drop(ask("POST", &path, ANSWER)));
            }
            b.open = Some(id);
        }
        self.dirty |= topic::VIEW;
    }
    pub fn save_attachment(&mut self, id: &str, n: usize) {
        let Some(f) = self.st.inbox.all.iter().find(|r| r.id == id).and_then(|r| r.files.get(n)).filter(|f| f.arrived) else { return };
        let (link, path, name) = (self.link.clone(), format!("/reports/{id}/files/{n}"), reports::safe_name(&f.name));
        util::thread("attachment", move || {
            let r = ask("GET", &path, reports::FILE as usize).and_then(|b| util::download(&name, &b).map_err(|e| e.to_string()));
            link.send(Msg::Mail(Mail::Saved(r.map(|p| p.to_string_lossy().into_owned()))));
        });
    }
    pub fn delete_report(&mut self, id: String) {
        self.st.inbox.asked = None;
        self.dirty |= topic::VIEW;
        let link = self.link.clone();
        util::thread("delete", move || {
            let r = ask("DELETE", &format!("/reports/{id}"), ANSWER).map(drop);
            link.send(Msg::Mail(Mail::Gone(id, r)));
        });
    }

    pub fn mail(&mut self, m: Mail) {
        self.dirty |= topic::VIEW;
        match m {
            Mail::Attached(v) => {
                for a in v {
                    let why = match reports::fits(&self.st.report.files, &a) {
                        Ok(()) => {
                            self.st.report.files.push(a);
                            continue;
                        }
                        Err(Unfit::Twice) => continue,
                        Err(Unfit::Kind) => tr("Only pictures, videos and text files"),
                        Err(Unfit::Size) => tr("It is larger than 20 MB"),
                        Err(Unfit::Empty) => tr("It is empty or cannot be read"),
                        Err(Unfit::Many) => tr("Not more than three files"),
                    };
                    self.say(&a.name, why);
                }
            }
            Mail::Sent(v) => {
                if let Sending::Going(x) = &mut self.st.report.stage {
                    *x = v;
                }
            }
            Mail::Done(r) => {
                self.st.report.stage = match r {
                    Ok((whole, number)) => {
                        self.st.drafts.remove(&Field::ReportText);
                        self.st.report.files.clear();
                        if matches!(self.st.field, Some(Field::ReportText | Field::ReportName)) {
                            self.set_field(None);
                        }
                        Sending::Gone(whole, number)
                    }
                    // What was written stays, so it can be sent again.
                    Err(e) => Sending::Failed(e),
                };
            }
            Mail::Batch(r, older) => {
                let b = &mut self.st.inbox;
                b.busy = false;
                match r {
                    Err(e) => b.trouble = Some(e),
                    Ok(new) => {
                        b.trouble = None;
                        b.more = new.reports.len() == reports::PAGE;
                        let before = std::mem::replace(&mut b.unseen, new.unseen);
                        let newest = new.reports.iter().find(|r| !r.seen).map(|r| (r.name.clone(), r.text.lines().next().unwrap_or("").to_string()));
                        if older {
                            b.all.extend(new.reports);
                        } else {
                            b.all = new.reports;
                        }
                        let reading = self.shown.desk == Some(crate::overlay::Desk::Settings(Page::Users));
                        if let Some((name, line)) = newest.filter(|_| new.unseen > before && !older && !reading) {
                            let title = if new.unseen > 1 {
                                plural(new.unseen as u64, "new report", "new reports", ["nouveau rapport", "nouveaux rapports"])
                            } else {
                                format!("{}: {}", tr("New report"), who(&name))
                            };
                            self.say(&title, &line);
                            if let Some(t) = self.st.toasts.first_mut() {
                                t.to = To::Users;
                                t.until += Duration::from_secs(4);
                            }
                        }
                    }
                }
            }
            Mail::Gone(id, r) => match r {
                Ok(()) => {
                    let b = &mut self.st.inbox;
                    b.unseen -= b.all.iter().filter(|r| r.id == id && !r.seen).count().min(b.unseen);
                    b.all.retain(|r| r.id != id);
                }
                Err(e) => self.st.inbox.trouble = Some(e),
            },
            Mail::Saved(r) => match r {
                Ok(p) => util::thread("reveal", move || util::reveal(&p)),
                Err(e) => self.st.inbox.trouble = Some(e),
            },
        }
    }
}
/// Nobody has to say who they are.
pub fn who(name: &str) -> &str {
    if name.is_empty() {
        tr("Somebody")
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `SMOOVE_HOME=<a folder with owner.key> cargo test -p smooth-shell -- --ignored a_report_there_and_back`
    #[test]
    #[ignore = "writes to the real service, and needs its key"]
    fn a_report_there_and_back() {
        let (link, rx) = Link::new(0);
        let next = || loop {
            match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
                Msg::Mail(Mail::Sent(_)) => {}
                Msg::Mail(m) => return m,
                _ => {}
            }
        };
        let path = std::env::temp_dir().join(format!("smoove-test-{}.png", std::process::id()));
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let files = vec![Attachment { path: path.to_string_lossy().into(), name: "test.png".into(), size: bytes.len() as u64 }];
        let text = format!("Test, please ignore.\nzażółć 🎉 {}", util::now());
        send(&link, reports::letter("Smoove", &text, &["A test".into()], &files), files);
        assert!(matches!(next(), Mail::Done(Ok((true, _)))));
        let _ = std::fs::remove_file(&path);

        look(&link, None);
        let Mail::Batch(Ok(b), false) = next() else { panic!("no list") };
        let r = b.reports.iter().find(|r| r.text == text).expect("it is on the list");
        assert!(!r.seen && r.name == "Smoove" && r.files[0].arrived);
        assert_eq!(ask("GET", &format!("/reports/{}/files/0", r.id), reports::FILE as usize).unwrap(), bytes);
        ask("POST", &format!("/reports/{}/seen", r.id), ANSWER).unwrap();
        ask("DELETE", &format!("/reports/{}", r.id), ANSWER).unwrap();
        assert!(ask("GET", &format!("/reports/{}/files/0", r.id), ANSWER).is_err());
        // Nobody without the key.
        assert_eq!(web::send("GET", &format!("{SERVICE}/reports"), "", &[], ANSWER, |_| {}).unwrap().0, 401);
    }
}
