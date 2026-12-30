//! What typing in Start finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::ask::{self, Named, Who};
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("About this PC", "ms-settings:about", g::INFO),
];

fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score }
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    h
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), 60);
    h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())), (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone()))];
    h
}

/// Whether there is an answer to go back to.
fn question_is_open(st: &State) -> bool {
    st.chat.as_ref().is_some_and(|c| c.turns.iter().any(|t| !t.answer.is_empty()))
}
/// Everything that can be answered at once. Files arrive later, from `file_hit`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    let asks = |w: Option<Who>| w.map_or_else(|| st.default_ai_name().map_or(tr("Ask an AI").to_string(), |n| tr("Ask {}").replace("{}", &n)), |w| tr("Ask {}").replace("{}", w.name()));
    let active_linked = st.active_linked();
    // A program on this computer answers with the model that was chosen for it.
    let whole = |w: Who| if w.model.is_empty() { st.with_model(w.tool) } else { w };
    if let Some((ai, question)) = ask::linked_command(q, &active_linked, &st.ai) {
        let who = tr("Ask {}").replace("{}", ai.name());
        let act = Act::AskLinked(ai, question.clone());
        return vec![if question.is_empty() {
            hit(&who, tr("Write your question, or press Enter first"), IconRef::Glyph(g::AI), tr("AI"), act, 2000)
        } else {
            hit(&question, &who, IconRef::Glyph(g::AI), tr("AI"), act, 2000)
        }];
    }
    if let Some((named, question)) = ask::command(q, &st.ai, &st.models) {
        let one = match named {
            Named::Usual => None,
            Named::One(w) => Some(whole(w)),
            // Nobody is asked before the user has said which.
            Named::Several(v) => {
                let row =
                    |(i, (key, w)): (usize, (String, Who))| hit(&format!("/{key}"), &asks(Some(w.clone())), IconRef::Glyph(g::AI), tr("AI"), Act::Ask(whole(w), question.clone()), 2000 - i as i32);
                return v.into_iter().enumerate().map(row).collect();
            }
        };
        let who = asks(one.clone().or(st.answers_usually()));
        let act = one.map_or(Act::AskUsual(question.clone()), |w| Act::Ask(w, question.clone()));
        let mut v = vec![if question.is_empty() {
            hit(&who, tr("Write your question, or press Enter first"), IconRef::Glyph(g::AI), tr("AI"), act, 2000)
        } else {
            hit(&question, &who, IconRef::Glyph(g::AI), tr("AI"), act, 2000)
        }];
        if question.is_empty() && question_is_open(st) {
            let last = st.chat.as_ref().and_then(|c| c.turns.last()).map_or("", |t| &t.question);
            v.push(hit(tr("The last answer"), last, IconRef::Glyph(g::CLOCK), tr("AI"), Act::AskShow, 1990));
        }
        if question.is_empty() && !st.talks.all.is_empty() {
            v.push(hit(tr("Earlier questions"), "", IconRef::Glyph(g::HISTORY), tr("AI"), Act::AskPast, 1985));
        }
        return v;
    }
    let mut v = vec![];
    for (i, (key, who)) in ask::commands(q, &st.ai, &st.models).into_iter().enumerate() {
        let who = who.map(whole);
        let act = who.clone().map_or(Act::AskUsual(String::new()), |w| Act::Ask(w, String::new()));
        v.push(hit(&format!("/{key}"), &asks(who.or(st.answers_usually())), IconRef::Glyph(g::AI), tr("AI"), act, 1980 - i as i32));
    }
    for (i, (key, ai)) in ask::linked_commands(q, &active_linked, &st.ai).into_iter().enumerate() {
        let label = tr("Ask {}").replace("{}", ai.name());
        v.push(hit(&format!("/{key}"), &label, IconRef::Glyph(g::AI), tr("AI"), Act::AskLinked(ai, String::new()), 1965 - i as i32));
    }
    if let Some(x) = calc::eval(q, smooth_platform::util::decimal_comma()) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.len() > 1 && ["timer", "minuteur"].contains(&words[0].to_lowercase().as_str()) {
        if let Some(s) = quickadd::duration(&words[1..].join(" ")) {
            v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::date::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
        }
    }
    if let Some(m) = smooth_core::shutdown::command(q) {
        v.push(hit(&tr("Shut down in {}").replace("{}", &smooth_core::date::span(m * 60)), "", IconRef::Glyph(g::POWER), tr("Command"), Act::ShutdownIn(m), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    let commands: [(&'static str, char, Act); 18] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Hibernate", g::NIGHT, Act::Session(Session::Hibernate)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Update and restart", g::DOWNLOAD, Act::Session(Session::UpdateRestart)),
        ("Update and shut down", g::DOWNLOAD, Act::Session(Session::UpdateShutDown)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Shut down in…", g::TIMER, Act::Open(What::Shutdown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Focus", g::FOCUS, Act::Focus),
        ("Night light", g::NIGHT, Act::NightLight),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Task Manager", g::SPEED, Act::Url("taskmgr.exe".into())),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        let there = match act {
            Act::Open(What::Weather) => st.weather.is_some(),
            Act::Session(Session::Hibernate) => st.can_hibernate,
            Act::Session(Session::UpdateRestart | Session::UpdateShutDown) => st.update_waits,
            _ => true,
        };
        if !there {
            continue;
        }
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30));
        }
    }
    let spaces = [tr("Workspaces"), "Workspaces"].iter().filter_map(|w| search::score(q, w)).max();
    if let Some(s) = spaces {
        v.push(hit(tr("Workspaces"), smooth_core::APP, IconRef::Glyph(g::SPACES), tr("Command"), Act::Open(What::Widget(smooth_core::config::Island::Spaces)), s - 30));
    }
    for w in &st.spaces {
        if let Some(s) = search::score(q, &w.name).or(spaces.map(|s| s - 35)) {
            v.push(hit(&w.name, "", IconRef::Glyph(g::SPACES), tr("Workspace"), Act::SpaceOpen(w.id), s + 20));
        }
    }
    let folders = [tr("App folders"), "App folders"].iter().filter_map(|w| search::score(q, w)).max();
    if let Some(s) = folders {
        v.push(hit(tr("App folders"), smooth_core::APP, IconRef::Glyph(g::FOLDER), tr("Command"), Act::Open(What::Folders), s - 30));
    }
    for f in &st.folders {
        let icon = crate::ui::icon_for_folder(&f.icon);
        if let Some(s) = search::score(q, &f.name).or(folders.map(|s| s - 35)) {
            let mut h = hit(&f.name, "", icon, tr("App folder"), Act::Open(What::FolderMenu(f.id)), s + 20);
            h.more = vec![(g::EDIT, tr("Edit folder…"), Act::FolderSelect(f.id))];
            v.push(h);
        }
        for item in &f.items {
            let name = st.folder_item_name(item);
            let dup = item.args.is_empty() && st.apps.iter().any(|a| a.id.eq_ignore_ascii_case(&item.target) && a.name.eq_ignore_ascii_case(&name));
            if dup {
                continue;
            }
            if let Some(s) = search::score(q, &name) {
                let mut h = hit(&name, &f.name, crate::ui::icon_for_folder_item(item), tr("App folder"), Act::FolderLaunch(f.id, item.id, false), s + 10);
                h.more = vec![(g::EDIT, tr("Edit…"), Act::FolderItemEdit(f.id, Some(item.id)))];
                v.push(h);
            }
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            v.push(hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45));
        }
    }
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    let e = st.cfg.search.engine;
    v.push(hit(q, &format!("{} {}", tr("Search with"), e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40));
    let ask = if st.enter_asks() { 41 } else { 39 };
    v.push(hit(q, &asks(st.answers_usually()), IconRef::Glyph(g::AI), tr("AI"), Act::AskUsual(q.into()), ask));
    v.retain(|h| fits(st.only, h));
    sort(&mut v);
    v
}
/// True ONLY for Windows Search file/folder hits (never for App Folders or Folder Items that have a custom PNG/ICO icon).
pub fn is_file_hit(h: &Hit) -> bool {
    matches!(h.act, Act::Url(_)) && matches!(h.icon, IconRef::File(_))
}

fn fits(only: Only, h: &Hit) -> bool {
    if matches!(h.act, Act::Ask(..) | Act::AskLinked(..) | Act::AskUsual(_)) && h.title.starts_with('/') {
        return true;
    }
    match (only, &h.icon) {
        (Only::All, _) => true,
        (Only::Apps, _) => matches!(h.act, Act::Launch(_) | Act::FolderLaunch(..)),
        (_, IconRef::File(p)) if is_file_hit(h) => only.files().is_some_and(|w| w.fits(p, h.kind == tr("Folder"))),
        _ => false,
    }
}
/// The results while files are all that counts: those of the last letter that still fit stay until the new ones are there,
/// so that the list is not empty in between.
pub fn narrowed(st: &State, query: &str, old: Vec<Hit>) -> Vec<Hit> {
    let mut v = results(st, query);
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if st.only.files().is_some() && !words.is_empty() && !v.iter().any(|h| matches!(h.act, Act::Ask(..) | Act::AskUsual(_))) {
        v.extend(old.into_iter().filter(|h| fits(st.only, h) && words.iter().all(|w| h.title.to_lowercase().contains(w))));
    }
    v
}
pub fn sort(v: &mut [Hit]) {
    v.sort_by(|a, b| b.score.cmp(&a.score).then(a.title.len().cmp(&b.title.len())));
}
/// After files have come: the row that was gone to stays the chosen one. Where nobody went anywhere the first one is, and
/// what was the first until now is returned.
pub fn stay(st: &mut State, was: Option<Hit>) -> Option<Hit> {
    let was = was?;
    let at = st.results.iter().take(crate::views::start::ROWS).position(|h| h.same(&was));
    if st.selected > 0 {
        st.selected = at.unwrap_or(st.selected).min(st.results.len().saturating_sub(1));
        return None;
    }
    (at != Some(0) && !is_file_hit(&was)).then_some(was)
}
/// Recompute search results after the app list changed, keeping file hits that arrived earlier.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let mut v = results(st, query);
    let q = query.trim();
    if !q.is_empty() && ask::command(q, &st.ai, &st.models).is_none() {
        v.extend(previous.iter().filter(|h| is_file_hit(h) && fits(st.only, h)).cloned());
        sort(&mut v);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, french: false };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn only_what_was_asked_for() {
        let mut st = state();
        let file = |name: &str, folder| file_hit(&smooth_platform::files::Hit { name: name.into(), path: format!(r"C:\x\{name}"), folder });
        let all = [file("not me.PNG", false), file("notes.txt", false), file("not.exe", false), file("nothing", true), file("song not.mp3", false)];
        st.only = Only::Apps;
        assert!(results(&st, "not").iter().all(|h| matches!(h.act, Act::Launch(_))) && results(&st, "not").len() == 2);
        let names = |st: &State, q: &str| narrowed(st, q, all.to_vec()).iter().map(|h| h.title.clone()).collect::<Vec<_>>();
        st.only = Only::Files;
        assert_eq!(names(&st, "not"), ["not me.PNG", "notes.txt", "nothing", "song not.mp3"]);
        assert_eq!(names(&st, "notes"), ["notes.txt"]);
        st.only = Only::Media;
        assert_eq!(names(&st, "not"), ["not me.PNG", "song not.mp3"]);
        assert!(names(&st, "  ").is_empty() && names(&st, "/ai not").len() == 1);
        // Files that are there stay when the list of apps comes again.
        assert_eq!(refresh(&st, "not", &all[..1]).len(), 1);
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn a_question_goes_to_the_ai_and_nowhere_else() {
        use smooth_core::ask::{Tool, Turn};
        let mut st = state();
        assert!(matches!(&results(&st, "/ai hi")[0].act, Act::AskUsual(q) if q == "hi"), "without one it is said how to get one");
        st.ai = vec![Tool::Codex];
        let r = results(&st, "/ai why is the sky blue");
        assert!(r.len() == 1 && matches!(&r[0].act, Act::AskUsual(q) if q == "why is the sky blue") && r[0].sub == "Ask Codex");
        assert!(matches!(&results(&st, "/chatgpt hi")[0].act, Act::Ask(w, q) if w.tool == Tool::Codex && q == "hi"));
        assert_eq!(results(&st, "/")[0].title, "/ai");
        assert!(matches!(&results(&st, "/co")[0].act, Act::Ask(w, q) if w.tool == Tool::Codex && q.is_empty()));
        assert_eq!(results(&st, "/ai").len(), 1);
        st.chat = Some(Chat { id: 0, tool: Tool::Codex, model: String::new(), turns: vec![Turn { question: "q".into(), answer: "a".into() }], stage: Asked::Ready });
        assert!(matches!(results(&st, "/ai")[1].act, Act::AskShow));
        assert!(matches!(results(&st, "/claude hi")[0].act, Act::Url(_)), "not on this computer");
        // Whatever is typed can be a question, right after the web.
        let r = results(&st, "how tall is the eiffel tower");
        assert!(matches!(&r[0].act, Act::Url(_)) && matches!(&r[1].act, Act::AskUsual(q) if q == "how tall is the eiffel tower"));
        // With two of them and none chosen nobody is named.
        st.ai = vec![Tool::Codex, Tool::Claude];
        assert_eq!(results(&st, "zzzz")[1].sub, "Ask an AI");
        st.cfg.search.ai = Some(Tool::Claude);
        assert_eq!(results(&st, "zzzz")[1].sub, "Ask Claude");
        st.talks.keep(0, &Tool::Codex.into(), 1, &[Turn { question: "q".into(), answer: "a".into() }]);
        assert!(results(&st, "/ai").iter().any(|h| matches!(h.act, Act::AskPast)));
    }
    #[test]
    fn models_are_asked_by_their_names() {
        use smooth_core::ask::Tool;
        let mut st = state();
        st.ai = vec![Tool::Claude, Tool::Ollama];
        st.models.insert(Tool::Ollama, vec!["qwen3:4b".into(), "qwen3:8b".into(), "gemma4-e4b:latest".into()]);
        assert!(matches!(&results(&st, "/gemma4 hi")[..], [h] if matches!(&h.act, Act::Ask(w, q) if w.model == "gemma4-e4b:latest" && q == "hi") && h.sub == "Ask gemma4-e4b"));
        let both = results(&st, "/qwen3 hi");
        assert_eq!(both.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["/qwen3-4b", "/qwen3-8b"]);
        assert!(both.iter().all(|h| matches!(&h.act, Act::Ask(w, q) if w.model.starts_with("qwen3") && q == "hi")));
        assert!(matches!(&results(&st, "/gemma")[0].act, Act::Ask(w, q) if w.model == "gemma4-e4b:latest" && q.is_empty()));
        // The program itself asks the one that was chosen for it.
        st.cfg.search.models.insert(Tool::Ollama, "qwen3:8b".into());
        assert!(matches!(&results(&st, "/ollama hi")[0].act, Act::Ask(w, _) if w.model == "qwen3:8b"));
        st.cfg.search.ai = Some(Tool::Ollama);
        assert_eq!(results(&st, "zzzz")[1].sub, "Ask qwen3:8b");
    }
    #[test]
    fn enter_can_ask_instead_of_searching() {
        use smooth_core::ask::Tool;
        use smooth_core::config::Enter;
        let mut st = state();
        let ai = |h: &Hit| matches!(h.act, Act::AskUsual(_));
        st.cfg.search.enter = Enter::Ai;
        assert!(matches!(results(&st, "zzzz")[0].act, Act::Url(_)), "without an AI it stays with the web");
        assert_eq!(st.search_signs(), ("Shift + ↵", "↵"));
        st.ai = vec![Tool::Claude];
        let r = results(&st, "zzzz");
        assert!(ai(&r[0]) && matches!(r[1].act, Act::Url(_)));
        assert_eq!(results(&st, "notep")[0].title, "Notepad", "what is found still opens");
        assert_eq!(st.search_signs(), ("↵", "Shift + ↵"));
        st.cfg.search.enter = Enter::Web;
        assert!(ai(&results(&st, "zzzz")[1]));
    }
    #[test]
    fn files_that_come_late_do_not_take_the_place_of_what_was_chosen() {
        let mut st = state();
        let file = file_hit(&smooth_platform::files::Hit { name: "zzzz.txt".into(), path: r"C:\zzzz.txt".into(), folder: false });
        let come = |st: &mut State, at: usize| {
            st.results = results(st, "zzzz");
            st.selected = at;
            let was = st.results.get(at).cloned();
            st.results.push(file.clone());
            sort(&mut st.results);
            stay(st, was)
        };
        let first = come(&mut st, 0).unwrap();
        assert!(matches!(first.act, Act::Url(_)) && st.selected == 0 && st.results[0].title == "zzzz.txt", "the web was meant until a moment ago");
        assert!(come(&mut st, 1).is_none());
        assert!(matches!(st.results[st.selected].act, Act::AskUsual(_)), "the row that was gone to");
        // The same file again is nothing new.
        let was = st.results.first().cloned();
        st.selected = 0;
        assert!(stay(&mut st, was).is_none());
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&smooth_platform::files::Hit { name: "notes.txt".into(), path: r"C:\notes.txt".into(), folder: false }));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        assert!(after.iter().any(|h| matches!(&h.icon, IconRef::File(p) if p == r"C:\notes.txt")));
    }
    #[test]
    fn finds_app_folders_and_custom_items() {
        let mut st = state();
        let fid = smooth_core::folders::add_folder(&mut st.folders, "Dev Tools");
        smooth_core::folders::add_item(
            &mut st.folders,
            fid,
            smooth_core::folders::FolderItem { id: 0, name: "Docs".into(), target: "https://docs.rs".into(), args: String::new(), icon: String::new() },
        );
        assert!(results(&st, "app folders").iter().any(|h| matches!(h.act, Act::Open(What::Folders))));
        assert!(results(&st, "dev tools").iter().any(|h| matches!(h.act, Act::Open(What::FolderMenu(id)) if id == fid)));
        assert!(results(&st, "docs").iter().any(|h| matches!(h.act, Act::FolderLaunch(f, _, false) if f == fid)));
    }
    #[test]
    fn folder_hits_use_custom_glyph_icons() {
        let mut st = state();
        let fid = smooth_core::folders::add_folder(&mut st.folders, "Arcade");
        smooth_core::folders::set_folder_icon(&mut st.folders, fid, "glyph:game");
        smooth_core::folders::add_item(
            &mut st.folders,
            fid,
            smooth_core::folders::FolderItem { id: 0, name: "Scratch".into(), target: r"C:\Tools\scratch.exe".into(), args: String::new(), icon: "glyph:code".into() },
        );
        let folder_hit = results(&st, "arcade").into_iter().find(|h| matches!(h.act, Act::Open(What::FolderMenu(id)) if id == fid)).unwrap();
        assert_eq!(folder_hit.icon, IconRef::Glyph(g::GAME));
        let item_hit = results(&st, "scratch").into_iter().find(|h| matches!(h.act, Act::FolderLaunch(f, _, false) if f == fid)).unwrap();
        assert_eq!(item_hit.icon, IconRef::Glyph(g::CODE));
    }
}
