#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod acts;
mod app;
mod ask;
mod carry;
mod clips;
mod coach;
mod desktop_widgets;
mod drop;
#[cfg(test)]
mod every_folder;
#[cfg(test)]
mod every_search;
mod fans;
mod gestures;
mod guard;
mod icons;
mod incoming;
mod input;
mod install;
mod jobs;
mod layout;
mod live;
mod mail;
mod mirror_overlay;
mod overlay;
mod peek;
mod pick;
mod render;
mod search;
mod skin;
mod spaces;
mod stage;
mod state;
mod surface;
mod take;
mod ui;
mod uia;
mod update;
mod views;
mod voice_ctrl;
mod voice_engine;
mod vpn;
mod win;

use smooth_platform::{notify, taskbar, util};
use std::time::{Duration, Instant};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::System::Threading::{GetCurrentProcess, SetPriorityClass, HIGH_PRIORITY_CLASS};
use windows::Win32::UI::HiDpi::*;

const HELP: &str = "smoove [option]
  (nothing)              start, or open the settings of the running copy
  --try                  start beside the Windows taskbar: nothing is hidden, no keys are taken
  --quit                 end the running copy
  --restore              bring the Windows taskbar back
  --install              copy to your programs, with a shortcut
  --uninstall            remove that copy
  --phone-mirror         open Phone Mirroring (Android)
  --install-admin-helper register the one-time silent Admin Helper task (requires elevation)
  --elevated-task        run a single allowlisted task for the silent Admin Helper
  --version";

/// How long to wait for Explorer where there is nothing else to do.
const PATIENCE: Duration = Duration::from_secs(2);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map_or("", |s| s.as_str());
    let first = arg(0);
    if matches!(first, "--render" | "--help" | "-h" | "/?" | "--version" | "--owner-key") {
        // A program without a console can still write to the one it was started from.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    let end = |r: windows::core::Result<()>| {
        if let Err(e) = r {
            install::failed(&e);
            std::process::exit(1);
        }
    };
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    smooth_core::i18n::set_french(util::system_look().french);
    let _ = smooth_core::shortcuts::NAME.set(smooth_platform::keys::name);
    match first {
        "" | "--try" | "--tour" | "--phone-mirror" => {
            let trial = first == "--try";
            let open_tour = first == "--tour";
            let open_phone_mirror = first == "--phone-mirror";
            if open_phone_mirror && win::call(win::Call::PhoneMirror).is_some() {
                return;
            }
            if !trial && !open_tour && !open_phone_mirror && install::should_auto_install(false) {
                util::migrate_legacy_data();
                return end(install::install());
            }
            run(trial, open_tour, open_phone_mirror);
        }
        "--install-admin-helper" => {
            let target = if install::target_exe().is_file() { install::target_exe() } else { std::env::current_exe().unwrap_or_default() };
            let cfg = smooth_core::config::Config::load(&app::file("config.toml"));
            if let Err(e) = smooth_platform::admin_helper::handle_install_subcommand(&target, cfg.lan_share.port) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--elevated-task" => {
            if let Err(e) = smooth_platform::admin_helper::handle_elevated_task() {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--render" => {
            if let Err(e) = render::run(&args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        "--fans" => std::process::exit(smooth_platform::fans::run_worker(arg(1).parse().unwrap_or(0), arg(2)) as i32),
        "--fans-guard" => smooth_platform::fans::detach_guard(arg(1).parse().unwrap_or(0), arg(2)),
        "--fans-watch" => smooth_platform::fans::run_guard(arg(1).parse().unwrap_or(0), arg(2)),
        "--tunnel" => {
            if !smooth_platform::vpn::run_tunnel(arg(1)) {
                std::process::exit(1);
            }
        }
        "--guard" => guard::detach(arg(1).parse().unwrap_or(0)),
        "--watch" => guard::watch(arg(1).parse().unwrap_or(0)),
        "--preview-worker" => smooth_platform::preview::run_worker(),
        "--live-wallpaper" => smooth_platform::live::run_worker(),
        "--film-pictures" => smooth_platform::live::run_pictures(&args[1..]),
        "--handover" => update::hand_over(arg(1).parse().unwrap_or(0), arg(2), &args[3.min(args.len())..]),
        "--restore" => {
            smooth_platform::match_win::undo_all();
            notify::restore_banners();
            taskbar::restore();
            smooth_platform::quiet::undo_now();
        }
        "--quit" => {
            // Come back only when it is gone, so that whatever follows can start a new one.
            if let Some(pid) = win::call(win::Call::Quit) {
                guard::ended(pid, Duration::from_secs(10));
            }
        }
        "--install" => end(install::install()),
        "--uninstall" => end(install::uninstall()),
        "--claude-statusline" => install::claude_line(),
        // For the one who reads the reports: what the service has to know about the key of this computer.
        "--owner-key" => match mail::make_key() {
            Ok(sum) => println!("{sum}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        "--version" => println!("{} {}", smooth_core::APP, smooth_core::release::own_name()),
        "--help" | "-h" | "/?" => println!("{HELP}"),
        other => {
            eprintln!("unknown option: {other}\n{HELP}");
            std::process::exit(2);
        }
    }
}

fn run(trial: bool, open_tour: bool, open_phone_mirror: bool) {
    let since = Instant::now();
    while !guard::alone() {
        // The other copy may be about to end. Then this one takes its place.
        let req = if open_phone_mirror { win::Call::PhoneMirror } else { win::Call::Show };
        match win::call(req) {
            Some(pid) if !guard::ended(pid, Duration::from_millis(1500)) => return,
            _ if since.elapsed() > Duration::from_secs(5) => return,
            _ => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    util::migrate_legacy_data();
    // Stay responsive under 100% CPU load so edge-reveal, animations, and taskbar suppression never stall.
    unsafe {
        let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
    }
    let var = |k: &str| std::env::var(k).ok();
    let screens = var("SMOOVE_SCREEN").or_else(|| var("SMOOTH_SCREEN")).map_or(0, |s| s.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter(|n| *n < 32).fold(0, |bits, n| bits | 1 << n));
    let how = app::Run { trial, hands_off: var("SMOOVE_TEST").or_else(|| var("SMOOTH_TEST")).is_some(), screens, open_tour, open_phone_mirror };
    if !trial {
        // Do NOT restore-then-rehide the taskbar on boot (that used to stall startup for up to 2 seconds).
        // `taskbar.txt` keeps the original pre-Smoove state intact while the guard guarantees restoration on exit/crash.
        guard::start();
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let text = format!("{} {}\n{p}\n{}\n", smooth_core::APP, env!("CARGO_PKG_VERSION"), std::backtrace::Backtrace::force_capture());
        let _ = std::fs::write(util::data_dir().join("crash.txt"), text);
        before(p);
    }));
    match std::panic::catch_unwind(|| app::start(how)) {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            taskbar::give_back(PATIENCE);
            install::failed(&e);
            std::process::exit(1);
        }
        Err(_) => {
            taskbar::give_back(PATIENCE);
            std::process::exit(guard::PANIC as i32);
        }
    }
}
