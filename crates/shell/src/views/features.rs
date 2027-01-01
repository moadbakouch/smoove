//! Everything there is to know about Smoove, once: the introduction, the hints and the suggestions are made of this list.
use crate::state::*;
use crate::ui::g;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use std::borrow::Cow;

/// What moves in the picture of a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// A click on a pill opens something above it. `true`: the one in the middle.
    Open(bool),
    /// A right click opens a menu; one of its lines is the point.
    Menu(On),
    /// These keys, and something comes up.
    Keys(&'static [&'static str]),
    /// This is typed, and that is the answer.
    Type(&'static str, &'static str),
    Move,
    Edge,
    Box,
    Between,
    Hide,
    Scroll,
    Middle,
    Peek,
    Tab,
    Carry,
    /// Its window comes forward.
    Front,
    Folder,
    Clocks,
    Shot,
    Corner,
    Progress,
    /// Windows find their places.
    Windows,
    /// Pills that come onto the bar.
    Pills,
    Banner,
    Look,
    /// StageFlow ELI5 tutorial diagrams.
    StageDesk,
    StageSwitch,
    StageGroup,
    StagePark,
    StageEdge,
    StageDesktop,
    StageDesktops,
    StageSafe,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Home,
    /// The same menu, for turning the PC off.
    Off,
    App,
    Pill,
}
/// What can be chosen right on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    No,
    Hide,
    Motion,
    Colours,
    Switch(Island),
    StageFlow,
}
#[derive(Clone, Debug)]
pub struct Feature {
    /// Kept on the disk as seen; it never changes.
    pub id: &'static str,
    pub chapter: u8,
    pub glyph: char,
    /// What to do.
    pub title: Cow<'static, str>,
    /// What happens then.
    pub text: String,
    /// Who needs it, where not everybody does.
    pub whom: &'static str,
    pub scene: Scene,
    /// It is in the short round, and which version introduced it.
    pub short: bool,
    pub since: smooth_core::release::Version,
    /// It can be tried on the real bar, on this pill.
    pub real: Option<Island>,
    pub pick: Pick,
    pub page: Option<Page>,
    /// The shortcuts it is about, as they are written in the list of them.
    pub keys: &'static [&'static str],
}
impl Feature {
    fn short(mut self) -> Self {
        self.short = true;
        self
    }
    fn fresh(mut self) -> Self {
        self.since = smooth_core::release::Version(0, 7, 0);
        self
    }
    fn since(mut self, v: smooth_core::release::Version) -> Self {
        self.since = v;
        self
    }
    pub fn is_new(&self) -> bool {
        self.since >= smooth_core::release::TOUR_VERSION
    }
    fn real(mut self, i: Island) -> Self {
        self.real = Some(i);
        self
    }
    fn pick(mut self, p: Pick) -> Self {
        self.pick = p;
        self
    }
    fn page(mut self, p: Page) -> Self {
        self.page = Some(p);
        self
    }
    fn keys(mut self, k: &'static [&'static str]) -> Self {
        self.keys = k;
        self
    }
    fn whom(mut self, w: &'static str) -> Self {
        self.whom = w;
        self
    }
}
fn f(id: &'static str, chapter: u8, glyph: char, title: &'static str, text: &str, scene: Scene) -> Feature {
    Feature {
        id,
        chapter,
        glyph,
        title: title.into(),
        text: text.into(),
        whom: "",
        scene,
        short: false,
        since: smooth_core::release::Version(0, 1, 0),
        real: None,
        pick: Pick::No,
        page: None,
        keys: &[],
    }
}

pub fn chapters() -> [(char, &'static str, &'static str); 6] {
    [
        (g::HOME, tr("The basics"), tr("The pill, the search, and the way back")),
        (g::DOCK, tr("Your bar"), tr("Move it, resize it, let it hide")),
        (g::SEARCH, tr("Search and AI"), tr("Filters, questions, sums")),
        (g::LAMP, tr("Hidden tricks"), tr("What no button tells you about")),
        (g::STAR, tr("For some people"), tr("Workspaces, folders, games")),
        (g::BRUSH, tr("Make it yours"), tr("Motion, colours and size")),
    ]
}

pub fn all(st: &State) -> Vec<Feature> {
    use Island::*;
    let ask = tr("Type a question and press {}. You can go on asking, and it goes on answering while you do something else.").replace("{}", st.search_keys().0);
    let list = vec![
        f("pill", 0, g::HOME, tr("Click the pill in the middle"), tr("It opens with your music, timer, clipboard, lists and calendar. At rest it shows what matters right now."), Scene::Open(true))
            .short()
            .real(Pill)
            .page(Page::Bar)
            .keys(&["Esc"]),
        f(
            "search",
            0,
            g::SEARCH,
            tr("Press the Windows key"),
            tr("Start opens and you can type at once, for apps, files and settings. Ctrl + Enter opens a program as administrator."),
            Scene::Keys(&["Win"]),
        )
        .short()
        .real(Apps)
        .page(Page::Search)
        .keys(&["Win", "Ctrl + ↵"]),
        f(
            "quick",
            0,
            g::SPEAKER,
            tr("Click the icons beside the clock"),
            tr("Sound, Wi-Fi, Bluetooth, brightness and the apps in the background are in there. With two or more keyboard layouts, switch them right there."),
            Scene::Open(false),
        )
        .real(Status)
        .keys(&["Win + A", "Win + B"]),
        f(
            "back",
            0,
            g::RESTART,
            tr("Right click the home icon"),
            tr("Everything about Smoove and Windows is in this menu. Quit Smoove brings the taskbar of Windows back at any time."),
            Scene::Menu(On::Home),
        )
        .short(),
        f("move", 1, g::SWITCH, tr("Drag a pill to another place"), tr("Every pill can be moved. The settings decide whether they stand in a row or stay where you drop them."), Scene::Move)
            .short()
            .real(Status)
            .page(Page::Bar),
        f(
            "resize",
            1,
            g::DOCK,
            tr("Pull the edge of a pill"),
            tr("The one with the apps and the one in the middle get wider or narrower. With several screens, each bar can show only its own apps."),
            Scene::Edge,
        )
        .real(Apps)
        .page(Page::Bar),
        f("box", 1, g::MORE, tr("Point at the three dots"), tr("Apps without room on the bar are in the box behind them. Drag one onto the bar, or from the bar into the box."), Scene::Box)
            .fresh()
            .page(Page::Apps),
        f("pin", 1, g::PIN, tr("Drag a program between two icons"), tr("A program, a shortcut or an app out of Start is pinned right there."), Scene::Between).fresh().page(Page::Apps),
        f("turn", 1, g::MEMORY, tr("Right click a pill"), tr("The menu shows what fits it, and turns a pill like memory into another one."), Scene::Menu(On::Pill)),
        f("hiding", 1, g::HIDE, tr("Choose when the bar is there"), tr("When it hides, touch the edge of the screen to bring it back. Floating, it lies on top of your apps."), Scene::Hide)
            .short()
            .fresh()
            .pick(Pick::Hide)
            .page(Page::Bar),
        f(
            "floating",
            1,
            g::DOWN,
            tr("Press Ctrl + Alt + B"),
            tr("A floating bar folds into a small button, and comes back the same way. The arrow beside the pill does it too."),
            Scene::Keys(&["Ctrl", "Alt", "B"]),
        )
        .fresh()
        .page(Page::Bar)
        .keys(&["Ctrl + Alt + B"]),
        f("filters", 2, g::PICTURE, tr("Press Ctrl + 1 to 4 in the search"), tr("It shows only apps, files or media. A click on their names does the same."), Scene::Keys(&["Ctrl", "4"]))
            .real(Apps)
            .page(Page::Search)
            .keys(&["Ctrl + 1…4"]),
        f("ask", 2, g::AI, tr("Ask an AI"), &ask, Scene::Type(tr("Why is the sky blue?"), tr("Because blue light is scattered most."))).short().page(Page::Ai).keys(&["Shift + ↵"]),
        f(
            "commands",
            2,
            g::TERMINAL,
            tr("Start with / to choose who answers"),
            tr("/codex, /claude and /gemini ask that one. Every model of Ollama has its own command."),
            Scene::Type("/claude", tr("Claude answers")),
        )
        .fresh()
        .page(Page::Ai),
        f(
            "enter",
            2,
            g::KEYBOARD,
            tr("Choose what Enter does"),
            tr("When nothing on this PC fits, Enter searches the web or asks the AI. With Shift it does the other one."),
            Scene::Keys(&["Shift", "↵"]),
        )
        .fresh()
        .page(Page::Search),
        f("calc", 2, g::CALC, tr("Type a sum or a time"), tr("12 * 7 shows the result, timer 10 rings in ten minutes, and shutdown 30 turns the PC off in half an hour."), Scene::Type("12 * 7", "84"))
            .page(Page::Search),
        f("volume", 3, g::VOLUME[3], tr("Scroll over an app"), tr("Only its volume changes."), Scene::Scroll).short().real(Apps).page(Page::Apps),
        f("peek", 3, g::PAUSE, tr("Point at a running app"), tr("You see its windows, and can pause, mute or close them. Buttons like those of Discord are there too."), Scene::Peek)
            .short()
            .real(Apps),
        f("middle", 3, g::ADD, tr("Middle click an app"), tr("It opens another window. Shift and a click does the same."), Scene::Middle),
        f("type", 3, g::WINDOW, tr("Type during Alt + Tab"), tr("Only the windows with that name stay, and Del closes one. With Ctrl it stays open after you let go."), Scene::Tab)
            .page(Page::Keys)
            .keys(&["Alt + Tab", "Ctrl + Alt + Tab"]),
        f(
            "carry",
            3,
            g::FILE,
            tr("Hold a file over an app"),
            tr("Its window comes forward for you to drop it there, and Alt + Tab works while you drag. Only programs that run as administrator take nothing."),
            Scene::Carry,
        )
        .short()
        .fresh(),
        f("shot", 3, g::CAMERA, tr("Drag a new screenshot out of the pill"), tr("Right into a chat or a folder, without saving it first."), Scene::Shot),
        f("cover", 3, g::MUSIC, tr("Click the cover in the pill"), tr("It brings up the app that plays."), Scene::Front),
        f("corner", 3, g::SCREEN, tr("Click the bottom right corner"), tr("It shows the desktop, and brings everything back. Hold a file there to drop it on the desktop."), Scene::Corner)
            .page(Page::Bar),
        f("keys", 3, g::KEYBOARD, tr("Press Win + 1 to 9"), tr("That app on the bar opens or comes forward. With Shift it opens another window, and with Alt its menu."), Scene::Keys(&["Win", "1"]))
            .page(Page::Keys)
            .keys(&["Win + 1…9", "Win + Shift + 1…9", "Win + Ctrl + 1…9", "Win + Alt + 1…9", "Win + Ctrl + Shift + 1…9"]),
        f("fans", 3, g::DEGREES, tr("See how hot your PC is"), tr("A pill shows processor and graphics card, with the fans right below. Pick a preset, a speed or a curve."), Scene::Pills)
            .since(smooth_core::release::Version(2, 1, 0))
            .page(Page::Tools),
        f("vpn", 3, g::SHIELD, tr("Put your VPN on the bar"), tr("Connect, pick a country and see its speed. Right-click it for your favourites."), Scene::Pills)
            .since(smooth_core::release::Version(2, 1, 0))
            .page(Page::Tools),
        f("gestures", 3, g::TAP, tr("Swipe with three fingers"), tr("Switch desktops, open panels or press your own keys from the touchpad. Try every gesture in the settings first."), Scene::Windows)
            .since(smooth_core::release::Version(2, 1, 0))
            .page(Page::Keys),
        f("walk", 3, g::RIGHT, tr("Press Win + T"), tr("Go through the apps on the bar with the arrow keys, and open one with Enter."), Scene::Keys(&["Win", "T"]))
            .fresh()
            .page(Page::Keys)
            .keys(&["Win + T"]),
        f("window", 3, g::MORE, tr("Right click an app"), tr("Its recent files, its tasks like a private window, and what else it offers."), Scene::Menu(On::App))
            .since(smooth_core::release::Version(1, 0, 0))
            .page(Page::Apps),
        f("window-peek", 3, g::SCREEN, tr("Rest on a preview"), tr("The window appears in its real place and size while the rest gets darker. Move away to end it."), Scene::Peek)
            .since(smooth_core::release::Version(1, 0, 0))
            .page(Page::Apps),
        f("pairs", 3, g::WINDOW, tr("Put two windows side by side"), tr("They show up as one tile at the end of previews and Alt + Tab. One click brings both back."), Scene::Windows)
            .since(smooth_core::release::Version(1, 0, 0))
            .page(Page::Apps),
        f(
            "preview",
            3,
            g::PICTURE,
            tr("Press Space on a file"),
            tr("Smoove Preview shows pictures, code, PDFs and archives at once. Hold Space to peek, or tap to keep it open."),
            Scene::Keys(&["Space"]),
        )
        .since(smooth_core::release::Version(1, 0, 0))
        .page(Page::Keys),
        f(
            "zones",
            3,
            g::DOCK,
            tr("Hold Shift while dragging a window"),
            tr("Glass zones appear on that screen and snap the window into place. Let go without Shift to keep Windows' own behaviour."),
            Scene::Windows,
        )
        .since(smooth_core::release::Version(1, 0, 0))
        .page(Page::Apps),
        f(
            "stageflow",
            3,
            g::SPACES,
            tr("Turn on StageFlow"),
            tr("Press Ctrl + Alt + S or use Quick settings to focus on one stage. Drag cards from the side strip to group apps together."),
            Scene::StageDesk,
        )
        .since(smooth_core::release::Version(1, 0, 0))
        .page(Page::Apps),
        f(
            "emoji-run",
            3,
            g::KEYBOARD,
            tr("Press Win + . or Win + R"),
            tr("Pick emoji and symbols in English or French without touching the clipboard, or launch commands with history."),
            Scene::Keys(&["Win", "."]),
        )
        .since(smooth_core::release::Version(1, 0, 0))
        .page(Page::Keys)
        .keys(&["Win + .", "Win + R"]),
        f("marks", 3, g::DOWNLOAD, tr("Look at the icons"), tr("A line shows how far a download or a copy has come, and a small picture what is new."), Scene::Progress).fresh().page(Page::Apps),
        f("spaces", 4, g::SPACES, tr("Save a workspace"), tr("It remembers which windows are open and where, and brings them back with one click."), Scene::Windows)
            .whom(tr("If you always open the same programs together:"))
            .pick(Pick::Switch(Spaces)),
        f("folders", 4, g::FOLDER, tr("Put apps into folders"), tr("Games, programs and links open from a menu on the bar, and a folder can hold others."), Scene::Folder)
            .whom(tr("If you have more apps than room:"))
            .pick(Pick::Switch(Folders)),
        f(
            "games",
            4,
            g::GAME,
            tr("Just start your game"),
            tr("The bar leaves, notifications wait, and the Windows key can be locked so that it does not throw you out."),
            Scene::Keys(&["Ctrl", "Alt", "Win"]),
        )
        .whom(tr("If you play:"))
        .page(Page::Games)
        .keys(&["Ctrl + Alt + Win"]),
        f("clips", 4, g::CAMERA, tr("Save a clip"), tr("A notification shows it at once, to watch it or to drag it into a chat."), Scene::Banner)
            .whom(tr("If you record your games:"))
            .page(Page::Alerts),
        f("pills", 4, g::CPU, tr("Put more pills on the bar"), tr("Memory, processor, disks, network, screen time, and the limits of your AI plans."), Scene::Pills)
            .whom(tr("If you like to see numbers:"))
            .pick(Pick::Switch(Memory))
            .page(Page::Bar),
        f("clipboard", 4, g::STASH, tr("Press Win + V"), tr("Everything you copied is there, pictures too. You can search it, and pin what you need often."), Scene::Keys(&["Win", "V"]))
            .whom(tr("If you copy a lot:"))
            .page(Page::Privacy)
            .keys(&["Win + V"]),
        f("shutdown", 4, g::POWER, tr("Let the PC turn itself off"), tr("Right click the home icon, choose Shut down in…, and say after how long."), Scene::Menu(On::Off))
            .whom(tr("If you fall asleep to a film:")),
        f("clocks", 4, g::GLOBE, tr("Add a clock for another place"), tr("It is in the calendar, and shows when you rest on the clock."), Scene::Clocks)
            .whom(tr("If somebody you know lives far away:"))
            .fresh()
            .page(Page::General),
        f("bars", 4, g::SCREEN, tr("Give each screen its own bar"), tr("Another edge, other pills, other sizes. Click a screen on the map in the settings to begin."), Scene::Edge)
            .whom(tr("If you have more than one screen:"))
            .since(smooth_core::release::Version(2, 1, 0))
            .page(Page::Bar),
        f("motion", 5, g::SPEED, tr("Choose how it moves"), tr("Calm or springy, and how fast. You see it right here."), Scene::Move).pick(Pick::Motion).page(Page::Look),
        f("colours", 5, g::BRUSH, tr("Choose colours and size"), tr("More of it is in the settings: glass, corners, fonts and your own colour."), Scene::Look).pick(Pick::Colours).page(Page::Look),
        f(
            "live-wallpaper",
            5,
            g::FILM,
            tr("Put a video on your desktop"),
            tr("Open the wallpaper pill and click a video of your folder. A right click on the pill pauses it, and it rests while you play."),
            Scene::Open(false),
        )
        .since(smooth_core::release::Version(2, 0, 0))
        .page(Page::Look),
        f("sounds", 5, g::SPEAKER, tr("Choose other sounds"), tr("Three free sets can replace what Windows plays. Each sound can be changed or silent, and yours come back any time."), Scene::Look)
            .since(smooth_core::release::Version(2, 1, 0))
            .page(Page::Alerts),
        f(
            "match-windows",
            5,
            g::BRUSH,
            tr("Match Windows to Smoove"),
            tr("One switch brings Smoove's accent, theme, borders, pointers and lock screen to Windows. Try it for 15 seconds, and revert anytime."),
            Scene::Look,
        )
        .since(smooth_core::release::Version(1, 0, 0))
        .page(Page::Look),
        f("widgets", 5, g::CLOCK, tr("Place widgets on the desktop"), tr("Clock, weather and music stay quietly below all windows and hide during games. Drag to move or resize them."), Scene::Clocks)
            .since(smooth_core::release::Version(1, 0, 0))
            .page(Page::Look),
    ];
    with_keys(st, list)
}
/// The shortcuts can have other keys by now, or none at all, and then there is nothing to show.
pub fn with_keys(st: &State, mut list: Vec<Feature>) -> Vec<Feature> {
    if st.cfg.shortcuts.is_usual() {
        return list;
    }
    let left = |f: &Feature| f.keys.iter().map(|k| st.keyed(k)).filter(|k| !k.is_empty()).collect::<Vec<_>>();
    list.retain(|f| f.keys.is_empty() || !left(f).is_empty());
    for f in &mut list {
        let title = st.keyed(&f.title).into_owned();
        // Some of the keys in it are gone, so it names the others.
        f.title = Cow::Owned(if title.is_empty() { left(f).join(", ") } else { title });
        f.text = st.keyed(&f.text).into_owned();
    }
    list
}

/// Complete, foolproof 8-step illustrated StageFlow guide ("Explain Like I'm 5").
pub fn stageflow_guide() -> Vec<Feature> {
    let v = smooth_core::release::Version(1, 0, 0);
    vec![
        f(
            "stageflow-1",
            3,
            g::SPACES,
            tr("Meet StageFlow, your clean desk"),
            tr("Think of your screen like a desk. StageFlow puts only the one thing you are doing right in the middle, while your other open apps wait neatly tilted on the side. Toggle it here or press Ctrl + Alt + S anytime."),
            Scene::StageDesk,
        )
        .since(v)
        .pick(Pick::StageFlow)
        .page(Page::Windows),
        f(
            "stageflow-2",
            3,
            g::SWITCH,
            tr("Switch with one click, or Alt + Tab"),
            tr("Click any waiting card on the side and it glides smoothly into the middle while your old app takes its exact spot. While StageFlow is on, Alt + Tab switches whole stages together instead of messy single windows."),
            Scene::StageSwitch,
        )
        .since(v)
        .page(Page::Windows)
        .keys(&["Alt + Tab"]),
        f(
            "stageflow-3",
            3,
            g::WINDOW,
            tr("Put 2 or 3 apps on the same stage"),
            tr("Need two apps side by side, like notes and a browser? Grab a card from the side and drop it into the middle, or Shift + click it. Now they are glued together as one team and wait as a stacked card with all their icons."),
            Scene::StageGroup,
        )
        .since(v)
        .page(Page::Windows),
        f(
            "stageflow-4",
            3,
            g::RIGHT,
            tr("Send a window back to the side"),
            tr("Done with one window in your group, or just want it out of the way without closing it? Grab its title bar and drag it toward the side strip until the glowing drop box shows up, then let go."),
            Scene::StagePark,
        )
        .since(v)
        .page(Page::Windows),
        f(
            "stageflow-5",
            3,
            g::HIDE,
            tr("When a big window needs the whole screen"),
            tr("Whenever a wide or maximized window reaches the edge, StageFlow politely tucks the side strip away so nothing covers your buttons. Just bump the screen edge or corner with your mouse to peek it right back."),
            Scene::StageEdge,
        )
        .since(v)
        .page(Page::Windows),
        f(
            "stageflow-6",
            3,
            g::SCREEN,
            tr("Click the wallpaper & right-click tricks"),
            tr("Click any empty spot on your wallpaper to slide your current stage aside and reach your desktop icons. Right-click any side card to add it to your stage, close it, or choose Keep across all stages so it always floats."),
            Scene::StageDesktop,
        )
        .since(v)
        .page(Page::Windows),
        f(
            "stageflow-7",
            3,
            g::DOCK,
            tr("Every Virtual Desktop keeps its own stages"),
            tr("Switch Windows Virtual Desktops (Win + Ctrl + Left / Right) and each desktop remembers its own stages and app groups separately. Turning StageFlow off brings all windows back, and turning it on later remembers every group."),
            Scene::StageDesktops,
        )
        .since(v)
        .page(Page::Windows),
        f(
            "stageflow-8",
            3,
            g::GAME,
            tr("Safe in games, Workspaces & Win + Tab"),
            tr("Start any fullscreen or borderless game and StageFlow steps completely aside with zero focus stealing. Win + Tab stays 100% normal Windows, and opening a saved Workspace turns StageFlow off cleanly for you."),
            Scene::StageSafe,
        )
        .since(v)
        .page(Page::Windows),
    ]
}

/// What is said to somebody who often takes the long way.
pub fn quicker(h: smooth_core::habits::Habit) -> &'static str {
    use smooth_core::habits::Habit::*;
    match h {
        Volume => tr("Point at an app on the bar and scroll. Only its volume changes."),
        Box => tr("Drag the app you open so often out of the box, onto the bar."),
        Pin => tr("Pin the app you look for so often. Then Win and its number open it."),
        Filters => tr("In the search, Ctrl + 3 shows only files and Ctrl + 4 only pictures."),
        Spaces => tr("A workspace opens the programs you always start together, with one click."),
        Turn => tr("Right click a pill on the bar to turn it into another one."),
        Type => tr("During Alt + Tab, type the name of the window you want."),
        Fold => tr("Ctrl + Alt + B folds the bar and brings it back."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::habits::Habit;

    fn state() -> State {
        State::new(Default::default(), smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false })
    }
    #[test]
    fn the_list_is_whole() {
        let v = all(&state());
        let mut ids: Vec<&str> = v.iter().map(|f| f.id).collect();
        assert!(v.is_sorted_by_key(|f| f.chapter) && v.last().unwrap().chapter as usize + 1 == chapters().len());
        for h in Habit::ALL {
            assert!(ids.contains(&h.id()), "{h:?} has no page");
        }
        for f in &v {
            assert!(!f.title.is_empty() && f.text.ends_with('.'), "{}", f.id);
            // One feature, two sentences at most.
            assert!(f.text.matches(". ").count() <= 1 && f.text.chars().count() < 160, "{}: {}", f.id, f.text);
            assert_eq!(f.chapter == 4, !f.whom.is_empty(), "{}", f.id);
        }
        assert!((6..=10).contains(&v.iter().filter(|f| f.short).count()) && v.iter().any(|f| f.is_new()));
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), v.len());
    }
    #[test]
    fn every_shortcut_has_a_page() {
        use smooth_core::shortcuts::{self, Action};
        let st = state();
        let known: Vec<&str> = all(&st).iter().flat_map(|f| f.keys.iter().copied()).collect();
        let given = Action::ALL
            .iter()
            .filter(|a| !matches!(a, Action::Search | Action::Voice | Action::Stage | Action::Emoji | Action::Run | Action::WinX))
            .map(|a| (shortcuts::label(&st.cfg, *a), "one of ours"));
        for (k, what) in crate::views::settings::fixed_shortcuts(&st).into_iter().map(|(k, w)| (k.to_string(), w)).chain(given) {
            assert!(known.contains(&k.as_str()), "{k} ({what}) is on no page");
        }
    }
}
