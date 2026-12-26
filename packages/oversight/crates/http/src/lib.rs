//! A minimal blocking HTTP/1.1 client: one request per connection
//! (`Connection: close`), over a unix socket or TCP. Enough for the Docker
//! Engine API (JSON answers, chunked bodies, the multiplexed log stream) and
//! the telemetry backends' query APIs on the environment's internal network;
//! no TLS (a remote engine or backend goes through a tunnel or a proxy, §8).
use std::io::{Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    #[cfg(unix)]
    Unix(String),
    Tcp(String),
}

impl Endpoint {
    /// `unix:///var/run/docker.sock`, `tcp://host:2375` or `http://host:2375`.
    pub fn parse(s: &str) -> Result<Self, String> {
        if let Some(path) = s.strip_prefix("unix://") {
            #[cfg(unix)]
            return Ok(Endpoint::Unix(path.to_owned()));
            #[cfg(not(unix))]
            return Err(format!("unix sockets aren't available here: {path}"));
        }
        for prefix in ["tcp://", "http://"] {
            if let Some(addr) = s.strip_prefix(prefix) {
                return Ok(Endpoint::Tcp(addr.trim_end_matches('/').to_owned()));
            }
        }
        Err(format!(
            "endpoint `{s}`: unix://PATH, tcp://HOST:PORT or http://HOST:PORT"
        ))
    }
}

pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

const TIMEOUT: Duration = Duration::from_secs(30);

pub fn request(ep: &Endpoint, method: &str, path: &str) -> Result<Response, String> {
    request_with(ep, method, path, &[], TIMEOUT)
}

/// A request with headers of its own (each `name`, `value`; an empty value
/// is left out) and a timeout for connecting, writing and reading.
pub fn request_with(
    ep: &Endpoint,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<Response, String> {
    let host = match ep {
        #[cfg(unix)]
        Endpoint::Unix(_) => "localhost",
        Endpoint::Tcp(a) => a.as_str(),
    };
    let req = text(host, method, path, headers);
    let raw = match ep {
        #[cfg(unix)]
        Endpoint::Unix(p) => {
            let mut s = UnixStream::connect(p).map_err(|e| format!("{p}: {e}"))?;
            s.set_read_timeout(Some(timeout))
                .map_err(|e| e.to_string())?;
            s.set_write_timeout(Some(timeout))
                .map_err(|e| e.to_string())?;
            exchange(&mut s, &req)?
        }
        Endpoint::Tcp(a) => {
            let addr = std::net::ToSocketAddrs::to_socket_addrs(a.as_str())
                .map_err(|e| format!("{a}: {e}"))?
                .next()
                .ok_or_else(|| format!("{a}: no address"))?;
            let mut s =
                TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("{a}: {e}"))?;
            s.set_read_timeout(Some(timeout))
                .map_err(|e| e.to_string())?;
            s.set_write_timeout(Some(timeout))
                .map_err(|e| e.to_string())?;
            exchange(&mut s, &req)?
        }
    };
    parse(&raw)
}

/// A request over a way of its own (a socket of another machine): `send` gives the bytes and reads the answer until its end.
pub fn request_over(
    method: &str,
    path: &str,
    send: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<Response, String> {
    parse(&send(text("localhost", method, path, &[]).as_bytes())?)
}

fn text(host: &str, method: &str, path: &str, headers: &[(&str, &str)]) -> String {
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: oversight\r\nAccept: application/json\r\n"
    );
    for (name, value) in headers.iter().filter(|(_, v)| !v.is_empty()) {
        req.push_str(&format!("{name}: {value}\r\n"));
    }
    req.push_str("Connection: close\r\nContent-Length: 0\r\n\r\n");
    req
}

fn exchange(s: &mut (impl Read + Write), req: &str) -> Result<Vec<u8>, String> {
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut raw = vec![];
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    Ok(raw)
}

pub fn parse(raw: &[u8]) -> Result<Response, String> {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("no end of headers")?;
    let head = String::from_utf8_lossy(&raw[..end]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|c| c.parse().ok())
        .ok_or("no status line")?;
    let chunked = lines.any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    let body = &raw[end + 4..];
    let body = if chunked {
        dechunk(body)?
    } else {
        body.to_vec()
    };
    Ok(Response { status, body })
}

fn dechunk(mut b: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    loop {
        let eol = b.windows(2).position(|w| w == b"\r\n").ok_or("bad chunk")?;
        let size_text = String::from_utf8_lossy(&b[..eol]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| format!("bad chunk size {size_text}"))?;
        b = &b[eol + 2..];
        if size == 0 {
            return Ok(out);
        }
        if b.len() < size {
            return Err("truncated chunk".into());
        }
        out.extend_from_slice(&b[..size]);
        b = b.get(size + 2..).unwrap_or_default();
    }
}

/// Percent-encodes a query value.
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_chunked_answers() {
        let r = parse(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n[1]")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((r.status, r.body.as_slice()), (200, b"[1]".as_slice()));
        let r = parse(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n[1,\r\n2\r\n2]\r\n0\r\n\r\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(r.body, b"[1,2]");
        assert_eq!(
            parse(b"HTTP/1.1 204 No Content\r\n\r\n").map(|r| r.status),
            Ok(204)
        );
    }

    #[test]
    fn endpoints_and_encoding() {
        assert_eq!(
            Endpoint::parse("tcp://h:2375/"),
            Ok(Endpoint::Tcp("h:2375".into()))
        );
        assert!(Endpoint::parse("ftp://x").is_err());
        assert_eq!(
            encode(r#"{"a":["b=c"]}"#),
            "%7B%22a%22%3A%5B%22b%3Dc%22%5D%7D"
        );
    }
}
