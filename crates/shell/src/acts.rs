//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::edit::TextBox;
use smooth_core::habits::Habit;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, media, net, notify, power, taskbar, tray, util, wins};
use std::time::{Duration, Instant};

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn act(&mut self, a: Act, at: At) {
        if let Act::App(id) | Act::Launch(id) = &a {
            match self.panel() {
                Some(What::Widget(smooth_core::config::Island::Apps) | What::BarApps) if at.slot == Slot::Pop => self.long(Habit::Box),
                Some(What::Start) if !self.st.draft(Field::Search).is_empty() => self.searched(id),
                _ => {}
            }
        }
        // A menu is gone once something was chosen from it (except inline pin/remove toggles, live-wallpaper controls that stay open, and submenu navigation which morphs in place).
        if at.slot == Slot::Menu && !matches!(&a, Act::AppRecentPin(..) | Act::AppRecentRemove(..) | Act::Open(What::Menu(_))) && !matches!(&a, Act::Film(r) if r.stays()) {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p, at.monitor) != Some(i))) {
                    self.close(false);
                }
                // Preserve the open menu's anchor when morphing into a submenu or going back so the glass box glides cleanly in place.
                let (mx, my) = if at.slot == Slot::Menu { self.shown.menu.as_ref().filter(|p| p.monitor == at.monitor).map_or((at.x, at.y), |p| (p.from.x, p.from.y)) } else { (at.x, at.y) };
                match m {
                    Menu::App(id) => self.open_app_menu(id, at.monitor, mx, my),
                    other => self.open_menu(What::Menu(other), at.monitor, mx, my),
                }
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = match &w {
                    What::Windows(_) => Some(at.from),
                    What::FolderMenu(_) if matches!(at.slot, Slot::Bar(_)) => Some(at.from),
                    _ => None,
                };
                self.open(w, Some(at.monitor), from)
            }
            Act::BarOf(name) => {
                self.st.bar_of = name;
                self.dirty |= topic::VIEW;
            }
            Act::OpenSetting(page, section) => {
                self.st.settings_focus = Some(section);
                self.st.settings_focus_pending = true;
                self.later(Tick::SettingFocus, 2800);
                self.open(What::Settings(page), Some(at.monitor), None);
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.dots_shut = matches!(w, What::Widget(smooth_core::config::Island::Apps));
                    self.close(true)
                } else {
                    let from = match &w {
                        What::Widget(smooth_core::config::Island::Apps) => Some(at.from),
                        What::FolderMenu(_) if matches!(at.slot, Slot::Bar(_)) => Some(at.from),
                        _ => None,
                    };
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close if at.monitor == self.st.desk && self.st.desk != 0 => self.close_desk(),
            Act::Close => self.close(true),
            Act::Minimize => crate::win::minimize(self.st.desk),

            Act::App(id) => self.app(&id),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::OpenWith(id, path) => {
                self.expect();
                self.close(false);
                let target = self
                    .st
                    .app(&id)
                    .map(|a| a.target.clone())
                    .filter(|t| !t.is_empty())
                    .or_else(|| self.st.wins.iter().find(|w| self.st.owner.get(&w.hwnd).is_some_and(|o| o.eq_ignore_ascii_case(&id)) && !w.exe.is_empty()).map(|w| w.exe.clone()))
                    .or_else(|| id.contains(":\\").then(|| id.clone()))
                    .unwrap_or_default();
                util::thread("open-with", move || {
                    let _ = smooth_platform::jump::open_file_with(&id, &target, &path);
                });
            }
            Act::JumpTask(aumid, target, args, dir) => {
                self.expect();
                wins::let_forward();
                self.close(false);
                let _ = std::thread::Builder::new().name("jump-task".into()).stack_size(512 * 1024).spawn(move || {
                    let _ = smooth_platform::jump::run_task(&aumid, &target, &args, &dir);
                });
            }
            Act::RecentPin(path) => {
                self.set(|c| {
                    smooth_core::jump::toggle_pin(&mut c.search.recent_pins, &mut c.search.recent_hidden, &path);
                });
            }
            Act::RecentRemove(path) => {
                self.set(|c| {
                    smooth_core::jump::hide_recent(&mut c.search.recent_pins, &mut c.search.recent_hidden, &path);
                });
            }
            Act::RecentClear => {
                let recent = self.st.recent.clone();
                self.set(|c| {
                    smooth_core::jump::hide_all_recent(&mut c.search.recent_pins, &mut c.search.recent_hidden, &recent);
                });
            }
            Act::AppRecentPin(app_id, path) => {
                self.set(|c| {
                    let pins = c.bar.app_recent_pins.entry(app_id.clone()).or_default();
                    let hidden = c.bar.app_recent_hidden.entry(app_id.clone()).or_default();
                    smooth_core::jump::toggle_pin(pins, hidden, &path);
                    if pins.is_empty() {
                        c.bar.app_recent_pins.remove(&app_id);
                    }
                    if hidden.is_empty() {
                        c.bar.app_recent_hidden.remove(&app_id);
                    }
                });
            }
            Act::AppRecentRemove(app_id, path) => {
                self.set(|c| {
                    let pins = c.bar.app_recent_pins.entry(app_id.clone()).or_default();
                    let hidden = c.bar.app_recent_hidden.entry(app_id.clone()).or_default();
                    smooth_core::jump::hide_recent(pins, hidden, &path);
                    if pins.is_empty() {
                        c.bar.app_recent_pins.remove(&app_id);
                    }
                });
            }
            Act::MatchTry => self.start_match_try(),
            Act::MatchKeep => self.keep_match_try(),
            Act::MatchRevert => self.revert_match_try(),
            Act::MatchFolderPick => jobs::pick_match_folder(&self.link),
            Act::MatchFoldersUndo => self.undo_match_folders(),
            Act::RunExec(admin) => {
                let raw = self.st.draft(Field::Run).trim().to_string();
                let cmd = if raw.is_empty() { crate::views::run::suggestions(&self.st).get(self.st.run_selected).cloned().unwrap_or_default() } else { raw };
                self.execute_run_cmd(cmd, admin);
            }
            Act::RunPick(cmd, admin) => self.execute_run_cmd(cmd, admin),
            Act::EmojiPick(glyph) => self.insert_emoji(glyph),
            Act::EmojiCat(cat) => {
                self.st.emoji_cat = cat;
                self.st.emoji_selected = 0;
                self.st.clips_extra_sel = 0;
                self.st.drafts.insert(Field::Emoji, TextBox::default());
                if self.panel() == Some(&What::Clips) {
                    self.st.drafts.insert(Field::Clips, TextBox::default());
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::ClipsTab(tab) => {
                self.st.clips_tab = tab;
                self.st.clips_extra_sel = 0;
                self.st.drafts.insert(Field::Clips, TextBox::default());
                if tab == ClipsTab::Clipboard {
                    self.list_clips();
                }
                self.dirty |= topic::VIEW | topic::LISTS | topic::EDIT;
            }
            Act::KaomojiCat(cat) => {
                self.st.kaomoji_cat = cat;
                self.st.clips_extra_sel = 0;
                self.st.drafts.insert(Field::Clips, TextBox::default());
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::SymbolCat(cat) => {
                self.st.symbol_cat = cat;
                self.st.clips_extra_sel = 0;
                self.st.drafts.insert(Field::Clips, TextBox::default());
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::EmojiTone(tone) => {
                self.st.emoji_history.tone = tone.min(5);
                self.unsaved.emoji = true;
                self.after(Tick::Save, 500);
                self.dirty |= topic::VIEW;
            }
            Act::DesktopView(sz) => {
                util::thread_sta("desktop-view", move || smooth_platform::shell_menu::desktop_set_icon_size(sz));
            }
            Act::DesktopAutoArrange => {
                util::thread_sta("desktop-arrange", smooth_platform::shell_menu::desktop_toggle_auto_arrange);
            }
            Act::DesktopToggleIcons => {
                util::thread_sta("desktop-icons", smooth_platform::shell_menu::desktop_toggle_icons);
            }
            Act::DesktopSort(by) => {
                util::thread_sta("desktop-sort", move || smooth_platform::shell_menu::desktop_sort(by));
            }
            Act::DesktopRefresh => {
                util::thread_sta("desktop-refresh", smooth_platform::shell_menu::desktop_refresh);
            }
            Act::DesktopPaste => {
                let owner = self.link_host();
                util::thread_sta("desktop-paste", move || {
                    let _ = smooth_platform::shell_menu::desktop_paste(owner);
                });
            }
            Act::DesktopNew(kind) => {
                let base = match kind {
                    smooth_platform::shell_menu::NewItemKind::Folder => tr("New folder").to_string(),
                    smooth_platform::shell_menu::NewItemKind::TextFile => tr("New Text Document").to_string(),
                };
                let click = Some(self.st.desktop_click);
                util::thread_sta("desktop-new", move || {
                    let _ = smooth_platform::shell_menu::desktop_create_new(kind, &base, click);
                });
            }
            Act::DesktopNextWallpaper => {
                self.next_wall(at.monitor);
            }
            Act::ShellWindowsMenu => {
                let (x, y) = if self.st.shell_click != (0, 0) { self.st.shell_click } else { self.st.desktop_click };
                let select = if self.st.desktop_icon_selected && !self.st.explorer_files.is_empty() {
                    smooth_platform::shell_menu::ClassicSelect::DesktopIcon
                } else if self.st.explorer_files.len() == 1 && !self.st.cfg.general.explorer_normal_click {
                    smooth_platform::shell_menu::ClassicSelect::ExplorerItem
                } else {
                    smooth_platform::shell_menu::ClassicSelect::None
                };
                self.close_menu();
                util::thread("shell-win-menu", move || {
                    std::thread::sleep(Duration::from_millis(35));
                    smooth_platform::shell_menu::send_windows_classic_right_click(x, y, select);
                });
            }
            Act::DesktopWindowsMenu | Act::ShellWindows11Menu => {
                let (x, y) = if self.st.shell_click != (0, 0) { self.st.shell_click } else { self.st.desktop_click };
                self.close_menu();
                util::thread("shell-win11-menu", move || {
                    std::thread::sleep(Duration::from_millis(35));
                    smooth_platform::shell_menu::send_windows_right_click(x, y);
                });
            }
            Act::FilesOpen => {
                for p in self.st.explorer_files.clone() {
                    self.act(Act::Url(p), at);
                }
            }
            Act::FilesRunAsAdmin => {
                if let Some(p) = self.st.explorer_files.first().cloned() {
                    util::thread_sta("file-run-admin", move || {
                        let _ = smooth_platform::shell_verbs::run_as_admin(&p);
                    });
                }
            }
            Act::FilesOpenLocation => {
                if let Some(p) = self.st.explorer_files.first().cloned() {
                    util::thread_sta("file-open-loc", move || smooth_platform::shell_verbs::open_file_location(&p));
                }
            }
            Act::FilesPinToBar => {
                if let Some(p) = self.st.explorer_files.first().cloned() {
                    let target = smooth_platform::shell_verbs::resolve_shortcut_target(&p).unwrap_or(p);
                    let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&target)).map(|a| a.id.clone()).unwrap_or(target);
                    self.act(Act::Pin(id), at);
                }
            }
            Act::FilesOpenWith => {
                if let Some(p) = self.st.explorer_files.first().cloned() {
                    util::thread_sta("file-open-with", move || smooth_platform::shell_menu::open_with_dialog(&p));
                }
            }
            Act::FilesOpenWithCmd(cmd) | Act::FilesInvokeVerb(cmd) => {
                if let Some(p) = self.st.explorer_files.first().cloned() {
                    util::thread_sta("shell-verb-run", move || {
                        let _ = smooth_platform::shell_verbs::invoke_verb(&cmd, &p);
                    });
                }
            }
            Act::FilesCopy(cut) => {
                let files = self.st.explorer_files.clone();
                let owner = self.link_host();
                let _ = smooth_platform::shell_menu::clipboard_files(owner, &files, cut);
            }
            Act::FilesCopyPath => {
                let text = self.st.explorer_files.join("\r\n");
                if !text.is_empty() {
                    self.copy(&text);
                }
            }
            Act::FilesRename => {
                if self.st.desktop_icon_selected {
                    if let Some(p) = self.st.explorer_files.first().cloned() {
                        util::thread_sta("desktop-rename", move || smooth_platform::shell_menu::desktop_rename_item(&p));
                    }
                } else {
                    smooth_platform::shell_menu::rename_in_explorer(self.st.explorer_hwnd);
                }
            }
            Act::FilesZip => {
                let files = self.st.explorer_files.clone();
                util::thread("file-zip", move || {
                    let _ = smooth_platform::shell_menu::zip_files(&files);
                });
            }
            Act::FilesSendTo(app_id) => {
                for p in self.st.explorer_files.clone() {
                    self.act(Act::OpenWith(app_id.clone(), p), at);
                }
            }
            Act::FilesProperties => {
                if let Some(p) = self.st.explorer_files.first().cloned() {
                    util::thread_sta("file-props", move || {
                        smooth_platform::shell_menu::show_properties(&p);
                        // Keep the STA COM apartment alive long enough for the modeless property sheet to initialize.
                        std::thread::sleep(Duration::from_secs(3));
                    });
                }
            }
            Act::FilesRecycle => {
                let files = self.st.explorer_files.clone();
                util::thread_sta("file-recycle", move || {
                    let _ = smooth_platform::shell_menu::recycle_files(&files);
                });
            }
            Act::BgPaste => {
                let dir = std::path::PathBuf::from(&self.st.explorer_dir);
                let hwnd = self.st.explorer_hwnd;
                let owner = self.link_host();
                util::thread_sta("bg-paste", move || {
                    if smooth_platform::shell_menu::folder_paste(owner, &dir) {
                        smooth_platform::shell_menu::folder_refresh(hwnd);
                    }
                });
            }
            Act::BgNew(kind) => {
                let dir = std::path::PathBuf::from(&self.st.explorer_dir);
                let hwnd = self.st.explorer_hwnd;
                let base = match kind {
                    smooth_platform::shell_menu::NewItemKind::Folder => tr("New folder").to_string(),
                    smooth_platform::shell_menu::NewItemKind::TextFile => tr("New Text Document").to_string(),
                };
                util::thread_sta("bg-new", move || {
                    if smooth_platform::shell_menu::folder_create_new(&dir, kind, &base).is_some() {
                        smooth_platform::shell_menu::folder_refresh(hwnd);
                    }
                });
            }
            Act::BgRefresh => {
                let hwnd = self.st.explorer_hwnd;
                util::thread_sta("bg-refresh", move || smooth_platform::shell_menu::folder_refresh(hwnd));
            }
            Act::BgTerminal => {
                let dir = self.st.explorer_dir.clone();
                if !dir.is_empty() {
                    util::thread_sta("bg-term", move || smooth_platform::shell_menu::open_terminal_in(&dir));
                }
            }
            Act::BgProperties => {
                let dir = self.st.explorer_dir.clone();
                if !dir.is_empty() {
                    util::thread_sta("bg-props", move || {
                        smooth_platform::shell_menu::show_properties(&dir);
                        std::thread::sleep(Duration::from_secs(3));
                    });
                }
            }
            Act::BgInvokeVerb(cmd) => {
                let dir = self.st.explorer_dir.clone();
                util::thread_sta("bg-verb", move || {
                    let _ = smooth_platform::shell_verbs::invoke_verb(&cmd, &dir);
                });
            }
            Act::TitlebarTopmost(h) => {
                smooth_platform::shell_menu::toggle_window_topmost(h);
            }
            Act::TitlebarSnap(h, half) => {
                smooth_platform::shell_menu::snap_window_to(h, at.monitor, half);
            }
            Act::TitlebarMove(h, mon) => {
                smooth_platform::shell_menu::move_window_to_monitor(h, mon);
            }
            Act::PreviewOpen => {
                if let Some(p) = self.st.preview.as_ref().map(|pv| pv.path.clone()) {
                    self.close_preview();
                    self.act(Act::Url(p), at);
                }
            }
            Act::PreviewPath(path) => self.open_preview_for(path, at.monitor),
            Act::PreviewOpenWith => {
                if let Some(p) = self.st.preview.as_ref().map(|pv| pv.path.clone()) {
                    util::thread_sta("preview-open-with", move || smooth_platform::shell_menu::open_with_dialog(&p));
                }
            }
            Act::PreviewShare => {
                if let Some(p) = self.st.preview.as_ref().map(|pv| pv.path.clone()) {
                    self.st.explorer_files = vec![p];
                    self.act(Act::Open(What::Menu(Menu::ExplorerSendTo)), at);
                }
            }
            Act::PreviewPin => {
                self.preview_hold.toggle_pin();
                self.st.preview_pinned = self.preview_hold.is_pinned();
                // Keep Spacebar free for normal typing while Preview is pinned.
                smooth_platform::keys::PREVIEW_OPEN.store(!self.st.preview_pinned && self.panel() == Some(&What::Preview), std::sync::atomic::Ordering::Relaxed);
                self.dirty |= topic::VIEW;
            }
            Act::PreviewClose => self.close_preview(),
            Act::PreviewStep(delta) => self.step_preview(delta),
            Act::PreviewPdfPage(delta) => self.step_preview_pdf(delta),
            Act::PreviewZoom(delta) => {
                let next = if delta > 0 { self.st.preview_zoom * 1.25 } else { self.st.preview_zoom / 1.25 };
                self.st.preview_zoom = next.clamp(0.5, 4.0);
                self.dirty |= topic::VIEW;
            }
            Act::PreviewMediaToggle => {
                self.preview_media_send(smooth_platform::preview_media::MediaCmd::TogglePause);
            }
            Act::PreviewMediaMute => {
                self.preview_media_send(smooth_platform::preview_media::MediaCmd::ToggleMute);
            }
            Act::DisableQuickLook => {
                smooth_platform::preview::disable_quicklook();
                self.st.quicklook = smooth_platform::preview::quicklook_status();
                self.dirty |= topic::VIEW;
            }
            Act::StageToggle => self.stage_toggle(),
            Act::StageSwitch(mon, gid) => {
                if self.panel() == Some(&What::Switcher) {
                    self.end_switch();
                }
                self.stage_switch_group(mon, gid);
            }
            Act::StageMerge(mon, gid) => self.stage_merge(mon, gid),
            Act::StageSplit(hwnd) => self.stage_split(hwnd),
            Act::StageMinimizeToBar(mon, gid) => self.stage_minimize_to_bar(mon, gid),
            Act::StageCloseGroup(gid) => {
                if self.panel() == Some(&What::Switcher) {
                    if let Some(i) = self.st.switch_stages.iter().position(|s| matches!(s, SwitchStage::Group { group_id, .. } if *group_id == gid)) {
                        self.st.switch_stages.remove(i);
                        self.switch_stages_all.retain(|s| !matches!(s, SwitchStage::Group { group_id, .. } if *group_id == gid));
                        if self.st.switch_stages.is_empty() {
                            self.end_switch();
                        } else {
                            self.st.selected = self.st.selected.min(self.st.switch_stages.len() - 1);
                            self.dirty |= topic::VIEW;
                        }
                    }
                }
                self.stage_close_group(gid);
            }
            Act::StageExclude(app_id) => {
                if !app_id.is_empty() {
                    self.set(|c| {
                        if !c.bar.stage.excluded.iter().any(|x| x.eq_ignore_ascii_case(&app_id)) {
                            c.bar.stage.excluded.push(app_id);
                        }
                    });
                }
            }
            Act::Keyboard(hkl) => {
                if std::env::var_os("SMOOVE_KBD_TEST").is_some() {
                    self.st.kbd_current = Some(hkl);
                    self.dirty |= topic::CLOCK;
                } else {
                    let target = if self.before != 0 { self.before } else { wins::foreground() };
                    if smooth_platform::kbd::switch_to(target, hkl) {
                        self.st.kbd_current = Some(hkl);
                        self.dirty |= topic::CLOCK;
                    } else {
                        self.say(tr("Could not switch keyboard language"), tr("This window did not accept the change"));
                    }
                }
            }
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                use smooth_core::tasks::{to_end, End, Living};
                // As it is now: a window that opened a moment ago may share the program.
                self.windows();
                let st = &self.st;
                let all: Vec<Living> = st.wins.iter().map(|w| Living { window: w.hwnd, app: st.owner.get(&w.hwnd).map_or("", |s| s), pid: w.pid, exe: &w.exe }).collect();
                let (mut failed, mut shared) = (false, false);
                for e in to_end(&id, &all) {
                    match e {
                        End::Program(p) => failed |= !wins::end_task(p),
                        End::Window(h) => {
                            shared = true;
                            wins::close(h);
                        }
                    }
                }
                if failed {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                } else if shared {
                    self.say(&self.st.app_name(&id), tr("Other apps use the same program, so only these windows were closed"));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::EndExe(exe, pids) => {
                let own = std::process::id();
                let mut ended_any = false;
                let mut refused_any = false;
                if smooth_core::stats::can_end_process_exe(&exe) {
                    for (pid, created) in pids {
                        if pid <= 4 || pid == own {
                            continue;
                        }
                        if wins::end_task_verified(pid, &exe, created) {
                            ended_any = true;
                        } else {
                            refused_any = true;
                        }
                    }
                } else {
                    refused_any = true;
                }
                if ended_any {
                    self.st.top.retain(|p| !p.exe.eq_ignore_ascii_case(&exe));
                    if self.st.net_top.as_ref().is_some_and(|n| n.exe.eq_ignore_ascii_case(&exe)) {
                        self.st.net_top = None;
                    }
                    self.dirty |= topic::STATS | topic::VIEW;
                    self.later(Tick::Stats, 250);
                    self.after(Tick::Windows, 150);
                } else if refused_any {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&exe));
                }
            }
            Act::Window(h) => {
                let from_game = self.game;
                if self.panel() == Some(&What::Switcher) {
                    self.end_switch();
                } else {
                    self.close(false);
                }
                if !self.stage_activate_hwnd(h) {
                    self.restore_stage_offscreen(h);
                    wins::switch_to(h, from_game);
                }
            }
            Act::Pair(a, b) => {
                let found = self.st.pairs.iter().find(|p| p.same_windows(a, b)).cloned();
                if self.panel() == Some(&What::Switcher) {
                    self.end_switch();
                } else {
                    self.close(false);
                }
                if let Some(p) = found {
                    self.restore_pair_like_workspace(p);
                }
            }
            Act::Player => self.show_player(),
            Act::AppButton(h, id) => {
                let leaves = self.st.app_buttons.get(&h).is_some_and(|v| v.iter().any(|b| b.id == id && b.dismisses()));
                smooth_platform::buttons::press(h, id);
                if leaves {
                    self.close(false);
                }
            }
            Act::Command(all, c) => {
                self.close(false);
                for h in all {
                    wins::command(h, c);
                }
            }
            Act::CloseWindow(h) => {
                wins::close(h);
                self.leave_switcher(h);
                self.after(Tick::Windows, 200);
            }

            Act::Media(c) => {
                if matches!(&c, media::Cmd::Toggle) {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::MediaFor(app, transport) => {
                if transport == media::Transport::Toggle && self.st.track.as_ref().is_some_and(|t| t.app.eq_ignore_ascii_case(&app)) {
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(media::Cmd::ForApp(app, transport));
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::ShutdownIn(minutes) => {
                let secs = minutes.clamp(1, smooth_core::shutdown::MOST) * 60;
                self.st.shutdown = Some(Shutdown { total: secs, ends: Instant::now() + Duration::from_secs(secs as u64), warned: secs <= smooth_core::shutdown::WARNING });
                self.st.shutdown_pick = secs / 60;
                self.st.toasts.retain(|t| t.to != To::Shutdown);
                self.set_field(None);
                self.st.drafts.remove(&Field::Shutdown);
                self.cancel(Tick::Shutdown);
                self.dirty |= topic::TIMER | topic::VIEW | topic::NOTES;
                // From the search: show what was understood, and how to take it back.
                if self.panel() != Some(&What::Shutdown) {
                    self.act(Act::Open(What::Shutdown), at);
                }
            }
            Act::Only(o) => {
                if o != Only::All {
                    self.long(Habit::Filters);
                }
                // The keyboard stays with what is typed.
                self.show_focus(None);
                self.set_field(Some(Field::Search));
                if self.st.only != o {
                    self.st.only = o;
                    self.edited(Field::Search);
                }
                self.dirty |= topic::EDIT;
            }
            Act::ShutdownStop => {
                self.st.shutdown = None;
                self.st.toasts.retain(|t| t.to != To::Shutdown);
                self.cancel(Tick::Shutdown);
                self.dirty |= topic::TIMER | topic::VIEW | topic::NOTES | topic::PILL;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::NoteOpen(uid) => {
                let note = self.st.note_by_uid(uid).cloned();
                let win_id = self.dismiss_note_local(uid);
                if let Some(n) = note {
                    self.open_note(n, win_id, at);
                } else if let Some(id) = win_id {
                    let _ = self.to.notes.send(notify::Cmd::Remove(id));
                }
            }
            Act::NoteDismiss(uid) => self.dismiss_note(uid),
            Act::NoteAction(uid, action_idx) => self.run_note_action(uid, action_idx, at),
            Act::NotePick(uid, input_id, opt_id) => {
                self.st.note_picks.insert((uid, input_id), opt_id);
                self.dirty |= topic::NOTES;
            }
            Act::NotesClearApp(key) => {
                let win_ids = self.st.note_store.clear_app(&key, util::now());
                if !win_ids.is_empty() {
                    let _ = self.to.notes.send(notify::Cmd::RemoveMany(win_ids));
                }
                let norm = key.trim().to_ascii_lowercase();
                self.st.toasts.retain(|t| t.note.app_key() != norm);
                self.st.sync_notes_view();
                let live_uids: std::collections::HashSet<u64> = self.st.notes.iter().map(|n| n.uid).collect();
                self.st.drafts.retain(|f, _| !matches!(f, Field::NoteReply(u, _) if !live_uids.contains(u)));
                self.st.note_picks.retain(|(u, _), _| live_uids.contains(u));
                if matches!(self.st.field, Some(Field::NoteReply(u, _)) if !live_uids.contains(&u)) {
                    self.set_field(None);
                }
                self.notes_changed();
                self.save();
            }
            Act::NotesClearCategory(cat) => {
                let keys: Vec<String> = self.st.notes.iter().filter(|n| smooth_core::notes::classify_category(&n.app, &n.aumid) == cat).map(|n| n.app_key()).collect();
                let mut win_ids = Vec::new();
                for k in keys {
                    win_ids.extend(self.st.note_store.clear_app(&k, util::now()));
                }
                if !win_ids.is_empty() {
                    let _ = self.to.notes.send(notify::Cmd::RemoveMany(win_ids));
                }
                self.st.toasts.retain(|t| smooth_core::notes::classify_category(&t.note.app, &t.note.aumid) != cat);
                self.st.sync_notes_view();
                let live_uids: std::collections::HashSet<u64> = self.st.notes.iter().map(|n| n.uid).collect();
                self.st.drafts.retain(|f, _| !matches!(f, Field::NoteReply(u, _) if !live_uids.contains(u)));
                self.st.note_picks.retain(|(u, _), _| live_uids.contains(u));
                if matches!(self.st.field, Some(Field::NoteReply(u, _)) if !live_uids.contains(&u)) {
                    self.set_field(None);
                }
                self.notes_changed();
                self.save();
            }
            Act::NotesGroupToggle(key) => {
                if !self.st.notes_collapsed.remove(&key) {
                    self.st.notes_collapsed.insert(key);
                }
                self.dirty |= topic::NOTES | topic::VIEW;
            }
            Act::ToastOpen(seq) => {
                let Some(t) = self.st.toast_by_seq(seq).cloned() else { return };
                if matches!(t.to, To::Try | To::BarPrompt) {
                    // A click beside the buttons is no answer.
                    return;
                }
                let fresh_note = if t.note.uid != 0 { self.st.note_by_uid(t.note.uid).cloned().unwrap_or(t.note) } else { t.note };
                self.hide_toast(seq);
                let win_id = if fresh_note.uid != 0 { self.dismiss_note_local(fresh_note.uid) } else { None };
                match t.to {
                    To::Sender => self.open_note(fresh_note, win_id, at),
                    To::Offer | To::Update => {
                        if let Some(id) = win_id {
                            let _ = self.to.notes.send(notify::Cmd::Remove(id));
                        }
                        self.act(Act::Open(What::Update), at);
                    }
                    To::Crash | To::Try => {
                        if let Some(id) = win_id {
                            let _ = self.to.notes.send(notify::Cmd::Remove(id));
                        }
                    }
                    To::Hint(h) => {
                        if let Some(id) = win_id {
                            let _ = self.to.notes.send(notify::Cmd::Remove(id));
                        }
                        self.hint_never(h);
                        self.act(Act::TourShow(h.id()), at)
                    }
                    To::Shutdown => self.act(Act::Open(What::Shutdown), at),
                    To::Clip(p) => self.act(Act::Url(p), at),
                    To::Users => self.act(Act::Open(What::Settings(Page::Users)), at),
                    To::SelfToggle | To::VoiceUndo | To::BarPrompt => {}
                    To::VoiceSetup => self.act(Act::Open(What::Settings(Page::Ai)), at),
                    To::Tip(idx) => self.open_hidden_tip(idx),
                }
            }
            Act::ToastDismiss(seq) => self.hide_toast(seq),
            Act::NotesClear => {
                let win_ids = self.st.note_store.clear_all(util::now());
                let _ = self.to.notes.send(notify::Cmd::Clear(win_ids));
                self.st.sync_notes_view();
                self.st.toasts.clear();
                self.st.note_picks.clear();
                self.st.drafts.retain(|k, _| !matches!(k, Field::NoteReply(_, _)));
                if matches!(self.st.field, Some(Field::NoteReply(_, _))) {
                    self.set_field(None);
                }
                self.notes_changed();
                self.save();
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                    self.search_used();
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                if self.run.hands_off {
                    let _ = std::fs::write(util::data_dir().join("session.txt"), format!("{s:?}"));
                    return;
                }
                match s {
                    Session::Hibernate => util::session::hibernate(),
                    Session::UpdateRestart => util::session::update(true),
                    Session::UpdateShutDown => util::session::update(false),
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(),
                    Session::Restart => util::session::restart(),
                    Session::ShutDown => util::session::shut_down(),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::NightLight => {
                let target = !power::night_light().unwrap_or(self.st.night_light);
                if power::set_night_light(target) {
                    self.st.night_light = target;
                    self.dirty |= topic::VIEW;
                } else {
                    util::open("ms-settings:nightlight");
                }
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe.eq_ignore_ascii_case(&exe)) {
                    s.muted = on;
                }
                if let Some(m) = self.st.app_mixer.as_mut().filter(|m| m.exe.eq_ignore_ascii_case(&exe)) {
                    m.muted = on;
                    m.until = Instant::now() + Duration::from_millis(1600);
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND | topic::VIEW;
            }
            Act::QuickEdit(on) => {
                self.st.quick_edit = on;
                self.st.quick_drag = None;
                self.dirty |= topic::VIEW;
            }
            Act::QuickRemove(ctrl) => {
                self.st.quick_drag = None;
                self.set(|c| {
                    c.quick.controls.retain(|x| *x != ctrl);
                });
            }
            Act::QuickAdd(ctrl) => {
                use smooth_core::config::Control;
                self.set(|c| {
                    if !c.quick.controls.contains(&ctrl) {
                        if ctrl == Control::Mixer {
                            let after = c.quick.controls.iter().position(|x| *x == Control::Volume).or_else(|| c.quick.controls.iter().position(|x| *x == Control::Brightness));
                            match after {
                                Some(i) => c.quick.controls.insert(i + 1, ctrl),
                                None => c.quick.controls.push(ctrl),
                            }
                        } else {
                            c.quick.controls.push(ctrl);
                        }
                    }
                });
                if ctrl == Control::Mixer {
                    let _ = self.to.audio.send(audio::Cmd::Watch(true));
                    let _ = self.to.audio.send(audio::Cmd::Refresh);
                }
            }
            Act::QuickPinMixer => {
                use smooth_core::config::Control;
                let has = self.st.cfg.quick.controls.contains(&Control::Mixer);
                if has {
                    self.set(|c| c.quick.controls.retain(|x| *x != Control::Mixer));
                } else {
                    self.act(Act::QuickAdd(Control::Mixer), at);
                    self.open(What::Quick(Quick::Main), Some(at.monitor), None);
                }
            }
            Act::QuickResize(ctrl) => {
                use smooth_core::config::ControlSize;
                self.set(|c| {
                    let cur = c.quick.sizes.get(&ctrl).copied().unwrap_or(ControlSize::Normal);
                    let wide_now = match cur {
                        ControlSize::Wide => true,
                        ControlSize::Compact => false,
                        ControlSize::Normal => ctrl.default_wide(),
                    };
                    c.quick.sizes.insert(ctrl, if wide_now { ControlSize::Compact } else { ControlSize::Wide });
                });
            }
            Act::QuickReset => {
                self.set(|c| c.quick = smooth_core::config::QuickCfg::default());
            }
            Act::Mode(m) => {
                self.power_gen = self.power_gen.wrapping_add(1);
                self.st.mode = Some(m);
                if self.st.plans.iter().any(|p| p.id == power::BALANCED_PLAN) {
                    self.st.plans.iter_mut().for_each(|p| p.active = p.id == power::BALANCED_PLAN);
                }
                let _ = self.to.power.send(power::Pick::Mode(self.power_gen, m));
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                self.power_gen = self.power_gen.wrapping_add(1);
                self.st.plans.iter_mut().for_each(|p| p.active = p.id == id);
                if id != power::BALANCED_PLAN {
                    self.st.mode = None;
                }
                let _ = self.to.power.send(power::Pick::Plan(self.power_gen, id));
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),
            Act::TrayPinToggle(key) => {
                if !key.is_empty() {
                    let key_c = key.clone();
                    self.act(
                        Act::Set(std::rc::Rc::new(move |c| {
                            if let Some(pos) = c.bar.pinned_tray.iter().position(|k| k == &key_c) {
                                c.bar.pinned_tray.remove(pos);
                            } else {
                                c.bar.pinned_tray.push(key_c.clone());
                            }
                        })),
                        at,
                    );
                    self.dirty |= topic::TRAY | topic::VIEW;
                }
            }

            Act::Wallpaper(p) => self.wall_pick(at.monitor, p, false),
            Act::Film(r) => self.reel(r, at),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::OpenOAuth(u) => {
                if self.run.hands_off {
                    let _ = std::fs::write(crate::app::file("opened.txt"), &u);
                    return;
                }
                util::thread("open-oauth", move || crate::jobs::open_oauth_url(&u));
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                // An automatic check has no business in the browser of whoever sits here.
                if self.run.hands_off {
                    let _ = std::fs::write(crate::app::file("opened.txt"), &u);
                    return;
                }
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Reveal(p) => {
                self.st.toasts.retain(|t| !matches!(&t.to, To::Clip(c) if *c == p));
                self.dirty |= topic::NOTES | topic::PILL;
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::AddClock(zone, name) => {
                self.st.drafts.insert(Field::Zone, TextBox::default());
                (self.st.zones, self.st.zone_hits) = (vec![], vec![]);
                self.set_field(None);
                self.set(|c| {
                    if c.general.clocks.len() < smooth_core::config::CLOCKS {
                        c.general.clocks.push(smooth_core::config::Elsewhere { zone, name });
                    }
                });
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ToggleInstall => {
                self.st.want_install ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::Install => self.install_and_handover(false),
            Act::Ask(who, q) => self.ask_new(who, &q),
            Act::AskUsual(q) => self.ask_usual(&q),
            Act::AskChoose(who) => self.ask_choose(who),
            Act::AskNew => self.ask_fresh(),
            Act::AskPast => {
                // From the settings there is no search yet to show it in.
                if self.panel() != Some(&What::Start) {
                    self.open(What::Start, None, None);
                }
                self.ask_past();
            }
            Act::AskTalk(id) => self.ask_talk(id),
            Act::AskPin(id) => self.ask_pin(id),
            Act::AskForget(id) => self.ask_forget(id),
            Act::AskForgetAll(sure) => self.ask_forget_all(sure),
            Act::AskLook => self.ask_look(),
            Act::AskPlace => jobs::ai_show(&self.link),
            Act::AskUnload => {
                self.ai_manually_unloaded = true;
                if self.st.chat.as_ref().is_some_and(|c| c.tool.local() && c.stage.busy()) {
                    self.ask_stop();
                }
                jobs::unload_local_models(&self.link);
            }
            Act::AiSleepAll => {
                self.ai_manually_unloaded = true;
                if self.st.chat.as_ref().is_some_and(|c| c.stage.busy()) {
                    self.ask_stop();
                }
                jobs::ai_warm_sleep(&self.link, false);
                jobs::unload_local_models(&self.link);
                crate::voice_engine::unload_warm_whisper();
                self.st.voice_warm = false;
                self.notify_self("ai-sleep", tr("AI engines put to sleep"), "", 4, To::SelfToggle, None);
            }
            Act::VoiceToggle => {
                if self.st.voice_phase.listening() {
                    self.voice_stop_and_transcribe();
                } else {
                    self.voice_start(true);
                }
            }
            Act::VoiceStop => self.voice_stop_and_transcribe(),
            Act::VoiceCancel => self.voice_cancel(),
            Act::KeysRecord(a) => {
                let same = self.st.recording.is_some_and(|r| r.action == a);
                self.record_keys((!same).then_some(Recording { action: a, about: None }));
            }
            Act::GestureOpen(x) => {
                self.record_gesture(None);
                self.st.gesture_open = (self.st.gesture_open != Some(x)).then_some(x);
                self.dirty |= topic::VIEW;
            }
            Act::SoundRows => {
                self.st.sound_rows ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::SoundOpen(e) => {
                self.st.sound_open = (self.st.sound_open != Some(e)).then_some(e);
                self.dirty |= topic::VIEW;
            }
            Act::SoundPlay(e) => self.play_sound(e),
            Act::SoundSet(s) => {
                // Switching to a pack applies it to all events so earlier per-event picks don't stay stuck.
                self.set(|c| {
                    c.sounds.set = s;
                    c.sounds.own.clear();
                });
                self.play_sound(smooth_core::sounds::SoundEvent::Notification);
            }
            Act::SoundFor(e, c) => self.choose_sound(e, c),
            Act::SoundPick(e) => jobs::pick_sound(&self.link, e),
            Act::GestureRecord(x) => self.record_gesture((self.st.gesture_keys != Some(x)).then_some(x)),
            Act::Vpn(a) => self.vpn(a),
            Act::Fan(a) => self.fan(a),
            Act::GestureTry => self.try_gestures(self.st.pad_try.is_none()),
            Act::KeysTry(a, k) => {
                self.record_keys(Some(Recording { action: a, about: None }));
                self.recorded(k);
            }
            Act::ExportLayout => {
                let bundle = smooth_core::config::LayoutBundle::from_app(&self.st.cfg, &self.st.folders, &self.st.spaces);
                if let Some(path) = smooth_platform::files::pick_save_json("smoove-layout.json") {
                    match bundle.export_json().and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string())) {
                        Ok(()) => self.say(tr("Layout exported"), &path.display().to_string()),
                        Err(e) => self.say(tr("That did not work"), &e),
                    }
                }
            }
            Act::ImportLayout => {
                if let Some(path) = smooth_platform::files::pick_open_json() {
                    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|raw| smooth_core::config::LayoutBundle::import_json(&raw)) {
                        Ok(bundle) => {
                            self.set(|c| {
                                c.bar = bundle.bar;
                                c.look = bundle.look;
                                c.quick = bundle.quick;
                            });
                            if !bundle.folders.is_empty() {
                                self.st.folders = bundle.folders;
                                self.folders_changed();
                            }
                            if !bundle.spaces.is_empty() {
                                self.st.spaces = bundle.spaces;
                                self.spaces_changed();
                            }
                            self.say(tr("Layout imported"), &path.display().to_string());
                        }
                        Err(e) => self.say(tr("Could not import layout"), &e),
                    }
                }
            }
            Act::ConvertFile(path, target) => {
                let p = std::path::PathBuf::from(&path);
                let link = self.link.clone();
                util::thread("convert-file", move || {
                    let msg = match smooth_platform::convert::convert_file(&p, target) {
                        Ok(out) => format!("{} -> {}", p.file_name().and_then(|s| s.to_str()).unwrap_or(""), out.file_name().and_then(|s| s.to_str()).unwrap_or("")),
                        Err(e) => e,
                    };
                    let _ = (link, msg);
                });
                self.say(tr("Converting file…"), &format!(".{}", target.ext()));
            }
            Act::KeepAwakeToggle => {
                self.st.keep_awake ^= true;
                self.st.keep_awake_until = None;
                self.st.keep_awake_total = 0;
                smooth_platform::power::set_keep_awake(self.st.keep_awake, true);
                self.say(if self.st.keep_awake { tr("Keep Awake is on") } else { tr("Keep Awake is off") }, "");
                self.dirty |= topic::VIEW | topic::PILL;
            }
            Act::KeepAwakeFor(secs) => {
                if secs == 0 {
                    // Explicit Stop / Turn off.
                    self.st.keep_awake = false;
                    self.st.keep_awake_until = None;
                    self.st.keep_awake_total = 0;
                    smooth_platform::power::set_keep_awake(false, true);
                    self.say(tr("Keep Awake is off"), "");
                } else if secs == u64::MAX {
                    // Smart Indefinite toggle: turns off when already on, otherwise enables Indefinite.
                    if self.st.keep_awake && self.st.keep_awake_until.is_none() {
                        self.st.keep_awake = false;
                        self.st.keep_awake_until = None;
                        self.st.keep_awake_total = 0;
                        smooth_platform::power::set_keep_awake(false, true);
                        self.say(tr("Keep Awake is off"), "");
                    } else {
                        self.st.keep_awake = true;
                        self.st.keep_awake_until = None;
                        self.st.keep_awake_total = 0;
                        smooth_platform::power::set_keep_awake(true, true);
                        self.say(tr("Keep Awake is on"), tr("Indefinite"));
                    }
                } else {
                    self.st.keep_awake = true;
                    self.st.keep_awake_until = Some(Instant::now() + Duration::from_secs(secs));
                    self.st.keep_awake_total = secs;
                    self.st.keep_awake_pick = (secs / 60).clamp(1, smooth_core::shutdown::MOST as u64) as i64;
                    self.st.drafts.remove(&Field::KeepAwake);
                    smooth_platform::power::set_keep_awake(true, true);
                    let lbl = smooth_core::date::span(secs as i64);
                    self.say(tr("Keep Awake is on"), &lbl);
                }
                self.dirty |= topic::VIEW | topic::PILL | topic::EDIT;
            }
            Act::ShelfAdd => {
                jobs::pick_shelf_files(&self.link);
            }
            Act::ShelfAddPath(path) => {
                let p = std::path::PathBuf::from(&path);
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or(&path).to_string();
                self.st.shelf.add_paths(std::slice::from_ref(&path), util::now());
                self.unsaved.shelf = true;
                self.after(Tick::Save, 500);
                self.say(tr("Added to File Shelf"), &name);
                self.dirty |= topic::VIEW;
            }
            Act::ShelfRemove(id) => {
                let gone = self.st.shelf.remove(id).into_iter().collect();
                self.close_menu();
                self.unshelve(gone);
            }
            Act::ShelfClear => {
                let gone = self.st.shelf.clear();
                self.unshelve(gone);
            }
            Act::PhoneQuickLaunch => {
                if let Some(hwnd) = self.st.wins.iter().find(|w| w.title.contains("Phone Mirroring")).map(|w| w.hwnd) {
                    self.close(false);
                    if !self.stage_activate_hwnd(hwnd) {
                        wins::activate(hwnd);
                    }
                    // One that an earlier Smoove started: with several phones nobody knows which it shows.
                    let serial = if let [only] = &self.st.adb_devices[..] { only.serial.clone() } else { String::new() };
                    crate::mirror_overlay::open(&self.gfx, self.skin(), serial, hwnd);
                } else if let Some(dev) = self.st.adb_devices.first().cloned() {
                    let serial = dev.serial.clone();
                    jobs::phone_launch(&self.link, Some(dev.serial), self.st.cfg.phone.clone());
                    self.attach_mirror_overlay(serial);
                } else {
                    self.st.home_tab = HomeTab::Phone;
                    jobs::adb_devices(&self.link);
                    self.open(What::Home, Some(at.monitor), None);
                }
            }
            Act::OpenInMainPill(tab) => {
                self.st.home_tab = tab;
                self.sync_camera();
                if tab == HomeTab::SmooveDrop {
                    jobs::check_admin_helper(&self.link);
                    if let Some(svc) = &self.smoovedrop {
                        svc.announce_now();
                    }
                } else if tab == HomeTab::Phone {
                    jobs::adb_devices(&self.link);
                }
                self.open(What::Home, Some(at.monitor), None);
                self.dirty |= topic::VIEW;
            }
            Act::LaunchScrcpy => {
                let serial = smooth_platform::scrcpy::list_adb_devices().into_iter().next().map(|d| d.serial);
                match smooth_platform::scrcpy::launch_scrcpy(serial.as_deref(), &smooth_core::lanshare::ScrcpyPreset::default()) {
                    Ok(()) => self.say("scrcpy", tr("Android screen mirror started")),
                    Err(e) => self.say("scrcpy", &e),
                }
            }
            Act::OpenCameraPreview => {
                if let Err(e) = smooth_platform::scrcpy::open_camera_preview() {
                    self.say(tr("Camera preview"), &e);
                }
            }
            Act::AdminHelperInstall => {
                let exe = if crate::install::target_exe().is_file() { crate::install::target_exe() } else { std::env::current_exe().unwrap_or_default() };
                match smooth_platform::admin_helper::request_install_once(&exe) {
                    Ok(()) => {
                        self.say(tr("Admin Helper"), tr("Approve the one-time Windows prompt to finish setup"));
                        self.later(Tick::AdminCheck, 2200);
                    }
                    Err(e) => self.say(tr("Admin Helper"), &e),
                }
            }
            Act::AdminHelperRemove => {
                let _ = smooth_platform::admin_helper::run_request(&smooth_platform::admin_helper::AdminRequest::ClearAllSmooveQos);
                match smooth_platform::admin_helper::uninstall_task() {
                    Ok(()) => {
                        self.st.admin_helper = false;
                        self.say(tr("Admin Helper"), tr("Removed"));
                        self.dirty |= topic::VIEW;
                    }
                    Err(e) => self.say(tr("Admin Helper"), &e),
                }
            }
            Act::HomeTab(tab) => {
                self.tab_was = None;
                if self.st.home_tab != tab {
                    self.st.home_tab = tab;
                    self.sync_camera();
                    if tab == HomeTab::SmooveDrop {
                        jobs::check_admin_helper(&self.link);
                        if let Some(svc) = &self.smoovedrop {
                            svc.announce_now();
                        }
                    } else if tab == HomeTab::Phone {
                        jobs::adb_devices(&self.link);
                    }
                    self.dirty |= topic::VIEW;
                }
            }
            Act::SmooveDropRefresh => {
                if let Some(svc) = &self.smoovedrop {
                    svc.announce_now();
                } else if self.st.cfg.lan_share.enabled {
                    self.sync_smoovedrop();
                }
                self.dirty |= topic::VIEW;
            }
            Act::SmooveDropFixFirewall => {
                jobs::fix_smoovedrop_firewall(&self.link, self.st.cfg.lan_share.port);
            }
            Act::SmooveDropRenameToggle => {
                self.st.lan_renaming ^= true;
                if self.st.lan_renaming {
                    self.st.drafts.insert(Field::SmooveDropAlias, TextBox::new(&self.st.cfg.lan_share.alias));
                    self.set_field(Some(Field::SmooveDropAlias));
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::SmooveDropQr(link) => {
                self.st.lan_qr = link;
                self.dirty |= topic::VIEW;
            }
            Act::SmooveDropSendPick(fp) => {
                jobs::pick_smoovedrop_files(&self.link, fp);
            }
            Act::SmooveDropPeerSend(fp) => {
                if !self.st.lan_staged.is_empty() {
                    let files = std::mem::take(&mut self.st.lan_staged);
                    self.beam_to(Some(fp), files);
                } else {
                    jobs::pick_smoovedrop_files(&self.link, fp);
                }
            }
            Act::SmooveDropClearStaged => {
                self.st.lan_staged.clear();
                self.dirty |= topic::VIEW;
            }
            Act::SmooveDropSendClipboard(fp) => {
                if let Some(peer) = self.st.lan_peers.iter().find(|p| p.fingerprint == fp).cloned() {
                    let clip = match smooth_platform::clipboard::read(0) {
                        Some(smooth_platform::clipboard::Clip::Text(t)) => t,
                        _ => String::new(),
                    };
                    if clip.trim().is_empty() {
                        self.say("SmooveDrop", tr("Clipboard is empty"));
                    } else if let Some(svc) = &self.smoovedrop {
                        svc.send_text(peer, clip);
                    }
                }
            }
            Act::SmooveDropOfferRespond(sid, accept) => {
                if let Some(svc) = &self.smoovedrop {
                    svc.respond_offer(&sid, accept);
                }
                self.st.lan_offer = None;
                self.dirty |= topic::VIEW | topic::PILL;
            }
            Act::SmooveDropCancel(sid) => {
                if let Some(svc) = &self.smoovedrop {
                    svc.cancel_transfer(&sid);
                }
                self.dirty |= topic::VIEW | topic::PILL;
            }
            Act::SmooveDropOpenFolder(dir) => {
                self.act(Act::Url(dir), at);
            }
            Act::CameraFlip => {
                self.set(|c| c.camera.mirrored ^= true);
            }
            Act::CameraNext => {
                if self.st.camera_devices.len() > 1 {
                    self.st.camera_index = (self.st.camera_index + 1) % self.st.camera_devices.len();
                    self.camera = None;
                    self.st.camera_frame = None;
                    self.sync_camera();
                    self.dirty |= topic::VIEW;
                }
            }
            Act::PhoneRefresh => {
                jobs::adb_devices(&self.link);
            }
            Act::PhoneLaunch(serial) => {
                let target_serial = serial.or_else(|| self.st.adb_devices.first().map(|d| d.serial.clone())).unwrap_or_default();
                jobs::phone_launch(&self.link, Some(target_serial.clone()).filter(|s| !s.is_empty()), self.st.cfg.phone.clone());
                self.attach_mirror_overlay(target_serial);
            }
            Act::PhoneWirelessToggle => {
                self.st.phone_wireless_open ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::PhonePair => {
                let ip = self.st.draft(Field::PhoneIpPort).trim().to_string();
                let code = self.st.draft(Field::PhoneCode).trim().to_string();
                jobs::phone_pair(&self.link, ip, code);
            }
            Act::PhoneConnect => {
                let ip = self.st.draft(Field::PhoneIpPort).trim().to_string();
                jobs::phone_connect(&self.link, ip);
            }
            Act::PhoneUsbToWifi(serial) => {
                self.st.phone_status = tr("Switching USB device to Wi-Fi…").into();
                self.dirty |= topic::VIEW;
                jobs::phone_usb_to_wifi(&self.link, serial);
            }
            Act::PhoneMdnsConnect(ip_port, is_pairing) => {
                self.st.drafts.insert(Field::PhoneIpPort, TextBox::new(&ip_port));
                if is_pairing {
                    self.st.phone_wireless_open = true;
                    self.set_field(Some(Field::PhoneCode));
                    self.st.phone_status = tr("Enter the 6-digit pairing code shown on your phone").into();
                    self.dirty |= topic::VIEW | topic::EDIT;
                } else {
                    jobs::phone_connect(&self.link, ip_port);
                }
            }
            Act::PhoneUnlockToggle => {
                self.st.phone_unlock_open ^= true;
                self.st.drafts.remove(&Field::PhoneUnlockPin);
                if self.st.phone_unlock_open {
                    self.set_field(Some(Field::PhoneUnlockPin));
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::PhoneUnlockSend(serial) => {
                let pin = self.st.draft(Field::PhoneUnlockPin).trim().to_string();
                // Immediately clear sensitive PIN from memory!
                self.st.drafts.remove(&Field::PhoneUnlockPin);
                self.st.phone_unlock_open = false;
                if self.st.field == Some(Field::PhoneUnlockPin) {
                    self.set_field(None);
                }
                jobs::phone_unlock(&self.link, serial, pin);
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::PhoneKey(serial, code) => {
                jobs::phone_key(&self.link, serial, code);
            }
            Act::PhoneNotifications(serial) => {
                jobs::phone_notifications(&self.link, serial);
            }
            Act::PhonePushFiles(serial) => {
                jobs::phone_push_pick(&self.link, serial);
            }
            Act::PhoneResize(sz) => {
                jobs::phone_resize(&self.link, sz);
            }
            Act::PhoneShortcutsToggle => {
                self.st.phone_shortcuts_open ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::PhoneGuideToggle => {
                self.st.phone_guide_open ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::PhoneCycleFps => self.set(|c| {
                c.phone.max_fps = match c.phone.max_fps {
                    60 => 90,
                    90 => 120,
                    _ => 60,
                }
            }),
            Act::PhoneCycleBitrate => self.set(|c| {
                c.phone.bitrate_mbps = match c.phone.bitrate_mbps {
                    8 => 12,
                    12 => 20,
                    _ => 8,
                }
            }),
            Act::PhoneCycleRes => self.set(|c| {
                c.phone.max_size = match c.phone.max_size {
                    1200 => 1600,
                    1600 => 1920,
                    _ => 1200,
                }
            }),
            Act::PhoneSetRes(v) => self.set(|c| c.phone.max_size = v),
            Act::PhoneSetBitrate(v) => self.set(|c| c.phone.bitrate_mbps = v),
            Act::PhoneSetFps(v) => self.set(|c| c.phone.max_fps = v),
            Act::ClipSelect(id, ctrl, shift) => self.select_clip(id, ctrl, shift),
            Act::ClipsMultiPaste => self.paste_many_clips(),
            Act::ClipsMultiCopy => self.copy_many_clips(),
            Act::ClipsMultiPin => self.pin_many_clips(),
            Act::ClipsMultiDelete => self.delete_many_clips(),
            Act::ClipsClearSelection => {
                self.st.clip_selected.clear();
                self.st.clip_anchor = None;
                self.dirty |= topic::VIEW;
            }
            Act::DeepUninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    self.say(&tr("Deep uninstalling {}…").replace("{}", &a.name), tr("Using Bulk Crap Uninstaller (downloads privately on first use)"));
                    jobs::deep_uninstall_bcu(&self.link, a);
                }
            }
            Act::PhoneToggleAudio => self.set(|c| c.phone.audio ^= true),
            Act::PhoneToggleScreenOff => self.set(|c| c.phone.turn_screen_off ^= true),
            Act::PhoneToggleStayAwake => self.set(|c| c.phone.stay_awake ^= true),
            Act::PhoneToggleTop => self.set(|c| c.phone.always_on_top ^= true),
            Act::PomodoroStart => {
                let mins = self.st.cfg.home.focus_minutes.max(1);
                self.timer(mins * 60, true);
                self.dirty |= topic::TIMER | topic::VIEW;
            }
            Act::FocusModeToggle => {
                self.set(|c| c.home.focus_hide_pills ^= true);
                let on = self.st.cfg.home.focus_hide_pills;
                self.say(tr("Focus bar"), if on { tr("Hiding non-task pills") } else { tr("Restored all bar pills") });
                self.dirty |= topic::VIEW;
            }
            Act::VoiceDownload => self.voice_start_download(),
            Act::VoiceDownloadCancel => self.voice_cancel_download(),
            Act::TtsDownload => self.tts_start_download(),
            Act::TtsDownloadCancel => self.tts_cancel_download(),
            Act::TtsDeleteData => self.tts_delete_data(),
            Act::TtsTest => self.tts_speak_text_force(tr("Hello! Smoove voice is ready.")),
            Act::TtsStop => self.tts_stop(),
            Act::VoiceDeleteData => self.voice_delete_data(),
            Act::VoiceRefreshDevices => self.voice_refresh_status(),
            Act::VoiceUndo => self.voice_undo(),
            Act::TipOpen(idx) => self.open_hidden_tip(idx),
            Act::TipNever => self.disable_hidden_tips(),
            Act::BarPromptKeep => self.bar_prompt_keep(),
            Act::BarPromptChoose => self.bar_prompt_choose(),
            Act::Fold => {
                self.fold(at.monitor);
                self.long(Habit::Fold);
            }
            Act::SearchHere => self.search_here(""),
            Act::AskShow => self.ask_show(),
            Act::AskAgain => self.ask_again(),
            Act::AskStop => self.ask_stop(),
            Act::AskCopy => self.ask_copy(),
            Act::AskText(_) => {}
            Act::AskCopyMarked => self.ask_copy_marked(),
            Act::AskCopyText(t) => {
                if let Some(t) = crate::views::start::said(&self.st, t).map(|t| t.into_owned()) {
                    self.ask_copied(&t);
                }
            }
            Act::AskMark(t) => self.ask_mark_all(t),
            Act::AskLeave => self.ask_leave(),
            Act::AskLogin(tool) => {
                if self.panel() != Some(&What::Settings(Page::Ai)) {
                    self.open(What::Settings(Page::Ai), None, None);
                }
                jobs::ai_login(&self.link, tool, &self.st.cfg.search.places);
            }
            Act::AskInstall(tool) => {
                if self.panel() != Some(&What::Settings(Page::Ai)) {
                    self.open(What::Settings(Page::Ai), None, None);
                }
                jobs::ai_install(&self.link, tool, &self.st.cfg.search.places);
            }
            Act::AskSetupCancel(tool) => {
                jobs::ai_setup_cancel(&self.link, tool);
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LimitsRefresh => {
                self.st.claude_ready = crate::install::claude_ready();
                jobs::limits(&self.link, &self.st.cfg.ai, true);
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => self.fetch_update(false),
            Act::ReportBug => {
                self.st.toasts.retain(|t| !matches!(t.to, To::Update | To::Crash));
                self.dirty |= topic::NOTES | topic::PILL;
                if smooth_core::reports::SERVICE.is_empty() {
                    let url = smooth_core::release::report(&self.about_this());
                    self.act(Act::Url(url), at);
                } else {
                    self.write_report();
                }
            }
            Act::SwitchPill(a, b) => {
                self.way("turn");
                self.switch_pill(a, b, at.monitor)
            }
            Act::ReportAttach => self.attach(),
            Act::ReportDetach(i) => self.detach(i),
            Act::ReportSend => self.send_report(),
            Act::Inbox(older) => self.look_inbox(older),
            Act::InboxOpen(id) => self.open_report(id),
            Act::InboxSave(id, n) => self.save_attachment(&id, n),
            Act::InboxAsk(id) => {
                self.st.inbox.asked = id;
                self.dirty |= topic::VIEW;
            }
            Act::InboxDelete(id) => self.delete_report(id),
            Act::CopyText(t) => {
                if self.copy(&t) {
                    self.say(tr("Copied"), "");
                }
            }
            Act::ColorPicker => {
                self.picker_target = None;
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::ToggleColorPicker(kind) => {
                if self.st.color_picker == Some(kind) {
                    self.st.color_picker = None;
                } else {
                    let cur = match kind {
                        ColorKind::Accent => smooth_core::color::Color::parse(&self.st.cfg.look.accent).unwrap_or(self.st.accent),
                        ColorKind::Glass => smooth_core::color::Color::parse(&self.st.cfg.look.glass_colour).unwrap_or(self.st.pal.solid),
                    };
                    self.st.picker_hsl[kind.index()] = Some(cur.hsl());
                    self.st.color_picker = Some(kind);
                }
                self.dirty |= topic::VIEW;
            }
            Act::PickScreenColor(kind) => {
                self.picker_target = Some(kind);
                self.reopen_settings = Some(Page::Look);
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::SettingsQuery(q) => {
                let focus = !q.is_empty();
                self.st.drafts.insert(Field::SettingsSearch, TextBox::new(&q));
                self.set_field(focus.then_some(Field::SettingsSearch));
                self.dirty |= topic::EDIT | topic::VIEW;
            }
            // The answer appears under the pointer, and a double click is none.
            Act::Reset(Part::All) if self.st.reset_ask.is_none_or(|t| t.elapsed() < Duration::from_millis(500)) => {}
            Act::Reset(part) => self.reset(part),
            Act::ResetAsk(on) => {
                self.st.reset_ask = on.then(Instant::now);
                self.dirty |= topic::VIEW;
            }
            Act::ResetUndo(part) => {
                if let Some(was) = self.st.before_reset.get_mut(&part).and_then(|v| v.pop()) {
                    self.set_part(part, &was);
                }
            }
            Act::ChooseMediaBlock => {
                self.reopen_settings = Some(Page::Bar);
                jobs::choose_media_block(&self.link);
            }
            Act::ShowDesktop => self.toggle_desktop(),
            Act::PillPin(id) => self.set(|c| {
                c.home.app_skip.retain(|p| *p != id);
                if c.home.app_pins.contains(&id) {
                    c.home.app_pins.retain(|p| *p != id);
                } else {
                    c.home.app_pins.push(id);
                }
            }),
            Act::PillSkip(id) => self.set(|c| c.home.app_skip.push(id)),
            Act::Strip(by) => self.strip(by),
            Act::SpaceOpen(id) => self.space_open(id),
            Act::SpaceUpdate(id) => self.space_update(id),
            Act::SpaceRename(id) => self.space_rename(id),
            Act::SpaceDelete(id, sure) => self.space_delete(id, sure),
            Act::SpaceKeep => {
                self.st.space_doomed = None;
                self.dirty |= topic::VIEW;
            }
            Act::SpaceCancel => {
                self.space_cancel();
                self.stage_unfinished();
            }
            Act::SpacesShowOnBar => {
                self.put_on_bar(Island::Spaces);
            }
            Act::FolderPage(page) => {
                self.st.folder_page = page;
                self.st.folder_selected = None;
                self.dirty |= topic::VIEW;
            }
            Act::FolderEnter(id) => {
                if let Some(root) = self.st.active_folder {
                    self.st.folder_at = Some(id).filter(|id| *id != root);
                    self.st.folder_page = 0;
                    // The keyboard goes on with the first one there.
                    self.st.folder_selected = self.st.folder_selected.map(|_| 0);
                    self.hide_tip();
                    self.dirty |= topic::VIEW;
                }
            }
            Act::FolderLaunch(fid, iid, admin) => {
                if let Some(item) = self.st.folder(fid).and_then(|f| f.items.iter().find(|i| i.id == iid)).cloned() {
                    self.expect();
                    self.close(false);
                    util::thread("launch", move || {
                        apps::launch_item(&item.target, &item.args, admin);
                    });
                }
            }
            Act::FolderCreate | Act::FolderCreateIn(_) => {
                let parent = if let Act::FolderCreateIn(p) = a { p } else { 0 };
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                let base = tr("New folder");
                let name = if !self.st.folders.iter().any(|f| f.name == base) {
                    base.to_string()
                } else {
                    (2..).map(|n| format!("{base} {n}")).find(|cand| !self.st.folders.iter().any(|f| f.name == *cand)).unwrap()
                };
                let id = smooth_core::folders::add_folder(&mut self.st.folders, &name);
                if let Some((layout, (cols, rows))) = self.st.folder(parent).map(|f| (f.layout, f.grid())) {
                    // It starts out looking like the one it is in.
                    smooth_core::folders::set_parent(&mut self.st.folders, id, parent);
                    smooth_core::folders::set_layout(&mut self.st.folders, id, layout, cols, rows);
                }
                if !self.st.on_a_bar(Island::Folders) {
                    self.put_on_bar(Island::Folders);
                }
                if !self.folders_open() {
                    self.open(What::Folders, Some(at.monitor), None);
                }
                self.st.folder_edit = Some(id);
                self.st.folder_item_edit = None;
                self.st.folder_adding_item = false;
                let mut tb = TextBox::new(&name);
                tb.select_all();
                self.st.drafts.insert(Field::FolderName, tb);
                self.set_field(Some(Field::FolderName));
                self.folders_changed();
            }
            Act::FoldersShowOnBar => self.put_on_bar(Island::Folders),
            Act::FolderSelect(id) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                if !self.folders_open() {
                    self.open(What::Folders, Some(at.monitor), None);
                }
                self.set_field(None);
                self.st.folder_edit = Some(id);
                self.st.folder_item_edit = None;
                self.st.folder_adding_item = false;
                let name = self.st.folder(id).map_or(String::new(), |f| f.name.clone());
                self.st.drafts.insert(Field::FolderName, TextBox::new(&name));
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FolderDelete(id) => {
                let parent = self.st.folder(id).map_or(0, |f| f.parent);
                if smooth_core::folders::delete_folder(&mut self.st.folders, id) {
                    if self.st.folder_edit == Some(id) {
                        // Clear folder_edit and discard the deleted folder's name draft BEFORE calling
                        // `set_field(None)` so `commit_field()` cannot rename the next surviving folder!
                        self.st.folder_edit = None;
                        self.st.folder_item_edit = None;
                        self.st.folder_adding_item = false;
                        self.st.drafts.remove(&Field::FolderName);
                        if matches!(self.st.field, Some(Field::FolderName | Field::FolderItemName | Field::FolderItemTarget | Field::FolderItemArgs | Field::FolderAppSearch)) {
                            self.set_field(None);
                        }
                        self.st.folder_edit = self.st.folder(parent).or(self.st.folders.first()).map(|f| f.id);
                        let name = self.st.folder_edit.and_then(|fid| self.st.folder(fid)).map_or(String::new(), |f| f.name.clone());
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&name));
                    }
                    if self.st.active_folder == Some(id) {
                        self.st.active_folder = None;
                        if self.panel() == Some(&What::FolderMenu(id)) {
                            self.close(false);
                        }
                    }
                    self.folders_changed();
                }
            }
            Act::FolderMove(id, delta) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                if smooth_core::folders::shift_folder(&mut self.st.folders, id, delta) {
                    self.folders_changed();
                }
            }
            Act::FolderParent(id, parent) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                if smooth_core::folders::set_parent(&mut self.st.folders, id, parent) {
                    // Its pill is gone from the bar, and the menu below that with it.
                    if self.panel() == Some(&What::FolderMenu(id)) {
                        self.close(false);
                    }
                    self.folders_changed();
                }
            }
            Act::FolderLayout(id, layout, cols, rows) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                if smooth_core::folders::set_layout(&mut self.st.folders, id, layout, cols, rows) {
                    self.folders_changed();
                }
            }
            Act::FolderView(id, view) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                if smooth_core::folders::set_folder_view(&mut self.st.folders, id, view) {
                    self.folders_changed();
                }
            }
            Act::FolderIcon(id, icon) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                if smooth_core::folders::set_folder_icon(&mut self.st.folders, id, &icon) {
                    self.folders_changed();
                }
            }
            Act::FolderChooseIcon(id) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                self.reopen_menu = if let Some(What::FolderMenu(root)) = self.panel() { Some((*root, self.st.folder_at)) } else { None };
                if !self.folders_open() {
                    self.close(false);
                }
                jobs::choose_folder_icon(&self.link, id, None);
            }
            Act::FolderItemStartAdd(on) => {
                self.st.folder_adding_item = on;
                self.st.folder_item_edit = None;
                self.st.folder_manual_form = false;
                self.st.folder_search_selected = 0;
                self.st.folder_search_extra.clear();
                self.st.folder_search_query.clear();
                if on {
                    self.st.folder_search_mode = smooth_core::folder_search::SearchMode::ProgramsOnly;
                    self.st.drafts.insert(Field::FolderAppSearch, TextBox::default());
                    self.st.drafts.insert(Field::FolderItemName, TextBox::default());
                    self.st.drafts.insert(Field::FolderItemTarget, TextBox::default());
                    self.st.drafts.insert(Field::FolderItemArgs, TextBox::default());
                    self.refresh_apps();
                    self.ensure_folder_index(false);
                    self.set_field(Some(Field::FolderAppSearch));
                } else if matches!(self.st.field, Some(Field::FolderAppSearch | Field::FolderItemName | Field::FolderItemTarget | Field::FolderItemArgs)) {
                    self.set_field(None);
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FolderItemAddApp(fid, app_id) => {
                let name = self.st.app(&app_id).map(|a| a.name.clone()).unwrap_or_else(|| self.st.app_name(&app_id));
                let item = smooth_core::folders::FolderItem { id: 0, name, target: app_id, args: String::new(), icon: String::new() };
                if smooth_core::folders::add_item(&mut self.st.folders, fid, item).is_some() {
                    self.folders_changed();
                }
            }
            Act::FolderItemAddTarget(fid, name, target) => {
                let item = smooth_core::folders::FolderItem { id: 0, name, target, args: String::new(), icon: String::new() };
                if smooth_core::folders::add_item(&mut self.st.folders, fid, item).is_some() {
                    self.folders_changed();
                }
            }
            Act::FolderItemToggleManual => {
                self.st.folder_manual_form ^= true;
                if self.st.folder_manual_form {
                    self.set_field(Some(Field::FolderItemTarget));
                } else {
                    self.set_field(Some(Field::FolderAppSearch));
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FolderSearchMode(mode) => {
                if self.st.folder_search_mode != mode {
                    self.st.folder_search_mode = mode;
                    self.st.folder_search_selected = 0;
                    self.st.folder_search_extra.clear();
                    self.st.folder_search_query.clear();
                    let q = self.st.draft(Field::FolderAppSearch).trim().to_string();
                    if q.chars().count() >= 2 {
                        jobs::folder_search(&self.link, q, mode);
                    }
                    self.set_field(Some(Field::FolderAppSearch));
                    self.dirty |= topic::VIEW | topic::EDIT;
                }
            }
            Act::FolderIndexRefresh => {
                self.st.folder_indexing = false;
                self.ensure_folder_index(true);
            }
            Act::FolderItemBrowse(fid) => {
                if !self.folders_open() {
                    self.close(false);
                }
                jobs::choose_folder_item(&self.link, fid);
            }
            Act::FolderItemEdit(fid, item_id) => {
                if self.st.field == Some(Field::FolderName) {
                    self.commit_field();
                }
                let switched = self.st.folder_edit != Some(fid);
                if !self.folders_open() {
                    self.open(What::Folders, Some(at.monitor), None);
                }
                self.st.folder_edit = Some(fid);
                self.st.folder_item_edit = item_id;
                if let Some(folder_name) = self.st.folder(fid).map(|f| f.name.clone()) {
                    if switched || self.st.draft(Field::FolderName) != folder_name {
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&folder_name));
                    }
                }
                let existing = item_id.and_then(|iid| self.st.folder(fid).and_then(|f| f.items.iter().find(|i| i.id == iid))).cloned();
                match existing {
                    Some(item) => {
                        self.st.folder_adding_item = false;
                        self.st.drafts.insert(Field::FolderItemName, TextBox::new(&item.name));
                        self.st.drafts.insert(Field::FolderItemTarget, TextBox::new(&item.target));
                        self.st.drafts.insert(Field::FolderItemArgs, TextBox::new(&item.args));
                        self.set_field(Some(Field::FolderItemName));
                    }
                    None => {
                        self.st.drafts.insert(Field::FolderItemName, TextBox::default());
                        self.st.drafts.insert(Field::FolderItemTarget, TextBox::default());
                        self.st.drafts.insert(Field::FolderItemArgs, TextBox::default());
                        if self.st.folder_adding_item {
                            self.set_field(Some(Field::FolderItemName));
                        } else if matches!(self.st.field, Some(Field::FolderItemName | Field::FolderItemTarget | Field::FolderItemArgs)) {
                            self.set_field(None);
                        }
                    }
                }
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Act::FolderItemSave(fid) => self.save_folder_item(fid),
            Act::FolderEntryMove(fid, id, by) => {
                let at = smooth_core::folders::entries(&self.st.folders, fid).iter().position(|e| e.id() == id);
                if at.and_then(|at| at.checked_add_signed(by)).is_some_and(|to| smooth_core::folders::move_entry(&mut self.st.folders, fid, id, to)) {
                    self.folders_changed();
                }
            }
            Act::FolderItemRemove(fid, iid) => {
                if smooth_core::folders::remove_item(&mut self.st.folders, fid, iid) {
                    if self.st.folder_item_edit == Some(iid) {
                        self.st.folder_item_edit = None;
                        if matches!(self.st.field, Some(Field::FolderItemName | Field::FolderItemTarget | Field::FolderItemArgs)) {
                            self.set_field(None);
                        }
                    }
                    self.folders_changed();
                }
            }
            Act::FolderItemChooseIcon(fid, iid) => {
                self.reopen_menu = if let Some(What::FolderMenu(root)) = self.panel() { Some((*root, self.st.folder_at)) } else { None };
                if !self.folders_open() {
                    self.close(false);
                }
                jobs::choose_folder_icon(&self.link, fid, Some(iid));
            }
            Act::FolderItemResetIcon(fid, iid) => {
                if smooth_core::folders::set_item_icon(&mut self.st.folders, fid, iid, "") {
                    self.folders_changed();
                }
            }
            Act::TourSkip => self.close(true),
            Act::TourGo(r) => self.tour_go(r, at),
            Act::TourShow(id) => self.tour_show(id, at),
            Act::TourTry(n) => self.tour_try(n),
            Act::TryOn => self.try_on(at),
            Act::TryUndo => self.try_undo(),
            Act::HintNever(h) => self.hint_never(h),
            Act::HintsForget => self.forget_habits(),
            Act::PrivacyAccept => self.accept_privacy(),
            Act::WipeAsk(w) => {
                self.st.wipe = w;
                self.dirty |= topic::VIEW;
            }
            Act::Wipe(w) => self.wipe(w, at),
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    pub(crate) fn windows_of(&self, id: &str) -> Vec<isize> {
        self.st.tasks.iter().find(|t| t.id.eq_ignore_ascii_case(id)).map(|t| t.windows.clone()).unwrap_or_default()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str) {
        let w = self.windows_of(id);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                if self.st.cfg.bar.stage.enabled && !self.game && !self.run.trial && !self.run.hands_off && self.stage_mgr.group_for_hwnd(w[i]).is_some() {
                    self.stage_park(w[i]);
                } else {
                    wins::minimize(w[i]);
                }
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                if let Some(&back) = w.last() {
                    if !self.stage_activate_hwnd(back) {
                        wins::activate(back);
                    }
                }
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                if !self.stage_activate_hwnd(first) {
                    wins::activate(first);
                }
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    pub fn show(&mut self, id: &str) {
        let Some(w) = smooth_core::tasks::to_show(&self.windows_of(id), self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        if !self.stage_activate_hwnd(w) {
            wins::activate(w);
        }
    }
    /// A pill for the bar of the screen in use, unless it is there.
    fn put_on_bar(&mut self, i: Island) {
        let name = self.st.my_screen();
        self.set(|c| c.bar.on_mut(&name).put(i));
    }
    /// Change the bar the settings are showing.
    pub fn set_bar(&mut self, f: impl Fn(&mut smooth_core::config::Face)) {
        let name = self.st.bar_of.clone();
        self.set(|c| f(c.bar.on_mut(&name)));
    }
    fn switch_pill(&mut self, a: Island, b: Island, monitor: isize) {
        // The menu may have been open for a while: whoever has gone from the bar since stays away.
        if !self.st.face(monitor).clone().switch(a, b) {
            return;
        }
        if matches!(self.panel(), Some(What::Widget(i)) if *i == a || *i == b) {
            self.close(false);
        }
        if let Some(ctx) = self.screen(monitor).map(|s| s.ctx).filter(|_| self.st.face(monitor).free) {
            crate::layout::settle(&mut self.st, &self.gfx.shared, ctx);
        }
        let name = self.st.screen_name(monitor).to_string();
        self.set(|c| {
            c.bar.on_mut(&name).switch(a, b);
        });
        // The others that have the same bar, too.
        let own = self.st.cfg.bar.screens.contains_key(&name);
        for s in &mut self.screens {
            let same = if own { s.m.id == monitor } else { !self.st.cfg.bar.screens.contains_key(self.st.screen_name(s.m.id)) };
            if same {
                s.rename(a, b);
            }
        }
        // What was under the pointer or had the focus goes by its new name.
        for slot in self.hover.iter_mut().map(|h| &mut h.1).chain(self.focus.iter_mut().map(|f| &mut f.1)) {
            if let Slot::Bar(i) = slot {
                *i = crate::overlay::other_name(*i, a, b);
            }
        }
        self.pill_data(b);
        self.dirty |= topic::VIEW;
        crate::uia::announce(self, crate::views::settings::island_name(b));
    }
    /// Get what it tells right away: nobody may have needed that until now.
    fn pill_data(&mut self, i: Island) {
        match i {
            Island::Memory | Island::Cpu | Island::Disk | Island::Network => self.later(Tick::Stats, 0),
            Island::Ai => self.after(Tick::Limits, 0),
            _ => {}
        }
    }
    /// Bring the app forward that plays: the window that names the song if there is one, as browsers do, or its last one.
    fn show_player(&mut self) {
        let Some(t) = self.st.track.clone() else { return };
        let st = &self.st;
        let mine = |id: &str| crate::views::widgets::media_source_matches(st, id, &crate::views::widgets::windows(st, 0, id), &t.app);
        let Some(id) = st.tasks.iter().filter(|x| !x.windows.is_empty()).map(|x| &x.id).chain(st.apps.iter().map(|a| &a.id)).find(|id| mine(id)).cloned() else {
            // Not on any list: a player without a window, or one that is hidden.
            return self.launch(t.app, false);
        };
        let named = st.wins.iter().find(|w| !t.title.is_empty() && st.owner.get(&w.hwnd) == Some(&id) && w.title.contains(&t.title)).map(|w| w.hwnd);
        match named {
            Some(h) => {
                self.close(false);
                self.poke(&id, Poke::Hop(STEP));
                wins::activate(h);
            }
            None => self.show(&id),
        }
    }
    pub fn strip(&mut self, by: i32) {
        let end = crate::views::home::strip_end(&self.st);
        self.st.strip_at = self.st.strip_at.min(end).saturating_add_signed(by as isize).min(end);
        self.dirty |= topic::VIEW;
    }
    pub(crate) fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    /// Minimise everything, or bring it all back the way it was.
    /// Show the desktop, but never bring the windows back.
    pub fn bare_desktop(&mut self) {
        if self.st.wins.iter().any(|w| !w.minimized && !self.st.desktop_stubborn.contains(&w.hwnd)) {
            self.toggle_desktop();
        }
    }
    fn toggle_desktop(&mut self) {
        if self.run.hands_off {
            return;
        }
        self.close(false);
        self.windows();
        let visible: Vec<isize> = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let minimized_saved = self.st.desktop_saved.iter().filter(|s| wins::exists(s.hwnd) && wins::is_minimized(s.hwnd)).count();
        let non_stubborn_visible = visible.iter().any(|h| !self.st.desktop_stubborn.contains(h));
        if !self.st.desktop_saved.is_empty() && minimized_saved > 0 && !non_stubborn_visible {
            let saved = std::mem::take(&mut self.st.desktop_saved);
            self.st.desktop_stubborn.clear();
            for s in saved.iter().rev() {
                if wins::exists(s.hwnd) {
                    wins::restore_snapshot(s);
                }
            }
            if let Some(top) = saved.iter().find(|s| wins::exists(s.hwnd)) {
                wins::front(top.hwnd);
            }
            self.st.desktop_placing = saved;
            self.st.desktop_snap_passes = 2;
            self.later(Tick::DesktopPlace, 140);
        } else if !visible.is_empty() {
            self.st.desktop_placing.clear();
            self.st.desktop_snap_passes = 0;
            self.st.desktop_stubborn.clear();
            self.cancel(Tick::DesktopPlace);
            let snaps: Vec<wins::Snapshot> = visible.iter().filter_map(|&h| wins::snapshot(h)).collect();
            self.st.desktop_saved = snaps;
            for &h in visible.iter().rev() {
                wins::minimize_quiet(h);
            }
            self.later(Tick::DesktopHideCheck, 180);
        }
        self.after(Tick::Windows, 160);
        self.dirty |= topic::APPS | topic::VIEW;
    }
    pub(crate) fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    /// Permanently dismiss a notification from Smoove's history and Windows Action Center.
    fn dismiss_note(&mut self, uid: u64) {
        if let Some(win_id) = self.dismiss_note_local(uid) {
            let _ = self.to.notes.send(notify::Cmd::Remove(win_id));
        }
    }
    /// Remove a notification from Smoove's UI immediately without removing it from Windows Action Center yet,
    /// returning its Windows notification ID so removal can happen after COM activation completes.
    fn dismiss_note_local(&mut self, uid: u64) -> Option<u32> {
        let win_id = self.st.note_store.dismiss_uid(uid, util::now());
        self.st.sync_notes_view();
        self.st.toasts.retain(|t| t.note.uid != uid);
        self.st.drafts.retain(|k, _| !matches!(k, Field::NoteReply(u, _) if *u == uid));
        self.st.note_picks.retain(|(u, _), _| *u != uid);
        if matches!(self.st.field, Some(Field::NoteReply(u, _)) if u == uid) {
            self.set_field(None);
        }
        self.notes_changed();
        win_id
    }
    /// Hide a popup banner only, keeping the notification in Notification Center history (like Windows 11).
    fn hide_toast(&mut self, seq: u64) {
        let info = self.st.toast_by_seq(seq).map(|t| (t.replace_key == Some("smoove-bar-prompt"), t.note.uid));
        if let Some((is_bar_prompt, uid)) = info {
            if is_bar_prompt {
                self.st.bar_prompt_until = None;
                self.cancel(Tick::BarPrompt);
            }
            if self.shown.panel.is_none() && matches!(self.st.field, Some(Field::NoteReply(u, _)) if u == uid) {
                self.set_field(None);
            }
        }
        self.st.toasts.retain(|t| t.seq != seq);
        self.dirty |= topic::NOTES | topic::PILL;
    }
    fn open_note(&mut self, n: notify::Note, win_id: Option<u32>, at: At) {
        let remove_now = |this: &Self, id: Option<u32>| {
            if let Some(id) = id {
                let _ = this.to.notes.send(notify::Cmd::Remove(id));
            }
        };
        if let Some(l) = n.link {
            remove_now(self, win_id);
            self.act(Act::Url(l), at);
            return;
        }
        if smooth_core::toast::is_snipping_aumid(&n.aumid) {
            if let Some(path) = self.recent_shot_path() {
                remove_now(self, win_id);
                self.draw_on(path);
                return;
            }
        }
        let sender = self.st.sender(&n);
        if !n.aumid.is_empty() {
            self.expect();
            wins::let_forward();
            if self.shown.panel.is_some() {
                self.close(false);
            }
            let activation = match n.launch_type {
                smooth_core::toast::ActivationType::Protocol => smooth_core::toast::ActivationType::Protocol,
                _ => smooth_core::toast::ActivationType::Foreground,
            };
            jobs::activate_note(&self.link, notify::ActivateReq { aumid: n.aumid, arguments: n.launch, activation, inputs: vec![] }, sender, win_id.unwrap_or(0));
            return;
        }
        remove_now(self, win_id);
        if !sender.is_empty() {
            self.show(&sender);
        }
    }
    fn run_note_action(&mut self, uid: u64, action_idx: usize, at: At) {
        use smooth_core::toast::{ActivationType, ToastInput};
        let Some(note) = self.st.note_by_uid(uid).cloned() else { return };
        let Some(action) = note.actions.get(action_idx).cloned() else { return };

        // Collect all inputs (text replies + dropdown selections) from the notification.
        let mut inputs = vec![];
        for (i, inp) in note.inputs.iter().enumerate() {
            match inp {
                ToastInput::Text { id, default, .. } => {
                    let f = Field::NoteReply(uid, i as u8);
                    let raw = if self.st.drafts.contains_key(&f) { self.st.draft(f).to_string() } else { default.clone() };
                    if action.input_id.as_deref() == Some(id.as_str()) && raw.trim().is_empty() {
                        // Don't submit an empty quick reply; focus the input so the user can type.
                        self.set_field(Some(f));
                        self.dirty |= topic::EDIT | topic::NOTES;
                        return;
                    }
                    inputs.push((id.clone(), raw));
                }
                ToastInput::Selection { id, default, options, .. } => {
                    let fallback = if !default.is_empty() { default.as_str() } else { options.first().map_or("", |o| o.id.as_str()) };
                    let val = self.st.note_pick(uid, id, fallback);
                    inputs.push((id.clone(), val));
                }
            }
        }

        match action.activation {
            ActivationType::System => {
                if action.arguments.eq_ignore_ascii_case("snooze") {
                    let mins = action.input_id.as_deref().and_then(|id| inputs.iter().find(|(k, _)| k == id)).or_else(|| inputs.first()).and_then(|(_, v)| v.trim().parse::<u64>().ok()).unwrap_or(9);
                    self.dismiss_note(uid);
                    self.schedule_snooze(note, mins);
                } else {
                    self.dismiss_note(uid);
                }
            }
            ActivationType::Protocol => {
                self.dismiss_note(uid);
                if smooth_core::toast::is_safe_link(&action.arguments) {
                    self.act(Act::Url(action.arguments), at);
                }
            }
            ActivationType::Background => {
                let fallback = String::new();
                let win_id = self.dismiss_note_local(uid).unwrap_or(0);
                jobs::activate_note(&self.link, notify::ActivateReq { aumid: note.aumid, arguments: action.arguments, activation: ActivationType::Background, inputs }, fallback, win_id);
            }
            ActivationType::Foreground => {
                let sender = self.st.sender(&note);
                let win_id = self.dismiss_note_local(uid).unwrap_or(0);
                self.expect();
                wins::let_forward();
                if self.shown.panel.is_some() {
                    self.close(false);
                }
                jobs::activate_note(&self.link, notify::ActivateReq { aumid: note.aumid, arguments: action.arguments, activation: ActivationType::Foreground, inputs }, sender, win_id);
            }
        }
    }
    pub fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            // Some programs open their menu with the left button too, but none with the middle one.
            if c == tray::Click::Right || c != tray::Click::Middle && self.shown.panel.is_none() {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    /// Delete something that was saved, for good.
    fn wipe(&mut self, w: Wipe, at: At) {
        self.st.wipe = None;
        match w {
            Wipe::All => return Wipe::EACH.into_iter().for_each(|w| self.wipe(w, at)),
            Wipe::Lists => {
                self.st.todos.clear();
                self.todos_changed();
                self.st.own.clear();
                self.events_changed();
            }
            Wipe::Clipboard => {
                // What is pinned, too.
                self.st.stash.items.iter_mut().for_each(|i| i.pinned = false);
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Wipe::Notes => self.act(Act::NotesClear, at),
            Wipe::Screen => {
                self.st.screen = Default::default();
                self.unsaved.screen = true;
            }
            Wipe::Talks => self.ask_forget_all(true),
            Wipe::Groups => {
                self.st.spaces.clear();
                self.spaces_changed();
                self.st.folders.clear();
                self.folders_changed();
                self.stage_mgr.set_app_stage_memory(Default::default());
                let _ = std::fs::remove_file(crate::app::file("stage_sizes.json"));
            }
            Wipe::Habits => {
                self.forget_habits();
                self.st.run_history.clear();
                self.unsaved.run = true;
                self.st.emoji_history.clear();
                self.unsaved.emoji = true;
            }
            Wipe::Faults => {
                for f in ["crash.txt", "winkey.txt"] {
                    let _ = std::fs::remove_file(crate::app::file(f));
                }
            }
            Wipe::Voice => {
                self.voice_delete_data();
            }
        }
        // Now, and not in a moment: who deletes something wants it gone.
        self.save();
        self.dirty = topic::ALL;
    }
    pub(crate) fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    pub(crate) fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search if self.st.chatting => self.ask_enter(&text),
            Field::ReportName => self.set_field(Some(Field::ReportText)),
            Field::ReportText => self.send_report(),
            Field::SmooveDropAlias => {
                let alias = if text.is_empty() { "Smoove PC".into() } else { text };
                self.st.lan_renaming = false;
                self.set(|c| c.lan_share.alias = alias);
                self.set_field(None);
                self.dirty |= topic::VIEW | topic::EDIT;
            }
            Field::PhoneIpPort => {
                let code = self.st.draft(Field::PhoneCode).trim().to_string();
                if code.is_empty() {
                    jobs::phone_connect(&self.link, text);
                } else {
                    jobs::phone_pair(&self.link, text, code);
                }
            }
            Field::PhoneCode => {
                let ip = self.st.draft(Field::PhoneIpPort).trim().to_string();
                jobs::phone_pair(&self.link, ip, text);
            }
            Field::PhoneUnlockPin => {
                if let Some(serial) = self.st.adb_devices.first().map(|d| d.serial.clone()) {
                    self.act(Act::PhoneUnlockSend(serial), self.keyboard());
                }
            }
            Field::Search | Field::Filter | Field::Clips | Field::Run | Field::Emoji | Field::SettingsSearch | Field::VpnSearch | Field::FolderAppSearch => {}
            Field::NoteReply(uid, idx) => {
                if let Some(note) = self.st.note_by_uid(uid).cloned() {
                    let input_id = note.inputs.get(idx as usize).map(|i| i.id().to_string());
                    let action_idx = input_id.as_deref().and_then(|id| note.input_action(id).map(|(i, _)| i)).or_else(|| note.visible_actions().first().map(|(i, _)| *i));
                    if let Some(ai) = action_idx {
                        self.run_note_action(uid, ai, self.keyboard());
                    }
                }
            }
            Field::FolderName => {
                if let Some(id) = self.st.folder_edit {
                    if !text.is_empty() && smooth_core::folders::rename_folder(&mut self.st.folders, id, &text) {
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&text));
                        self.folders_changed();
                    } else if let Some(folder) = self.st.folder(id) {
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&folder.name));
                    }
                }
                self.set_field(None);
            }
            Field::FolderItemName | Field::FolderItemTarget | Field::FolderItemArgs => {
                if let Some(fid) = self.st.folder_edit {
                    self.save_folder_item(fid);
                }
            }
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                // On another day's page a day has to be named only to mean a different one.
                let page = if f == Field::Agenda { self.st.day } else { today };
                let Some(e) = quickadd::parse(&text, today, page) else { return };
                let day = e.day;
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::PillApps => {
                let of = match self.panel() {
                    Some(What::BarApps) => Pins::Bar,
                    Some(What::StartApps) => Pins::Start,
                    _ => Pins::Pill,
                };
                let Some(id) = crate::views::home::choices(&self.st, of).first().map(|a| a.0.to_string()).filter(|_| !text.is_empty()) else { return };
                let mut pins = match of {
                    Pins::Bar => self.st.pins().to_vec(),
                    Pins::Pill => self.st.cfg.home.app_pins.clone(),
                    Pins::Start => crate::views::start::pinned(&self.st),
                };
                if !pins.contains(&id) {
                    pins.push(id);
                }
                self.set(|c| match of {
                    Pins::Bar => c.bar.pins = Some(pins),
                    Pins::Pill => c.home.app_pins = pins,
                    Pins::Start => c.bar.start_pins = Some(pins),
                });
                clear(self);
            }
            Field::SpaceName => {
                clear(self);
                self.set_field(None);
                self.space_save(&text);
            }
            Field::SpaceRename => self.space_renamed(&text),
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::Shutdown => {
                if text.trim().is_empty() || smooth_core::shutdown::minutes(&text).is_some() {
                    self.act(Act::ShutdownIn(self.st.shutdown_pick), self.keyboard());
                }
            }
            Field::KeepAwake => {
                if text.trim().is_empty() || smooth_core::shutdown::minutes(&text).is_some() {
                    let secs = (self.st.keep_awake_pick.clamp(1, smooth_core::shutdown::MOST) * 60) as u64;
                    self.act(Act::KeepAwakeFor(secs), self.keyboard());
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Zone => {
                if let Some((i, name)) = self.st.zone_hits.first().cloned() {
                    self.act(Act::AddClock(self.st.zones[i].0.clone(), name), self.keyboard());
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::MediaBlock => {
                if !text.is_empty() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.home.media_disabled.iter().any(|x| x.eq_ignore_ascii_case(&text)) {
                            c.home.media_disabled.push(text);
                        }
                    });
                }
            }
            Field::Name | Field::Font | Field::Accent | Field::GlassColour | Field::ClockName(_) => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::ClockName(i) => {
                // Without a name nobody would know what it shows.
                if t.is_empty() {
                    self.clock_fields();
                } else {
                    self.set(|c| c.general.clocks.get_mut(i as usize).into_iter().for_each(|z| z.name = t.clone()));
                }
            }
            Field::Accent => {
                let hex = smooth_core::color::Color::parse(&t).map_or(String::new(), |c| c.hex());
                self.st.drafts.insert(Field::Accent, TextBox::new(&hex));
                self.set(|c| c.look.accent = hex);
            }
            Field::GlassColour => {
                let hex = smooth_core::color::Color::parse(&t).map_or(String::new(), |c| c.hex());
                self.st.drafts.insert(Field::GlassColour, TextBox::new(&hex));
                self.set(|c| c.look.glass_colour = hex);
            }
            Field::FolderName => {
                if let Some(id) = self.st.folder_edit {
                    if !t.is_empty() && smooth_core::folders::rename_folder(&mut self.st.folders, id, &t) {
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&t));
                        self.folders_changed();
                    } else if let Some(folder) = self.st.folder(id) {
                        self.st.drafts.insert(Field::FolderName, TextBox::new(&folder.name));
                    }
                }
            }
            _ => {}
        }
    }

    fn save_folder_item(&mut self, fid: u64) {
        let name = self.st.draft(Field::FolderItemName).trim().to_string();
        let target = smooth_core::folders::normalize_target(self.st.draft(Field::FolderItemTarget));
        let args = self.st.draft(Field::FolderItemArgs).trim().to_string();
        if target.is_empty() {
            self.say(tr("Enter a target path or address"), "");
            return;
        }
        let saved = match self.st.folder_item_edit {
            Some(iid) => smooth_core::folders::update_item(&mut self.st.folders, fid, iid, &name, &target, &args),
            None => smooth_core::folders::add_item(&mut self.st.folders, fid, smooth_core::folders::FolderItem { id: 0, name, target, args, icon: String::new() }).is_some(),
        };
        if saved {
            self.st.folder_item_edit = None;
            self.st.folder_adding_item = false;
            self.st.drafts.insert(Field::FolderItemName, TextBox::default());
            self.st.drafts.insert(Field::FolderItemTarget, TextBox::default());
            self.st.drafts.insert(Field::FolderItemArgs, TextBox::default());
            self.set_field(None);
            self.folders_changed();
        }
    }

    /// The colour under the pointer, and the click that takes it.
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else {
            self.picker_target = None;
            if let Some(page) = self.reopen_settings.take() {
                self.open(What::Settings(page), None, None);
            }
            return;
        };
        let hex = c.hex();
        if taken {
            if let Some(target) = self.picker_target.take() {
                self.st.picker_hsl[target.index()] = Some(c.hsl());
                let h = hex.clone();
                match target {
                    ColorKind::Accent => self.set(|cfg| cfg.look.accent = h),
                    ColorKind::Glass => self.set(|cfg| cfg.look.glass_colour = h),
                }
                if let Some(page) = self.reopen_settings.take() {
                    self.open(What::Settings(page), None, None);
                }
            } else {
                self.copy(&hex);
                self.keep(StashKind::Text(hex.clone()));
                self.say(tr("Copied"), &hex);
            }
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
