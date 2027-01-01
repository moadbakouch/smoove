//! SmooveDrop — Real LocalSend v2 LAN File & Text Sharing Engine.
//!
//! Features:
//! - Persistent self-signed TLS certificate (`smoovedrop.pem`) with SHA-256 DER fingerprint
//! - Multi-NIC UDP multicast discovery (`224.0.0.167:53317`) across all active IPv4 interfaces
//! - Instant `/api/localsend/v2/register` response to announcements (sub-second iPhone discovery)
//! - Dual HTTPS + HTTP server (peeks TLS ClientHello `0x16`) handling `info`, `register`,
//!   `prepare-upload`, streaming `upload` (`Content-Length` & chunked), and `cancel`
//! - Real outbound HTTPS/HTTP client (`send_files`, `send_text`) with live progress & cancel
//!
//! Attribution: Compatible with LocalSend (Apache 2.0).
use crate::util::data_dir;
use crate::Post;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, Error as TlsError, ServerConfig, ServerConnection, SignatureScheme, StreamOwned};
use serde::{Deserialize, Serialize};
use smooth_core::lanshare::{
    parse_query_param, sanitize_filename, Announcement, IncomingOffer, LanShareCfg, LanTransfer, Peer, TransferDirection, TransferFile, TransferStatus, DEFAULT_PORT, PROTOCOL_VERSION,
};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::os::windows::io::FromRawSocket;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const CERT_FILE: &str = "smoovedrop.pem";

#[derive(Clone, Debug)]
pub enum SmooveDropEvent {
    Peers(Vec<Peer>),
    Incoming(IncomingOffer),
    Transfer(LanTransfer),
    ReceivedText { from: String, text: String },
    Error(String),
}

#[derive(Clone)]
struct TlsIdentity {
    cert_der: CertificateDer<'static>,
    key_der: Vec<u8>,
    fingerprint: String,
}

struct PendingSession {
    sender_alias: String,
    sender_model: String,
    files: HashMap<String, (TransferFile, String)>, // file_id -> (meta, token)
    bytes_total: u64,
    bytes_done: u64,
    started_at: Instant,
    cancelled: bool,
}

struct Shared {
    cfg: Mutex<LanShareCfg>,
    fingerprint: String,
    peers: Mutex<HashMap<String, (Peer, Instant)>>,
    pending_offers: Mutex<HashMap<String, Sender<bool>>>,
    sessions: Mutex<HashMap<String, PendingSession>>,
    outbound_cancel: AtomicBool,
    paused: AtomicBool,
    stop: AtomicBool,
    port: u16,
    server_tls: Arc<ServerConfig>,
    client_tls: Arc<ClientConfig>,
    post: Post<SmooveDropEvent>,
}

/// Running SmooveDrop background service (UDP multicast discovery + HTTPS/HTTP v2 server).
pub struct SmooveDropService {
    shared: Arc<Shared>,
    actual_port: u16,
}

impl SmooveDropService {
    /// Start the LocalSend v2 server and multicast discovery threads.
    pub fn start(cfg: LanShareCfg, post: Post<SmooveDropEvent>) -> Result<Self, String> {
        Self::start_with_cert_path(cfg, data_dir().join(CERT_FILE), true, post)
    }

    fn start_with_cert_path(mut cfg: LanShareCfg, cert_path: PathBuf, enable_multicast: bool, post: Post<SmooveDropEvent>) -> Result<Self, String> {
        ensure_crypto_provider();
        let ident = ensure_tls_identity(&cert_path)?;
        cfg.fingerprint = ident.fingerprint.clone();

        let server_tls = build_server_tls(&ident)?;
        let client_tls = build_client_tls()?;

        let bind_port = cfg.port;
        let listener =
            TcpListener::bind(("0.0.0.0", bind_port)).map_err(|_| format!("Port {bind_port} is already in use (another LocalSend app may be running). Change the SmooveDrop port in Settings."))?;
        let actual_port = listener.local_addr().map(|a| a.port()).unwrap_or(bind_port);
        cfg.port = actual_port;

        let shared = Arc::new(Shared {
            cfg: Mutex::new(cfg.clone()),
            fingerprint: ident.fingerprint,
            peers: Mutex::new(HashMap::new()),
            pending_offers: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            outbound_cancel: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            port: actual_port,
            server_tls,
            client_tls,
            post,
        });

        // 1. HTTP / HTTPS LocalSend v2 server loop.
        let s_http = Arc::clone(&shared);
        let _ = std::thread::Builder::new().name("smoovedrop-http".into()).spawn(move || {
            http_accept_loop(listener, s_http);
        });

        // 2. Multi-NIC UDP multicast listener + initial announce.
        if enable_multicast {
            let s_udp = Arc::clone(&shared);
            let _ = std::thread::Builder::new().name("smoovedrop-udp".into()).spawn(move || {
                udp_discovery_loop(s_udp);
            });
        }

        Ok(Self { shared, actual_port })
    }

    pub fn port(&self) -> u16 {
        self.actual_port
    }

    pub fn fingerprint(&self) -> &str {
        &self.shared.fingerprint
    }

    /// Update live settings (alias, auto_accept, pin, save_dir, https, pause_in_games) without restarting sockets.
    pub fn update_cfg(&self, mut cfg: LanShareCfg) {
        cfg.fingerprint = self.shared.fingerprint.clone();
        cfg.port = self.actual_port;
        let alias_changed = {
            let mut g = self.shared.cfg.lock().unwrap_or_else(|e| e.into_inner());
            let changed = g.alias != cfg.alias || g.https != cfg.https;
            *g = cfg;
            changed
        };
        if alias_changed {
            self.announce_now();
        }
    }

    /// Pause or resume discovery (e.g. while a fullscreen game is running).
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

    /// Trigger an immediate multi-NIC multicast announcement (e.g. when user opens SmooveDrop or clicks Refresh).
    pub fn announce_now(&self) {
        if self.shared.paused.load(Ordering::Relaxed) || self.shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let s = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new().name("smoovedrop-announce".into()).spawn(move || {
            let cfg = s.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let _ = broadcast_announce(&cfg, true);
        });
    }

    /// Accept or decline an incoming LocalSend v2 transfer offer.
    pub fn respond_offer(&self, session_id: &str, accept: bool) {
        let tx = self.shared.pending_offers.lock().unwrap_or_else(|e| e.into_inner()).remove(session_id);
        if let Some(tx) = tx {
            let _ = tx.send(accept);
        }
    }

    /// Cancel an active outbound or inbound transfer.
    pub fn cancel_transfer(&self, session_id: &str) {
        self.shared.outbound_cancel.store(true, Ordering::Relaxed);
        if let Some(sess) = self.shared.sessions.lock().unwrap_or_else(|e| e.into_inner()).get_mut(session_id) {
            sess.cancelled = true;
        }
    }

    /// Send local files to a discovered peer over LocalSend v2 (HTTPS or HTTP).
    pub fn send_files(&self, peer: Peer, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let s = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new().name("smoovedrop-send".into()).spawn(move || {
            s.outbound_cancel.store(false, Ordering::Relaxed);
            if let Err(e) = send_files_blocking(&s, &peer, &paths) {
                (s.post)(SmooveDropEvent::Error(e));
            }
        });
    }

    /// Send clipboard/plain text to a discovered peer over LocalSend v2.
    pub fn send_text(&self, peer: Peer, text: String) {
        if text.is_empty() {
            return;
        }
        let s = Arc::clone(&self.shared);
        let _ = std::thread::Builder::new().name("smoovedrop-send-text".into()).spawn(move || {
            s.outbound_cancel.store(false, Ordering::Relaxed);
            if let Err(e) = send_text_blocking(&s, &peer, &text) {
                (s.post)(SmooveDropEvent::Error(e));
            }
        });
    }

    /// Stop background loops cleanly.
    pub fn stop(&self) {
        if self.shared.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        // Both loops sleep until something arrives, so something does.
        let me = std::net::SocketAddr::from((Ipv4Addr::LOCALHOST, self.actual_port));
        let _ = TcpStream::connect_timeout(&me, Duration::from_millis(300));
        nudge(self.actual_port);
        let mut offers = self.shared.pending_offers.lock().unwrap_or_else(|e| e.into_inner());
        for (_, tx) in offers.drain() {
            let _ = tx.send(false);
        }
    }
}

impl Drop for SmooveDropService {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Check whether `port` (default 53317) is available or already bound (e.g. by standalone LocalSend).
pub fn check_port_available(port: u16) -> Result<(), String> {
    match TcpListener::bind(("0.0.0.0", port)) {
        Ok(listener) => {
            drop(listener);
            Ok(())
        }
        Err(_) => Err(format!("Port {port} is already in use (another LocalSend app may be running). Change the SmooveDrop port in Settings.")),
    }
}

/// Broadcast a single LocalSend v2 multicast announcement across all active IPv4 NICs.
pub fn send_multicast_announce(cfg: &LanShareCfg) -> Result<(), String> {
    broadcast_announce(cfg, true)
}

/// Parse a raw LocalSend v2 JSON announcement packet into a `Peer`.
pub fn parse_peer_announcement(json: &str, ip: &str) -> Option<Peer> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let alias = v.get("alias")?.as_str()?.to_string();
    let fingerprint = v.get("fingerprint")?.as_str()?.to_string();
    let device_model = v.get("deviceModel").and_then(|x| x.as_str()).unwrap_or("Device").to_string();
    let device_type = v.get("deviceType").and_then(|x| x.as_str()).unwrap_or("mobile").to_string();
    let https = v.get("protocol").and_then(|x| x.as_str()).is_some_and(|p| p.eq_ignore_ascii_case("https"));
    let port = v.get("port").and_then(|x| x.as_u64()).map(|n| n as u16).unwrap_or(DEFAULT_PORT);
    Some(Peer { alias, device_model, device_type, fingerprint, ip: ip.into(), port, https })
}

// ---------------------------------------------------------------------------
// TLS Identity & Crypto
// ---------------------------------------------------------------------------

#[allow(deprecated)]
fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn ensure_crypto_provider() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

fn ensure_tls_identity(path: &Path) -> Result<TlsIdentity, String> {
    if let Ok(pem_bytes) = std::fs::read(path) {
        if let Ok(id) = parse_tls_identity(&pem_bytes) {
            return Ok(id);
        }
    }
    let certified = rcgen::generate_simple_self_signed(vec!["smoovedrop.local".into(), "localhost".into()]).map_err(|e| format!("TLS cert generation failed: {e}"))?;
    let cert_pem = certified.cert.pem();
    let key_pem = certified.key_pair.serialize_pem();
    let combined = format!("{cert_pem}\n{key_pem}");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = smooth_core::store::write_atomic(path, combined.as_bytes());
    parse_tls_identity(combined.as_bytes())
}

fn parse_tls_identity(pem_bytes: &[u8]) -> Result<TlsIdentity, String> {
    let mut cert_reader = std::io::Cursor::new(pem_bytes);
    let cert_der = rustls_pemfile::certs(&mut cert_reader).filter_map(|r| r.ok()).next().ok_or_else(|| "Missing certificate in smoovedrop.pem".to_string())?;
    let mut key_reader = std::io::Cursor::new(pem_bytes);
    let key = rustls_pemfile::private_key(&mut key_reader).map_err(|e| e.to_string())?.ok_or_else(|| "Missing private key in smoovedrop.pem".to_string())?;
    let fingerprint = sha256_hex(cert_der.as_ref());
    Ok(TlsIdentity { cert_der, key_der: key.secret_der().to_vec(), fingerprint })
}

fn build_server_tls(ident: &TlsIdentity) -> Result<Arc<ServerConfig>, String> {
    let key = PrivateKeyDer::try_from(ident.key_der.clone()).map_err(|e| e.to_string())?;
    let cfg = ServerConfig::builder_with_provider(ring_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![ident.cert_der.clone()], key)
        .map_err(|e| format!("TLS server config failed: {e}"))?;
    Ok(Arc::new(cfg))
}

#[derive(Debug)]
struct AcceptLanSelfSignedCert;

impl ServerCertVerifier for AcceptLanSelfSignedCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, _message: &[u8], _cert: &CertificateDer<'_>, _dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(&self, _message: &[u8], _cert: &CertificateDer<'_>, _dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::ECDSA_NISTP521_SHA512,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ED25519,
        ]
    }
}

fn build_client_tls() -> Result<Arc<ClientConfig>, String> {
    let cfg = ClientConfig::builder_with_provider(ring_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptLanSelfSignedCert))
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Pure-Rust SHA-256 hex digest (used for LocalSend v2 X.509 DER certificate fingerprint).
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

// ---------------------------------------------------------------------------
// Multi-NIC IPv4 Enumeration & UDP Multicast Discovery
// ---------------------------------------------------------------------------

/// Enumerate all active non-loopback, non-link-local IPv4 interface addresses on Windows.
fn active_ipv4_interfaces() -> Vec<Ipv4Addr> {
    use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let mut out = Vec::new();
    let mut size = 16384u32;
    let mut buf = vec![0u8; size as usize];
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let res = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
    if res != 0 {
        buf.resize(size as usize, 0);
        let res2 = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH), &mut size) };
        if res2 != 0 {
            return out;
        }
    }
    let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !cur.is_null() {
        let adapter = unsafe { &*cur };
        if adapter.OperStatus == IfOperStatusUp {
            let mut ua = adapter.FirstUnicastAddress;
            while !ua.is_null() {
                let addr = unsafe { &*ua };
                let sa = addr.Address.lpSockaddr;
                if !sa.is_null() && unsafe { (*sa).sa_family } == AF_INET {
                    let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                    let ip = Ipv4Addr::from(u32::from_be(unsafe { sin.sin_addr.S_un.S_addr }));
                    if !ip.is_loopback() && !ip.is_link_local() && !out.contains(&ip) {
                        out.push(ip);
                    }
                }
                ua = addr.Next;
            }
        }
        cur = adapter.Next;
    }
    out
}

fn bind_reusable_multicast_udp(port: u16, mcast: Ipv4Addr, ifaces: &[Ipv4Addr]) -> std::io::Result<UdpSocket> {
    use windows::Win32::Networking::WinSock::{
        bind, setsockopt, socket, WSAStartup, AF_INET, INVALID_SOCKET, IN_ADDR, IPPROTO_UDP, SOCKADDR, SOCKADDR_IN, SOCK_DGRAM, SOL_SOCKET, SO_REUSEADDR, WSADATA,
    };

    unsafe {
        let mut wsa = WSADATA::default();
        let _ = WSAStartup(0x0202, &mut wsa);
        let Ok(raw) = socket(AF_INET.0 as i32, SOCK_DGRAM, IPPROTO_UDP.0) else {
            return UdpSocket::bind(("0.0.0.0", port));
        };
        if raw == INVALID_SOCKET {
            return UdpSocket::bind(("0.0.0.0", port));
        }
        let yes: i32 = 1;
        let yes_bytes = yes.to_ne_bytes();
        let _ = setsockopt(raw, SOL_SOCKET, SO_REUSEADDR, Some(&yes_bytes));
        let mut addr = SOCKADDR_IN { sin_family: AF_INET, sin_port: port.to_be(), sin_addr: IN_ADDR::default(), sin_zero: [0; 8] };
        if bind(raw, &mut addr as *mut SOCKADDR_IN as *const SOCKADDR, std::mem::size_of::<SOCKADDR_IN>() as i32) != 0 {
            let _ = windows::Win32::Networking::WinSock::closesocket(raw);
            return UdpSocket::bind(("0.0.0.0", port));
        }
        let sock = UdpSocket::from_raw_socket(raw.0 as u64);
        if ifaces.is_empty() {
            let _ = sock.join_multicast_v4(&mcast, &Ipv4Addr::UNSPECIFIED);
        } else {
            for &ip in ifaces {
                let _ = sock.join_multicast_v4(&mcast, &ip);
            }
        }
        Ok(sock)
    }
}

fn broadcast_announce(cfg: &LanShareCfg, announce: bool) -> Result<(), String> {
    let mcast = Ipv4Addr::from_str(&cfg.multicast_addr).unwrap_or(Ipv4Addr::new(224, 0, 0, 167));
    let ann = Announcement::from_cfg(cfg, announce);
    let payload = serde_json::to_vec(&ann).map_err(|e| e.to_string())?;
    let ifaces = active_ipv4_interfaces();
    let mut sent = false;
    for ip in ifaces {
        if let Ok(sock) = UdpSocket::bind((ip, 0)) {
            let _ = sock.set_multicast_ttl_v4(4);
            if sock.send_to(&payload, SocketAddrV4::new(mcast, cfg.port)).is_ok() {
                sent = true;
            }
        }
    }
    if !sent {
        let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        let _ = sock.set_multicast_ttl_v4(4);
        sock.send_to(&payload, SocketAddrV4::new(mcast, cfg.port)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn udp_discovery_loop(shared: Arc<Shared>) {
    let cfg0 = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mcast = Ipv4Addr::from_str(&cfg0.multicast_addr).unwrap_or(Ipv4Addr::new(224, 0, 0, 167));
    let ifaces = active_ipv4_interfaces();
    let Ok(sock) = bind_reusable_multicast_udp(shared.port, mcast, &ifaces) else {
        (shared.post)(SmooveDropEvent::Error("Could not bind SmooveDrop UDP discovery port".into()));
        return;
    };

    // Immediate startup announcement so nearby iPhones/Androids see this PC right away.
    if !shared.paused.load(Ordering::Relaxed) {
        let _ = broadcast_announce(&cfg0, true);
    }

    let mut buf = [0u8; 8192];
    let mut last_prune = Instant::now();
    while !shared.stop.load(Ordering::SeqCst) {
        // Only somebody who was seen can be gone. The long one is for a wake-up that another program got.
        let alone = shared.peers.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
        let _ = sock.set_read_timeout(Some(Duration::from_secs(if alone { 300 } else { 15 })));
        if let Ok((n, src)) = sock.recv_from(&mut buf) {
            if shared.paused.load(Ordering::Relaxed) {
                continue;
            }
            if let Ok(text) = std::str::from_utf8(&buf[..n]) {
                let ip = src.ip().to_string();
                if let Some(peer) = parse_peer_announcement(text, &ip) {
                    if peer.fingerprint != shared.fingerprint {
                        let wants_reply = serde_json::from_str::<serde_json::Value>(text).ok().and_then(|v| v.get("announce").and_then(|b| b.as_bool())).unwrap_or(false);
                        upsert_peer(&shared, peer.clone());
                        if wants_reply {
                            let s = Arc::clone(&shared);
                            let _ = std::thread::Builder::new().name("smoovedrop-reply".into()).spawn(move || {
                                reply_to_peer_announcement(&s, &peer);
                            });
                        }
                    }
                }
            }
        }
        // Expire peers unseen for > 90s (zero extra traffic).
        if last_prune.elapsed() >= Duration::from_secs(15) {
            last_prune = Instant::now();
            prune_stale_peers(&shared);
        }
    }
}

/// Wake the loop that listens for announcements.
fn nudge(port: u16) {
    let _ = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).and_then(|s| s.send_to(b"-", (Ipv4Addr::LOCALHOST, port)));
}
fn upsert_peer(shared: &Shared, peer: Peer) {
    let list: Vec<Peer> = {
        let mut map = shared.peers.lock().unwrap_or_else(|e| e.into_inner());
        // From now on it looks whether they are still there.
        if map.is_empty() {
            nudge(shared.port);
        }
        map.insert(peer.fingerprint.clone(), (peer, Instant::now()));
        let mut v: Vec<Peer> = map.values().map(|(p, _)| p.clone()).collect();
        v.sort_by_key(|a| a.alias.to_lowercase());
        v
    };
    (shared.post)(SmooveDropEvent::Peers(list));
}

fn prune_stale_peers(shared: &Shared) {
    let mut map = shared.peers.lock().unwrap_or_else(|e| e.into_inner());
    let before = map.len();
    map.retain(|_, (_, seen)| seen.elapsed() < Duration::from_secs(90));
    if map.len() != before {
        let mut v: Vec<Peer> = map.values().map(|(p, _)| p.clone()).collect();
        v.sort_by_key(|a| a.alias.to_lowercase());
        drop(map);
        (shared.post)(SmooveDropEvent::Peers(v));
    }
}

/// Reply to a peer's UDP announcement via LocalSend v2 HTTP/HTTPS `/register` AND direct UDP response.
fn reply_to_peer_announcement(shared: &Shared, peer: &Peer) {
    let cfg = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let ann = Announcement::from_cfg(&cfg, false);
    let Ok(body) = serde_json::to_vec(&ann) else { return };

    // 1. Direct UDP unicast reply (fast fallback for LANs where TCP/HTTPS register is slow).
    if let Ok(ip) = IpAddr::from_str(&peer.ip) {
        if let Ok(u) = UdpSocket::bind("0.0.0.0:0") {
            let _ = u.send_to(&body, SocketAddr::new(ip, peer.port));
        }
    }

    // 2. Official LocalSend v2 POST /api/localsend/v2/register (required by iOS LocalSend!).
    let _ = client_post_json(shared, peer, "/api/localsend/v2/register", &body);
}

// ---------------------------------------------------------------------------
// Dual HTTPS + HTTP LocalSend v2 Server
// ---------------------------------------------------------------------------

fn http_accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    loop {
        // Sleeps until somebody comes, who can also be `stop`.
        let came = listener.accept();
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        match came {
            Ok((stream, addr)) => {
                let s = Arc::clone(&shared);
                let _ = std::thread::Builder::new().name("smoovedrop-conn".into()).spawn(move || {
                    handle_connection(stream, addr, s);
                });
            }
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

enum ConnStream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Read for ConnStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for ConnStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

fn handle_connection(stream: TcpStream, peer_addr: SocketAddr, shared: Arc<Shared>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(75)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let mut first = [0u8; 1];
    if stream.peek(&mut first).is_err() {
        return;
    }
    let conn = if first[0] == 0x16 {
        let Ok(sc) = ServerConnection::new(Arc::clone(&shared.server_tls)) else { return };
        ConnStream::Tls(Box::new(StreamOwned::new(sc, stream)))
    } else {
        ConnStream::Plain(stream)
    };

    let mut reader = BufReader::new(conn);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let mut headers: HashMap<String, String> = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let chunked = headers.get("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    match (method, path) {
        ("GET", "/api/localsend/v2/info") => {
            let body = device_info_json(&shared);
            let _ = write_http_response(reader.get_mut(), 200, "OK", "application/json", body.as_bytes());
        }
        ("POST", "/api/localsend/v2/register") => {
            let body_bytes = read_bounded_body(&mut reader, content_len, chunked, 64 * 1024).unwrap_or_default();
            if let Ok(text) = std::str::from_utf8(&body_bytes) {
                if let Some(peer) = parse_peer_announcement(text, &peer_addr.ip().to_string()) {
                    if peer.fingerprint != shared.fingerprint {
                        upsert_peer(&shared, peer);
                    }
                }
            }
            let resp = device_info_json(&shared);
            let _ = write_http_response(reader.get_mut(), 200, "OK", "application/json", resp.as_bytes());
        }
        ("POST", "/api/localsend/v2/prepare-upload") => {
            let body_bytes = read_bounded_body(&mut reader, content_len, chunked, 2 * 1024 * 1024).unwrap_or_default();
            handle_prepare_upload(&shared, query, &body_bytes, reader.get_mut());
        }
        ("POST", "/api/localsend/v2/upload") => {
            handle_upload(&shared, query, content_len, chunked, &mut reader);
        }
        ("POST", "/api/localsend/v2/cancel") => {
            if let Some(sid) = parse_query_param(query, "sessionId") {
                if let Some(sess) = shared.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(&sid) {
                    (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
                        session_id: sid,
                        direction: TransferDirection::Receive,
                        peer_alias: sess.sender_alias,
                        peer_model: sess.sender_model,
                        files: vec![],
                        current_file: String::new(),
                        bytes_done: sess.bytes_done,
                        bytes_total: sess.bytes_total,
                        speed_bps: 0.0,
                        status: TransferStatus::Cancelled,
                        saved_dir: default_save_dir(&shared),
                    }));
                }
            }
            let _ = write_http_response(reader.get_mut(), 200, "OK", "text/plain", b"");
        }
        _ => {
            let _ = write_http_response(reader.get_mut(), 404, "Not Found", "text/plain", b"Not Found");
        }
    }
}

fn device_info_json(shared: &Shared) -> String {
    let cfg = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let ann = Announcement::from_cfg(&cfg, false);
    serde_json::to_string(&ann).unwrap_or_else(|_| "{}".into())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareUploadReq {
    info: PrepareInfo,
    files: HashMap<String, PrepareFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareInfo {
    alias: String,
    #[serde(default)]
    device_model: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareFile {
    id: String,
    file_name: String,
    size: u64,
    #[serde(default)]
    file_type: String,
    #[serde(default)]
    preview: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PrepareUploadResp {
    session_id: String,
    files: HashMap<String, String>,
}

fn next_id(prefix: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{prefix}-{n:x}-{:x}", t & 0xFFFF_FFFF_FFFF)
}

fn handle_prepare_upload(shared: &Shared, query: &str, body: &[u8], out: &mut ConnStream) {
    let cfg = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !cfg.pin.is_empty() {
        let given = parse_query_param(query, "pin").unwrap_or_default();
        if given != cfg.pin {
            let _ = write_http_response(out, 401, "Unauthorized", "application/json", br#"{"message":"Invalid PIN"}"#);
            return;
        }
    }
    let Ok(req) = serde_json::from_slice::<PrepareUploadReq>(body) else {
        let _ = write_http_response(out, 400, "Bad Request", "application/json", br#"{"message":"Invalid JSON"}"#);
        return;
    };
    if req.files.is_empty() {
        let _ = write_http_response(out, 400, "Bad Request", "application/json", br#"{"message":"No files"}"#);
        return;
    }

    let sender_alias = req.info.alias.clone();
    let sender_model = req.info.device_model.clone().unwrap_or_else(|| "Device".into());

    // LocalSend text-only message: 1 text/plain item whose full content is in `preview`.
    if req.files.len() == 1 {
        if let Some(f) = req.files.values().next() {
            if f.file_type.eq_ignore_ascii_case("text/plain") {
                if let Some(preview) = &f.preview {
                    if preview.len() as u64 == f.size {
                        (shared.post)(SmooveDropEvent::ReceivedText { from: sender_alias, text: preview.clone() });
                        // 204 tells LocalSend the text message was received immediately with no upload needed.
                        let _ = write_http_response(out, 204, "No Content", "text/plain", b"");
                        return;
                    }
                }
            }
        }
    }

    let session_id = next_id("sd");
    let mut files_list: Vec<TransferFile> = Vec::with_capacity(req.files.len());
    let mut token_map: HashMap<String, String> = HashMap::new();
    let mut sess_files: HashMap<String, (TransferFile, String)> = HashMap::new();
    let mut total_bytes = 0u64;

    for (fid, pf) in req.files {
        let tf = TransferFile { id: if pf.id.is_empty() { fid.clone() } else { pf.id }, name: sanitize_filename(&pf.file_name), size: pf.size, mime: pf.file_type, preview: pf.preview };
        total_bytes = total_bytes.saturating_add(tf.size);
        let tok = next_id("tk");
        token_map.insert(tf.id.clone(), tok.clone());
        sess_files.insert(tf.id.clone(), (tf.clone(), tok));
        files_list.push(tf);
    }

    let accepted = if cfg.auto_accept {
        true
    } else {
        let (tx, rx) = mpsc::channel();
        shared.pending_offers.lock().unwrap_or_else(|e| e.into_inner()).insert(session_id.clone(), tx);
        (shared.post)(SmooveDropEvent::Incoming(IncomingOffer {
            session_id: session_id.clone(),
            sender_alias: sender_alias.clone(),
            sender_model: sender_model.clone(),
            files: files_list.clone(),
            total_bytes,
        }));
        let res = rx.recv_timeout(Duration::from_secs(60)).unwrap_or(false);
        shared.pending_offers.lock().unwrap_or_else(|e| e.into_inner()).remove(&session_id);
        res
    };

    if !accepted {
        let _ = write_http_response(out, 403, "Forbidden", "application/json", br#"{"message":"Rejected"}"#);
        return;
    }

    shared.sessions.lock().unwrap_or_else(|e| e.into_inner()).insert(
        session_id.clone(),
        PendingSession {
            sender_alias: sender_alias.clone(),
            sender_model: sender_model.clone(),
            files: sess_files,
            bytes_total: total_bytes,
            bytes_done: 0,
            started_at: Instant::now(),
            cancelled: false,
        },
    );

    (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
        session_id: session_id.clone(),
        direction: TransferDirection::Receive,
        peer_alias: sender_alias,
        peer_model: sender_model,
        files: files_list,
        current_file: String::new(),
        bytes_done: 0,
        bytes_total: total_bytes,
        speed_bps: 0.0,
        status: TransferStatus::Active,
        saved_dir: default_save_dir(shared),
    }));

    let resp = serde_json::to_string(&PrepareUploadResp { session_id, files: token_map }).unwrap_or_else(|_| "{}".into());
    let _ = write_http_response(out, 200, "OK", "application/json", resp.as_bytes());
}

fn handle_upload(shared: &Shared, query: &str, content_len: usize, chunked: bool, reader: &mut BufReader<ConnStream>) {
    let Some(sid) = parse_query_param(query, "sessionId") else {
        let _ = write_http_response(reader.get_mut(), 400, "Bad Request", "text/plain", b"Missing sessionId");
        return;
    };
    let Some(fid) = parse_query_param(query, "fileId") else {
        let _ = write_http_response(reader.get_mut(), 400, "Bad Request", "text/plain", b"Missing fileId");
        return;
    };
    let Some(tok) = parse_query_param(query, "token") else {
        let _ = write_http_response(reader.get_mut(), 400, "Bad Request", "text/plain", b"Missing token");
        return;
    };

    let (file_meta, sender_alias, sender_model, bytes_total, started_at) = {
        let map = shared.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let Some(sess) = map.get(&sid) else {
            let _ = write_http_response(reader.get_mut(), 403, "Forbidden", "text/plain", b"Unknown session");
            return;
        };
        if sess.cancelled {
            let _ = write_http_response(reader.get_mut(), 409, "Conflict", "text/plain", b"Cancelled");
            return;
        }
        let Some((meta, expected_tok)) = sess.files.get(&fid) else {
            let _ = write_http_response(reader.get_mut(), 403, "Forbidden", "text/plain", b"Unknown file");
            return;
        };
        if expected_tok != &tok {
            let _ = write_http_response(reader.get_mut(), 403, "Forbidden", "text/plain", b"Invalid token");
            return;
        }
        (meta.clone(), sess.sender_alias.clone(), sess.sender_model.clone(), sess.bytes_total, sess.started_at)
    };

    let save_dir = default_save_dir(shared);
    let _ = std::fs::create_dir_all(&save_dir);
    let out_path = unique_dest_path(Path::new(&save_dir), &file_meta.name);
    let Ok(mut out_file) = std::fs::File::create(&out_path) else {
        let _ = write_http_response(reader.get_mut(), 500, "Internal Server Error", "text/plain", b"Cannot create file");
        return;
    };

    let mut last_emit = Instant::now();
    let stream_res = stream_http_body(reader, content_len, chunked, |chunk| {
        out_file.write_all(chunk)?;
        let (done, cancelled) = {
            let mut map = shared.sessions.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(sess) = map.get_mut(&sid) {
                sess.bytes_done = sess.bytes_done.saturating_add(chunk.len() as u64);
                (sess.bytes_done, sess.cancelled)
            } else {
                (0, true)
            }
        };
        if cancelled {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "Transfer cancelled"));
        }
        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let elapsed = started_at.elapsed().as_secs_f64().max(0.05);
            (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
                session_id: sid.clone(),
                direction: TransferDirection::Receive,
                peer_alias: sender_alias.clone(),
                peer_model: sender_model.clone(),
                files: vec![file_meta.clone()],
                current_file: file_meta.name.clone(),
                bytes_done: done,
                bytes_total,
                speed_bps: done as f64 / elapsed,
                status: TransferStatus::Active,
                saved_dir: save_dir.clone(),
            }));
        }
        Ok(())
    });

    drop(out_file);
    if let Err(e) = stream_res {
        let _ = std::fs::remove_file(&out_path);
        let _ = write_http_response(reader.get_mut(), 500, "Internal Server Error", "text/plain", e.to_string().as_bytes());
        return;
    }

    let (done, all_done) = {
        let mut map = shared.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sess) = map.get_mut(&sid) {
            sess.files.remove(&fid);
            let done = sess.bytes_done;
            let all_done = sess.files.is_empty();
            if all_done {
                map.remove(&sid);
            }
            (done, all_done)
        } else {
            (bytes_total, true)
        }
    };

    let elapsed = started_at.elapsed().as_secs_f64().max(0.05);
    (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
        session_id: sid,
        direction: TransferDirection::Receive,
        peer_alias: sender_alias,
        peer_model: sender_model,
        files: vec![file_meta.clone()],
        current_file: file_meta.name,
        bytes_done: done,
        bytes_total,
        speed_bps: done as f64 / elapsed,
        status: if all_done { TransferStatus::Done } else { TransferStatus::Active },
        saved_dir: save_dir,
    }));

    let _ = write_http_response(reader.get_mut(), 200, "OK", "text/plain", b"");
}

fn default_save_dir(shared: &Shared) -> String {
    let custom = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).save_dir.trim().to_string();
    if !custom.is_empty() {
        return custom;
    }
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let dl = PathBuf::from(profile).join("Downloads");
        if dl.is_dir() {
            return dl.to_string_lossy().into_owned();
        }
    }
    std::env::temp_dir().to_string_lossy().into_owned()
}

fn unique_dest_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let stem = candidate.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = candidate.extension().and_then(|s| s.to_str());
    for i in 1..10_000 {
        let name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({i}).{e}"),
            _ => format!("{stem} ({i})"),
        };
        let p = dir.join(name);
        if !p.exists() {
            return p;
        }
    }
    candidate
}

fn read_bounded_body(reader: &mut BufReader<ConnStream>, content_len: usize, chunked: bool, max_bytes: usize) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    stream_http_body(reader, content_len, chunked, |chunk| {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "Body too large"));
        }
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(out)
}

fn stream_http_body(reader: &mut BufReader<ConnStream>, content_len: usize, chunked: bool, mut on_chunk: impl FnMut(&[u8]) -> std::io::Result<()>) -> std::io::Result<()> {
    let mut buf = [0u8; 32 * 1024];
    if chunked {
        loop {
            let mut size_line = String::new();
            if reader.read_line(&mut size_line)? == 0 {
                break;
            }
            let hex = size_line.split(';').next().unwrap_or("").trim();
            let mut rem = usize::from_str_radix(hex, 16).unwrap_or(0);
            if rem == 0 {
                let mut trailer = String::new();
                let _ = reader.read_line(&mut trailer);
                break;
            }
            while rem > 0 {
                let want = rem.min(buf.len());
                let n = reader.read(&mut buf[..want])?;
                if n == 0 {
                    return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "Truncated chunk"));
                }
                on_chunk(&buf[..n])?;
                rem -= n;
            }
            let mut crlf = [0u8; 2];
            let _ = reader.read_exact(&mut crlf);
        }
    } else {
        let mut rem = content_len;
        while rem > 0 {
            let want = rem.min(buf.len());
            let n = reader.read(&mut buf[..want])?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "Truncated body"));
            }
            on_chunk(&buf[..n])?;
            rem -= n;
        }
    }
    Ok(())
}

fn write_http_response(out: &mut ConnStream, code: u16, reason: &str, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    let header = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    out.write_all(header.as_bytes())?;
    if !body.is_empty() {
        out.write_all(body)?;
    }
    out.flush()
}

// ---------------------------------------------------------------------------
// Outbound LocalSend v2 Client (HTTPS & HTTP)
// ---------------------------------------------------------------------------

enum ClientConn {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Read for ClientConn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for ClientConn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

fn connect_peer(shared: &Shared, peer: &Peer) -> Result<ClientConn, String> {
    let ip: IpAddr = peer.ip.parse().map_err(|_| format!("Invalid peer IP {}", peer.ip))?;
    let stream = TcpStream::connect_timeout(&SocketAddr::new(ip, peer.port), Duration::from_secs(5)).map_err(|e| format!("Could not connect to {}: {e}", peer.alias))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(75)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    if peer.https {
        let server_name = ServerName::from(ip);
        let cc = ClientConnection::new(Arc::clone(&shared.client_tls), server_name).map_err(|e| e.to_string())?;
        Ok(ClientConn::Tls(Box::new(StreamOwned::new(cc, stream))))
    } else {
        Ok(ClientConn::Plain(stream))
    }
}

fn client_post_json(shared: &Shared, peer: &Peer, path: &str, body: &[u8]) -> Result<(u16, String), String> {
    let mut conn = connect_peer(shared, peer)?;
    let req = format!("POST {path} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", peer.ip, peer.port, body.len());
    conn.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    conn.write_all(body).map_err(|e| e.to_string())?;
    conn.flush().map_err(|e| e.to_string())?;
    read_client_response(conn)
}

fn read_client_response(conn: ClientConn) -> Result<(u16, String), String> {
    let mut reader = BufReader::new(conn);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).map_err(|e| e.to_string())?;
    let code: u16 = status_line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = String::new();
    if content_len > 0 {
        let mut buf = vec![0u8; content_len.min(1024 * 1024)];
        let _ = reader.read_exact(&mut buf);
        body = String::from_utf8_lossy(&buf).into_owned();
    } else {
        let _ = reader.read_to_string(&mut body);
    }
    Ok((code, body))
}

fn guess_mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

fn send_text_blocking(shared: &Shared, peer: &Peer, text: &str) -> Result<(), String> {
    let cfg = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let ann = Announcement::from_cfg(&cfg, false);
    let fid = "text-1";
    let payload = serde_json::json!({
        "info": {
            "alias": ann.alias,
            "version": PROTOCOL_VERSION,
            "deviceModel": ann.device_model,
            "deviceType": ann.device_type,
            "fingerprint": ann.fingerprint,
            "port": ann.port,
            "protocol": ann.protocol,
            "download": false
        },
        "files": {
            fid: {
                "id": fid,
                "fileName": "message.txt",
                "size": text.len(),
                "fileType": "text/plain",
                "preview": text
            }
        }
    });
    let body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    let (code, resp_body) = client_post_json(shared, peer, "/api/localsend/v2/prepare-upload", &body)?;
    if code == 204 || code == 200 {
        // If peer returned 200 with sessionId/token, upload the text body as well.
        if code == 200 {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp_body) {
                if let (Some(sid), Some(tok)) = (v.get("sessionId").and_then(|x| x.as_str()), v.get("files").and_then(|f| f.get(fid)).and_then(|t| t.as_str())) {
                    let path = format!("/api/localsend/v2/upload?sessionId={sid}&fileId={fid}&token={tok}");
                    let mut conn = connect_peer(shared, peer)?;
                    let req = format!("POST {path} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", peer.ip, peer.port, text.len());
                    let _ = conn.write_all(req.as_bytes());
                    let _ = conn.write_all(text.as_bytes());
                    let _ = conn.flush();
                    let _ = read_client_response(conn);
                }
            }
        }
        (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
            session_id: next_id("txt"),
            direction: TransferDirection::Send,
            peer_alias: peer.alias.clone(),
            peer_model: peer.device_model.clone(),
            files: vec![TransferFile { id: fid.into(), name: "message.txt".into(), size: text.len() as u64, mime: "text/plain".into(), preview: Some(text.into()) }],
            current_file: "message.txt".into(),
            bytes_done: text.len() as u64,
            bytes_total: text.len() as u64,
            speed_bps: 0.0,
            status: TransferStatus::Done,
            saved_dir: String::new(),
        }));
        Ok(())
    } else if code == 403 {
        Err(format!("{} declined the text", peer.alias))
    } else {
        Err(format!("{} returned HTTP {code}", peer.alias))
    }
}

fn send_files_blocking(shared: &Shared, peer: &Peer, paths: &[PathBuf]) -> Result<(), String> {
    let cfg = shared.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let ann = Announcement::from_cfg(&cfg, false);

    let mut files_json = serde_json::Map::new();
    let mut plan: Vec<(String, PathBuf, TransferFile)> = Vec::new();
    let mut total_bytes = 0u64;

    for (idx, p) in paths.iter().enumerate() {
        let Ok(meta) = std::fs::metadata(p) else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("file").to_string();
        let fid = format!("f{idx}");
        let mime = guess_mime(p).to_string();
        let size = meta.len();
        total_bytes = total_bytes.saturating_add(size);
        files_json.insert(
            fid.clone(),
            serde_json::json!({
                "id": fid,
                "fileName": name,
                "size": size,
                "fileType": mime
            }),
        );
        plan.push((fid.clone(), p.clone(), TransferFile { id: fid, name, size, mime, preview: None }));
    }

    if plan.is_empty() {
        return Err("No valid files selected".into());
    }

    let files_meta: Vec<TransferFile> = plan.iter().map(|(_, _, tf)| tf.clone()).collect();
    let temp_sid = next_id("out");
    (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
        session_id: temp_sid.clone(),
        direction: TransferDirection::Send,
        peer_alias: peer.alias.clone(),
        peer_model: peer.device_model.clone(),
        files: files_meta.clone(),
        current_file: files_meta[0].name.clone(),
        bytes_done: 0,
        bytes_total: total_bytes,
        speed_bps: 0.0,
        status: TransferStatus::PendingAccept,
        saved_dir: String::new(),
    }));

    let req_body = serde_json::json!({
        "info": {
            "alias": ann.alias,
            "version": PROTOCOL_VERSION,
            "deviceModel": ann.device_model,
            "deviceType": ann.device_type,
            "fingerprint": ann.fingerprint,
            "port": ann.port,
            "protocol": ann.protocol,
            "download": false
        },
        "files": files_json
    });
    let body_bytes = serde_json::to_vec(&req_body).map_err(|e| e.to_string())?;
    let (code, resp_body) = client_post_json(shared, peer, "/api/localsend/v2/prepare-upload", &body_bytes)?;
    if code == 403 {
        (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
            session_id: temp_sid,
            direction: TransferDirection::Send,
            peer_alias: peer.alias.clone(),
            peer_model: peer.device_model.clone(),
            files: files_meta,
            current_file: String::new(),
            bytes_done: 0,
            bytes_total: total_bytes,
            speed_bps: 0.0,
            status: TransferStatus::Rejected,
            saved_dir: String::new(),
        }));
        return Ok(());
    }
    if code != 200 {
        return Err(format!("{} returned HTTP {code}", peer.alias));
    }

    let v: serde_json::Value = serde_json::from_str(&resp_body).map_err(|e| format!("Invalid prepare-upload response: {e}"))?;
    let sid = v.get("sessionId").and_then(|x| x.as_str()).ok_or("Missing sessionId")?.to_string();
    let tokens = v.get("files").and_then(|x| x.as_object()).ok_or("Missing file tokens")?;

    let started_at = Instant::now();
    let mut bytes_done = 0u64;
    let mut last_emit = Instant::now();
    let mut buf = vec![0u8; 64 * 1024];

    for (fid, path, tf) in &plan {
        let Some(token) = tokens.get(fid).and_then(|t| t.as_str()) else { continue };
        let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut conn = connect_peer(shared, peer)?;
        let req_path = format!("/api/localsend/v2/upload?sessionId={sid}&fileId={fid}&token={token}");
        let header = format!("POST {req_path} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", peer.ip, peer.port, tf.size);
        conn.write_all(header.as_bytes()).map_err(|e| e.to_string())?;

        loop {
            if shared.outbound_cancel.load(Ordering::Relaxed) {
                let _ = client_post_json(shared, peer, &format!("/api/localsend/v2/cancel?sessionId={sid}"), b"");
                (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
                    session_id: sid,
                    direction: TransferDirection::Send,
                    peer_alias: peer.alias.clone(),
                    peer_model: peer.device_model.clone(),
                    files: files_meta,
                    current_file: tf.name.clone(),
                    bytes_done,
                    bytes_total: total_bytes,
                    speed_bps: 0.0,
                    status: TransferStatus::Cancelled,
                    saved_dir: String::new(),
                }));
                return Ok(());
            }
            let n = file.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            conn.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            bytes_done = bytes_done.saturating_add(n as u64);
            if last_emit.elapsed() >= Duration::from_millis(120) {
                last_emit = Instant::now();
                let elapsed = started_at.elapsed().as_secs_f64().max(0.05);
                (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
                    session_id: sid.clone(),
                    direction: TransferDirection::Send,
                    peer_alias: peer.alias.clone(),
                    peer_model: peer.device_model.clone(),
                    files: files_meta.clone(),
                    current_file: tf.name.clone(),
                    bytes_done,
                    bytes_total: total_bytes,
                    speed_bps: bytes_done as f64 / elapsed,
                    status: TransferStatus::Active,
                    saved_dir: String::new(),
                }));
            }
        }
        conn.flush().map_err(|e| e.to_string())?;
        let (up_code, _) = read_client_response(conn)?;
        if up_code != 200 {
            return Err(format!("Upload of {} failed (HTTP {up_code})", tf.name));
        }
    }

    let elapsed = started_at.elapsed().as_secs_f64().max(0.05);
    (shared.post)(SmooveDropEvent::Transfer(LanTransfer {
        session_id: sid,
        direction: TransferDirection::Send,
        peer_alias: peer.alias.clone(),
        peer_model: peer.device_model.clone(),
        files: files_meta,
        current_file: String::new(),
        bytes_done,
        bytes_total: total_bytes,
        speed_bps: bytes_done as f64 / elapsed,
        status: TransferStatus::Done,
        saved_dir: String::new(),
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localsend_v2_peer_announcement() {
        let raw = r#"{"alias":"Pixel 9","version":"2.0","deviceModel":"Pixel 9","deviceType":"mobile","fingerprint":"abc123","port":53317,"protocol":"https","download":false,"announce":true}"#;
        let peer = parse_peer_announcement(raw, "192.168.1.42").unwrap();
        assert_eq!(peer.alias, "Pixel 9");
        assert_eq!(peer.port, 53317);
        assert!(peer.https);
        assert_eq!(peer.ip, "192.168.1.42");
    }

    #[test]
    fn sha256_matches_standard_vector() {
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn it_lets_go_of_its_port_at_once() {
        let tmp = std::env::temp_dir().join(format!("smoovedrop-stop-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let cfg = LanShareCfg { port: 0, ..Default::default() };
        let s = SmooveDropService::start_with_cert_path(cfg, tmp.join("c.pem"), true, Arc::new(|_| {})).unwrap();
        let port = s.port();
        assert!(check_port_available(port).is_err());
        std::thread::sleep(Duration::from_millis(200));
        let shared = Arc::downgrade(&s.shared);
        drop(s);
        let since = Instant::now();
        // Both loops have ended when nobody holds it any more.
        while shared.upgrade().is_some() && since.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
        assert!(check_port_available(port).is_ok());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn localsend_v2_https_file_transfer_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("smoovedrop-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let recv_dir = tmp.join("recv");
        std::fs::create_dir_all(&recv_dir).unwrap();
        let src_file = tmp.join("hello.txt");
        let payload = b"SmooveDrop LocalSend v2 HTTPS end-to-end payload!";
        std::fs::write(&src_file, payload).unwrap();

        let (tx_a, rx_a) = mpsc::channel();
        let (tx_b, rx_b) = mpsc::channel();

        let cfg_recv =
            LanShareCfg { enabled: true, alias: "Receiver PC".into(), port: 0, https: true, auto_accept: false, save_dir: recv_dir.to_string_lossy().into_owned(), ..LanShareCfg::default() };
        let cfg_send = LanShareCfg { enabled: true, alias: "Sender iPhone".into(), port: 0, https: true, ..LanShareCfg::default() };

        let svc_recv = SmooveDropService::start_with_cert_path(
            cfg_recv,
            tmp.join("recv.pem"),
            false,
            Arc::new(move |ev| {
                let _ = tx_a.send(ev);
            }),
        )
        .unwrap();
        let svc_send = SmooveDropService::start_with_cert_path(
            cfg_send,
            tmp.join("send.pem"),
            false,
            Arc::new(move |ev| {
                let _ = tx_b.send(ev);
            }),
        )
        .unwrap();

        assert_eq!(svc_recv.fingerprint().len(), 64);

        let target_peer = Peer {
            alias: "Receiver PC".into(),
            device_model: "Windows".into(),
            device_type: "desktop".into(),
            fingerprint: svc_recv.fingerprint().to_string(),
            ip: "127.0.0.1".into(),
            port: svc_recv.port(),
            https: true,
        };
        svc_send.send_files(target_peer, vec![src_file]);

        // Wait for receiver to see IncomingOffer, then accept it!
        let mut accepted = false;
        let mut recv_done = false;
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline && !recv_done {
            if let Ok(ev) = rx_a.recv_timeout(Duration::from_millis(200)) {
                match ev {
                    SmooveDropEvent::Incoming(offer) => {
                        assert_eq!(offer.sender_alias, "Sender iPhone");
                        assert_eq!(offer.files.len(), 1);
                        svc_recv.respond_offer(&offer.session_id, true);
                        accepted = true;
                    }
                    SmooveDropEvent::Transfer(t) if t.status == TransferStatus::Done => {
                        recv_done = true;
                    }
                    _ => {}
                }
            }
        }
        assert!(accepted, "receiver should receive IncomingOffer");
        assert!(recv_done, "receiver should complete file download");

        // Wait for sender Done event too.
        let mut send_done = false;
        let deadline2 = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline2 && !send_done {
            if let Ok(SmooveDropEvent::Transfer(t)) = rx_b.recv_timeout(Duration::from_millis(200)) {
                if t.status == TransferStatus::Done {
                    send_done = true;
                }
            }
        }
        assert!(send_done, "sender should report Done");

        let received = std::fs::read(recv_dir.join("hello.txt")).unwrap();
        assert_eq!(received, payload);

        svc_send.stop();
        svc_recv.stop();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
