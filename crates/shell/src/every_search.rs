//! The search, the talks with an AI, the pill and the settings, painted with any settings on any screen: everything that
//! can be clicked has to be where it can be seen. What goes wrong is gathered first, so that one run shows all of it.
use crate::every_folder::{Dice, Wrong};
use crate::state::*;
use crate::ui::{Ctx, Out, Ui};
use crate::views;
use smooth_compose::Gfx;
use smooth_core::ask::{Talks, Tool, Turn, Who, Why};
use smooth_core::config::*;
use smooth_core::edit::TextBox;
use smooth_core::{rect, Rect};

const SAID: &[&str] = &[
    "",
    "why",
    "how tall is the Eiffel Tower and who built it, and what else did they build before and after it?",
    "Żółć i gęśla jaźń 🎮",
    "/",
    "/ai",
    "/codex hi",
    "/gemini",
    "/a-model hi",
    "averyveryverylongwordthatdoesnotendandhasnospaceanywheresothatnothingcanbebrokenatall",
    "2+2",
];
const ANSWERS: &[&str] = &["", "Rabat.", "# Heading\n\n- one\n- two **bold**\n\n```rust\nfn main() { println!(\"a line of code that is far too long for the panel, whatever its size\"); }\n```\nend"];

fn any(d: &mut Dice) -> (State, Ctx, What) {
    let look = smooth_platform::util::SystemLook { dark: d.roll(2) == 0, transparency: true, animations: true, h24: d.roll(2) == 0, french: false };
    let mut st = State::new(Config::default(), look);
    let (w, h) = d.of(&[(1920.0, 1080.0), (2560.0, 1440.0), (3840.0, 1080.0), (1366.0, 768.0), (1280.0, 720.0), (1080.0, 1920.0), (800.0, 1280.0)]);
    let k = d.of(&[1.0, 1.25, 1.5]) * d.of(&[Size::Small, Size::Normal, Size::Large, Size::Larger]).factor();
    // Nothing real is narrower than that; on 800 pixels nobody chooses the largest size.
    let ctx = Ctx { apps: 0, monitor: 1, w: (w / k).floor().max(480.0), h: (h / k).floor() };
    let s = &mut st.cfg.search;
    s.style = d.of(&[StartStyle::Panel, StartStyle::Pill]);
    s.big = d.roll(2) == 0;
    s.recent = d.roll(2) == 0;
    s.talks = d.roll(2) == 0;
    s.ai = d.of(&[None, Some(Tool::Codex), Some(Tool::Ollama), Some(Tool::GeminiCli)]);
    st.cfg.search.enter = d.of(&[Enter::Web, Enter::Ai]);
    if d.roll(2) == 0 {
        st.cfg.search.models.insert(Tool::Ollama, d.of(&["a-model-with-quite-a-long-name-from-somewhere/number-1:70b-instruct-q4", "gone"]).into());
    }
    st.cfg.look.corners = d.of(&[0.0, 0.5, 1.0]);
    st.cfg.home.search = d.roll(3) > 0;
    st.here = d.roll(4) == 0;
    st.ai = Tool::ALL.into_iter().filter(|_| d.roll(2) == 0).collect();
    for t in [Tool::Ollama, Tool::LmStudio] {
        st.models.insert(t, (0..d.of(&[0, 1, 3, 20])).map(|i| format!("a-model-with-quite-a-long-name-from-somewhere/number-{i}:70b-instruct-q4")).collect());
    }
    st.talks = Talks::default();
    for _ in 0..d.of(&[0, 1, 3, 30]) {
        let turns = vec![Turn { question: d.of(&SAID[1..]).into(), answer: d.of(ANSWERS).into() }; 1 + d.roll(3)];
        st.talks.keep(0, &Who::of(d.of(&Tool::ALL), d.of(&["", "m:1b"])), 1_790_000_000, &turns);
    }
    let text = d.of(SAID);
    let what = match d.roll(10) {
        0..6 => {
            st.field = Some(Field::Search);
            st.drafts.insert(Field::Search, TextBox::new(text));
            st.only = d.of(&Only::ALL);
            st.finding = d.roll(2) == 0;
            st.results = crate::search::results(&st, text);
            st.chatting = d.roll(3) > 0;
            st.ask_view = d.of(&[AskView::Talk, AskView::Talk, AskView::Who, AskView::Past]);
            if (st.chatting || d.roll(3) == 0) && (st.ask_view == AskView::Talk || d.roll(2) == 0) {
                let stage = d.of(&[
                    Asked::Ready,
                    Asked::Busy(smooth_core::ask::Stage::Starting),
                    Asked::Busy(smooth_core::ask::Stage::Loading),
                    Asked::Busy(smooth_core::ask::Stage::Reasoning),
                    Asked::Failed(Why::SignedOut),
                    Asked::Failed(Why::NoModel),
                    Asked::Failed(Why::Asleep),
                    Asked::Failed(Why::Gone),
                    Asked::Failed(Why::Other("x ".repeat(200))),
                ]);
                let n = if stage == Asked::Ready { d.of(&[0, 1, 5]) } else { d.of(&[1, 5]) };
                let turns = (0..n).map(|_| Turn { question: d.of(&SAID[1..]).into(), answer: d.of(ANSWERS).into() }).collect();
                st.last_answer = !st.chatting;
                st.chat =
                    Some(Chat { id: 0, session_id: 0, tool: d.of(&Tool::ALL), model: d.of(&["", "a-model-with-quite-a-long-name-from-somewhere/number-1:70b-instruct-q4"]).into(), turns, stage });
            }
            What::Start
        }
        6 => What::Home,
        7 => {
            st.drafts.insert(Field::PillApps, TextBox::new(text));
            What::StartApps
        }
        _ => {
            st.drafts.insert(Field::SettingsSearch, TextBox::new(d.of(&["", "", "", "ai", "small", "zzzz"])));
            st.talks_doomed = d.roll(2) == 0;
            What::Settings(d.of(&[Page::Ai, Page::Search, Page::Bar, Page::Windows, Page::Keys, Page::Privacy]))
        }
    };
    (st, ctx, what)
}
fn told(st: &State, ctx: &Ctx, w: &What) -> String {
    let c = &st.cfg.search;
    let stage = st.chat.as_ref().map(|c| (c.turns.len(), format!("{:?}", c.stage).chars().take(30).collect::<String>()));
    format!(
        "{}x{} {w:?} {:?} big {} here {} typed {:?} chatting {} {:?} {stage:?} talks {} ai {:?} settings {:?}",
        ctx.w,
        ctx.h,
        c.style,
        c.big,
        st.here,
        st.draft(Field::Search),
        st.chatting,
        st.ask_view,
        st.talks.all.len(),
        st.ai,
        st.draft(Field::SettingsSearch)
    )
}
/// Two places neither of which lies in the other, but which touch.
fn cross(a: Rect, b: Rect) -> bool {
    let (w, h) = (a.right().min(b.right()) - a.x.max(b.x), a.bottom().min(b.bottom()) - a.y.max(b.y));
    let within = |a: Rect, b: Rect| a.x >= b.x - 0.5 && a.right() <= b.right() + 0.5 && a.y >= b.y - 0.5 && a.bottom() <= b.bottom() + 0.5;
    w > 1.0 && h > 1.0 && !within(a, b) && !within(b, a)
}
fn check(bad: &mut Wrong, o: &Out, room: Rect, say: &dyn Fn() -> String) {
    let inside = |r: Rect| r.x >= room.x - 1.0 && r.right() <= room.right() + 1.0 && r.y >= room.y - 1.0 && r.bottom() <= room.bottom() + 1.0;
    for s in &o.spots {
        bad.check(s.r.w > 4.0 && s.r.h > 4.0, "something to click has no size", || format!("{} {:?} {}", s.label, s.r, say()));
        bad.check(inside(s.r), "something to click is outside", || format!("{} {:?} of {room:?} {}", s.label, s.r, say()));
        bad.check(!s.label.trim().is_empty(), "something to click has no name", || format!("{:?} {}", s.r, say()));
    }
    for (i, a) in o.spots.iter().enumerate() {
        for b in &o.spots[..i] {
            bad.check(!cross(a.r, b.r), "two things to click lie on each other", || format!("{} {:?} and {} {:?} {}", a.label, a.r, b.label, b.r, say()));
        }
    }
    bad.check(o.ring.is_none_or(|r| inside(r.0)), "the frame is outside", say);
    for (f, r, _) in &o.edits {
        bad.check(r.w > 40.0 && r.y >= room.y - 1.0 && r.bottom() <= room.bottom() + 1.0, "a field has no room", || format!("{f:?} {r:?} {}", say()));
    }
}

#[test]
fn everything_can_be_reached_with_any_settings() {
    use windows::Win32::System::WinRT::*;
    let given = |k: &str, or: u64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let _queue = unsafe {
        let _ = RoInitialize(RO_INIT_SINGLETHREADED);
        CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })
    };
    let gfx = Gfx::new().unwrap();
    let tries = given("SMOOVE_TRIES", 400) as usize;
    let (mut d, mut bad) = (Dice(given("SMOOVE_SEED", 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), Wrong::default());
    for _ in 0..tries {
        let (st, ctx, what) = any(&mut d);
        let say = || told(&st, &ctx, &what);
        let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
        bad.check(w > 100.0 && h > 40.0 && w <= ctx.w && h <= ctx.h, "it does not fit the screen", || format!("{w}x{h} {}", say()));
        let mut out = Out::default();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::draw(&mut ui, &what);
                out = ui.out;
            })
        })
        .unwrap();
        check(&mut bad, &out, rect(0.0, 0.0, w, h), &say);
        let Some((area, total)) = out.body else { continue };
        bad.check(area.h > 40.0 && area.bottom() <= h + 1.0, "the list has no room", || format!("{area:?} in {h} {}", say()));
        let mut inner = Out::default();
        gfx.offscreen(area.w.ceil() as u32, (total.ceil() as u32).clamp(1, 8000), 1.0, |p| {
            p.inner(rect(0.0, 0.0, area.w, total), |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::body(&mut ui, &what);
                inner = ui.out;
            })
        })
        .unwrap();
        check(&mut bad, &inner, rect(0.0, 0.0, area.w, total), &say);
    }
    bad.end(tries);
}
