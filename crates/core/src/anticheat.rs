//! Tells anti-cheats and games apart by name alone, before any handle to them is opened.

/// Anti-cheat programs, lowercase without the extension. They are never opened, ended or sent input.
const ANTICHEAT_EXES: &[&str] = &[
    "vgc",
    "vgtray",
    "vgk",
    "vanguard",
    "easyanticheat",
    "easyanticheat_eos",
    "easyanticheat_x64",
    "easyanticheat_x86",
    "eac_launcher",
    "beservice",
    "bedaisy",
    "battleye",
    "faceit",
    "faceitservice",
    "faceitclient",
    "eaanticheat",
    "eaanticheat.gameservice",
    "eaanticheat.gameservicelauncher",
    "javelin",
    "ricochet",
    "gamemon",
    "gamemon64",
    "npggnt",
    "xhunter",
    "xcorona",
    "pnkbstra",
    "pnkbstrb",
    "sguard64",
    "sguardsvc64",
    "ace-tray",
    "anti-cheat",
    "blackcipher",
    "blackcipher64",
    "nexonguard",
    "mhyprot2",
    "hoyokprotect",
    "wellbia",
    "denuvo",
];

/// Parts of a path that mean a game library.
const GAME_PATHS: &[&str] =
    &["\\steamapps\\common\\", "\\riot games\\", "\\epic games\\", "\\ea games\\", "\\ubisoft game launcher\\games\\", "\\gog galaxy\\games\\", "\\xboxgames\\", "\\battle.net\\"];

/// Genuine games that may run windowed or outside standard launcher folders.
const GAME_EXES: &[&str] = &[
    "league of legends.exe",
    "valorant-win64-shipping.exe",
    "valorant.exe",
    "cs2.exe",
    "fortniteclient-win64-shipping.exe",
    "r5apex.exe",
    "r5apex_dx12.exe",
    "cod.exe",
    "rainbowsix.exe",
    "rainbowsix_vulkan.exe",
    "pubg.exe",
    "tslgame.exe",
    "escapefromtarkov.exe",
    "destiny2.exe",
    "rustclient.exe",
    "overwatch.exe",
    "fc25.exe",
    "fc26.exe",
    "gta5.exe",
    "gta5_enhanced.exe",
    "gta6.exe",
    "helldivers2.exe",
    "marvel-win64-shipping.exe",
    "deadlock.exe",
    "dota2.exe",
    "robloxplayerbeta.exe",
    "fivem.exe",
    "osu!.exe",
    "minecraft.windows.exe",
    "genshinimpact.exe",
    "starrail.exe",
    "zenlesszonezero.exe",
    "warframe.x64.exe",
    "wow.exe",
    "ffxiv_dx11.exe",
    "eldenring.exe",
    "cyberpunk2077.exe",
    "rocketleague.exe",
    "aces.exe",
    "pathofexile.exe",
    "pathofexilesteam.exe",
    "blackdesert64.exe",
    "lostark.exe",
    "bg3.exe",
    "bg3_dx11.exe",
    "palworld-win64-shipping.exe",
    "forzahorizon5.exe",
    "forzahorizon6.exe",
];

/// Window classes that belong exclusively to browsers, Electron/Chromium apps, shells, terminals, or Office — never real games.
const DESKTOP_CLASSES: &[&str] = &[
    "Chrome_WidgetWin_0",
    "Chrome_WidgetWin_1",
    "MozillaWindowClass",
    "CabinetWClass",
    "ExploreWClass",
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "CASCADIA_HOSTING_WINDOW_CLASS",
    "ConsoleWindowClass",
    "mintty",
    "ApplicationFrameWindow",
    "Notepad",
    "XLMAIN",
    "OpusApp",
    "PPTFrameClass",
    "AcrobatSDIWindow",
    "XamlExplorerHostIslandWindow",
    "Windows.UI.Core.CoreWindow",
];

/// Window classes created by real 3D game engines.
const GAME_CLASSES: &[&str] = &[
    "UnrealWindow",
    "UnityWndClass",
    "Valve001",
    "Respawn001",
    "RiotWindowClass",
    "grcWindow",
    "Frostbite",
    "CryENGINE",
    "CreationEngine",
    "RE Engine",
    "W2ViewportClass",
    "WINDOWSCLIENT",
    "LaunchUnrealUWindowsClient",
];

/// Windows of games that run inside something else, such as Java. In full screen nothing but a game has them.
const FULLSCREEN_CLASSES: &[&str] = &["GLFW30", "LWJGL"];

/// Engine/middleware files or folders found right next to genuine PC game executables (pure filesystem check, zero OpenProcess).
const GAME_MARKERS: &[&str] = &[
    "UnityPlayer.dll",
    "GameAssembly.dll",
    "steam_api64.dll",
    "steam_api.dll",
    "EOSSDK-Win64-Shipping.dll",
    "EOSSDK-Win32-Shipping.dll",
    "nvngx_dlss.dll",
    "sl.interposer.dll",
    "bink2w64.dll",
    "fmodstudio.dll",
    "fmod.dll",
    "PhysX_64.dll",
    "PhysX3_x64.dll",
    "amd_ags_x64.dll",
    "EasyAntiCheat",
    "BattlEye",
];

/// Common non-game desktop apps that Windows' GameConfigStore often misclassifies (e.g. after Win+G or WebGL).
const DESKTOP_APPS: &[&str] = &[
    "brave.exe",
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "opera_gx.exe",
    "vivaldi.exe",
    "arc.exe",
    "zen.exe",
    "waterfox.exe",
    "librewolf.exe",
    "discord.exe",
    "discordptb.exe",
    "discordcanary.exe",
    "vesktop.exe",
    "slack.exe",
    "teams.exe",
    "ms-teams.exe",
    "telegram.exe",
    "whatsapp.exe",
    "spotify.exe",
    "vlc.exe",
    "mpv.exe",
    "obs64.exe",
    "obs32.exe",
    "mpc-hc.exe",
    "mpc-hc64.exe",
    "mpc-be.exe",
    "mpc-be64.exe",
    "potplayer.exe",
    "potplayer64.exe",
    "potplayermini.exe",
    "potplayermini64.exe",
    "smplayer.exe",
    "wmplayer.exe",
    "kodi.exe",
    "plex.exe",
    "powerpnt.exe",
    "vmware.exe",
    "vmplayer.exe",
    "virtualboxvm.exe",
    "code.exe",
    "cursor.exe",
    "windsurf.exe",
    "antigravity.exe",
    "claude.exe",
    "devenv.exe",
    "windowsterminal.exe",
    "powershell.exe",
    "pwsh.exe",
    "cmd.exe",
    "explorer.exe",
    "javaw.exe",
    "robloxstudiobeta.exe",
    "blender.exe",
    "photoshop.exe",
    "figma.exe",
    "notion.exe",
    "obsidian.exe",
    "smoove.exe",
];

/// Shops and launchers. They live among the games and are built like them, but nobody plays in them.
const LAUNCHERS: &[&str] = &[
    "leagueclient.exe",
    "leagueclientux.exe",
    "leagueclientuxrender.exe",
    "riot client.exe",
    "riotclientux.exe",
    "riotclientservices.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "steam.exe",
    "steamwebhelper.exe",
    "battle.net.exe",
    "battle.net launcher.exe",
    "eadesktop.exe",
    "ealauncher.exe",
    "origin.exe",
    "ubisoftconnect.exe",
    "upc.exe",
    "galaxyclient.exe",
    "xboxpcapp.exe",
];

/// Folders that programs of all kinds share. What lies in them says nothing about any one of them.
const SHARED_FOLDERS: &[&str] = &["local", "locallow", "roaming", "programs", "program files", "program files (x86)", "programdata"];

fn file_name_lower(path_or_name: &str) -> String {
    let base = path_or_name.rsplit(['\\', '/']).next().unwrap_or(path_or_name);
    base.trim().to_ascii_lowercase()
}

/// True for browsers, chat apps, editors, launchers, and other everyday desktop programs that must never trigger Game Mode.
pub fn is_desktop_app(path_or_name: &str) -> bool {
    let lower = path_or_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower.starts_with(r"c:\windows\") || lower.contains(r"\windowsapps\microsoft.") {
        return true;
    }
    let name = file_name_lower(&lower);
    DESKTOP_APPS.iter().chain(LAUNCHERS).any(|a| name == *a)
}

pub fn is_desktop_class(class: &str) -> bool {
    !class.is_empty() && DESKTOP_CLASSES.iter().any(|c| class.eq_ignore_ascii_case(c))
}

pub fn is_game_class(class: &str) -> bool {
    !class.is_empty() && GAME_CLASSES.iter().any(|c| class.eq_ignore_ascii_case(c))
}

/// Pure filesystem check for game-engine DLLs/folders next to `exe` (never opens any process).
pub fn has_game_markers(exe: &str) -> bool {
    if exe.is_empty() {
        return false;
    }
    let name = file_name_lower(exe);
    if name.ends_with("-win64-shipping.exe") || name.ends_with("-win32-shipping.exe") {
        return true;
    }
    let path = std::path::Path::new(exe);
    let Some(dir) = path.parent() else { return false };
    if GAME_MARKERS.iter().any(|m| dir.join(m).exists()) {
        return true;
    }
    // Unreal Engine binaries often live under `<Game>\Binaries\Win64\Foo.exe` with `Content\Paks` two levels up.
    // Anti-cheats also leave folders of their own in `AppData\Local`, two levels above `Local\<App>\current\app.exe`.
    let shared = |p: &std::path::Path| p.file_name().is_none_or(|n| SHARED_FOLDERS.iter().any(|s| n.eq_ignore_ascii_case(s)));
    if let Some(root) = dir.parent().and_then(|p| p.parent()).filter(|p| !shared(p)) {
        if root.join("Content").join("Paks").is_dir() || root.join("EasyAntiCheat").is_dir() || root.join("BattlEye").is_dir() {
            return true;
        }
    }
    false
}

/// Matches an entry the user manually added to `games.exes`.
pub fn is_custom_game(exe: &str, custom: &[String]) -> bool {
    if exe.is_empty() || custom.is_empty() {
        return false;
    }
    let lower = exe.to_ascii_lowercase();
    let name = file_name_lower(&lower);
    custom.iter().any(|e| {
        let e = e.trim().to_ascii_lowercase();
        !e.is_empty() && (lower.ends_with(&e) || name == e)
    })
}

/// Smart multi-signal game detector: guarantees browsers, Electron apps, editors, terminals, and shell windows
/// NEVER trigger Game Mode, while catching Steam/Riot/Epic/GOG/EA/Ubisoft/standalone/indie games accurately.
pub fn classify_game(exe: &str, class: &str, custom: &[String], front_full: bool, store_listed: bool, d3d_fullscreen: bool, has_markers: bool) -> bool {
    // Explicit user override always wins.
    if is_custom_game(exe, custom) {
        return true;
    }
    // Games known by name, wherever they are: those of Microsoft lie in the folder of its everyday apps.
    let name = file_name_lower(exe);
    if GAME_EXES.iter().any(|g| name == *g) || front_full && FULLSCREEN_CLASSES.iter().any(|c| class.eq_ignore_ascii_case(c)) {
        return true;
    }
    // Hard non-game barrier: Chromium/Electron, browsers, chat apps, IDEs, Windows system apps can NEVER be games.
    if is_desktop_class(class) || is_desktop_app(exe) {
        return false;
    }
    // Real game engine window class, known game exe/library path, or sibling game-engine DLLs/markers.
    if is_game_class(class) || is_game_exe(exe, &[]) || has_markers {
        return true;
    }
    // Direct3D exclusive fullscreen or Windows GameConfigStore — only when actually fullscreen and past the non-game barrier.
    front_full && (d3d_fullscreen || store_listed)
}

/// Whether something full screen keeps the edge of the screen to itself, also while another window has the keyboard. All
/// games do, and what nobody knows might be one. Videos and presentations let the pointer call the bar.
pub fn keeps_the_edge(exe: &str, class: &str, game: bool) -> bool {
    game || !is_desktop_class(class) && !is_desktop_app(exe)
}

pub fn is_anticheat(path_or_name: &str) -> bool {
    let name = file_name_lower(path_or_name);
    if name.is_empty() {
        return false;
    }
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    ANTICHEAT_EXES.iter().any(|k| stem == *k || stem.starts_with(k) || stem.contains("anticheat") || stem.contains("anti-cheat"))
}

/// A known game, anything in a game library, or one the user has named.
pub fn is_game_exe(exe: &str, custom: &[String]) -> bool {
    if exe.is_empty() {
        return false;
    }
    let lower = exe.to_ascii_lowercase();
    let name = file_name_lower(&lower);
    if is_anticheat(&name) {
        return true;
    }
    if GAME_EXES.iter().any(|g| name == *g) {
        return true;
    }
    if GAME_PATHS.iter().any(|p| lower.contains(p)) {
        return true;
    }
    custom.iter().any(|e| {
        let e = e.trim().to_ascii_lowercase();
        !e.is_empty() && (lower.ends_with(&e) || name == e)
    })
}

pub fn media_blocked(source_id: &str, disabled: &[String]) -> bool {
    if source_id.is_empty() || disabled.is_empty() {
        return false;
    }
    let id_l = source_id.trim().to_ascii_lowercase();
    let base = file_name_lower(&id_l);
    let stem = base.strip_suffix(".exe").unwrap_or(&base);
    disabled.iter().any(|d| {
        let d = d.trim().to_ascii_lowercase();
        if d.is_empty() {
            return false;
        }
        let d_base = file_name_lower(&d);
        let d_stem = d_base.strip_suffix(".exe").unwrap_or(&d_base);
        id_l == d || base == d || base == d_base || stem == d_stem || id_l.contains(&d_base)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_common_anticheat_processes() {
        for p in ["vgc.exe", r"C:\Program Files\Riot Vanguard\vgtray.exe", "EasyAntiCheat_EOS.exe", "BEService.exe", "EAAntiCheat.GameServiceLauncher.exe", "faceitservice.exe", "SGuard64.exe"] {
            assert!(is_anticheat(p), "expected anti-cheat: {p}");
        }
        for safe in ["explorer.exe", "chrome.exe", "Spotify.exe", "notepad.exe", "smoove.exe", "smooth.exe"] {
            assert!(!is_anticheat(safe), "unexpected anti-cheat: {safe}");
        }
    }

    #[test]
    fn identifies_games_and_custom_exes() {
        assert!(is_game_exe(r"C:\Riot Games\League of Legends\Game\League of Legends.exe", &[]));
        assert!(is_game_exe(r"D:\SteamLibrary\steamapps\common\CS2\game\bin\win64\cs2.exe", &[]));
        assert!(is_game_exe(r"C:\Games\MyCustomGame.exe", &["MyCustomGame.exe".into()]));
        assert!(!is_game_exe(r"C:\Program Files\Google\Chrome\Application\chrome.exe", &[]));
    }

    #[test]
    fn desktop_apps_are_excluded_from_game_store_false_positives() {
        for app in [
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
            r"C:\Users\me\AppData\Local\Discord\app-1.0.9271\Discord.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Users\me\AppData\Roaming\Spotify\Spotify.exe",
            "javaw.exe",
            "RobloxStudioBeta.exe",
        ] {
            assert!(is_desktop_app(app), "expected desktop app: {app}");
        }
        for game in [
            r"D:\ELDEN RING\Game\eldenring.exe",
            r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe",
            r"D:\SteamLibrary\steamapps\common\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe",
        ] {
            assert!(!is_desktop_app(game), "unexpected desktop app: {game}");
        }
    }

    #[test]
    fn smart_classifier_never_bugs_on_non_games_and_catches_real_games() {
        // Browsers, Electron apps, Discord, terminals, and fullscreen YouTube NEVER trigger game mode — even if in GameConfigStore or D3D fullscreen.
        assert!(!classify_game(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", "Chrome_WidgetWin_1", &[], true, true, true, false));
        assert!(!classify_game(r"C:\Users\me\AppData\Local\Discord\app-1.0.9271\Discord.exe", "Chrome_WidgetWin_1", &[], true, true, true, false));
        assert!(!classify_game(r"C:\Program Files\SomeRandomElectronApp\app.exe", "Chrome_WidgetWin_1", &[], true, true, true, false));
        assert!(!classify_game(r"C:\Riot Games\League of Legends\LeagueClientUx.exe", "Chrome_WidgetWin_1", &[], false, true, false, false));
        assert!(!classify_game(r"C:\Windows\System32\notepad.exe", "Notepad", &[], true, true, false, false));

        // Genuine games ALWAYS trigger cleanly (Steam, Riot, Epic, Unity, Unreal, standalone with markers, fullscreen store game).
        assert!(classify_game(r"C:\Riot Games\League of Legends\Game\League of Legends.exe", "RiotWindowClass", &[], false, false, false, false));
        assert!(classify_game(r"D:\SteamLibrary\steamapps\common\CS2\game\bin\win64\cs2.exe", "SDL_app", &[], true, false, false, false));
        assert!(classify_game(r"C:\Program Files\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe", "UnrealWindow", &[], true, false, false, false));
        assert!(classify_game(r"D:\IndieFolder\MyUnityGame.exe", "UnityWndClass", &[], false, false, false, false));
        assert!(classify_game(r"D:\PiratedFolder\Game.exe", "CustomClass", &[], false, false, false, true));
        assert!(classify_game(r"D:\Standalone\SomeGame.exe", "CustomClass", &[], true, true, false, false));
        assert!(!classify_game(r"D:\Standalone\SomeGame.exe", "CustomClass", &[], false, true, false, false));

        // Custom user override wins even for unusual exes.
        assert!(classify_game(r"C:\MyApp\custom.exe", "Chrome_WidgetWin_1", &["custom.exe".into()], false, false, false, false));
    }

    #[test]
    fn games_inside_something_else() {
        let java = r"C:\Program Files\Java\bin\javaw.exe";
        assert!(classify_game(java, "GLFW30", &[], true, false, false, false));
        assert!(!classify_game(java, "SunAwtFrame", &[], true, true, false, false) && !classify_game(java, "GLFW30", &[], false, false, false, false));
        assert!(classify_game(r"C:\Program Files\WindowsApps\Microsoft.MinecraftUWP_1.21\Minecraft.Windows.exe", "Bedrock", &[], true, false, false, false));
        assert!(classify_game(r"D:\Old\Binaries\Win32\Some.exe", "LaunchUnrealUWindowsClient", &[], false, false, false, false));
    }

    #[test]
    fn who_keeps_the_edge() {
        assert!(keeps_the_edge(r"D:\Games\Nobody Knows\it.exe", "SDL_app", false), "it might be a game");
        assert!(keeps_the_edge("", "Whatever", false), "and so might one that hides its name");
        assert!(keeps_the_edge("javaw.exe", "GLFW30", true));
        for (exe, class) in [("brave.exe", "Chrome_WidgetWin_1"), ("vlc.exe", "Qt5QWindowIcon"), ("mpc-hc64.exe", "MediaPlayerClassicW"), ("POWERPNT.EXE", "screenClass")] {
            assert!(!keeps_the_edge(exe, class, false), "{exe}");
        }
    }

    #[test]
    fn launchers_are_not_games() {
        for (exe, class) in [
            (r"C:\Riot Games\League of Legends\LeagueClientUx.exe", "RCLIENT"),
            (r"C:\Riot Games\Riot Client\RiotClientServices.exe", ""),
            (r"C:\Users\me\AppData\Local\Epic Games\Launcher\EpicGamesLauncher.exe", "UnrealWindow"),
            (r"C:\Program Files (x86)\Battle.net\Battle.net.exe", "Qt5QWindowIcon"),
        ] {
            assert!(!classify_game(exe, class, &[], true, true, true, true), "{exe}");
        }
        assert!(classify_game(r"C:\Riot Games\League of Legends\Game\League of Legends.exe", "RiotWindowClass", &[], false, false, false, false));
        assert!(classify_game(r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe", "UnrealWindow", &[], false, false, false, false));
        // Whoever wants it can still have it.
        assert!(classify_game(r"C:\Riot Games\League of Legends\LeagueClientUx.exe", "RCLIENT", &["LeagueClientUx.exe".into()], false, false, false, false));
    }

    #[test]
    fn what_an_anticheat_leaves_behind_makes_no_games_of_its_neighbours() {
        let base = std::env::temp_dir().join(format!("smooth-markers-{}", std::process::id()));
        for d in [r"Local\BattlEye", r"Local\notes\current", r"Some Game\BattlEye", r"Some Game\Binaries\Win64"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let has = |p: &str| has_game_markers(&base.join(p).to_string_lossy());
        let (app, game) = (has(r"Local\notes\current\notes.exe"), has(r"Some Game\Binaries\Win64\some.exe"));
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!((app, game), (false, true));
    }

    #[test]
    fn matches_disabled_media_apps_flexibly() {
        let list = vec!["chrome.exe".into(), "Spotify".into(), r"C:\Program Files\VideoLAN\VLC\vlc.exe".into()];
        assert!(media_blocked("chrome.exe", &list));
        assert!(media_blocked("Chrome", &list));
        assert!(media_blocked("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", &list));
        assert!(media_blocked("vlc.exe", &list));
        assert!(!media_blocked("msedge.exe", &list));
        assert!(!media_blocked("firefox.exe", &list));
    }
}
