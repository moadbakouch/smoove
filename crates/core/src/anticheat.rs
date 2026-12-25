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

/// Games with a kernel anti-cheat that may run in a window.
const GAME_EXES: &[&str] = &[
    "league of legends.exe",
    "leagueclient.exe",
    "leagueclientux.exe",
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
];

fn file_name_lower(path_or_name: &str) -> String {
    let base = path_or_name.rsplit(['\\', '/']).next().unwrap_or(path_or_name);
    base.trim().to_ascii_lowercase()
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
