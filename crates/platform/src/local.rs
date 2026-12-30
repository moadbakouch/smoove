//! A program on this computer that answers other programs: just enough HTTP to ask it something. It never leaves the
//! computer, because the address is always this one.
use crate::child::{End, Leash};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often it is looked whether somebody has lost interest.
const LOOK: Duration = Duration::from_millis(150);
/// Nothing it says in one line is longer than this.
const LINE: usize = 1 << 20;

fn connect(port: u16, time: Duration) -> std::io::Result<TcpStream> {
    let s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), time)
        .or_else(|_| TcpStream::connect_timeout(&SocketAddr::from((Ipv6Addr::LOCALHOST, port)), time.min(Duration::from_millis(200))))?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(LOOK))?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?;
    Ok(s)
}
pub fn answers(port: u16) -> bool {
    connect(port, Duration::from_millis(400)).is_ok()
}

/// Reads on until there is something, the time is over or nobody wants it any more.
struct Patient<'a> {
    from: TcpStream,
    until: Instant,
    leash: &'a Leash,
    late: bool,
}
impl Read for Patient<'_> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if self.leash.is_cut() {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            if Instant::now() >= self.until {
                self.late = true;
                return Err(ErrorKind::ConnectionAborted.into());
            }
            match self.from.read(b) {
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                r => return r,
            }
        }
    }
}

fn line(r: &mut impl BufRead, out: &mut Vec<u8>) -> std::io::Result<usize> {
    out.clear();
    let n = r.take(LINE as u64).read_until(b'\n', out)?;
    if n == LINE {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(n)
}
/// What comes in pieces with their length before each, in one.
struct Pieces<R> {
    from: R,
    left: usize,
    over: bool,
}
impl<R: BufRead> Read for Pieces<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        if self.over || b.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut l = vec![];
            // The end of the last one is an empty line.
            while line(&mut self.from, &mut l)? > 0 && l.trim_ascii().is_empty() {}
            let size = String::from_utf8_lossy(&l);
            let size = size.trim().split(';').next().unwrap_or("");
            self.left = usize::from_str_radix(size, 16).map_err(|_| std::io::Error::from(ErrorKind::InvalidData))?;
            if self.left == 0 {
                self.over = true;
                return Ok(0);
            }
        }
        let most = b.len().min(self.left);
        let n = self.from.read(&mut b[..most])?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.left -= n;
        Ok(n)
    }
}

/// Ask, and pass on the answer line by line until `each` returns `false`. An error means that nobody is there.
pub fn talk(leash: &Arc<Leash>, port: u16, path: &str, body: Option<&str>, time: Duration, mut each: impl FnMut(&str) -> bool) -> std::io::Result<End> {
    let mut to = connect(port, Duration::from_millis(1500))?;
    let head = match body {
        Some(b) => format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()),
        None => format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
    };
    to.write_all(head.as_bytes())?;
    to.write_all(body.unwrap_or("").as_bytes())?;
    let mut r = BufReader::new(Patient { from: to, until: Instant::now() + time, leash, late: false });
    let mut go = || -> std::io::Result<()> {
        let mut l = vec![];
        line(&mut r, &mut l)?;
        if !l.starts_with(b"HTTP/1.") {
            return Err(ErrorKind::InvalidData.into());
        }
        let (mut pieces, mut length) = (false, None);
        while line(&mut r, &mut l)? > 0 && !l.trim_ascii().is_empty() {
            let h = String::from_utf8_lossy(&l).to_lowercase();
            match h.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())) {
                Some((k, v)) if k == "transfer-encoding" => pieces = v.contains("chunked"),
                Some((k, v)) if k == "content-length" => length = v.parse::<u64>().ok(),
                _ => {}
            }
        }
        // What went wrong is told in the same way as an answer, so the code does not matter.
        let body: Box<dyn Read + '_> = if pieces { Box::new(Pieces { from: &mut r, left: 0, over: false }) } else { Box::new((&mut r).take(length.unwrap_or(u64::MAX))) };
        let mut body = BufReader::new(body);
        while line(&mut body, &mut l)? > 0 {
            let s = String::from_utf8_lossy(&l);
            if !s.trim().is_empty() && !each(s.trim()) {
                break;
            }
        }
        Ok(())
    };
    let done = go();
    if leash.is_cut() {
        return Ok(End::Cut);
    }
    if r.get_ref().late {
        return Ok(End::Late);
    }
    // It has gone away in the middle, which whoever listens finds out from what is missing.
    Ok(End::Done(done.err().map_or(String::new(), |e| e.to_string())))
}

/// Strict HTTP GET that requires a 2xx status, complete body, and no timeout/cut/transport error.
/// Prevents cold-start 503s or timeouts from being mistaken for an empty local model list.
pub fn get_json(leash: &Arc<Leash>, port: u16, path: &str, time: Duration, max_bytes: usize) -> std::io::Result<String> {
    let mut to = connect(port, Duration::from_millis(2000))?;
    let head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    to.write_all(head.as_bytes())?;
    let mut r = BufReader::new(Patient { from: to, until: Instant::now() + time, leash, late: false });
    let mut l = vec![];
    line(&mut r, &mut l)?;
    let status_line = String::from_utf8_lossy(&l);
    let status: u16 = status_line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| std::io::Error::from(ErrorKind::InvalidData))?;
    if !(200..300).contains(&status) {
        return Err(std::io::Error::other(format!("HTTP {status}")));
    }
    let (mut pieces, mut length) = (false, None);
    while line(&mut r, &mut l)? > 0 && !l.trim_ascii().is_empty() {
        let h = String::from_utf8_lossy(&l).to_lowercase();
        match h.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())) {
            Some((k, v)) if k == "transfer-encoding" => pieces = v.contains("chunked"),
            Some((k, v)) if k == "content-length" => length = v.parse::<u64>().ok(),
            _ => {}
        }
    }
    let mut body_reader: Box<dyn Read + '_> = if pieces { Box::new(Pieces { from: &mut r, left: 0, over: false }) } else { Box::new((&mut r).take(length.unwrap_or(u64::MAX))) };
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = body_reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        let room = max_bytes.saturating_sub(out.len());
        if n > room {
            return Err(std::io::Error::new(ErrorKind::InvalidData, "response exceeds size limit"));
        }
        out.extend_from_slice(&buf[..n]);
    }
    drop(body_reader);
    if leash.is_cut() {
        return Err(std::io::Error::from(ErrorKind::Interrupted));
    }
    if r.get_ref().late {
        return Err(std::io::Error::from(ErrorKind::TimedOut));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Somebody who answers one question like this, bit by bit.
    fn server(parts: &'static [&'static str], wait: u64) -> (u16, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
            let (mut all, mut b) = (vec![], [0u8; 4096]);
            while let Ok(n) = s.read(&mut b) {
                if n == 0 {
                    break;
                }
                all.extend_from_slice(&b[..n]);
                if all.ends_with(b"}") {
                    break;
                }
            }
            for p in parts {
                if s.write_all(p.as_bytes()).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(wait));
            }
            String::from_utf8_lossy(&all).into_owned()
        });
        (port, t)
    }
    fn ask(port: u16, leash: &Arc<Leash>, time: u64) -> (Vec<String>, End) {
        let mut said = vec![];
        let e = talk(leash, port, "/api/chat", Some("{\"q\":1}"), Duration::from_millis(time), |l| {
            said.push(l.to_string());
            true
        });
        (said, e.unwrap())
    }

    #[test]
    fn an_answer_in_pieces_is_put_together() {
        // A line can end in the middle of a piece, and a piece in the middle of a line or of a letter.
        let (port, t) = server(&["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n", "5\r\n{\"a\":\r\n", "4\r\n1}\n{\r\n", "6;x=y\r\n\"b\":2}\r\n", "1\r\n\n\r\n0\r\n\r\n"], 30);
        let (said, end) = ask(port, &Leash::new().unwrap(), 5000);
        assert_eq!((said, end), (vec!["{\"a\":1}".to_string(), "{\"b\":2}".into()], End::Done(String::new())));
        let asked = t.join().unwrap();
        assert!(asked.starts_with("POST /api/chat HTTP/1.1") && asked.contains("Content-Length: 7") && asked.ends_with("{\"q\":1}"));
    }
    #[test]
    fn an_answer_with_a_length_ends_there() {
        let (port, _t) = server(&["HTTP/1.1 404 Not Found\r\ncontent-length: 13\r\n\r\n{\"error\":\"x\"}and more"], 400);
        assert_eq!(ask(port, &Leash::new().unwrap(), 5000), (vec!["{\"error\":\"x\"}".to_string()], End::Done(String::new())));
    }
    #[test]
    fn it_can_be_stopped_and_does_not_wait_forever() {
        let (port, _t) = server(&["HTTP/1.1 200 OK\r\n\r\n", "a\n", "b\n", "c\n", "d\n"], 900);
        let l = Leash::new().unwrap();
        let c = l.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            c.cut();
        });
        let since = Instant::now();
        assert_eq!(ask(port, &l, 60_000).1, End::Cut);
        assert!(since.elapsed() < Duration::from_millis(1500));
        let (port, _t) = server(&["HTTP/1.1 200 OK\r\n\r\n", ""], 2000);
        assert_eq!(ask(port, &Leash::new().unwrap(), 400).1, End::Late);
    }
    #[test]
    fn nonsense_and_nobody_are_told_apart() {
        let (port, _t) = server(&["HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n"], 0);
        assert!(matches!(ask(port, &Leash::new().unwrap(), 3000), (v, End::Done(e)) if v.is_empty() && !e.is_empty()));
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(!answers(port));
        assert!(talk(&Leash::new().unwrap(), port, "/", None, Duration::from_secs(1), |_| true).is_err());
    }
}
