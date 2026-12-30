//! Flow-Launcher-style smart search and ranking for App Folders.
//!
//! Prioritizes installed apps, executables (`.exe`, `.bat`, `.cmd`), and shortcuts (`.lnk`, `.url`, `.appref-ms`),
//! with parent-folder-aware fuzzy matching, noise filtering, deduplication, and an explicit fallback to all files.
use crate::anticheat::{is_anticheat, is_desktop_app, is_game_exe};
use crate::search::{edit_dist, fold, score};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// What kind of target an entry represents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntryKind {
    App,
    #[default]
    Executable,
    Shortcut,
    File,
}

/// Which mode the App Folders search box is in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchMode {
    /// Default: installed apps, executables, and shortcuts only.
    #[default]
    ProgramsOnly,
    /// Fallback: search documents, folders, and any other file.
    AllFiles,
}

/// One discovered local program, shortcut, or file entry.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexedEntry {
    pub name: String,
    pub path: String,
    pub parent: String,
    pub kind: EntryKind,
    /// A shop said it is a game.
    pub game: bool,
}

/// On-disk cache of indexed executables and shortcuts (`folder_index.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndexCache {
    pub updated_at: i64,
    pub entries: Vec<IndexedEntry>,
}

/// One ranked search hit ready for display in the Folders UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub name: String,
    pub sub: String,
    pub target: String,
    pub kind: EntryKind,
    pub score: i32,
    pub added: bool,
}

/// Classify whether a path is a program executable or shortcut.
pub fn program_kind(path: &str) -> Option<EntryKind> {
    let ext = path.rsplit('.').next()?.to_ascii_lowercase();
    if path.len() <= ext.len() + 1 {
        return None;
    }
    match ext.as_str() {
        "exe" | "bat" | "cmd" | "com" => Some(EntryKind::Executable),
        "lnk" | "url" | "appref-ms" => Some(EntryKind::Shortcut),
        _ => None,
    }
}

/// Directories skipped while indexing executables and shortcuts to stay fast and clutter-free.
pub fn should_skip_dir(dir_name: &str, full_path: &str) -> bool {
    let low = dir_name.to_ascii_lowercase();
    if low.starts_with('.') || low.starts_with('$') {
        return true;
    }
    if matches!(
        low.as_str(),
        "windows"
            | "winsxs"
            | "system volume information"
            | "recovery"
            | "perflogs"
            | "msocache"
            | "config.msi"
            | "node_modules"
            | "__pycache__"
            | "venv"
            | ".venv"
            | "temp"
            | "tmp"
            | "cache"
            | "caches"
            | "gpucache"
            | "shadercache"
            | "code cache"
            | "dawncache"
            | "crashpad"
            | "logs"
            | "log"
            | "_commonredist"
            | "commonredist"
            | "redist"
            | "redistributables"
            | "directx"
            | "dotnet"
            | "vcredist"
            | "prereq"
            | "prerequisites"
            | "thirdparty"
            | "third_party"
            | "package cache"
            | "installer"
            | "debug"
            | "obj"
            | "symbols"
            | "saved"
            | "intermediate"
            | "deriveddatacache"
    ) {
        return true;
    }
    let path_low = full_path.replace('/', "\\").to_ascii_lowercase();
    let skip_sub = [
        r"\appdata\local\temp",
        r"\appdata\local\microsoft\windows",
        r"\appdata\local\packages",
        r"\appdata\local\crashdumps",
        r"\appdata\locallow",
        r"\programdata\package cache",
        r"\programdata\microsoft\windows",
        r"\engine\binaries\thirdparty",
    ];
    skip_sub.iter().any(|p| path_low.contains(p))
}

/// Helper, crash-reporter, uninstaller, and redistributable EXEs filtered out of default program results.
pub fn is_noise_binary(file_name: &str) -> bool {
    let low = file_name.to_ascii_lowercase();
    let stem = low.strip_suffix(".exe").unwrap_or(&low);
    if stem.is_empty() {
        return true;
    }
    if matches!(
        stem,
        "update"
            | "updater"
            | "squirrel"
            | "elevate"
            | "elevation_service"
            | "notification_helper"
            | "chrome_proxy"
            | "chrome_pwa_launcher"
            | "createdump"
            | "dxsetup"
            | "vcredist"
            | "vc_redist"
            | "werfault"
            | "werfaultsecure"
            | "wermgr"
            | "vgc"
            | "vgtray"
            | "qtwebengineprocess"
            | "steamwebhelper"
            | "steamerrorreporter"
            | "epicwebhelper"
            | "riotclientcrashhandler"
            | "7z"
            | "7za"
            | "7zg"
            | "curl"
            | "tar"
            | "conhost"
            | "openconsole"
    ) {
        return true;
    }
    let prefixes = [
        "unins",
        "uninstall",
        "vc_redist",
        "vcredist",
        "ue4prereq",
        "ue5prereq",
        "ueprereq",
        "ndp4",
        "dotnetfx",
        "easyanticheat",
        "eac_",
        "beservice",
        "battleye",
        "crashreport",
        "crashhandler",
        "unitycrashhandler",
        "cefsharp",
    ];
    if prefixes.iter().any(|p| stem.starts_with(p)) {
        return true;
    }
    let contains = ["crashreport", "crashhandler", "crashsender", "bugreport", "uninstaller", "subprocess", "webhelper", "prereqsetup", "redist", "diagnostics", "telemetry", "reportbug"];
    contains.iter().any(|p| stem.contains(p))
}

fn is_generic_folder(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "" | "bin"
            | "binaries"
            | "x64"
            | "x86"
            | "win64"
            | "win32"
            | "win_x64"
            | "windows"
            | "windowsnoeditor"
            | "game"
            | "games"
            | "client"
            | "launcher"
            | "release"
            | "retail"
            | "shipping"
            | "app"
            | "apps"
            | "application"
            | "data"
            | "engine"
            | "dist"
            | "build"
            | "content"
            | "common"
            | "program files"
            | "program files (x86)"
            | "programs"
            | "desktop"
            | "downloads"
            | "documents"
            | "users"
            | "steamapps"
            | "epic games"
            | "gog games"
            | "riot games"
            | "xboxgames"
            | "ea games"
            | "ubisoft game launcher"
    ) || low.ends_with(':')
        || low.starts_with("app-")
}

fn is_generic_exe_stem(stem: &str) -> bool {
    let low = stem.to_ascii_lowercase();
    matches!(
        low.as_str(),
        "game" | "launcher" | "start" | "run" | "play" | "client" | "app" | "application" | "main" | "bin" | "shipping" | "retail" | "release" | "loader" | "bootstrapper" | "gamelaunchhelper"
    )
}

/// Finds the meaningful game or app folder name above a binary path.
pub fn meaningful_parent(path: &str) -> String {
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.len() <= 1 {
        return String::new();
    }
    for &part in parts[..parts.len() - 1].iter().rev() {
        if !is_generic_folder(part) {
            return part.to_string();
        }
    }
    parts[parts.len() - 2].to_string()
}

fn strip_binary_suffixes(stem: &str) -> String {
    let mut s = stem.trim().to_string();
    for suffix in ["-Win64-Shipping", "-Win32-Shipping", "_Win64_Shipping", "-Shipping", "_Shipping", "_Win64", "-Win64", "_x64", "-x64", "_dx12", "_dx11", "_vulkan"] {
        if let Some(cut) = s.len().checked_sub(suffix.len()).filter(|&i| i > 0 && s.is_char_boundary(i)) {
            if s[cut..].eq_ignore_ascii_case(suffix) {
                s.truncate(cut);
                break;
            }
        }
    }
    s.trim_end_matches(['-', '_', ' ']).to_string()
}

fn alnum_folded(s: &str) -> String {
    s.chars().map(fold).filter(|c| c.is_alphanumeric()).collect()
}

/// Derives a clean, Flow-Launcher-style display name for an indexed binary or shortcut.
pub fn display_name(path: &str, kind: EntryKind) -> String {
    let file = path.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or(path);
    let raw_stem = file.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or(file, |(s, _)| s);
    if kind == EntryKind::Shortcut || kind == EntryKind::File {
        return raw_stem.trim().to_string();
    }
    let clean = strip_binary_suffixes(raw_stem);
    let stem = if clean.is_empty() { raw_stem } else { clean.as_str() };
    let parent = meaningful_parent(path);
    if !parent.is_empty() {
        if is_generic_exe_stem(stem) {
            return parent;
        }
        // e.g. `D:\Games\Elden Ring\Game\eldenring.exe` -> "Elden Ring"
        let s_key = alnum_folded(stem);
        let p_key = alnum_folded(&parent);
        if !s_key.is_empty() && s_key == p_key {
            return parent;
        }
    }
    stem.to_string()
}

/// Parses an Epic Games Launcher `.item` manifest JSON into `(display_name, full_exe_path)`.
pub fn parse_epic_manifest(json: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let loc = v.get("InstallLocation")?.as_str()?.trim();
    let exe = v.get("LaunchExecutable")?.as_str()?.trim();
    if loc.is_empty() || exe.is_empty() {
        return None;
    }
    let display = v.get("DisplayName").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let loc_clean = loc.replace('/', "\\").trim_end_matches('\\').to_string();
    let exe_clean = exe.replace('/', "\\").trim_start_matches('\\').to_string();
    Some((display, format!("{loc_clean}\\{exe_clean}")))
}

/// Builds an `IndexedEntry` from a discovered filesystem path.
pub fn entry_from_path(path: &str, kind: EntryKind) -> IndexedEntry {
    let parent = meaningful_parent(path);
    let name = display_name(path, kind);
    IndexedEntry { name, path: path.to_string(), parent, kind, game: false }
}

/// Splits camelCase, underscores, hyphens, dots, and digit transitions into searchable words.
pub fn normalize_words(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 8);
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '_' | '-' | '.' | '\\' | '/') {
            if !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        if i > 0 {
            let prev = chars[i - 1];
            let camel = c.is_uppercase() && prev.is_lowercase();
            let acro_end = c.is_uppercase() && prev.is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            let digit_boundary = c.is_ascii_digit() != prev.is_ascii_digit() && prev.is_alphanumeric() && c.is_alphanumeric();
            if (camel || acro_end || digit_boundary) && !out.ends_with(' ') {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

fn typo_word_score(q_word: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = q_word.chars().map(fold).filter(|c| c.is_alphanumeric()).collect();
    if q.len() < 4 {
        return None;
    }
    let max_d = if q.len() >= 7 { 2 } else { 1 };
    let mut best: Option<i32> = None;
    for tok in normalize_words(text).split(|c: char| !c.is_alphanumeric()) {
        let t: Vec<char> = tok.chars().map(fold).collect();
        if t.len() < 3 {
            continue;
        }
        let mut d = edit_dist(&q, &t, max_d);
        if d > max_d && t.len() > q.len() {
            let prefix_len = (q.len() + 1).min(t.len());
            d = d.min(edit_dist(&q, &t[..prefix_len], max_d));
            d = d.min(edit_dist(&q, &t[..q.len()], max_d));
        }
        if d <= max_d {
            let s = if d == 1 { 240 } else { 150 };
            best = best.max(Some(s));
        }
    }
    best
}

fn score_field(query: &str, text: &str) -> Option<i32> {
    if text.is_empty() {
        return None;
    }
    let norm = normalize_words(text);
    if let Some(s) = score(query, text).max(score(query, &norm)) {
        return Some(s);
    }
    // Space-collapsed match: "eldenring" matches "Elden Ring" and vice versa.
    let q_flat = alnum_folded(query);
    let t_flat = alnum_folded(text);
    if q_flat.len() >= 3 && !t_flat.is_empty() {
        if t_flat == q_flat {
            return Some(900);
        }
        if t_flat.starts_with(&q_flat) {
            return Some(720 + q_flat.len() as i32 * 3);
        }
        if t_flat.contains(&q_flat) {
            return Some(320 + q_flat.len() as i32 * 2);
        }
    }
    // Word-by-word typo tolerance.
    let mut total = 0i32;
    let mut words = 0i32;
    for w in query.split_whitespace() {
        words += 1;
        let ws = score(w, text).or_else(|| score(w, &norm)).or_else(|| typo_word_score(w, text))?;
        total += ws;
    }
    (words > 0).then_some(total)
}

/// Flow-Launcher-style multi-field score combining display name, file stem, and parent game folder.
pub fn smart_score(query: &str, name: &str, path: &str, parent: &str) -> Option<i32> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let file = path.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or("");
    let stem = file.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or(file, |(s, _)| s);

    let s_name = score_field(q, name).map(|s| s + 220);
    let s_stem = (!stem.is_empty() && !stem.eq_ignore_ascii_case(name)).then(|| score_field(q, stem).map(|s| s + 160)).flatten();
    let s_parent = (!parent.is_empty() && !parent.eq_ignore_ascii_case(name)).then(|| score_field(q, parent).map(|s| s + 110)).flatten();
    let combined = if !parent.is_empty() && !parent.eq_ignore_ascii_case(name) {
        let joined = format!("{parent} {name} {stem}");
        score_field(q, &joined).map(|s| s + 80)
    } else {
        None
    };

    [s_name, s_stem, s_parent, combined].into_iter().flatten().max()
}

fn norm_key(s: &str) -> String {
    s.trim().trim_matches('"').replace('/', "\\").to_ascii_lowercase()
}

fn parent_display(path: &str) -> String {
    let clean = path.trim_end_matches(['\\', '/']);
    clean.rsplit_once(['\\', '/']).map_or(String::new(), |(dir, _)| dir.to_string())
}

fn kind_rank(kind: EntryKind) -> u8 {
    match kind {
        EntryKind::App => 0,
        EntryKind::Shortcut => 1,
        EntryKind::Executable => 2,
        EntryKind::File => 3,
    }
}

/// What to offer before anything was typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggestions {
    pub games: Vec<SearchHit>,
    pub often: Vec<SearchHit>,
}

/// Steam lists these among the games, but nobody plays them.
fn is_steam_extra(name: &str) -> bool {
    let low = name.to_lowercase();
    low.starts_with("proton ") || ["steam linux runtime", "steamworks", "redistributable", "dedicated server", "soundtrack", "steamvr"].iter().any(|w| low.contains(w))
}

fn is_game_app(id: &str, name: &str, target: &str) -> bool {
    let low = target.replace('/', "\\").to_ascii_lowercase();
    if name.to_lowercase().contains("uninstall") {
        return false;
    }
    if id.starts_with("steam:") {
        return !is_steam_extra(name);
    }
    // All games of Riot are started by the same program.
    if low.ends_with("\\riotclientservices.exe") {
        return !name.to_lowercase().starts_with("riot");
    }
    is_game_file(&low)
}
fn is_game_file(path: &str) -> bool {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    is_game_exe(path, &[]) && !is_desktop_app(path) && !is_anticheat(path) && !is_noise_binary(file)
}

/// The games on this computer and the programs used the most, without what is in the folder already.
/// Programs that merely lie on the disk are not among them. `often`: ids and paths, the most used first.
pub fn suggest(apps: &[(&str, &str, &str)], indexed: &[IndexedEntry], often: &[String], existing: &HashSet<String>, limit: usize) -> Suggestions {
    let hit = |name: &str, target: &str, place: &str, kind| SearchHit { name: name.into(), sub: parent_display(place), target: target.into(), kind, score: 0, added: false };
    let mut seen = HashSet::new();
    let mut out = Suggestions::default();
    let used = |keys: [&str; 2]| often.iter().position(|o| keys.iter().any(|k| !k.is_empty() && norm_key(o) == norm_key(k))).unwrap_or(usize::MAX);
    let mut games: Vec<(usize, SearchHit)> = vec![];
    for &(id, name, target) in apps.iter().filter(|a| is_game_app(a.0, a.1, a.2)) {
        if seen.insert(alnum_folded(name)) {
            games.push((used([id, target]), hit(name, id, target, EntryKind::App)));
        }
    }
    for e in indexed.iter().filter(|e| e.kind == EntryKind::Executable) {
        let low = e.path.replace('/', "\\").to_ascii_lowercase();
        // Steam and Riot start theirs themselves, and of other folders only the program named like the game is one.
        let own = || !low.contains("\\steamapps\\") && !low.contains("\\riot games\\") && e.name == e.parent && is_game_file(&low);
        if (e.game || own()) && seen.insert(alnum_folded(&e.name)) {
            games.push((used([&e.path, ""]), hit(&e.name, &e.path, &e.path, e.kind)));
        }
    }
    games.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    let there = |h: &SearchHit, target: &str| [h.target.as_str(), target].iter().any(|t| !t.is_empty() && existing.contains(&norm_key(t)));
    out.games = games.into_iter().map(|g| g.1).filter(|h| !there(h, "")).take(limit).collect();
    for id in often {
        let app = apps.iter().find(|a| norm_key(a.0) == norm_key(id));
        let (h, target) = match app {
            Some((id, name, target)) => (hit(name, id, target, EntryKind::App), *target),
            None if is_noise_binary(id.rsplit(['\\', '/']).next().unwrap_or(id)) => continue,
            None => (hit(&display_name(id, EntryKind::Executable), id, id, EntryKind::Executable), ""),
        };
        if out.often.len() < limit && !there(&h, target) && seen.insert(alnum_folded(&h.name)) {
            out.often.push(h);
        }
    }
    out
}

/// Search installed apps, indexed executables, and shortcuts (Flow-Launcher mode).
///
/// `apps` entries are `(id, name, resolved_target)`.
pub fn search_programs(query: &str, apps: &[(&str, &str, &str)], indexed: &[IndexedEntry], extra_programs: &[IndexedEntry], existing_targets: &HashSet<String>, limit: usize) -> Vec<SearchHit> {
    let q = query.trim();
    let mut seen_targets: HashSet<String> = HashSet::new();
    let mut seen_names: HashSet<(String, EntryKind)> = HashSet::new();
    let mut out: Vec<SearchHit> = Vec::new();

    // 1. Installed apps first (register their IDs and resolved EXE targets for dedup).
    for &(id, name, target) in apps {
        let id_key = norm_key(id);
        let tgt_key = norm_key(target);
        if !seen_targets.insert(id_key.clone()) {
            continue;
        }
        if !tgt_key.is_empty() {
            seen_targets.insert(tgt_key.clone());
        }
        let added = existing_targets.contains(&id_key) || (!tgt_key.is_empty() && existing_targets.contains(&tgt_key));
        let sub = if target.is_empty() { String::new() } else { parent_display(target) };
        if q.is_empty() {
            out.push(SearchHit { name: name.to_string(), sub, target: id.to_string(), kind: EntryKind::App, score: 100, added });
        } else if let Some(s) = smart_score(q, name, target, &meaningful_parent(target)) {
            out.push(SearchHit { name: name.to_string(), sub, target: id.to_string(), kind: EntryKind::App, score: s + 35, added });
        }
    }

    // A program that is found as an app does not come again as a file.
    let app_names: HashSet<String> = out.iter().map(|h| alnum_folded(&h.name)).collect();

    // 2. Indexed + live-supplement executables and shortcuts.
    for entry in indexed.iter().chain(extra_programs.iter()) {
        if !matches!(entry.kind, EntryKind::Executable | EntryKind::Shortcut) {
            continue;
        }
        let p_key = norm_key(&entry.path);
        if p_key.is_empty() || !seen_targets.insert(p_key.clone()) {
            continue;
        }
        let file = entry.path.rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or(&entry.path);
        let noisy = entry.kind == EntryKind::Executable && is_noise_binary(file);
        if q.is_empty() {
            // When query is empty, show apps + clean shortcuts first so the list stays tidy.
            if entry.kind != EntryKind::Shortcut {
                continue;
            }
            if !seen_names.insert((entry.name.to_ascii_lowercase(), entry.kind)) {
                continue;
            }
            let added = existing_targets.contains(&p_key);
            out.push(SearchHit { name: entry.name.clone(), sub: parent_display(&entry.path), target: entry.path.clone(), kind: entry.kind, score: 80, added });
            continue;
        }

        if entry.kind == EntryKind::Executable && app_names.contains(&alnum_folded(&entry.name)) {
            continue;
        }
        let Some(mut s) = smart_score(q, &entry.name, &entry.path, &entry.parent) else {
            continue;
        };
        if noisy {
            // Keep noise binaries hidden unless the user explicitly typed their exact/prefix name.
            let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
            if score(q, stem).is_none_or(|x| x < 700) {
                continue;
            }
            s -= 350;
        }
        if entry.kind == EntryKind::Shortcut {
            s += 20;
        }
        let added = existing_targets.contains(&p_key);
        out.push(SearchHit { name: entry.name.clone(), sub: parent_display(&entry.path), target: entry.path.clone(), kind: entry.kind, score: s, added });
    }

    if q.is_empty() {
        out.sort_by(|a, b| kind_rank(a.kind).cmp(&kind_rank(b.kind)).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
    } else {
        out.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| kind_rank(a.kind).cmp(&kind_rank(b.kind)))
                .then_with(|| a.name.len().cmp(&b.name.len()))
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
    }
    out.truncate(limit);
    out
}

/// Search fallback across all files (documents, folders, scripts, etc.).
pub fn search_files(query: &str, files: &[IndexedEntry], existing_targets: &HashSet<String>, limit: usize) -> Vec<SearchHit> {
    let q = query.trim();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<SearchHit> = Vec::new();
    for entry in files {
        let p_key = norm_key(&entry.path);
        if p_key.is_empty() || !seen.insert(p_key.clone()) {
            continue;
        }
        let s = if q.is_empty() { 100 } else { smart_score(q, &entry.name, &entry.path, &entry.parent).unwrap_or(50) };
        let added = existing_targets.contains(&p_key);
        out.push(SearchHit { name: entry.name.clone(), sub: parent_display(&entry.path), target: entry.path.clone(), kind: entry.kind, score: s, added });
    }
    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_games_and_what_is_used_but_no_loose_programs() {
        let apps = [
            ("steam://rungameid/292030", "The Witcher 3", ""),
            ("steam://rungameid/228980", "Steamworks Common Redistributables", ""),
            ("steam://rungameid/1493710", "Proton Experimental", ""),
            ("Riot.League", "League of Legends", r"C:\Riot Games\Riot Client\RiotClientServices.exe"),
            ("Riot.Client", "Riot Client", r"C:\Riot Games\Riot Client\RiotClientServices.exe"),
            ("Valve.Steam", "Steam", r"C:\Steam\steam.exe"),
            ("Brave", "Brave", r"C:\Brave\brave.exe"),
            ("Notepad", "Notepad", r"C:\Windows\notepad.exe"),
        ];
        let epic = IndexedEntry { game: true, name: "RocketLeague".into(), ..entry_from_path(r"D:\Epic\rocketleague\Binaries\Win64\RocketLeague.exe", EntryKind::Executable) };
        let exe = |p: &str| entry_from_path(p, EntryKind::Executable);
        let indexed = [
            epic,
            exe(r"D:\GOG Galaxy\Games\Stardew Valley\Stardew Valley.exe"),
            exe(r"D:\GOG Galaxy\Games\Stardew Valley\StardewModdingAPI.exe"),
            exe(r"D:\SteamLibrary\steamapps\common\The Witcher 3\bin\x64\witcher3.exe"),
            exe(r"C:\Riot Games\League of Legends\Game\League of Legends.exe"),
            exe(r"C:\Tools\random.exe"),
        ];
        let often: Vec<String> = ["Brave", r"D:\Epic\rocketleague\Binaries\Win64\RocketLeague.exe", r"C:\Mine\Paint Thing\paintthing.exe", "Valve.Steam"].map(String::from).into();
        let names = |v: &[SearchHit]| v.iter().map(|h| h.name.clone()).collect::<Vec<_>>();
        let s = suggest(&apps, &indexed, &often, &HashSet::new(), 10);
        assert_eq!(names(&s.games), ["RocketLeague", "League of Legends", "Stardew Valley", "The Witcher 3"]);
        assert_eq!(names(&s.often), ["Brave", "Paint Thing", "Steam"]);
        // What is in the folder is not offered again, also when it was added by its path.
        let there = HashSet::from(["steam://rungameid/292030".replace('/', "\\"), r"c:\brave\brave.exe".to_string()]);
        let s = suggest(&apps, &indexed, &often, &there, 2);
        assert_eq!((names(&s.games), names(&s.often)), (vec!["RocketLeague".to_string(), "League of Legends".into()], vec!["Paint Thing".to_string(), "Steam".into()]));
    }

    #[test]
    fn classifies_programs_and_shortcuts_only() {
        assert_eq!(program_kind(r"D:\Games\Hades\Hades.exe"), Some(EntryKind::Executable));
        assert_eq!(program_kind(r"C:\Users\Me\Desktop\Game.LNK"), Some(EntryKind::Shortcut));
        assert_eq!(program_kind(r"C:\Users\Me\Desktop\Steam.url"), Some(EntryKind::Shortcut));
        assert_eq!(program_kind(r"C:\Tools\launch.bat"), Some(EntryKind::Executable));
        assert_eq!(program_kind(r"C:\Tools\run.cmd"), Some(EntryKind::Executable));
        assert_eq!(program_kind(r"C:\Docs\notes.pdf"), None);
        assert_eq!(program_kind(r"C:\Docs\readme.txt"), None);
        assert_eq!(program_kind(r"C:\Docs\save.sav"), None);
    }

    #[test]
    fn skips_system_and_cache_dirs_and_noise_binaries() {
        assert!(should_skip_dir("node_modules", r"D:\Proj\node_modules"));
        assert!(should_skip_dir("_CommonRedist", r"D:\Games\Hades\_CommonRedist"));
        assert!(should_skip_dir("Windows", r"C:\Windows"));
        assert!(!should_skip_dir("Games", r"D:\Games"));
        assert!(!should_skip_dir("Elden Ring", r"D:\Games\Elden Ring"));

        assert!(is_noise_binary("unins000.exe"));
        assert!(is_noise_binary("UnityCrashHandler64.exe"));
        assert!(is_noise_binary("vc_redist.x64.exe"));
        assert!(is_noise_binary("CrashReportClient.exe"));
        assert!(is_noise_binary("EasyAntiCheat_EOS_Setup.exe"));
        assert!(!is_noise_binary("eldenring.exe"));
        assert!(!is_noise_binary("Hades.exe"));
        assert!(!is_noise_binary("Cyberpunk2077.exe"));
    }

    #[test]
    fn derives_clean_display_names_for_games_in_nested_folders() {
        assert_eq!(display_name(r"D:\Games\Elden Ring\Game\eldenring.exe", EntryKind::Executable), "Elden Ring");
        assert_eq!(display_name(r"D:\Games\Palworld\Pal\Binaries\Win64\Palworld-Win64-Shipping.exe", EntryKind::Executable), "Palworld");
        assert_eq!(display_name(r"D:\Games\Hollow Knight\bin\x64\Game.exe", EntryKind::Executable), "Hollow Knight");
        assert_eq!(display_name(r"C:\Users\Me\Desktop\Rocket League.lnk", EntryKind::Shortcut), "Rocket League");
    }

    #[test]
    fn finds_games_by_folder_name_camelcase_initials_and_typos() {
        let indexed = vec![
            entry_from_path(r"D:\Games\Elden Ring\Game\eldenring.exe", EntryKind::Executable),
            entry_from_path(r"D:\Games\Red Dead Redemption 2\RDR2.exe", EntryKind::Executable),
            entry_from_path(r"D:\Games\Hollow Knight\hollow_knight.exe", EntryKind::Executable),
            entry_from_path(r"D:\Games\Elden Ring\unins000.exe", EntryKind::Executable),
            entry_from_path(r"D:\Games\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe", EntryKind::Executable),
            entry_from_path(r"D:\Docs\elden_ring_guide.pdf", EntryKind::File),
        ];
        let apps = [("notepad", "Notepad", r"C:\Windows\notepad.exe")];
        let existing = HashSet::new();

        // Finds game inside custom folder, excludes PDF & uninstaller.
        let hits = search_programs("elden ring", &apps, &indexed, &[], &existing, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Elden Ring");
        assert_eq!(hits[0].kind, EntryKind::Executable);

        // Matches parent folder name when exe is abbreviated ("RDR2.exe").
        let rdr = search_programs("red dead", &apps, &indexed, &[], &existing, 10);
        assert_eq!(rdr.first().map(|h| h.target.as_str()), Some(r"D:\Games\Red Dead Redemption 2\RDR2.exe"));

        // Matches underscore/camelCase split and initials.
        let hk = search_programs("hollow knight", &apps, &indexed, &[], &existing, 10);
        assert_eq!(hk.first().map(|h| h.target.as_str()), Some(r"D:\Games\Hollow Knight\hollow_knight.exe"));

        // Typo tolerance ("cyberpnk").
        let cp = search_programs("cyberpnk", &apps, &indexed, &[], &existing, 10);
        assert_eq!(cp.first().map(|h| h.target.as_str()), Some(r"D:\Games\Cyberpunk 2077\bin\x64\Cyberpunk2077.exe"));

        // Deduplicates installed apps against raw exe paths.
        let apps_with_game = [("steam://rungameid/1245620", "ELDEN RING", r"D:\Games\Elden Ring\Game\eldenring.exe")];
        let deduped = search_programs("elden", &apps_with_game, &indexed, &[], &existing, 10);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].kind, EntryKind::App);
    }

    #[test]
    fn parses_epic_manifest_json() {
        let json = r#"{"DisplayName":"Rocket League","InstallLocation":"D:/Games/rocketleague","LaunchExecutable":"Binaries/Win64/RocketLeague.exe"}"#;
        assert_eq!(parse_epic_manifest(json), Some(("Rocket League".into(), r"D:\Games\rocketleague\Binaries\Win64\RocketLeague.exe".into())));
        assert_eq!(parse_epic_manifest("{}"), None);
    }

    #[test]
    fn all_files_mode_returns_non_executables() {
        let files = vec![entry_from_path(r"D:\Docs\elden_ring_guide.pdf", EntryKind::File), entry_from_path(r"D:\Notes\todo.txt", EntryKind::File)];
        let hits = search_files("elden", &files, &HashSet::new(), 10);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].target, r"D:\Docs\elden_ring_guide.pdf");
    }
}
