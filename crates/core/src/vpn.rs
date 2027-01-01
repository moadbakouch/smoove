//! VPN apps: what each of them can be asked, and making sense of their answers.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Proton,
    Nord,
    Mullvad,
    Tailscale,
    Warp,
    WireGuard,
    OpenVpn,
    Windows,
    Pia,
    Surfshark,
    Express,
    /// A tunnel whose app Smoove does not know.
    Other,
}
impl Kind {
    /// Those an app can be looked for.
    pub const ALL: [Kind; 11] = [Kind::Proton, Kind::Nord, Kind::Mullvad, Kind::Tailscale, Kind::Warp, Kind::WireGuard, Kind::OpenVpn, Kind::Windows, Kind::Pia, Kind::Surfshark, Kind::Express];
    pub fn name(self) -> &'static str {
        match self {
            Kind::Proton => "Proton VPN",
            Kind::Nord => "NordVPN",
            Kind::Mullvad => "Mullvad VPN",
            Kind::Tailscale => "Tailscale",
            Kind::Warp => "Cloudflare WARP",
            Kind::WireGuard => "WireGuard",
            Kind::OpenVpn => "OpenVPN",
            Kind::Windows => "Windows VPN",
            Kind::Pia => "Private Internet Access",
            Kind::Surfshark => "Surfshark",
            Kind::Express => "ExpressVPN",
            Kind::Other => "VPN",
        }
    }
    /// It can be connected and disconnected from outside. The others only open.
    pub fn obeys(self) -> bool {
        !matches!(self, Kind::Proton | Kind::Surfshark | Kind::Express | Kind::Other)
    }
    /// Nothing happens without one of the places: there is no usual one.
    pub fn needs_place(self) -> bool {
        matches!(self, Kind::WireGuard | Kind::OpenVpn | Kind::Windows)
    }
    /// Which one a network adapter belongs to.
    pub fn of_adapter(name: &str, description: &str) -> Option<Kind> {
        let s = format!("{name} {description}").to_lowercase();
        // The name of the product goes before the technique it uses.
        [
            ("proton", Kind::Proton),
            ("nordlynx", Kind::Nord),
            ("nordvpn", Kind::Nord),
            ("mullvad", Kind::Mullvad),
            ("tailscale", Kind::Tailscale),
            ("cloudflare", Kind::Warp),
            ("surfshark", Kind::Surfshark),
            ("expressvpn", Kind::Express),
            ("private internet access", Kind::Pia),
            ("wgpia", Kind::Pia),
            ("wireguard", Kind::WireGuard),
            ("openvpn", Kind::OpenVpn),
            ("tap-windows", Kind::OpenVpn),
            ("wintun", Kind::Other),
            ("zerotier", Kind::Other),
            ("anyconnect", Kind::Other),
            ("globalprotect", Kind::Other),
            ("vpn", Kind::Other),
        ]
        .into_iter()
        .find(|(word, _)| s.contains(word))
        .map(|x| x.1)
    }
}

/// Where a connection can go: a country, a city, a profile or a mode.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// What the app wants to hear.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub sub: String,
    /// Two letters of a country.
    #[serde(default)]
    pub code: String,
}
impl Place {
    fn new(id: impl Into<String>, name: impl Into<String>, sub: impl Into<String>, code: &str) -> Self {
        Self { id: id.into(), name: name.into(), sub: sub.into(), code: code.to_uppercase() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favourite {
    pub kind: Kind,
    pub place: Place,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VpnCfg {
    /// The one the pill is about. None: the first there is, or the one that is connected.
    pub kind: Option<Kind>,
    pub favourites: Vec<Favourite>,
    /// Ask for the address and the country as others see them, whenever a connection is there.
    pub look_up: bool,
    /// Keep the address covered until it is clicked.
    pub hide_address: bool,
    pub show_country: bool,
}
impl Default for VpnCfg {
    fn default() -> Self {
        Self { kind: None, favourites: vec![], look_up: false, hide_address: true, show_country: true }
    }
}
impl VpnCfg {
    pub const MOST: usize = 24;
    pub fn is_favourite(&self, kind: Kind, id: &str) -> bool {
        self.favourites.iter().any(|f| f.kind == kind && f.place.id == id)
    }
    pub fn turn_favourite(&mut self, kind: Kind, place: Place) {
        let had = self.favourites.len();
        self.favourites.retain(|f| f.kind != kind || f.place.id != place.id);
        if self.favourites.len() == had {
            self.favourites.insert(0, Favourite { kind, place });
            self.favourites.truncate(Self::MOST);
        }
    }
}

/// What an app says about its connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub connected: bool,
    /// The server, the city or the mode, as far as it tells.
    pub server: String,
    pub country: String,
    pub code: String,
}

/// The countries most VPNs have, for those that do not list theirs.
pub const COUNTRIES: [(&str, &str); 62] = [
    ("AL", "Albania"),
    ("AR", "Argentina"),
    ("AU", "Australia"),
    ("AT", "Austria"),
    ("BE", "Belgium"),
    ("BA", "Bosnia and Herzegovina"),
    ("BR", "Brazil"),
    ("BG", "Bulgaria"),
    ("CA", "Canada"),
    ("CL", "Chile"),
    ("CO", "Colombia"),
    ("CR", "Costa Rica"),
    ("HR", "Croatia"),
    ("CY", "Cyprus"),
    ("CZ", "Czech Republic"),
    ("DK", "Denmark"),
    ("EG", "Egypt"),
    ("EE", "Estonia"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GE", "Georgia"),
    ("DE", "Germany"),
    ("GR", "Greece"),
    ("HK", "Hong Kong"),
    ("HU", "Hungary"),
    ("IS", "Iceland"),
    ("IN", "India"),
    ("ID", "Indonesia"),
    ("IE", "Ireland"),
    ("IL", "Israel"),
    ("IT", "Italy"),
    ("JP", "Japan"),
    ("LV", "Latvia"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("MY", "Malaysia"),
    ("MX", "Mexico"),
    ("MD", "Moldova"),
    ("MA", "Morocco"),
    ("NL", "Netherlands"),
    ("NZ", "New Zealand"),
    ("MK", "North Macedonia"),
    ("NO", "Norway"),
    ("PE", "Peru"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("RO", "Romania"),
    ("RS", "Serbia"),
    ("SG", "Singapore"),
    ("SK", "Slovakia"),
    ("SI", "Slovenia"),
    ("ZA", "South Africa"),
    ("KR", "South Korea"),
    ("ES", "Spain"),
    ("SE", "Sweden"),
    ("CH", "Switzerland"),
    ("TW", "Taiwan"),
    ("TH", "Thailand"),
    ("TR", "Turkey"),
    ("AE", "United Arab Emirates"),
    ("GB", "United Kingdom"),
    ("US", "United States"),
];
pub fn country(code: &str) -> Option<&'static str> {
    let code = if code.eq_ignore_ascii_case("uk") { "GB" } else { code };
    COUNTRIES.iter().find(|c| c.0.eq_ignore_ascii_case(code)).map(|c| c.1)
}
fn code_of(name: &str) -> &'static str {
    COUNTRIES.iter().find(|c| c.1.eq_ignore_ascii_case(name.trim())).map_or(if name.trim() == "USA" { "US" } else { "" }, |c| c.0)
}
pub fn all_countries() -> Vec<Place> {
    COUNTRIES.iter().map(|(code, name)| Place::new(*name, *name, "", code)).collect()
}
/// `NL-FREE#12`, `wg-CH-5`, `proton_jp`: the country a profile goes to, if its name says so.
pub fn code_in(name: &str) -> &'static str {
    name.split(|c: char| !c.is_ascii_alphabetic())
        .filter(|w| w.len() == 2 && w.chars().all(|c| c.is_ascii_uppercase()) || name.len() <= 5 && w.len() == 2)
        .find_map(|w| COUNTRIES.iter().find(|c| c.0.eq_ignore_ascii_case(w) || w.eq_ignore_ascii_case("uk") && c.0 == "GB"))
        .map_or("", |c| c.0)
}

/// `mullvad status`, in its older and its newer form.
pub fn mullvad_status(s: &str) -> Said {
    let first = s.lines().next().unwrap_or_default().trim();
    let mut out = Said { connected: first.starts_with("Connected"), ..Said::default() };
    if let Some((server, place)) = first.strip_prefix("Connected to ").and_then(|r| r.split_once(" in ")) {
        out.server = server.trim().into();
        out.country = place.rsplit(',').next().unwrap_or_default().trim().trim_end_matches('.').into();
    }
    for l in s.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("Relay:") {
            out.server = v.split_whitespace().next().unwrap_or_default().into();
        } else if let Some(v) = l.strip_prefix("Visible location:") {
            out.country = v.split([',', '.']).next().unwrap_or_default().trim().into();
        }
    }
    let code = out.server.split('-').next().unwrap_or_default();
    out.code = if code.len() == 2 { code.to_uppercase() } else { code_of(&out.country).into() };
    out
}
/// `mullvad relay list`: countries, and the cities in them.
pub fn mullvad_places(s: &str) -> Vec<Place> {
    let named = |l: &str| -> Option<(String, String)> {
        let at = l.find(" (")?;
        let code = l[at + 2..].split(')').next()?;
        (!code.is_empty() && code.len() <= 4).then(|| (l[..at].trim().to_string(), code.to_string()))
    };
    let mut out: Vec<Place> = vec![];
    let mut land = (String::new(), String::new());
    for l in s.lines().filter(|l| !l.trim().is_empty()) {
        match l.len() - l.trim_start_matches(['\t']).len() {
            0 => {
                if let Some(x) = named(l) {
                    out.push(Place::new(x.1.clone(), x.0.clone(), "", &x.1));
                    land = x;
                }
            }
            1 => {
                if let Some((city, code)) = named(l.trim()).filter(|_| !land.1.is_empty()) {
                    out.push(Place::new(format!("{} {code}", land.1), city, land.0.clone(), &land.1));
                }
            }
            _ => {}
        }
    }
    out
}

/// `tailscale status --json`: how it stands, and the exit nodes to choose from.
pub fn tailscale(s: &str) -> Option<(Said, Vec<Place>)> {
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    let mut said = Said { connected: v["BackendState"] == "Running", ..Said::default() };
    let mut places = vec![Place::new("none", "No exit node", "", "")];
    for p in v["Peer"].as_object().into_iter().flat_map(|o| o.values()) {
        if p["ExitNodeOption"] != true {
            continue;
        }
        let text = |x: &serde_json::Value| x.as_str().unwrap_or_default().to_string();
        let (code, land, city) = (text(&p["Location"]["CountryCode"]), text(&p["Location"]["Country"]), text(&p["Location"]["City"]));
        let host = text(&p["HostName"]);
        let Some(ip) = p["TailscaleIPs"].as_array().and_then(|a| a.first()).and_then(|a| a.as_str()) else { continue };
        let name = if city.is_empty() { host.clone() } else { city };
        if p["ExitNode"] == true {
            (said.server, said.country, said.code) = (name.clone(), land.clone(), code.to_uppercase());
        }
        // There are hundreds from Mullvad; one for each city is enough.
        if land.is_empty() || !places.iter().any(|q| q.name == name && q.sub == land) {
            places.push(Place::new(ip, name, land, &code));
        }
    }
    places[1..].sort_by(|a, b| (a.sub.as_str(), a.name.as_str()).cmp(&(b.sub.as_str(), b.name.as_str())));
    Some((said, places))
}

/// `warp-cli status`.
pub fn warp_status(s: &str) -> Said {
    let connected = s.lines().any(|l| {
        let l = l.trim().trim_start_matches("Status update:").trim();
        l == "Connected"
    });
    Said { connected, ..Said::default() }
}
pub fn warp_modes() -> Vec<Place> {
    vec![
        Place::new("warp", "WARP", "All traffic, with the usual DNS", ""),
        Place::new("warp+doh", "WARP and 1.1.1.1", "All traffic, with private DNS", ""),
        Place::new("doh", "1.1.1.1", "Only DNS, without a tunnel", ""),
    ]
}

/// `piactl get regions`.
pub fn pia_places(s: &str) -> Vec<Place> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains(' '))
        .map(|id| {
            let name =
                id.split('-').map(|w| if w.len() == 2 { w.to_uppercase() } else { w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect() }).collect::<Vec<_>>().join(" ");
            let head = id.split('-').next().unwrap_or_default();
            let code = if country(head).is_some() && id.contains('-') {
                if head == "uk" {
                    "GB"
                } else {
                    head
                }
            } else {
                code_of(&id.replace('-', " "))
            };
            Place::new(id, name, "", code)
        })
        .collect()
}

/// The VPNs among the connections in a phone book of Windows.
pub fn phone_book(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut name = String::new();
    for l in s.lines().map(str::trim) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            name = n.into();
        } else if l == "Type=2" && !name.is_empty() {
            out.push(std::mem::take(&mut name));
        }
    }
    out
}

/// Whether this text is a tunnel for WireGuard that only connects. Commands in it would run as administrator.
pub fn good_tunnel(s: &str) -> bool {
    let keys: Vec<String> = s.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, _)| k.trim().to_lowercase()).collect();
    let has = |k: &str| keys.iter().any(|x| x == k);
    s.contains("[Interface]") && s.contains("[Peer]") && has("privatekey") && has("endpoint") && !["preup", "postup", "predown", "postdown"].iter().any(|k| has(k))
}
/// WireGuard takes a tunnel's name from its file, and only a few characters.
pub fn tunnel_name(file: &str) -> String {
    let stem = file.rsplit(['\\', '/']).next().unwrap_or(file);
    let stem = stem.strip_suffix(".conf").or_else(|| stem.strip_suffix(".CONF")).unwrap_or(stem);
    let s: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || "_=+.-".contains(c) { c } else { '-' }).take(32).collect();
    let s = s.trim_matches(['-', '.']).to_string();
    if s.is_empty() {
        "tunnel".into()
    } else {
        s
    }
}
pub fn tunnels(names: impl IntoIterator<Item = String>) -> Vec<Place> {
    let mut v: Vec<Place> = names
        .into_iter()
        .map(|n| {
            let code = code_in(&n);
            Place::new(n.clone(), n, country(code).unwrap_or_default(), code)
        })
        .collect();
    v.sort_by_key(|p| p.name.to_lowercase());
    v
}

/// What the page with the address says: `(address, two letters of the country)`.
pub fn trace(s: &str) -> Option<(String, String)> {
    let of = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    let ip = of("ip=").filter(|i| i.parse::<std::net::IpAddr>().is_ok())?;
    let loc = of("loc=").filter(|l| l.len() == 2 && l.chars().all(|c| c.is_ascii_uppercase())).unwrap_or_default();
    Some((ip, loc))
}

/// Those a search finds, favourites first.
pub fn listed<'p>(places: &'p [Place], cfg: &VpnCfg, kind: Kind, search: &str) -> Vec<&'p Place> {
    let words: Vec<String> = search.to_lowercase().split_whitespace().map(Into::into).collect();
    let mut v: Vec<&Place> = places
        .iter()
        .filter(|p| {
            let all = format!("{} {} {} {}", p.name, p.sub, p.code, country(&p.code).unwrap_or_default()).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        })
        .collect();
    v.sort_by_key(|p| !cfg.is_favourite(kind, &p.id));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn adapters_are_told_apart() {
        assert_eq!(Kind::of_adapter("ProtonVPN", "WireGuard Tunnel"), Some(Kind::Proton));
        assert_eq!(Kind::of_adapter("NL-12", "WireGuard Tunnel"), Some(Kind::WireGuard));
        assert_eq!(Kind::of_adapter("CloudflareWARP", "Cloudflare WARP Interface Tunnel"), Some(Kind::Warp));
        assert_eq!(Kind::of_adapter("Ethernet", "Realtek PCIe GbE"), None);
    }
    #[test]
    fn mullvad_is_understood() {
        let old = mullvad_status("Connected to se-got-wg-001 in Gothenburg, Sweden\n");
        assert_eq!((old.connected, old.server.as_str(), old.country.as_str(), old.code.as_str()), (true, "se-got-wg-001", "Sweden", "SE"));
        let new = mullvad_status("Connected\n    Relay:                  nl-ams-wg-003\n    Visible location:       Netherlands, Amsterdam. IPv4: 1.2.3.4\n");
        assert_eq!((new.server.as_str(), new.country.as_str(), new.code.as_str()), ("nl-ams-wg-003", "Netherlands", "NL"));
        assert!(!mullvad_status("Disconnected").connected);
        let list = mullvad_places("Albania (al)\n\tTirana (tia) @ 41.3°N, 19.8°W\n\t\tal-tia-wg-001 (1.2.3.4) - WireGuard\n\nSweden (se)\n\tGothenburg (got) @ 57°N, 11°W\n");
        assert_eq!(list.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["al", "al tia", "se", "se got"]);
        assert_eq!((list[3].name.as_str(), list[3].sub.as_str(), list[3].code.as_str()), ("Gothenburg", "Sweden", "SE"));
    }
    #[test]
    fn the_others_are_understood() {
        let (said, places) = tailscale(
            r#"{"BackendState":"Running","Peer":{"a":{"HostName":"nas","TailscaleIPs":["100.1.1.1"],"ExitNodeOption":true,"ExitNode":true},
            "b":{"HostName":"laptop","TailscaleIPs":["100.1.1.2"],"ExitNodeOption":false},
            "c":{"HostName":"x1","TailscaleIPs":["100.1.1.3"],"ExitNodeOption":true,"Location":{"Country":"Japan","CountryCode":"jp","City":"Tokyo"}},
            "d":{"HostName":"x2","TailscaleIPs":["100.1.1.4"],"ExitNodeOption":true,"Location":{"Country":"Japan","CountryCode":"jp","City":"Tokyo"}}}}"#,
        )
        .unwrap();
        assert_eq!((said.connected, said.server.as_str()), (true, "nas"));
        assert_eq!(places.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["No exit node", "nas", "Tokyo"]);
        assert!(tailscale("nonsense").is_none());
        assert!(warp_status("Status update: Connected\nSuccess").connected && !warp_status("Status update: Disconnected. Reason: Manual").connected);
        let pia = pia_places("auto\nuk-london\nus-new-york\nfrance\n");
        assert_eq!((pia[1].name.as_str(), pia[1].code.as_str(), pia[2].code.as_str(), pia[3].code.as_str()), ("UK London", "GB", "US", "FR"));
        assert_eq!(phone_book("[Work]\nEncoding=1\nType=2\n[Modem]\nType=1\n"), ["Work"]);
        assert_eq!(trace("fl=1\nip=1.2.3.4\nloc=NL\n"), Some(("1.2.3.4".into(), "NL".into())));
        assert_eq!(trace("<html>"), None);
    }
    #[test]
    fn a_tunnel_runs_nothing() {
        let good = "[Interface]\nPrivateKey = a=\nAddress = 10.0.0.2/32\n[Peer]\nPublicKey = b=\nEndpoint = 1.2.3.4:51820\n";
        assert!(good_tunnel(good));
        assert!(!good_tunnel(&good.replace("Address", "PostUp = calc.exe\nAddress")) && !good_tunnel(&good.replace("Address", "  PoStUp=calc\nAddress")) && !good_tunnel("hello"));
        assert_eq!(tunnel_name(r"C:\x\wg NL#12.conf"), "wg-NL-12");
        assert_eq!((code_in("wg-NL-12"), code_in("home"), code_in("us")), ("NL", "", "US"));
    }
    #[test]
    fn favourites_come_first() {
        let mut c = VpnCfg::default();
        let all = all_countries();
        let jp = all.iter().find(|p| p.code == "JP").unwrap().clone();
        c.turn_favourite(Kind::Nord, jp.clone());
        assert_eq!(listed(&all, &c, Kind::Nord, "")[0], &jp);
        assert_eq!(listed(&all, &c, Kind::Nord, "united k")[0].code, "GB");
        c.turn_favourite(Kind::Nord, jp);
        assert!(c.favourites.is_empty());
    }
}
