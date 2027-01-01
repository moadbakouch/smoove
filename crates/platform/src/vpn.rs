//! VPN apps on this PC: which there are, whether a tunnel is up, and telling them what to do. Smoove only uses what the
//! apps offer everybody: their own commands, and the connections of Windows.
use smooth_core::vpn::{self, Kind, Place, Said};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::CreateDirectoryW;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, CREATE_NO_WINDOW};
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub kind: Kind,
    /// What opens it. Empty for the VPN of Windows.
    pub app: PathBuf,
    cli: PathBuf,
}
impl App {
    /// One that is not really there, for pictures.
    pub fn named(kind: Kind) -> Self {
        Self { kind, app: PathBuf::new(), cli: PathBuf::new() }
    }
}
/// A connection that is up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tunnel {
    pub kind: Kind,
    pub name: String,
    pub luid: u64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub said: Option<Said>,
    pub places: Vec<Place>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Empty: wherever it usually goes.
    Connect(String),
    Disconnect,
}

fn programs(rest: &str) -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(|d| Path::new(&d).join(rest)).find(|p| p.is_file())
}
pub fn installed() -> Vec<App> {
    Kind::ALL
        .into_iter()
        .filter_map(|kind| {
            let both = |app: &str, cli: &str| {
                let cli = programs(cli)?;
                Some(App { kind, app: programs(app).unwrap_or_else(|| cli.clone()), cli })
            };
            match kind {
                Kind::Proton => both(r"Proton\VPN\ProtonVPN.Launcher.exe", r"Proton\VPN\ProtonVPN.Launcher.exe"),
                Kind::Nord => both(r"NordVPN\NordVPN.exe", r"NordVPN\NordVPN.exe"),
                Kind::Mullvad => both(r"Mullvad VPN\Mullvad VPN.exe", r"Mullvad VPN\resources\mullvad.exe"),
                Kind::Tailscale => both(r"Tailscale\tailscale-ipn.exe", r"Tailscale\tailscale.exe"),
                Kind::Warp => both(r"Cloudflare\Cloudflare WARP\Cloudflare WARP.exe", r"Cloudflare\Cloudflare WARP\warp-cli.exe"),
                Kind::WireGuard => both(r"WireGuard\wireguard.exe", r"WireGuard\wireguard.exe"),
                Kind::OpenVpn => both(r"OpenVPN\bin\openvpn-gui.exe", r"OpenVPN\bin\openvpn-gui.exe"),
                Kind::Pia => both(r"Private Internet Access\pia-client.exe", r"Private Internet Access\piactl.exe"),
                Kind::Surfshark => both(r"Surfshark\Surfshark.exe", r"Surfshark\Surfshark.exe"),
                Kind::Express => both(r"ExpressVPN\expressvpn-ui\ExpressVPN.exe", r"ExpressVPN\expressvpn-ui\ExpressVPN.exe"),
                Kind::Windows => (!windows_connections().is_empty()).then(|| App { kind, app: PathBuf::new(), cli: PathBuf::new() }),
                Kind::Other => None,
            }
        })
        .collect()
}

fn windows_connections() -> Vec<String> {
    let mut out: Vec<String> = ["APPDATA", "ProgramData"]
        .iter()
        .filter_map(std::env::var_os)
        .filter_map(|d| std::fs::read(Path::new(&d).join(r"Microsoft\Network\Connections\Pbk\rasphone.pbk")).ok())
        .flat_map(|b| vpn::phone_book(&String::from_utf8_lossy(&b)))
        .collect();
    out.dedup();
    out
}
fn open_vpn_profiles() -> Vec<String> {
    let dirs = [("USERPROFILE", r"OpenVPN\config"), ("ProgramFiles", r"OpenVPN\config"), ("ProgramFiles", r"OpenVPN\config-auto")];
    let mut out = vec![];
    for dir in dirs.iter().filter_map(|(v, rest)| Some(Path::new(&std::env::var_os(v)?).join(rest))) {
        // A profile may have a folder of its own.
        let inside = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
        let all: Vec<PathBuf> = inside(&dir).into_iter().flat_map(|p| if p.is_dir() { inside(&p) } else { vec![p] }).collect();
        out.extend(all.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ovpn"))).filter_map(|p| Some(p.file_stem()?.to_str()?.to_string())));
    }
    out.sort();
    out.dedup();
    out
}
/// The tunnels somebody gave to Smoove.
fn own_tunnels(dir: &Path) -> Vec<String> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    all.filter(|p| p.extension().is_some_and(|e| e == "conf")).filter_map(|p| Some(p.file_stem()?.to_str()?.to_string())).collect()
}

/// All VPN connections that are up. Asks Windows once. `dir` holds the tunnels Smoove set up, which have any name.
pub fn tunnels(dir: &Path) -> Vec<Tunnel> {
    let own = own_tunnels(dir);
    let mut size = 16384u32;
    let mut buf: Vec<u64> = vec![];
    for _ in 0..3 {
        buf.resize((size as usize).div_ceil(8), 0);
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        match unsafe { GetAdaptersAddresses(0, flags, None, Some(buf.as_mut_ptr().cast()), &mut size) } {
            0 => break,
            // ERROR_BUFFER_OVERFLOW: `size` says how much it takes.
            111 => buf.clear(),
            _ => return vec![],
        }
    }
    let mut out = vec![];
    let mut at = if buf.is_empty() { std::ptr::null() } else { buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH };
    while let Some(a) = unsafe { at.as_ref() } {
        if a.OperStatus == IfOperStatusUp {
            let (name, about) = unsafe { (a.FriendlyName.to_string().unwrap_or_default(), a.Description.to_string().unwrap_or_default()) };
            // The VPNs of Windows come as a dialled connection with the name the user gave them, and a tunnel has the name of
            // its file. Only then does a name say which app it belongs to.
            let kind = if a.IfType == 23 {
                Some(Kind::Windows)
            } else if own.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
                Some(Kind::WireGuard)
            } else {
                Kind::of_adapter(&name, &about)
            };
            if let Some(kind) = kind {
                out.push(Tunnel { kind, name, luid: unsafe { a.Luid.Value } });
            }
        }
        at = a.Next;
    }
    out
}
/// Bytes in and out since the tunnel is there.
pub fn octets(luid: u64) -> Option<(u64, u64)> {
    let mut row = MIB_IF_ROW2 { InterfaceLuid: NET_LUID_LH { Value: luid }, ..Default::default() };
    unsafe { GetIfEntry2(&mut row) }.is_ok().then_some((row.InOctets, row.OutOctets))
}

/// Ask a program something and wait for the answer, but not for ever.
fn run(exe: &Path, args: &[&str], most: Duration) -> std::result::Result<String, String> {
    let mut c = Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(|e| e.to_string())?;
    let reader = |r: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut v = vec![];
            if let Some(r) = r {
                let _ = r.take(4 << 20).read_to_end(&mut v);
            }
            let _ = tx.send(String::from_utf8_lossy(&v).into_owned());
        });
        rx
    };
    let (out, err) = (reader(c.stdout.take().map(|r| Box::new(r) as _)), reader(c.stderr.take().map(|r| Box::new(r) as _)));
    let began = Instant::now();
    let code = loop {
        match c.try_wait() {
            Ok(Some(code)) => break code,
            Ok(None) if began.elapsed() < most => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = c.kill();
                let _ = c.wait();
                return Err(String::new());
            }
        }
    };
    // What it started may keep the line open for ever.
    let said = |r: std::sync::mpsc::Receiver<String>| r.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let (out, err) = (said(out), said(err));
    if code.success() {
        return Ok(out);
    }
    let first = |s: &str| s.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(160).collect::<String>());
    Err(first(&err).or(first(&out)).unwrap_or_default())
}

/// For a program that may turn out to be the app itself: it is never ended, and says nothing.
fn hand_over(exe: &Path, args: &[&str]) -> std::result::Result<(), String> {
    let mut c = Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(|e| e.to_string())?;
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(8) {
        match c.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Ok(Some(code)) if !code.success() => return Err(String::new()),
            _ => break,
        }
    }
    Ok(())
}

const SHORT: Duration = Duration::from_secs(6);
const LONG: Duration = Duration::from_secs(30);

/// How it stands and where it could go. `dir` holds the tunnels somebody gave to Smoove.
pub fn ask(app: &App, dir: &Path) -> Answer {
    let said = |args: &[&str]| run(&app.cli, args, SHORT).unwrap_or_default();
    match app.kind {
        Kind::Mullvad => Answer { said: Some(vpn::mullvad_status(&said(&["status"]))), places: vpn::mullvad_places(&said(&["relay", "list"])) },
        Kind::Tailscale => vpn::tailscale(&said(&["status", "--json"])).map_or_else(Answer::default, |(s, places)| Answer { said: Some(s), places }),
        Kind::Warp => Answer { said: Some(vpn::warp_status(&said(&["--no-ansi", "status"]))), places: vpn::warp_modes() },
        Kind::Pia => {
            let connected = said(&["get", "connectionstate"]).trim() == "Connected";
            let server = said(&["get", "region"]).trim().to_string();
            let places = vpn::pia_places(&said(&["get", "regions"]));
            let code = places.iter().find(|p| p.id == server).map_or(String::new(), |p| p.code.clone());
            Answer { said: Some(Said { connected, server, code, country: String::new() }), places }
        }
        Kind::Nord => Answer { said: None, places: vpn::all_countries() },
        Kind::OpenVpn => Answer { said: None, places: vpn::tunnels(open_vpn_profiles()) },
        Kind::Windows => Answer { said: None, places: vpn::tunnels(windows_connections()) },
        Kind::WireGuard => Answer { said: None, places: vpn::tunnels(own_tunnels(dir)) },
        _ => Answer::default(),
    }
}

/// Do it, and wait until it is done. An empty error means that it took too long.
pub fn order(app: &App, what: &Order, now: &[Tunnel], dir: &Path) -> std::result::Result<(), String> {
    let go = |args: &[&str]| run(&app.cli, args, LONG).map(|_| ());
    let to = match what {
        Order::Connect(to) => to.as_str(),
        Order::Disconnect => "",
    };
    // What begins with a dash would be an option instead of a place.
    if to.starts_with(['-', '/']) {
        return Err(String::new());
    }
    let mine = now.iter().find(|t| t.kind == app.kind).map(|t| t.name.as_str());
    match (app.kind, what) {
        (Kind::Mullvad, Order::Connect(_)) => {
            if !to.is_empty() {
                let mut args = vec!["relay", "set", "location"];
                args.extend(to.split(' '));
                go(&args)?;
            }
            go(&["connect"])
        }
        (Kind::Mullvad | Kind::Warp | Kind::Pia, Order::Disconnect) => go(&["disconnect"]),
        (Kind::Nord, Order::Connect(_)) if to.is_empty() => hand_over(&app.cli, &["-c"]),
        (Kind::Nord, Order::Connect(_)) => hand_over(&app.cli, &["-c", "-g", to]),
        (Kind::Nord, Order::Disconnect) => hand_over(&app.cli, &["-d"]),
        (Kind::Tailscale, Order::Connect(_)) => {
            go(&["up"])?;
            match to {
                "" => Ok(()),
                "none" => go(&["set", "--exit-node="]),
                _ => go(&["set", &format!("--exit-node={to}")]),
            }
        }
        (Kind::Tailscale, Order::Disconnect) => go(&["down"]),
        (Kind::Warp, Order::Connect(_)) => {
            if !to.is_empty() {
                go(&["mode", to])?;
            }
            go(&["connect"])
        }
        (Kind::Pia, Order::Connect(_)) => {
            if !to.is_empty() {
                go(&["set", "region", to])?;
            }
            go(&["connect"])
        }
        (Kind::OpenVpn, Order::Connect(_)) => {
            // Its window stays open and takes the commands of later ones.
            Command::new(&app.cli).args(["--command", "disconnect_all"]).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(|e| e.to_string())?;
            std::thread::sleep(Duration::from_millis(600));
            Command::new(&app.cli).args(["--command", "connect", &format!("{to}.ovpn")]).creation_flags(CREATE_NO_WINDOW.0).spawn().map(|_| ()).map_err(|e| e.to_string())
        }
        (Kind::OpenVpn, Order::Disconnect) => Command::new(&app.cli).args(["--command", "disconnect_all"]).creation_flags(CREATE_NO_WINDOW.0).spawn().map(|_| ()).map_err(|e| e.to_string()),
        (Kind::Windows, _) => {
            let ras = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join(r"System32\rasdial.exe");
            if let Some(name) = mine {
                run(&ras, &[name, "/disconnect"], LONG)?;
            }
            if to.is_empty() {
                Ok(())
            } else {
                run(&ras, &[to], LONG).map(|_| ())
            }
        }
        (Kind::WireGuard, _) => elevated(dir, to),
        _ => Err(String::new()),
    }
}

/// Setting up a tunnel takes an administrator. Uses the one-time `SmooveAdminHelper` silently when available,
/// falling back to a UAC prompt only if the helper has not been enabled.
fn elevated(dir: &Path, to: &str) -> std::result::Result<(), String> {
    let file = if to.is_empty() { String::new() } else { dir.join(format!("{to}.conf")).to_string_lossy().into_owned() };
    if crate::admin_helper::is_installed() {
        return crate::admin_helper::run_request(&crate::admin_helper::AdminRequest::RunTunnel { file }).map(|_| ());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let args = HSTRING::from(format!("--tunnel \"{file}\""));
    let me = HSTRING::from(me.as_os_str());
    unsafe {
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            lpVerb: w!("runas"),
            lpFile: PCWSTR(me.as_ptr()),
            lpParameters: PCWSTR(args.as_ptr()),
            ..Default::default()
        };
        ShellExecuteExW(&mut i).map_err(|_| String::new())?;
        let mut code = 1;
        if WaitForSingleObject(i.hProcess, 60_000).0 == 0 {
            let _ = GetExitCodeProcess(i.hProcess, &mut code);
        }
        let _ = CloseHandle(i.hProcess);
        if code == 0 {
            Ok(())
        } else {
            Err(String::new())
        }
    }
}
/// The copy with the rights of an administrator: take down the tunnels Smoove may have set up, then set up this one.
pub fn run_tunnel(file: &str) -> bool {
    // Not by the environment, which every program of the user can change.
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.map(crate::util::take).unwrap_or_default();
    let wg = Path::new(&folder).join(r"WireGuard\wireguard.exe");
    if folder.is_empty() || !wg.is_file() {
        return false;
    }
    // The folder of WireGuard itself belongs to Windows alone.
    let dir = Path::new(&folder).join("Smoove tunnels");
    // First the new one, so that nobody is left without a tunnel because of a bad file.
    let mut new = None;
    if !file.is_empty() {
        // The file belongs to the user, so it is looked at again, and kept where only administrators can change or read it.
        let Ok(text) = std::fs::read_to_string(file) else { return false };
        let at = dir.join(format!("{}.conf", vpn::tunnel_name(file)));
        if !vpn::good_tunnel(&text) || !locked_folder(&dir) || std::fs::write(&at, &text).is_err() {
            return false;
        }
        new = Some(at);
    }
    for t in tunnels(&dir).iter().filter(|t| t.kind == Kind::WireGuard) {
        let _ = run(&wg, &["/uninstalltunnelservice", &t.name], LONG);
    }
    // There are keys in them.
    for f in std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| Some(p) != new.as_ref() && p.extension().is_some_and(|e| e == "conf")) {
        let _ = std::fs::remove_file(f);
    }
    let Some(at) = new else {
        let _ = std::fs::remove_dir(&dir);
        return true;
    };
    std::thread::sleep(Duration::from_millis(400));
    run(&wg, &["/installtunnelservice", &at.to_string_lossy()], LONG).is_ok()
}
/// A folder for Windows and administrators only.
fn locked_folder(dir: &Path) -> bool {
    if dir.is_dir() {
        return true;
    }
    unsafe {
        let mut rights = PSECURITY_DESCRIPTOR::default();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"), SDDL_REVISION_1, &mut rights, None).is_err() {
            return false;
        }
        let a = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: rights.0, bInheritHandle: false.into() };
        let ok = CreateDirectoryW(&HSTRING::from(dir.as_os_str()), Some(&a)).is_ok();
        let _ = LocalFree(Some(HLOCAL(rights.0)));
        ok
    }
}

/// Keep copies of these tunnels. Returns how many were fit for it.
pub fn take_in(files: &[String], dir: &Path) -> usize {
    let _ = std::fs::create_dir_all(dir);
    let good = files.iter().filter_map(|f| Some((f, std::fs::read_to_string(f).ok().filter(|s| s.len() < 1 << 16 && vpn::good_tunnel(s))?)));
    good.filter(|(f, text)| std::fs::write(dir.join(format!("{}.conf", vpn::tunnel_name(f))), text).is_ok()).count()
}

/// The address and the country others see: `(1.2.3.4, NL)`. Asks Cloudflare, which needs no account and gets nothing else.
pub fn look_up() -> Option<(String, String)> {
    vpn::trace(&crate::web::get("https://www.cloudflare.com/cdn-cgi/trace").ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn programs_answer_or_are_stopped() {
        let cmd = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\cmd.exe");
        assert_eq!(run(&cmd, &["/c", "echo hello"], SHORT).unwrap().trim(), "hello");
        assert_eq!(run(&cmd, &["/c", "echo no 1>&2 & exit 3"], SHORT), Err("no".into()));
        let began = Instant::now();
        assert_eq!(run(&cmd, &["/c", "ping -n 30 127.0.0.1 >nul"], Duration::from_millis(300)), Err(String::new()));
        assert!(began.elapsed() < Duration::from_secs(5));
    }
    #[test]
    fn only_good_tunnels_are_taken_in() {
        let d = std::env::temp_dir().join(format!("smoove-vpn-{}", std::process::id()));
        std::fs::create_dir_all(d.join("in")).unwrap();
        let (good, bad) = (d.join("in").join("wg NL#1.conf"), d.join("in").join("bad.conf"));
        std::fs::write(&good, "[Interface]\nPrivateKey=a\n[Peer]\nEndpoint=1.2.3.4:1\n").unwrap();
        std::fs::write(&bad, "[Interface]\nPrivateKey=a\nPostUp=calc\n[Peer]\nEndpoint=1.2.3.4:1\n").unwrap();
        let files = [good, bad].map(|p| p.to_string_lossy().into_owned());
        assert_eq!(take_in(&files, &d.join("own")), 1);
        assert_eq!(own_tunnels(&d.join("own")), ["wg-NL-1"]);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn looks_without_harm() {
        for t in tunnels(Path::new("")) {
            assert!(octets(t.luid).is_some());
        }
        installed();
    }
}
