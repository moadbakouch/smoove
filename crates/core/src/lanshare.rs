//! Native LAN File Sharing ("Beam" — LocalSend v2 Protocol) + Offline Store QR + Direct `scrcpy`.
//!
//! Attribution: Compatible with LocalSend (Apache 2.0).
use serde::{Deserialize, Serialize};

pub const LOCALSEND_ATTRIBUTION: &str = "Compatible with LocalSend (Apache 2.0)";
pub const DEFAULT_PORT: u16 = 53317;
pub const DEFAULT_MULTICAST_ADDR: &str = "224.0.0.167";
pub const PROTOCOL_VERSION: &str = "2.0";

/// Official LocalSend mobile download URLs for offline QR rendering.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreLink {
    Ios,
    Android,
    All,
}

impl StoreLink {
    pub fn url(self) -> &'static str {
        match self {
            Self::Ios => "https://apps.apple.com/app/localsend/id1661733229",
            Self::Android => "https://play.google.com/store/apps/details?id=org.localsend.localsend_app",
            Self::All => "https://localsend.org/download",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ios => "iOS (App Store)",
            Self::Android => "Android (Google Play)",
            Self::All => "All platforms",
        }
    }
}

/// Where live SmooveDrop transfer progress is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SmooveDropProgress {
    #[default]
    Pill,
    Notifications,
    Both,
    Off,
}

impl SmooveDropProgress {
    pub fn show_in_pill(self) -> bool {
        matches!(self, Self::Pill | Self::Both)
    }

    pub fn show_in_notifications(self) -> bool {
        matches!(self, Self::Notifications | Self::Both)
    }
}

/// Full LocalSend v2 configuration parity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanShareCfg {
    pub enabled: bool,
    pub alias: String,
    pub device_model: String,
    pub device_type: String,
    pub fingerprint: String,
    pub port: u16,
    pub multicast_addr: String,
    pub https: bool,
    pub legacy_subnet_scan: bool,
    pub save_dir: String,
    pub auto_accept: bool,
    pub pin: String,
    pub pause_in_games: bool,
    pub progress: SmooveDropProgress,
}

impl Default for LanShareCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            alias: "Smoove PC".into(),
            device_model: "Windows".into(),
            device_type: "desktop".into(),
            fingerprint: String::new(),
            port: DEFAULT_PORT,
            multicast_addr: DEFAULT_MULTICAST_ADDR.into(),
            https: true,
            legacy_subnet_scan: false,
            save_dir: String::new(),
            auto_accept: false,
            pin: String::new(),
            pause_in_games: true,
            progress: SmooveDropProgress::Pill,
        }
    }
}

/// LocalSend v2 UDP multicast announcement packet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub alias: String,
    pub version: String,
    pub device_model: String,
    pub device_type: String,
    pub fingerprint: String,
    pub port: u16,
    pub protocol: String,
    pub download: bool,
    pub announce: bool,
}

impl Announcement {
    pub fn from_cfg(cfg: &LanShareCfg, announce: bool) -> Self {
        Self {
            alias: if cfg.alias.trim().is_empty() { "Smoove PC".into() } else { cfg.alias.clone() },
            version: PROTOCOL_VERSION.into(),
            device_model: cfg.device_model.clone(),
            device_type: cfg.device_type.clone(),
            fingerprint: if cfg.fingerprint.is_empty() { "smoove-local".into() } else { cfg.fingerprint.clone() },
            port: cfg.port,
            protocol: if cfg.https { "https".into() } else { "http".into() },
            download: false,
            announce,
        }
    }
}

/// A discovered peer on the local network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub alias: String,
    pub device_model: String,
    pub device_type: String,
    pub fingerprint: String,
    pub ip: String,
    pub port: u16,
    pub https: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferDirection {
    Send,
    Receive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub mime: String,
    pub preview: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferStatus {
    PendingAccept,
    Active,
    Done,
    Rejected,
    Cancelled,
    Error(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct LanTransfer {
    pub session_id: String,
    pub direction: TransferDirection,
    pub peer_alias: String,
    pub peer_model: String,
    pub files: Vec<TransferFile>,
    pub current_file: String,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub speed_bps: f64,
    pub status: TransferStatus,
    pub saved_dir: String,
}

impl LanTransfer {
    pub fn fraction(&self) -> f32 {
        if self.bytes_total == 0 {
            if matches!(self.status, TransferStatus::Done) {
                1.0
            } else {
                0.0
            }
        } else {
            (self.bytes_done as f64 / self.bytes_total as f64).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingOffer {
    pub session_id: String,
    pub sender_alias: String,
    pub sender_model: String,
    pub files: Vec<TransferFile>,
    pub total_bytes: u64,
}

/// Sanitize a filename received from a LAN peer so path traversal or invalid Windows characters are impossible.
pub fn sanitize_filename(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or(raw).trim();
    let mut clean: String = leaf.chars().filter(|c| !c.is_control() && !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')).collect();
    clean = clean.trim_matches(['.', ' ']).to_string();
    if clean.is_empty() || clean == "." || clean == ".." {
        "received_file".into()
    } else {
        clean
    }
}

/// Extract and percent-decode a query parameter from a URL query string (`a=1&b=hello%20world`).
pub fn parse_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Direct `scrcpy` Android screen-mirroring launch options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScrcpyPreset {
    pub max_size: u16,
    pub bitrate_mbps: u8,
    pub max_fps: u8,
    pub audio: bool,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    pub always_on_top: bool,
}

impl Default for ScrcpyPreset {
    fn default() -> Self {
        Self { max_size: 1600, bitrate_mbps: 12, max_fps: 60, audio: true, turn_screen_off: false, stay_awake: true, always_on_top: false }
    }
}

/// Official Genymobile/scrcpy keyboard shortcut entry (`MOD` = Left Alt or Left Super).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrcpyShortcut {
    pub keys: &'static str,
    pub label: &'static str,
    pub category: &'static str,
}

pub const SCRCPY_SHORTCUTS: &[ScrcpyShortcut] = &[
    ScrcpyShortcut { keys: "Alt + H", label: "Home", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + B", label: "Back (or Right-click)", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + S", label: "App Switcher (Recents)", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + M", label: "Menu", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + N", label: "Expand notifications", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + N ×2", label: "Quick Settings panel", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + Shift + N", label: "Collapse panels", category: "Navigation" },
    ScrcpyShortcut { keys: "Alt + P", label: "Power (wake / lock)", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + O", label: "Turn phone screen off", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + Shift + O", label: "Turn phone screen on", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + R", label: "Rotate device screen", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + F", label: "Toggle fullscreen", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + G", label: "Resize window to 1:1", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + W", label: "Remove black borders", category: "Display & Power" },
    ScrcpyShortcut { keys: "Alt + ↑ / ↓", label: "Volume up / down", category: "Audio & Clipboard" },
    ScrcpyShortcut { keys: "Alt + C / X", label: "Copy / Cut to PC", category: "Audio & Clipboard" },
    ScrcpyShortcut { keys: "Alt + V", label: "Paste PC clipboard", category: "Audio & Clipboard" },
    ScrcpyShortcut { keys: "Alt + Shift + V", label: "Type clipboard text", category: "Audio & Clipboard" },
    ScrcpyShortcut { keys: "Drag file", label: "Push to /sdcard/Download", category: "Files & APKs" },
    ScrcpyShortcut { keys: "Drag .apk", label: "Install APK on phone", category: "Files & APKs" },
];

/// Build CLI arguments for `scrcpy`.
pub fn scrcpy_args(serial: Option<&str>, p: &ScrcpyPreset) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(s) = serial.filter(|s| !s.trim().is_empty()) {
        args.push("-s".into());
        args.push(s.trim().into());
    }
    if p.max_size > 0 {
        args.push("--max-size".into());
        args.push(p.max_size.to_string());
    }
    if p.bitrate_mbps > 0 {
        args.push("--video-bit-rate".into());
        args.push(format!("{}M", p.bitrate_mbps));
    }
    if p.max_fps > 0 {
        args.push("--max-fps".into());
        args.push(p.max_fps.to_string());
    }
    if !p.audio {
        args.push("--no-audio".into());
    }
    if p.turn_screen_off {
        args.push("-S".into());
    }
    if p.stay_awake {
        args.push("-w".into());
    }
    if p.always_on_top {
        args.push("--always-on-top".into());
    }
    args
}

/// Minimal offline QR matrix (Version 4-L, 33×33, up to 78 bytes) for rendering mobile store links with zero network calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
}

/// Encode an ASCII/UTF-8 URL (up to 78 bytes) into a standard QR Version 4-L (33×33) matrix.
pub fn encode_qr_v4_l(text: &str) -> Option<QrMatrix> {
    let bytes = text.as_bytes();
    if bytes.len() > 78 {
        return None;
    }
    // 1. Data codewords: 80 bytes for Version 4-L (100 total = 80 data + 20 EC).
    let mut bits = Vec::with_capacity(80 * 8);
    push_bits(&mut bits, 0b0100, 4); // Byte mode
    push_bits(&mut bits, bytes.len() as u32, 8);
    for &b in bytes {
        push_bits(&mut bits, b as u32, 8);
    }
    let cap = 80 * 8;
    let term = (cap - bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data = Vec::with_capacity(80);
    for chunk in bits.chunks(8) {
        let mut b = 0u8;
        for &bit in chunk {
            b = (b << 1) | u8::from(bit);
        }
        data.push(b);
    }
    let pad = [0xECu8, 0x11u8];
    let mut pi = 0;
    while data.len() < 80 {
        data.push(pad[pi & 1]);
        pi += 1;
    }
    // 2. Reed-Solomon 20 EC codewords over GF(256) poly 0x11D.
    let ec = rs_encode(&data, 20);
    let mut codewords = data;
    codewords.extend_from_slice(&ec);

    // 3. Place function patterns on 33x33 grid.
    const N: usize = 33;
    let mut grid = vec![false; N * N];
    let mut func = vec![false; N * N];
    place_finder(&mut grid, &mut func, N, 0, 0);
    place_finder(&mut grid, &mut func, N, N - 7, 0);
    place_finder(&mut grid, &mut func, N, 0, N - 7);
    place_alignment(&mut grid, &mut func, N, 26, 26);
    for i in 8..(N - 8) {
        set_func(&mut grid, &mut func, N, i, 6, i % 2 == 0);
        set_func(&mut grid, &mut func, N, 6, i, i % 2 == 0);
    }
    // Dark module
    set_func(&mut grid, &mut func, N, 8, N - 8, true);
    // Reserve format info areas (filled after data).
    for i in 0..9 {
        if i != 6 {
            func[8 * N + i] = true;
            func[i * N + 8] = true;
        }
    }
    for i in 0..8 {
        func[8 * N + (N - 1 - i)] = true;
        func[(N - 1 - i) * N + 8] = true;
    }

    // 4. Zigzag data placement with mask 0 ((x + y) % 2 == 0).
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut col = N as isize - 1;
    let mut upward = true;
    while col > 0 {
        if col == 6 {
            col -= 1;
        }
        for step in 0..N {
            let y = if upward { N - 1 - step } else { step };
            for dx in 0..2 {
                let x = (col - dx) as usize;
                if !func[y * N + x] {
                    let bit = if bit_idx < total_bits { ((codewords[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0 } else { false };
                    bit_idx += 1;
                    let mask = (x + y).is_multiple_of(2);
                    grid[y * N + x] = bit ^ mask;
                }
            }
        }
        col -= 2;
        upward = !upward;
    }

    // 5. Format info for EC Level L (01) + Mask 0 (000) -> 15-bit BCH(15,5) ^ 0x5412 = 0x77C4.
    let fmt: u16 = 0x77C4;
    for i in 0..15 {
        let bit = ((fmt >> i) & 1) != 0;
        // Top-left horizontal + vertical
        let (x1, y1) = match i {
            0..=5 => (8, i),
            6 => (8, 7),
            7 => (8, 8),
            8 => (7, 8),
            _ => (14 - i, 8),
        };
        grid[y1 * N + x1] = bit;
        // Bottom-left vertical + top-right horizontal
        let (x2, y2) = if i < 8 { (N - 1 - i, 8) } else { (8, N - 15 + i) };
        grid[y2 * N + x2] = bit;
    }

    Some(QrMatrix { size: N, modules: grid })
}

fn push_bits(out: &mut Vec<bool>, val: u32, len: usize) {
    for i in (0..len).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn set_func(grid: &mut [bool], func: &mut [bool], n: usize, x: usize, y: usize, dark: bool) {
    grid[y * n + x] = dark;
    func[y * n + x] = true;
}

fn place_finder(grid: &mut [bool], func: &mut [bool], n: usize, ox: usize, oy: usize) {
    for dy in -1..=7isize {
        for dx in -1..=7isize {
            let x = ox as isize + dx;
            let y = oy as isize + dy;
            if x >= 0 && y >= 0 && (x as usize) < n && (y as usize) < n {
                let inside = (0..=6).contains(&dx) && (0..=6).contains(&dy);
                let border = dx == 0 || dx == 6 || dy == 0 || dy == 6;
                let center = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                set_func(grid, func, n, x as usize, y as usize, inside && (border || center));
            }
        }
    }
}

fn place_alignment(grid: &mut [bool], func: &mut [bool], n: usize, cx: usize, cy: usize) {
    for dy in -2..=2isize {
        for dx in -2..=2isize {
            let x = (cx as isize + dx) as usize;
            let y = (cy as isize + dy) as usize;
            let dark = dx.abs() == 2 || dy.abs() == 2 || (dx == 0 && dy == 0);
            set_func(grid, func, n, x, y, dark);
        }
    }
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    p
}

fn rs_encode(data: &[u8], ec_len: usize) -> Vec<u8> {
    let mut gen = vec![1u8];
    let mut root = 1u8;
    for _ in 0..ec_len {
        let mut next = vec![0u8; gen.len() + 1];
        for (i, &c) in gen.iter().enumerate() {
            next[i] ^= c;
            next[i + 1] ^= gf_mul(c, root);
        }
        gen = next;
        root = gf_mul(root, 2);
    }
    let mut rem = vec![0u8; ec_len];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[ec_len - 1] = 0;
        for i in 0..ec_len {
            rem[i] ^= gf_mul(gen[i + 1], factor);
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcement_and_store_links_match_localsend_v2() {
        let cfg = LanShareCfg { enabled: true, alias: "Moad PC".into(), ..LanShareCfg::default() };
        let ann = Announcement::from_cfg(&cfg, true);
        assert_eq!(ann.version, "2.0");
        assert_eq!(ann.port, 53317);
        assert_eq!(ann.protocol, "https");
        assert_eq!(cfg.progress, SmooveDropProgress::Pill);
        assert!(cfg.progress.show_in_pill() && !cfg.progress.show_in_notifications());
        assert_eq!(sanitize_filename("../../evil/..\\photo:1?.jpg"), "photo1.jpg");
        assert_eq!(sanitize_filename(".."), "received_file");
        assert_eq!(parse_query_param("sessionId=abc&fileId=f%201&token=t+2", "fileId").as_deref(), Some("f 1"));
        assert_eq!(parse_query_param("sessionId=abc&token=t+2", "token").as_deref(), Some("t 2"));
        assert!(StoreLink::Ios.url().contains("id1661733229"));
        assert!(StoreLink::Android.url().contains("org.localsend.localsend_app"));
        assert!(StoreLink::All.url().contains("localsend.org/download"));
    }

    #[test]
    fn encodes_all_mobile_store_urls_offline_to_33x33_qr() {
        for link in [StoreLink::Ios, StoreLink::Android, StoreLink::All] {
            let qr = encode_qr_v4_l(link.url()).expect("URL fits in QR Version 4-L");
            assert_eq!(qr.size, 33);
            assert_eq!(qr.modules.len(), 33 * 33);
            // Top-left finder corners are dark
            assert!(qr.get(0, 0));
            assert!(qr.get(6, 6));
            assert!(qr.get(3, 3));
        }
    }

    #[test]
    fn builds_scrcpy_args_cleanly() {
        let args = scrcpy_args(Some("R58M1234"), &ScrcpyPreset { max_size: 1440, bitrate_mbps: 16, max_fps: 90, audio: false, turn_screen_off: true, stay_awake: true, always_on_top: true });
        assert!(args.contains(&"-s".to_string()));
        assert!(args.contains(&"R58M1234".to_string()));
        assert!(args.contains(&"--max-fps".to_string()));
        assert!(args.contains(&"90".to_string()));
        assert!(args.contains(&"--no-audio".to_string()));
        assert!(args.contains(&"-S".to_string()));
        assert!(args.contains(&"-w".to_string()));
        assert!(args.contains(&"--always-on-top".to_string()));
    }
}
