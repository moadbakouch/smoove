//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use crate::views::settings;
use smooth_compose::painter::Shared;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let open = t.is_some_and(|t| !t.windows.is_empty());
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if t.is_some_and(|t| t.windows.len() > 1) {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                let many = t.is_some_and(|t| t.windows.len() > 1);
                v.push(i(g::CLOSE, if many { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::PillApp(id) => {
            let pinned = st.cfg.home.app_pins.contains(id);
            let open = st.tasks.iter().any(|t| t.id == *id && !t.windows.is_empty());
            let [run, _, _] = search::with_app(st, id);
            let mut v = vec![if open { i(g::ADD, tr("New window"), Act::NewWindow(id.clone())) } else { i(g::WINDOW, tr("Open"), Act::Launch(id.clone())) }];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.push(if pinned { i(g::UNPIN, tr("Unpin from the pill"), Act::PillPin(id.clone())) } else { i(g::PIN, tr("Pin to the pill"), Act::PillPin(id.clone())) });
            if !pinned {
                v.push(i(g::HIDE, tr("Do not show here"), Act::PillSkip(id.clone())));
            }
            v.push(i(g::ADD, tr("Choose apps"), Act::Open(What::PillApps)));
            if open {
                v.push(None);
                let many = st.tasks.iter().any(|t| t.id == *id && t.windows.len() > 1);
                v.push(i(g::CLOSE, if many { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Pill(id) => {
            let mut v = vec![i(g::SWITCH, tr("Switch pill…"), Act::Open(What::Menu(Menu::SwitchPill(*id)))), None];
            v.extend(items(st, &Menu::Bar));
            v
        }
        Menu::SwitchPill(id) => {
            let name = |to: Island| match st.cfg.bar.order.contains(&to) {
                true if to != *id => format!("{} · {}", settings::island_name(to), tr("swaps places")),
                _ => settings::island_name(to).to_string(),
            };
            Island::INFO.into_iter().map(|to| if to == *id { i(g::CHECK, &name(to), Act::None) } else { i(settings::island_icon(to), &name(to), Act::SwitchPill(*id, to)) }).collect()
        }
        Menu::Bar => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v = vec![i(g::DOWNLOAD, tr("Update Smoove"), Act::Open(What::Update)), None];
            }
            if st.unread() > 0 {
                v.extend([i(g::DELETE, tr("Clear all notifications"), Act::NotesClear), None]);
            }
            v.extend([
                i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))),
                i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))),
                i(g::SPACES, tr("Workspaces"), Act::Open(What::Widget(smooth_core::config::Island::Spaces))),
                None,
                i(g::SPEED, tr("Task Manager"), Act::Url("taskmgr.exe".into())),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                i(g::BUG, tr("Report a bug"), Act::ReportBug),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Folder(id) => {
            let Some(folder) = st.folder(*id) else { return vec![] };
            let row: Vec<u64> = smooth_core::folders::inside(&st.folders, folder.parent).map(|f| f.id).collect();
            let on_bar = folder.parent == 0;
            let mut v = vec![];
            if on_bar {
                v.push(i(g::FOLDER, tr("Open folder"), Act::Open(What::FolderMenu(*id))));
            }
            v.push(i(g::EDIT, tr("Edit folder…"), Act::FolderSelect(*id)));
            v.push(i(g::PICTURE, tr("Change icon…"), Act::FolderChooseIcon(*id)));
            if !folder.icon.is_empty() {
                v.push(i(g::RESTART, tr("Reset icon"), Act::FolderIcon(*id, String::new())));
            }
            v.push(None);
            let (back, on) = if on_bar { ((g::LEFT, tr("Move left")), (g::RIGHT, tr("Move right"))) } else { ((g::UP, tr("Move up")), (g::DOWN, tr("Move down"))) };
            if row.first() != Some(id) {
                v.push(i(back.0, back.1, Act::FolderMove(*id, -1)));
            }
            if row.last() != Some(id) {
                v.push(i(on.0, on.1, Act::FolderMove(*id, 1)));
            }
            if st.folders.len() > 1 {
                v.push(i(g::FOLDER, tr("Put into…"), Act::Open(What::Menu(Menu::FolderInto(*id)))));
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete folder"), Act::FolderDelete(*id)));
            v
        }
        Menu::FolderInto(id) => {
            use smooth_core::folders::{is_within, tree};
            let Some(folder) = st.folder(*id) else { return vec![] };
            let here = |at: u64| if folder.parent == at { g::CHECK } else { g::FOLDER };
            let mut v = vec![i(if folder.parent == 0 { g::CHECK } else { g::DOCK }, tr("On the bar"), Act::FolderParent(*id, 0))];
            // More would not fit on a small screen; the others can be reached step by step.
            for (depth, f) in tree(&st.folders).into_iter().filter(|(_, f)| !is_within(&st.folders, f.id, *id)).take(16) {
                v.push(i(here(f.id), &format!("{}{}", "    ".repeat(depth.min(4)), crate::views::folders::folder_name(f)), Act::FolderParent(*id, f.id)));
            }
            v
        }
        Menu::FoldersBar => vec![i(g::FOLDER, tr("Manage folders…"), Act::Open(What::Folders)), i(g::ADD, tr("New folder"), Act::FolderCreate)],
        Menu::FolderInside(id) => {
            use smooth_core::folders::FolderLayout;
            let Some(folder) = st.folder(*id) else { return vec![] };
            let (cols, rows) = folder.grid();
            let look = match folder.layout {
                FolderLayout::List => i(g::APPS, tr("Show as icons"), Act::FolderLayout(*id, FolderLayout::Grid, cols, rows)),
                FolderLayout::Grid => i(g::TEXT, tr("Show as a list"), Act::FolderLayout(*id, FolderLayout::List, cols, rows)),
            };
            vec![i(g::EDIT, tr("Edit folder…"), Act::FolderSelect(*id)), i(g::FOLDER, tr("New folder in here"), Act::FolderCreateIn(*id)), None, look]
        }
        Menu::FolderItem(fid, iid) => {
            let Some(item) = st.folder(*fid).and_then(|f| f.items.iter().find(|x| x.id == *iid)) else { return vec![] };
            let target = &item.target;
            let is_web_or_steam = smooth_core::folders::classify_target(target) == smooth_core::folders::TargetKind::Url || target.to_ascii_lowercase().starts_with("steam:");
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::FolderLaunch(*fid, *iid, false))];
            if !is_web_or_steam {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::FolderLaunch(*fid, *iid, true)));
            }
            if target.contains(":\\") || target.starts_with("\\\\") {
                v.push(i(g::FOLDER, tr("Open file location"), Act::Reveal(target.clone())));
            } else if let Some((gl, label, act)) = search::place(st, target) {
                v.push(i(gl, label, act));
            }
            v.push(None);
            v.push(i(g::EDIT, tr("Edit…"), Act::FolderItemEdit(*fid, Some(*iid))));
            v.push(i(g::PICTURE, tr("Change icon…"), Act::FolderItemChooseIcon(*fid, *iid)));
            if !item.icon.is_empty() {
                v.push(i(g::RESTART, tr("Reset icon"), Act::FolderItemResetIcon(*fid, *iid)));
            }
            v.push(bad(g::DELETE, tr("Remove"), Act::FolderItemRemove(*fid, *iid)));
            v
        }
        Menu::Home | Menu::Power => {
            let mut v = if *m == Menu::Home { vec![i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))), None] } else { vec![] };
            v.extend([
                i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
                i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
                i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
                None,
                i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
                i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
            ]);
            v
        }
        Menu::Tray(pid) => vec![bad(g::STOP, tr("End task"), Act::EndProcess(*pid))],
        Menu::Note(uid) => {
            let Some(n) = st.note_by_uid(*uid) else { return vec![] };
            let mut v = vec![];
            for (ai, action) in n.context_actions() {
                v.push(i(g::BOLT, &action.content, Act::NoteAction(*uid, ai)));
            }
            if !v.is_empty() {
                v.push(None);
            }
            if !n.aumid.is_empty() {
                let muted = st.cfg.alerts.muted.contains(&n.aumid);
                v.push(i(if muted { g::BELL } else { g::MUTE }, if muted { tr("Unmute app") } else { tr("Mute app") }, Act::MuteApp(n.aumid.clone(), !muted)));
                v.push(i(g::DELETE, tr("Clear all from this app"), Act::NotesClearApp(n.app_key())));
                v.push(None);
            }
            v.push(bad(g::CLOSE, tr("Dismiss"), Act::NoteDismiss(*uid)));
            v
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

pub fn size(st: &State, sh: &Shared, m: &Menu) -> (f32, f32) {
    let v = items(st, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        ui.p.icon(i.glyph, q.cut_left(16.0), 14.0, if i.bad { c.bad } else { c.dim });
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}
