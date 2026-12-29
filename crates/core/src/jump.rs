//! Reading Windows Jump List (`CustomDestinations`) files and mapping app ids to their hashed names.
//! Smoove only ever reads these files; it never writes them.

/// At most this many tasks are shown in an app's right-click menu.
pub const MAX_TASKS: usize = 6;
/// At most this many recent files are shown in an app's right-click menu.
pub const MAX_FILES: usize = 8;
/// At most this many items per custom Jump List category (e.g. Most visited, Recently closed).
pub const MAX_CATEGORY_ITEMS: usize = 5;
/// At most this many items total across all custom Jump List categories.
pub const MAX_CUSTOM_TOTAL: usize = 8;

/// `CLSID_ShellLink` (`{00021401-0000-0000-C000-000000000046}`) in binary little-endian form.
const SHELL_LINK_CLSID: [u8; 16] = [0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46];

/// End-of-category marker (`0xBABFFBAB` little-endian).
const FOOTER: u32 = 0xBABF_FBAB;

/// Windows Shell CRC-64 over the uppercased UTF-16LE bytes of an app id.
/// Polynomial `0x92C64265D32139A4` (bit-reversed), init `0xFFFFFFFFFFFFFFFF`, no final XOR.
pub fn app_id_hash(id: &str) -> u64 {
    const POLY: u64 = 0x92C6_4265_D321_39A4;
    let mut crc = u64::MAX;
    for unit in id.to_uppercase().encode_utf16() {
        for byte in unit.to_le_bytes() {
            crc ^= byte as u64;
            for _ in 0..8 {
                crc = if (crc & 1) != 0 { (crc >> 1) ^ POLY } else { crc >> 1 };
            }
        }
    }
    crc
}

/// Filename inside `%APPDATA%\Microsoft\Windows\Recent\CustomDestinations`.
/// Windows formats the 64-bit hash with lowercase hex and **no** leading zero padding (`%I64x`).
pub fn custom_destinations_name(id: &str) -> String {
    format!("{:x}.customDestinations-ms", app_id_hash(id))
}

/// Candidate filenames for `id`: Windows' unpadded hex first, plus 16-char zero-padded fallback if different.
pub fn custom_destinations_names(id: &str) -> Vec<String> {
    let h = app_id_hash(id);
    let unpadded = format!("{h:x}.customDestinations-ms");
    let padded = format!("{h:016x}.customDestinations-ms");
    if unpadded == padded {
        vec![unpadded]
    } else {
        vec![unpadded, padded]
    }
}

/// Replace a known folder prefix (e.g. `C:\Program Files`) with its `{GUID}` form used by Windows Jump Lists.
/// `known` should list longer prefixes first (e.g. `C:\Windows\System32` before `C:\Windows`).
pub fn normalize_path_id(path: &str, known: &[(&str, &str)]) -> Option<String> {
    let norm = path.replace('/', "\\");
    let lower = norm.to_lowercase();
    for &(prefix, guid) in known {
        if prefix.is_empty() {
            continue;
        }
        let p = prefix.replace('/', "\\");
        let p = p.trim_end_matches('\\');
        let p_lower = p.to_lowercase();
        if let Some(rest) = lower.strip_prefix(&p_lower) {
            if rest.starts_with('\\') {
                return Some(format!("{guid}{}", &norm[p.len()..]));
            }
        }
    }
    None
}

/// One custom Jump List category (e.g. *Most visited*, *Recently closed*, *Pinned*).
#[derive(Debug, PartialEq, Eq)]
pub struct CustomCategory<'a> {
    pub title: String,
    pub links: Vec<&'a [u8]>,
}

/// All parsed sections of a version-2 `.customDestinations-ms` file.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ParsedDestinations<'a> {
    pub tasks: Vec<&'a [u8]>,
    pub categories: Vec<CustomCategory<'a>>,
}

/// Extract raw `IShellLink` binary streams from the Tasks category of a version-2 `.customDestinations-ms` file.
/// Anything unknown, truncated, or malformed is skipped safely without panicking.
/// Returns at most `MAX_TASKS` slices.
pub fn parse_custom_destinations(data: &[u8]) -> Vec<&[u8]> {
    parse_custom_destinations_full(data).tasks
}

/// Extract both custom categories (e.g. *Most visited*, *Recently closed*) and Tasks from a version-2
/// `.customDestinations-ms` file. Anything unknown, truncated, or malformed is skipped safely without panicking.
pub fn parse_custom_destinations_full(data: &[u8]) -> ParsedDestinations<'_> {
    let mut out = ParsedDestinations::default();
    let Some(version) = read_u32(data, 0) else { return out };
    if version != 2 {
        return out;
    }
    let Some(categories) = read_u32(data, 4) else { return out };
    // Header is 12 bytes: version (u32), category_count (u32), reserved (u32).
    if data.len() < 12 {
        return out;
    }
    let mut pos = 12usize;
    let max_cats = categories.min(64);
    let mut custom_total = 0usize;
    for _ in 0..max_cats {
        let Some(cat_type) = read_u32(data, pos) else { break };
        pos += 4;
        match cat_type {
            // Custom category: u16 char count, UTF-16LE title, u32 item count, items, footer.
            0 => {
                let Some(chars) = read_u16(data, pos) else { break };
                pos += 2;
                let Some(next) = pos.checked_add((chars as usize).saturating_mul(2)) else { break };
                if next > data.len() {
                    break;
                }
                let units: Vec<u16> = data[pos..next].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
                let title = String::from_utf16_lossy(&units).trim_end_matches('\0').trim().to_string();
                pos = next;
                let Some(count) = read_u32(data, pos) else { break };
                pos += 4;
                let room = MAX_CUSTOM_TOTAL.saturating_sub(custom_total).min(MAX_CATEGORY_ITEMS);
                let mut links = Vec::new();
                let Some(after) = skip_links(data, pos, count, (room > 0).then_some((&mut links, room))) else { break };
                pos = after;
                if read_u32(data, pos) != Some(FOOTER) {
                    break;
                }
                pos += 4;
                if !links.is_empty() && !title.is_empty() {
                    custom_total += links.len();
                    out.categories.push(CustomCategory { title, links });
                }
            }
            // Known category (1 = Frequent, 2 = Recent): u32 known_id, footer.
            1 => {
                if read_u32(data, pos).is_none() {
                    break;
                }
                pos += 4;
                if read_u32(data, pos) != Some(FOOTER) {
                    break;
                }
                pos += 4;
            }
            // Tasks category: u32 item count, items, footer.
            2 => {
                let Some(count) = read_u32(data, pos) else { break };
                pos += 4;
                let room = MAX_TASKS.saturating_sub(out.tasks.len());
                let Some(after) = skip_links(data, pos, count, (room > 0).then_some((&mut out.tasks, room))) else { break };
                pos = after;
                if read_u32(data, pos) != Some(FOOTER) {
                    break;
                }
                pos += 4;
            }
            _ => break,
        }
    }
    out.tasks.truncate(MAX_TASKS);
    out
}

fn skip_links<'a>(data: &'a [u8], mut pos: usize, count: u32, mut collect: Option<(&mut Vec<&'a [u8]>, usize)>) -> Option<usize> {
    let n = count.min(256);
    for _ in 0..n {
        if data.get(pos..pos + 16)? != SHELL_LINK_CLSID {
            return None;
        }
        pos += 16;
        let len = shell_link_len(data.get(pos..)?)?;
        if let Some((out, max)) = collect.as_mut() {
            if out.len() < *max {
                out.push(&data[pos..pos + len]);
            }
        }
        pos += len;
    }
    Some(pos)
}

/// Measure one MS-SHLLINK binary stream starting at `buf[0]`. Returns its exact byte length if valid.
fn shell_link_len(buf: &[u8]) -> Option<usize> {
    // ShellLinkHeader is 76 bytes (0x4C).
    if buf.len() < 76 {
        return None;
    }
    if read_u32(buf, 0)? != 0x4C || buf.get(4..20)? != SHELL_LINK_CLSID {
        return None;
    }
    let flags = read_u32(buf, 20)?;
    let mut pos = 76usize;

    // HasLinkTargetIDList (0x01)
    if (flags & 0x01) != 0 {
        let size = read_u16(buf, pos)? as usize;
        pos = pos.checked_add(2)?.checked_add(size)?;
        if pos > buf.len() {
            return None;
        }
    }
    // HasLinkInfo (0x02)
    if (flags & 0x02) != 0 {
        let size = read_u32(buf, pos)? as usize;
        if size < 4 {
            return None;
        }
        pos = pos.checked_add(size)?;
        if pos > buf.len() {
            return None;
        }
    }
    // StringData: Name (0x04), RelativePath (0x08), WorkingDir (0x10), Arguments (0x20), IconLocation (0x40)
    let unit = if (flags & 0x80) != 0 { 2usize } else { 1usize };
    for bit in [0x04u32, 0x08, 0x10, 0x20, 0x40] {
        if (flags & bit) != 0 {
            let chars = read_u16(buf, pos)? as usize;
            let bytes = chars.checked_mul(unit)?;
            pos = pos.checked_add(2)?.checked_add(bytes)?;
            if pos > buf.len() {
                return None;
            }
        }
    }
    // ExtraData blocks, terminated by a u32 < 4 (usually 0).
    for _ in 0..256 {
        let block = read_u32(buf, pos)? as usize;
        if block < 4 {
            return pos.checked_add(4);
        }
        pos = pos.checked_add(block)?;
        if pos > buf.len() {
            return None;
        }
    }
    None
}

fn read_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn read_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Normalize a Windows path for case-insensitive comparison.
fn path_key(path: &str) -> String {
    path.trim().replace('/', "\\").to_ascii_lowercase()
}

/// Display name of a file path (its filename or folder name).
pub fn file_label(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    if base.is_empty() {
        path.to_string()
    } else {
        base.to_string()
    }
}

/// Whether `path` is currently pinned (case-insensitive Windows path match).
pub fn is_pinned(pins: &[String], path: &str) -> bool {
    let key = path_key(path);
    pins.iter().any(|p| path_key(p) == key)
}

/// Merge pinned recent files (first) with live recent files, skipping hidden ones and deduplicating.
/// Returns `(display_name, path, pinned)` up to `max` entries.
pub fn merge_recent(recent: &[(String, String)], pins: &[String], hidden: &[String], max: usize) -> Vec<(String, String, bool)> {
    let hidden_keys: Vec<String> = hidden.iter().map(|p| path_key(p)).collect();
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<(String, String, bool)> = Vec::new();

    for pin in pins {
        if out.len() >= max {
            break;
        }
        let key = path_key(pin);
        if key.is_empty() || hidden_keys.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key.clone());
        let name = recent.iter().find(|(_, p)| path_key(p) == key).map(|(n, _)| n.clone()).unwrap_or_else(|| file_label(pin));
        out.push((name, pin.clone(), true));
    }

    for (name, path) in recent {
        if out.len() >= max {
            break;
        }
        let key = path_key(path);
        if key.is_empty() || hidden_keys.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push((name.clone(), path.clone(), false));
    }

    out
}

/// Toggle whether a recent file path is pinned. Pinning removes it from `hidden`. Returns new pinned state.
pub fn toggle_pin(pins: &mut Vec<String>, hidden: &mut Vec<String>, path: &str) -> bool {
    let key = path_key(path);
    if key.is_empty() {
        return false;
    }
    if let Some(pos) = pins.iter().position(|p| path_key(p) == key) {
        pins.remove(pos);
        false
    } else {
        hidden.retain(|p| path_key(p) != key);
        pins.push(path.to_string());
        true
    }
}

/// Hide a recent file path from the list (and unpin it if pinned). Caps `hidden` at 200 entries.
pub fn hide_recent(pins: &mut Vec<String>, hidden: &mut Vec<String>, path: &str) {
    let key = path_key(path);
    if key.is_empty() {
        return;
    }
    pins.retain(|p| path_key(p) != key);
    if !hidden.iter().any(|p| path_key(p) == key) {
        hidden.push(path.to_string());
        if hidden.len() > 200 {
            let excess = hidden.len() - 200;
            hidden.drain(0..excess);
        }
    }
}

/// Hide all recent files in `recent` and clear any pinned recent files.
pub fn hide_all_recent(pins: &mut Vec<String>, hidden: &mut Vec<String>, recent: &[(String, String)]) {
    pins.clear();
    for (_, path) in recent {
        hide_recent(pins, hidden, path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_link(with_args: bool) -> Vec<u8> {
        let mut b = vec![0u8; 76];
        b[0..4].copy_from_slice(&0x4Cu32.to_le_bytes());
        b[4..20].copy_from_slice(&SHELL_LINK_CLSID);
        let flags: u32 = if with_args { 0x20 | 0x80 } else { 0x80 };
        b[20..24].copy_from_slice(&flags.to_le_bytes());
        if with_args {
            // Arguments string: 3 UTF-16 chars ("--x")
            b.extend_from_slice(&3u16.to_le_bytes());
            for u in "--x".encode_utf16() {
                b.extend_from_slice(&u.to_le_bytes());
            }
        }
        // Terminal ExtraData block
        b.extend_from_slice(&0u32.to_le_bytes());
        b
    }

    fn fake_custom_dest(tasks: usize) -> Vec<u8> {
        let mut b = Vec::new();
        // Version 2, 2 categories (Known + Tasks), reserved 0
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        // Category 1: Known (Recent = 2)
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&FOOTER.to_le_bytes());
        // Category 2: Tasks
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&(tasks as u32).to_le_bytes());
        for i in 0..tasks {
            b.extend_from_slice(&SHELL_LINK_CLSID);
            b.extend_from_slice(&fake_link(i % 2 == 0));
        }
        b.extend_from_slice(&FOOTER.to_le_bytes());
        b
    }

    #[test]
    fn known_app_id_hashes_match_windows() {
        assert_eq!(custom_destinations_name("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a.customDestinations-ms");
        assert_eq!(custom_destinations_name("Chrome"), "5d696d521de238c3.customDestinations-ms");
        assert_eq!(custom_destinations_name("MSEdge"), "ccba5a5986c77e43.customDestinations-ms");
        assert_eq!(custom_destinations_name("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"), "16f2f0042ddbe0e8.customDestinations-ms");
    }

    #[test]
    fn normalize_path_uses_known_guid() {
        let known = [(r"C:\Windows\System32", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"), (r"C:\Windows", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}")];
        assert_eq!(normalize_path_id(r"c:\windows\system32\notepad.exe", &known).as_deref(), Some(r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\notepad.exe"));
        assert_eq!(normalize_path_id(r"C:\Windows\explorer.exe", &known).as_deref(), Some(r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\explorer.exe"));
        assert_eq!(normalize_path_id(r"D:\Other\app.exe", &known), None);
    }

    #[test]
    fn good_file_and_cap_at_six() {
        let good = fake_custom_dest(4);
        assert_eq!(parse_custom_destinations(&good).len(), 4);

        let many = fake_custom_dest(12);
        assert_eq!(parse_custom_destinations(&many).len(), MAX_TASKS);
    }

    #[test]
    fn truncated_at_every_byte_never_panics() {
        let good = fake_custom_dest(3);
        for len in 0..=good.len() {
            let found = parse_custom_destinations(&good[..len]);
            assert!(found.len() <= MAX_TASKS);
        }
    }

    #[test]
    fn wrong_version_and_random_bytes() {
        let mut wrong = fake_custom_dest(2);
        wrong[0] = 1;
        assert!(parse_custom_destinations(&wrong).is_empty());
        wrong[0] = 3;
        assert!(parse_custom_destinations(&wrong).is_empty());

        // Deterministic pseudo-random fuzzing.
        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        for size in [0, 1, 11, 12, 32, 128, 1024] {
            let mut buf = vec![0u8; size];
            for b in &mut buf {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                *b = (seed >> 33) as u8;
            }
            assert!(parse_custom_destinations(&buf).len() <= MAX_TASKS);
        }
    }

    #[test]
    fn merge_pin_and_hide_recent_files() {
        let recent = vec![("notes.txt".into(), r"C:\Docs\notes.txt".into()), ("shot.png".into(), r"C:\Pics\shot.png".into()), ("budget.xlsx".into(), r"C:\Docs\budget.xlsx".into())];
        let mut pins = vec![];
        let mut hidden = vec![];

        // Pinning puts budget.xlsx first and deduplicates case-insensitively.
        assert!(toggle_pin(&mut pins, &mut hidden, r"c:\docs\BUDGET.XLSX"));
        assert!(is_pinned(&pins, r"C:\Docs\budget.xlsx"));
        let merged = merge_recent(&recent, &pins, &hidden, 6);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0], ("budget.xlsx".into(), r"c:\docs\BUDGET.XLSX".into(), true));
        assert_eq!(merged[1].0, "notes.txt");
        assert!(!merged[1].2);

        // Hiding removes shot.png from the list, and hiding a pinned item also unpins it.
        hide_recent(&mut pins, &mut hidden, r"C:\Pics\shot.png");
        let merged = merge_recent(&recent, &pins, &hidden, 6);
        assert_eq!(merged.len(), 2);
        assert!(!merged.iter().any(|(_, p, _)| p.contains("shot.png")));

        hide_recent(&mut pins, &mut hidden, r"C:\Docs\budget.xlsx");
        assert!(!is_pinned(&pins, r"C:\Docs\budget.xlsx"));
        let merged = merge_recent(&recent, &pins, &hidden, 6);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].0, "notes.txt");

        // Re-pinning a previously hidden file un-hides it.
        assert!(toggle_pin(&mut pins, &mut hidden, r"C:\Docs\budget.xlsx"));
        let merged = merge_recent(&recent, &pins, &hidden, 6);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].0, "budget.xlsx");
        assert!(merged[0].2);

        // Unpinning removes it from pins.
        assert!(!toggle_pin(&mut pins, &mut hidden, r"C:\Docs\budget.xlsx"));
        assert!(pins.is_empty());

        // Respects max limit.
        assert_eq!(merge_recent(&recent, &pins, &[], 2).len(), 2);

        // Clearing everything hides all current recent files and clears pinned ones too.
        assert!(toggle_pin(&mut pins, &mut hidden, r"C:\Docs\only-pinned.txt"));
        hide_all_recent(&mut pins, &mut hidden, &recent);
        assert!(pins.is_empty());
        assert!(merge_recent(&recent, &pins, &hidden, 6).is_empty());
        // A brand-new recent file opened later still appears.
        let later = vec![("new.txt".into(), r"C:\Docs\new.txt".into()), ("notes.txt".into(), r"C:\Docs\notes.txt".into())];
        let merged = merge_recent(&later, &pins, &hidden, 6);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].0, "new.txt");
    }

    #[test]
    fn unpadded_hash_matches_brave_and_parses_custom_categories() {
        assert_eq!(custom_destinations_name("Brave"), "407962ce3d4220f.customDestinations-ms");
        assert_eq!(custom_destinations_names("Brave"), ["407962ce3d4220f.customDestinations-ms", "0407962ce3d4220f.customDestinations-ms"]);
        assert_eq!(custom_destinations_name("Chrome"), "5d696d521de238c3.customDestinations-ms");
        assert_eq!(custom_destinations_names("Chrome"), ["5d696d521de238c3.customDestinations-ms"]);

        // Build a synthetic v2 file with 1 custom category ("Most visited", 2 items) + 1 Tasks category (2 items).
        let mut b = Vec::new();
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        // Category 0: Custom
        b.extend_from_slice(&0u32.to_le_bytes());
        let title: Vec<u16> = "Most visited".encode_utf16().collect();
        b.extend_from_slice(&(title.len() as u16).to_le_bytes());
        for u in title {
            b.extend_from_slice(&u.to_le_bytes());
        }
        b.extend_from_slice(&2u32.to_le_bytes());
        for _ in 0..2 {
            b.extend_from_slice(&SHELL_LINK_CLSID);
            b.extend_from_slice(&fake_link(true));
        }
        b.extend_from_slice(&FOOTER.to_le_bytes());
        // Category 2: Tasks
        b.extend_from_slice(&2u32.to_le_bytes());
        b.extend_from_slice(&2u32.to_le_bytes());
        for _ in 0..2 {
            b.extend_from_slice(&SHELL_LINK_CLSID);
            b.extend_from_slice(&fake_link(false));
        }
        b.extend_from_slice(&FOOTER.to_le_bytes());

        let parsed = parse_custom_destinations_full(&b);
        assert_eq!(parsed.categories.len(), 1);
        assert_eq!(parsed.categories[0].title, "Most visited");
        assert_eq!(parsed.categories[0].links.len(), 2);
        assert_eq!(parsed.tasks.len(), 2);

        // Truncating at every byte never panics.
        for len in 0..=b.len() {
            let p = parse_custom_destinations_full(&b[..len]);
            assert!(p.tasks.len() <= MAX_TASKS);
        }
    }
}
