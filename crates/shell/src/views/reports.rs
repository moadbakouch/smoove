//! The page to write about a bug, and the one where whoever has the key reads what others wrote.
use super::settings::{List, ROW_PAD};
use crate::mail::{who, Sending};
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::reports::{self, Report};
use smooth_core::{rect, Rect};

const SIZE: f32 = 13.5;

/// `1.4 MB`
fn weight(b: u64) -> String {
    match b {
        0..1024 => format!("{b} B"),
        1024..1_048_576 => format!("{} KB", b.div_ceil(1024)),
        _ => format!("{:.1} MB", b as f64 / 1_048_576.0),
    }
}

/// `about`: what goes along by itself.
pub fn write(l: &mut List, about: &[String]) {
    let st = l.ui.st;
    let r = &st.report;
    if let Sending::Gone(whole, number) = &r.stage {
        l.group(tr("Thank you"), |l| {
            l.button(
                tr("Your report has arrived"),
                if *whole { tr("Only the maker of Smoove can read it") } else { tr("The text is there, but not every file made it") },
                tr("Write another"),
                Act::ReportBug,
            );
            l.row(&tr("Its number is {}").replace("{}", number), tr("With it you can ask for it to be deleted"), 0.0);
        });
        return;
    }
    l.group(tr("What happened"), |l| {
        l.field(tr("Your name"), tr("You can leave this empty"), Field::ReportName, tr("Name"));
        let w = l.width() - 2.0 * ROW_PAD;
        let text = st.draft(Field::ReportText);
        // It grows with what is written, and the page scrolls.
        let h = Ui::area_height(l.ui.p.shared(), text, SIZE, w).max(150.0);
        if let Some(q) = l.space(h + 24.0) {
            l.ui.area(rect(q.x + ROW_PAD, q.y + 12.0, w, h), Field::ReportText, tr("What went wrong, and what did you do just before?"), SIZE);
        }
        let n = text.chars().count();
        if n > reports::TEXT - 1000 {
            l.note(&tr("{} characters left").replace("{}", &(reports::TEXT - n.min(reports::TEXT)).to_string()));
        }
    });
    l.group(tr("Files"), |l| {
        for (i, f) in r.files.iter().enumerate() {
            l.button(&f.name, &weight(f.size), tr("Remove"), Act::ReportDetach(i));
        }
        if r.files.len() < reports::FILES {
            l.button(tr("Pictures, videos and logs"), tr("Up to three, 20 MB each"), tr("Add"), Act::ReportAttach);
        }
    });
    l.group(tr("This goes along"), |l| l.note(&about.join("\n")));
    l.note(tr("It goes to the maker of Smoove and is deleted when you ask for it. Please check your pictures for things you do not want to show."));
    l.a.cut_top(14.0);
    if let Some(q) = l.space(40.0) {
        let c = l.ui.c;
        let ready = !st.draft(Field::ReportText).trim().is_empty();
        let going = matches!(r.stage, Sending::Going(_));
        let b = rect(q.right() - 130.0, q.y + 2.0, 130.0, 36.0);
        let label = if going { tr("Sending…") } else { tr("Send") };
        if ready && !going {
            l.ui.button(b, Some(g::SEND), label, Kind::Primary, Act::ReportSend);
        } else {
            l.ui.p.fill(b, 14.0, c.track);
            l.ui.center(label, b, 13.0, 600, c.faint);
        }
        let left = rect(q.x + 4.0, q.y, q.w - 150.0, q.h);
        match &r.stage {
            Sending::Failed(e) => drop(l.ui.para(e, rect(left.x, left.y + 4.0, left.w, left.h), 12.5, c.bad)),
            Sending::Going(v) => {
                let bar = rect(left.x, left.cy() - 2.5, left.w, 5.0);
                l.ui.level("report", bar, rect(bar.x, bar.y, (bar.w * v).max(5.0), bar.h), c.accent, None, false);
            }
            _ => l.ui.text(tr("Nothing is sent until you press Send"), left, 12.0, 400, c.faint),
        }
    }
}

pub fn users(l: &mut List) {
    let st = l.ui.st;
    let b = &st.inbox;
    l.group(tr("Reports"), |l| {
        let title = if b.all.is_empty() && !b.busy {
            tr("Nobody has written yet").to_string()
        } else if b.unseen == 0 {
            tr("No new reports").to_string()
        } else {
            plural(b.unseen as u64, "new report", "new reports", ["nouveau rapport", "nouveaux rapports"])
        };
        let sub = b.trouble.as_deref().unwrap_or(tr("Only this computer has the key to read them"));
        if b.busy {
            l.row(&title, tr("Looking…"), 0.0);
        } else {
            l.button(&title, sub, tr("Look again"), Act::Inbox(false));
        }
    });
    if b.all.is_empty() {
        return;
    }
    l.group(tr("From users"), |l| {
        for r in &b.all {
            one(l, r, b.open.as_ref() == Some(&r.id), b.asked.as_ref() == Some(&r.id));
        }
        if b.more && !b.busy {
            l.button(tr("Older ones"), "", tr("Show"), Act::Inbox(true));
        }
    });
}
fn one(l: &mut List, r: &Report, open: bool, asked: bool) {
    let st = l.ui.st;
    if let Some(q) = l.space(60.0) {
        let c = l.ui.c;
        l.ui.spot(q.inset(3.0, 2.0), &format!("{}: {}", who(&r.name), r.text), 10.0, Act::InboxOpen(r.id.clone())).role = Role::Radio(open);
        let mut a = q.inset(ROW_PAD, 0.0);
        if !r.seen {
            l.ui.p.circle(q.x + 8.0, q.y + 20.0, 3.5, c.accent);
        }
        l.ui.p.icon(if open { g::UP } else { g::DOWN }, a.cut_right(16.0), 10.0, c.faint);
        a.cut_right(8.0);
        let at = smooth_platform::util::to_local(r.at);
        let at = format!("{}  {}", smooth_core::date::Date::of(at).key(), st.clock(smooth_core::date::minutes(at)));
        let w = l.ui.p.measure(&at, 11.5, 400) + 4.0;
        l.ui.right(&at, rect(a.right() - w, a.y + 10.0, w, 20.0), 11.5, 400, c.faint);
        l.ui.text(who(&r.name), rect(a.x, a.y + 10.0, a.w - w - 10.0, 20.0), 13.5, if r.seen { 400 } else { 600 }, c.text);
        let files = if r.files.is_empty() { String::new() } else { format!("{} · ", plural(r.files.len() as u64, "file", "files", ["fichier", "fichiers"])) };
        l.ui.text(&format!("{files}{}", r.text.lines().find(|x| !x.trim().is_empty()).unwrap_or("")), rect(a.x, a.y + 30.0, a.w, 18.0), 12.0, 400, c.faint);
    }
    if !open {
        return;
    }
    let about = format!("{}\n{}", r.about, reports::number(&r.id));
    for (text, size, dim) in [(&r.text, SIZE, false), (&about, 12.0, true)] {
        let w = l.width() - 2.0 * ROW_PAD;
        let h = l.ui.p.shared().measure(text, size, 400, Some(w)).1;
        if let Some(q) = l.space(h + 20.0).filter(|_| !text.is_empty()) {
            let col = if dim { l.ui.c.dim } else { l.ui.c.text };
            l.ui.para(text, rect(q.x + ROW_PAD, q.y + 10.0, w, h + 2.0), size, col);
        }
    }
    for (n, f) in r.files.iter().enumerate() {
        if f.arrived {
            l.button(&f.name, &weight(f.size), tr("Save"), Act::InboxSave(r.id.clone(), n));
        } else {
            l.row(&f.name, tr("This file never arrived"), 0.0);
        }
    }
    if let Some(q) = l.space(52.0) {
        let mut a: Rect = q.inset(ROW_PAD, 0.0).center(q.w - 2.0 * ROW_PAD, 32.0);
        let go = if asked { (tr("Delete for good"), Kind::Primary, Act::InboxDelete(r.id.clone())) } else { (tr("Delete"), Kind::Normal, Act::InboxAsk(Some(r.id.clone()))) };
        let mut put = |label: &str, kind, act| {
            let w = l.ui.p.measure(label, 13.0, 600) + 32.0;
            l.ui.button(a.cut_right(w), None, label, kind, act).detail = who(&r.name).into();
            a.cut_right(8.0);
        };
        put(go.0, go.1, go.2);
        if asked {
            put(tr("Cancel"), Kind::Normal, Act::InboxAsk(None));
        } else {
            put(tr("Copy text"), Kind::Normal, Act::CopyText(r.text.clone()));
        }
    }
}
