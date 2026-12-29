//! Which app buttons the bar shows, and matching windows to apps.

/// The app that is also the desktop.
pub const EXPLORER: &str = "Microsoft.Windows.Explorer";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub windows: Vec<isize>,
    pub pinned: bool,
}

/// `order` is the user's arrangement and survives between calls; new apps go to its end.
/// `windows` are `(window, app id)`, front to back.
pub fn arrange(order: &mut Vec<String>, pins: &[String], windows: &[(isize, String)], hidden: &[String]) -> Vec<Task> {
    let mut seen = std::collections::HashSet::new();
    order.retain(|id| (pins.contains(id) || windows.iter().any(|w| w.1 == *id)) && seen.insert(id.clone()));
    for p in pins {
        if !order.contains(p) {
            // After the pin before it, so that pins keep their order when nothing was moved.
            let i = pins.iter().position(|x| x == p).unwrap_or(0);
            let at = pins[..i].iter().rev().find_map(|q| order.iter().position(|o| o == q)).map_or(0, |x| x + 1);
            order.insert(at, p.clone());
        }
    }
    // Older windows are at the back.
    for (_, id) in windows.iter().rev() {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    order.iter().filter(|id| !hidden.contains(id)).map(|id| Task { id: id.clone(), windows: windows.iter().filter(|w| w.1 == *id).map(|w| w.0).collect(), pinned: pins.contains(id) }).collect()
}

/// The window of an app to bring forward when one of its messages is clicked: the one in use, or else the
/// one that was used last. `windows` are front to back.
pub fn to_show(windows: &[isize], active: isize) -> Option<isize> {
    windows.iter().find(|w| **w == active).or(windows.first()).copied()
}

/// How to end an app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Nothing else lives in it: stop the program.
    Program(u32),
    /// Its program also shows windows of other apps: ask only this window to close.
    Window(isize),
}
/// A window as far as ending its app is concerned.
pub struct Living<'a> {
    pub window: isize,
    pub app: &'a str,
    pub pid: u32,
    pub exe: &'a str,
}
/// What to stop for the app `id`, and nothing that belongs to another one. The profiles and web apps of a browser
/// are apps of their own in one program, and Windows keeps the frames of all store apps in another.
pub fn to_end(id: &str, windows: &[Living]) -> Vec<End> {
    let mut out = vec![];
    for w in windows.iter().filter(|w| w.app == id) {
        let frame = w.exe.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case("ApplicationFrameHost.exe"));
        let shared = frame || windows.iter().any(|o| o.pid == w.pid && o.app != id);
        let end = if shared { End::Window(w.window) } else { End::Program(w.pid) };
        if !out.contains(&end) {
            out.push(end);
        }
    }
    out
}

/// Move an app from one place to another in a row of which the first `seen` are on the bar and the rest in the box
/// next to it. From one to the other two change places: out of the box, it is the last one on the bar that goes to
/// where it was. Into the box, the one that was there comes to the end of the bar. All others in the box stay.
pub fn trade<T>(row: &mut Vec<T>, seen: usize, from: usize, to: usize) {
    if from.max(to) >= row.len() {
        return;
    }
    if to < seen && seen <= from {
        crate::layout::move_item(row, from, to);
        crate::layout::move_item(row, seen, from);
    } else if from < seen && seen <= to {
        let x = row.remove(from);
        crate::layout::move_item(row, to - 1, seen - 1);
        row.insert(to, x);
    } else {
        crate::layout::move_item(row, from, to);
    }
}
/// Give those in `now` this order. Whatever else is in the row, such as hidden apps, stays where it is.
pub fn rearrange(order: &mut [String], now: &[String]) {
    let mut next = now.iter().filter(|n| order.contains(n)).cloned().collect::<Vec<_>>().into_iter();
    for o in order.iter_mut().filter(|o| now.contains(o)) {
        if let Some(n) = next.next() {
            *o = n;
        }
    }
}

/// Whether a window on `win_monitor` belongs on the bar of `monitor`.
/// When only one screen is connected, or the bar is only on one screen, every window is shown.
pub fn show_window_on(mode: crate::config::AppsOn, monitor: isize, primary: isize, win_monitor: isize, monitor_count: usize, all_screens: bool) -> bool {
    if monitor_count <= 1 || !all_screens || monitor == 0 {
        return true;
    }
    match mode {
        crate::config::AppsOn::Everywhere => true,
        crate::config::AppsOn::Own => win_monitor == monitor,
        crate::config::AppsOn::MainAndOwn => monitor == primary || win_monitor == monitor,
    }
}

/// Whether an app icon should appear on a screen's bar. Pinned apps stay everywhere.
pub fn show_task_on(pinned: bool, launcher: bool, has_window_here: bool) -> bool {
    pinned || (!launcher && has_window_here)
}

/// Pins first and in their order, then the rest as it was. For when the pins become known after the open windows.
pub fn pins_first(order: &mut [String], pins: &[String]) {
    order.sort_by_key(|id| pins.iter().position(|p| p == id).unwrap_or(pins.len()));
}

/// Whether a Start shortcut already lists a game found in a Steam library.
pub fn same_steam_game(id: &str, name: &str, game_id: &str, game_name: &str) -> bool {
    // The shortcut and the manifest can differ in punctuation or trailing spaces.
    if id.starts_with("steam://rungameid/") {
        id == game_id
    } else {
        name == game_name
    }
}

/// Finds the installed app a window belongs to. `apps` are `(id, program behind the shortcut)`.
pub fn match_app(aumid: &str, exe: &str, apps: &[(&str, &str)]) -> Option<usize> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if !aumid.is_empty() {
        if let Some(i) = apps.iter().position(|a| same(a.0, aumid)) {
            return Some(i);
        }
    }
    if exe.is_empty() {
        return None;
    }
    // Folder windows do not say whose they are.
    if exe.to_lowercase().ends_with("\\explorer.exe") {
        if let Some(i) = apps.iter().position(|a| same(a.0, EXPLORER)) {
            return Some(i);
        }
    }
    if let Some(i) = apps.iter().position(|a| same(a.1, exe)) {
        return Some(i);
    }
    // Launchers that update themselves: `…\Name\Update.exe` or `…\Name\Name.exe` starts `…\Name\app-1.2\Name.exe`.
    let split = |p: &str| p.rfind('\\').map(|i| (p[..=i].to_lowercase(), p[i + 1..].to_lowercase()));
    let (dir, name) = split(exe)?;
    let same_name = apps.iter().position(|a| split(a.1).is_some_and(|(d, n)| (n == "update.exe" || n == name) && dir.starts_with(&d)));
    // Games are below the folder of Steam, but they are not Steam.
    if same_name.is_some() || dir.contains("\\steamapps\\") {
        return same_name;
    }
    // Programs that leave their windows to a helper further down: `…\Steam.exe` to `…\bin\steamwebhelper.exe`,
    // `…\Name.Launcher.exe` to `…\v1.2\Name.Client.exe`.
    apps.iter().position(|a| {
        split(a.1).is_some_and(|(d, n)| {
            let own = n.trim_end_matches(".exe").trim_end_matches("launcher").trim_end_matches(['.', '-', '_', ' ']);
            own.len() > 2 && name.starts_with(own) && dir.len() > d.len() && dir.starts_with(&d)
        })
    })
}

/// Something pinned to the Windows taskbar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcut {
    pub id: String,
    /// What it starts, if that is all it does. With arguments it can be anything the program does, such as a web
    /// page in a window of its own or one profile of a browser.
    pub program: String,
    /// The file of the shortcut.
    pub file: String,
}

/// The pins, with those that cannot be started exchanged for the app they stand for. That is a helper pinned
/// from its window, or a name that only the shortcut on the taskbar uses. If the program is in no list of apps, it
/// goes by its path, and if there is more to it than the program, by the shortcut. A pin that nobody recognises
/// stays as it is.
pub fn mend(pins: &[String], shortcuts: &[Shortcut], apps: &[(&str, &str)]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for p in pins {
        let known = apps.iter().any(|a| a.0 == p);
        let shortcut = shortcuts.iter().find(|s| s.id == *p);
        let exe = if p.contains(":\\") { p } else { shortcut.map_or("", |s| &s.program) };
        let app = if known { None } else { match_app("", exe, apps) };
        let id = match app {
            Some(i) => apps[i].0,
            None if known || apps.is_empty() => p,
            None if exe.is_empty() => shortcut.map_or(p, |s| &s.file),
            None => exe,
        };
        let id = id.to_string();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

/// A window that names itself like a shortcut on the taskbar belongs to that one: it is how the profiles of a browser
/// stay apart. Apps in the list keep their own names.
pub fn own_shortcut<'a>(aumid: &str, shortcuts: &'a [Shortcut], apps: &[(&str, &str)]) -> Option<&'a str> {
    let s = shortcuts.iter().find(|s| !aumid.is_empty() && s.id.eq_ignore_ascii_case(aumid))?;
    (s.program.is_empty() && !s.file.is_empty() && !apps.iter().any(|a| a.0.eq_ignore_ascii_case(aumid))).then_some(&s.file)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    fn ids(t: &[Task]) -> String {
        t.iter().map(|t| t.id.as_str()).collect()
    }
    #[test]
    fn apps_change_places_between_the_bar_and_the_box() {
        let to = |from: usize, to: usize| {
            let mut v: Vec<char> = "abcd1234".chars().collect();
            trade(&mut v, 4, from, to);
            v.into_iter().collect::<String>()
        };
        // Out of the box: the last on the bar takes its place there.
        assert_eq!((to(6, 1).as_str(), to(6, 3).as_str(), to(4, 0).as_str()), ("a3bc12d4", "abc312d4", "1abcd234"));
        // Into the box, on the bar and in the box.
        assert_eq!((to(1, 6).as_str(), to(3, 4).as_str(), to(0, 2).as_str(), to(7, 4).as_str()), ("acd312b4", "abc1d234", "bcad1234", "abcd4123"));
        for (seen, n) in (0..7).flat_map(|n| (0..=n).map(move |s| (s, n))) {
            for (a, b) in (0..n + 1).flat_map(|a| (0..n + 1).map(move |b| (a, b))) {
                let mut v: Vec<usize> = (0..n).collect();
                trade(&mut v, seen, a, b);
                let mut all = v.clone();
                all.sort();
                assert_eq!(all, (0..n).collect::<Vec<_>>(), "nothing is lost");
                if a < n && b < n {
                    assert_eq!(v[b], a, "{a} goes to {b} of {n}, {seen} on the bar");
                    if (a < seen) != (b < seen) {
                        assert!((seen..n).filter(|i| ![a, b].contains(i)).all(|i| v[i] == i), "the others in the box stay: {v:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn hidden_apps_stay_where_they_are() {
        let mut order = s(&["a", "hidden", "b", "c"]);
        rearrange(&mut order, &s(&["c", "gone", "a", "b"]));
        assert_eq!(order, s(&["c", "hidden", "a", "b"]));
    }
    #[test]
    fn steam_shortcuts_can_have_different_titles() {
        let id = "steam://rungameid/10";
        assert!(same_steam_game(id, "Game", id, "Game "));
        assert!(same_steam_game(id, "Game Edition", id, "Game: Edition"));
    }
    #[test]
    fn steam_games_can_share_a_title() {
        assert!(!same_steam_game("steam://rungameid/10", "Game", "steam://rungameid/20", "Game"));
    }
    #[test]
    fn shortcuts_without_a_steam_id_still_match_by_name() {
        let id = "steam://rungameid/10";
        assert!(same_steam_game("Shortcut", "Game", id, "Game"));
        assert!(!same_steam_game("Shortcut", "Other", id, "Game"));
    }
    #[test]
    fn a_message_shows_the_window_in_use() {
        assert_eq!(to_show(&[], 7), None);
        assert_eq!(to_show(&[1, 2], 7), Some(1));
        // Already in front: that one stays, instead of the next one coming or it being put away.
        assert_eq!(to_show(&[1], 1), Some(1));
        assert_eq!(to_show(&[1, 2], 2), Some(2));
    }
    #[test]
    fn ending_an_app_leaves_the_others_alone() {
        let w = |window, app, pid, exe| Living { window, app, pid, exe };
        let (b, f) = (r"C:\B\browser.exe", r"C:\Windows\System32\ApplicationFrameHost.exe");
        let all =
            [w(1, "Browser", 10, b), w(2, "Browser.Work", 10, b), w(3, "Notes", 20, "n.exe"), w(4, "Notes", 20, "n.exe"), w(5, "Notes", 21, "n.exe"), w(6, "Work.App", 10, b), w(7, "Store", 30, f)];
        assert_eq!(to_end("Browser", &all), [End::Window(1)], "a profile does not take the other one with it");
        assert_eq!(to_end("Work.App", &all), [End::Window(6)]);
        assert_eq!(to_end("Notes", &all), [End::Program(20), End::Program(21)], "each program once");
        assert_eq!(to_end("Store", &all), [End::Window(7)], "the frame of store apps is never stopped, even if this is the only one seen");
        assert_eq!(to_end("Browser", &all[..1]), [End::Program(10)], "alone in its program");
        assert!(to_end("Gone", &all).is_empty());
    }
    #[test]
    fn pins_first_then_open_ones() {
        let mut o = vec![];
        let w = [(1, "x".to_string()), (2, "b".into()), (3, "y".into()), (4, "x".into())];
        let t = arrange(&mut o, &s(&["a", "b"]), &w, &[]);
        assert_eq!(ids(&t), "abxy");
        assert_eq!((t[2].windows.as_slice(), t[2].pinned, t[0].windows.len()), (&[1, 4][..], false, 0));
        // Moved by the user: the arrangement holds, a closed app leaves, a new pin finds its place.
        o = s(&["x", "a", "b", "y"]);
        let t = arrange(&mut o, &s(&["a", "c", "b"]), &w[..2], &[]);
        assert_eq!(ids(&t), "xacb");
        assert_eq!(ids(&arrange(&mut o, &s(&["a"]), &w, &s(&["x"]))), "aby");
    }
    #[test]
    fn a_helper_belongs_to_its_app() {
        let apps = [("Steam", r"C:\Steam\steam.exe"), ("Vpn", r"C:\P\Vpn\Vpn.Launcher.exe"), ("Go", r"C:\P\go.exe")];
        assert_eq!(match_app("", r"C:\Steam\bin\cef\steamwebhelper.exe", &apps), Some(0));
        assert_eq!(match_app("", r"C:\P\Vpn\v5.1\Vpn.Client.exe", &apps), Some(1));
        assert_eq!(match_app("", r"C:\Steam\steamapps\common\World\steamworld.exe", &apps), None, "a game is not Steam");
        assert_eq!(match_app("", r"C:\Steam\steamreport.exe", &apps), None, "next to the app, not below it");
        assert_eq!(match_app("", r"C:\P\Other\gopher.exe", &apps), None, "too short a name to go by");
    }
    #[test]
    fn pins_that_cannot_be_started_are_exchanged() {
        let apps = [("Edge", r"C:\Edge\msedge.exe"), ("Steam", r"C:\Steam\steam.exe"), ("Vpn", r"C:\P\Vpn\Vpn.Launcher.exe")];
        let shortcuts = [("Vpn.Taskbar", r"C:\P\Vpn\Vpn.Launcher.exe"), ("Only.Pinned", r"D:\only.exe"), ("Edge", r"C:\old.exe")];
        let shortcuts = shortcuts.map(|(id, exe)| Shortcut { id: id.into(), program: exe.into(), file: format!(r"C:\Pins\{id}.lnk") });
        let pins = s(&["Edge", r"C:\Steam\bin\cef\steamwebhelper.exe", "Vpn.Taskbar", "Gone", r"C:\other.exe", "Steam", "Only.Pinned"]);
        let good = mend(&pins, &shortcuts, &apps);
        assert_eq!(good, s(&["Edge", "Steam", "Vpn", "Gone", r"C:\other.exe", r"D:\only.exe"]));
        assert_eq!(mend(&good, &shortcuts, &apps), good);
        assert_eq!(mend(&pins, &shortcuts, &[]), pins, "before the apps are known");
    }
    #[test]
    fn profiles_of_a_browser_stay_apart() {
        let apps = [("Browser", r"C:\B\browser.exe")];
        let own = |n: u8| Shortcut { id: format!("Browser.UserData.Profile{n}"), program: String::new(), file: format!(r"C:\Pins\{n}\Browser.lnk") };
        let shortcuts = [own(1), own(2), Shortcut { id: "Browser".into(), program: String::new(), file: r"C:\Pins\Browser.lnk".into() }];
        let pins = s(&["Browser.UserData.Profile1", "Browser", "Browser.UserData.Profile2"]);
        assert_eq!(mend(&pins, &shortcuts, &apps), s(&[r"C:\Pins\1\Browser.lnk", "Browser", r"C:\Pins\2\Browser.lnk"]));
        assert_eq!(own_shortcut("Browser.UserData.Profile2", &shortcuts, &apps), Some(r"C:\Pins\2\Browser.lnk"));
        assert_eq!(own_shortcut("Browser", &shortcuts, &apps), None, "an app of its own");
        assert_eq!(own_shortcut("", &shortcuts, &apps), None);
        assert_eq!(own_shortcut("Browser.UserData.Profile3", &shortcuts, &apps), None);
    }
    #[test]
    fn pins_that_come_late_still_lead() {
        let w = [(1, "c".to_string()), (2, "x".into()), (3, "a".into())];
        let mut o = vec![];
        arrange(&mut o, &[], &w, &[]);
        let pins = s(&["a", "b", "c"]);
        pins_first(&mut o, &pins);
        assert_eq!(ids(&arrange(&mut o, &pins, &w, &[])), "abcx");
    }
    #[test]
    fn per_screen_filtering_and_reordering_preserves_offscreen_apps() {
        use crate::config::AppsOn;
        // Two screens (1 = primary, 2 = secondary), bar on both.
        assert!(show_window_on(AppsOn::Everywhere, 1, 1, 2, 2, true));
        assert!(show_window_on(AppsOn::Everywhere, 2, 1, 1, 2, true));

        assert!(show_window_on(AppsOn::Own, 1, 1, 1, 2, true));
        assert!(!show_window_on(AppsOn::Own, 1, 1, 2, 2, true));
        assert!(show_window_on(AppsOn::Own, 2, 1, 2, 2, true));
        assert!(!show_window_on(AppsOn::Own, 2, 1, 1, 2, true));

        assert!(show_window_on(AppsOn::MainAndOwn, 1, 1, 2, 2, true));
        assert!(show_window_on(AppsOn::MainAndOwn, 2, 1, 2, 2, true));
        assert!(!show_window_on(AppsOn::MainAndOwn, 2, 1, 1, 2, true));

        // Screen unplugged -> everything appears on the remaining screen.
        assert!(show_window_on(AppsOn::Own, 1, 1, 2, 1, true));
        assert!(show_window_on(AppsOn::MainAndOwn, 2, 1, 1, 1, true));

        // Pinned apps stay everywhere; unpinned running apps need a window on this screen.
        assert!(show_task_on(true, false, false));
        assert!(show_task_on(true, true, false));
        assert!(!show_task_on(false, false, false));
        assert!(show_task_on(false, false, true));
        assert!(!show_task_on(false, true, true));

        // Dragging on screen 2 (where only a, c, e are visible) never loses b and d's positions.
        let mut full = s(&["a", "b", "c", "d", "e"]);
        rearrange(&mut full, &s(&["e", "a", "c"]));
        assert_eq!(full, s(&["e", "b", "a", "d", "c"]));
    }
    #[test]
    fn whose_window() {
        let apps = [
            ("Brave", r"C:\Brave\brave.exe"),
            ("Discord.Discord", r"C:\L\Discord\Update.exe"),
            ("Edge", r"C:\Edge\msedge.exe"),
            ("Kit", r"C:\Windows\explorer.exe"),
            ("Microsoft.Windows.Explorer", ""),
        ];
        assert_eq!(match_app("", r"C:\Windows\Explorer.EXE", &apps), Some(4));
        assert_eq!(match_app("brave", r"C:\other.exe", &apps), Some(0));
        assert_eq!(match_app("", r"c:\edge\MSEDGE.exe", &apps), Some(2));
        assert_eq!(match_app("", r"C:\L\Discord\app-1.0\Discord.exe", &apps), Some(1));
        let apps = [("Discord.Discord", r"C:\L\Discord\Discord.exe")];
        assert_eq!(match_app("", r"C:\L\discord\app-1.0\Discord.exe", &apps), Some(0));
        assert_eq!(match_app("", r"C:\L\Discord\app-1.0\Tool.exe", &apps), None);
        assert_eq!(match_app("Unknown", r"C:\L\tool.exe", &apps), None);
        assert_eq!(match_app("", "", &[("a", "")]), None);
    }
}
