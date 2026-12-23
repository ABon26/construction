//! A small blocking HTTP/1.1 client (http and https) for the three things this app asks over the network: Authelia (plain
//! http inside Docker), Anthropic (https, fixed address) and recipe pages (https, address typed by a person, so the caller
//! checks it and passes the addresses to connect to: see linkfetch.rs).
//!
//! It never follows redirects and never sends a body unless it is given one. Everything is run on a worker thread.

use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;

pub trait Conn: Read + Write {}
impl<T: Read + Write> Conn for T {}

#[derive(Debug)]
pub enum NetError {
    /// The secure connection could not be made (certificate, protocol).
    Tls,
    /// Too slow.
    Slow,
    /// Anything else: refused, reset, not reachable, an answer that is not HTTP.
    Io,
}

pub fn classify(problem: &io::Error) -> NetError {
    if problem.get_ref().map(|inner| inner.is::<rustls::Error>()).unwrap_or(false) {
        return NetError::Tls;
    }
    match problem.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => NetError::Slow,
        _ => NetError::Io,
    }
}

static TLS: LazyLock<Arc<rustls::ClientConfig>> = LazyLock::new(|| {
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
});

/// Connects to the first address that answers. Reads and writes give up after `timeout` of silence.
pub fn connect(addresses: &[IpAddr], port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no address");
    for address in addresses {
        match TcpStream::connect_timeout(&SocketAddr::new(*address, port), timeout) {
            Ok(stream) => {
                stream.set_read_timeout(Some(timeout))?;
                stream.set_write_timeout(Some(timeout))?;
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(problem) => last = problem,
        }
    }
    Err(last)
}

/// Wraps a connected socket in TLS for `host` (the certificate must be valid for that name).
pub fn tls(stream: TcpStream, host: &str) -> Result<Box<dyn Conn>, NetError> {
    let name = ServerName::try_from(host.to_string()).map_err(|_| NetError::Tls)?;
    let session = rustls::ClientConnection::new(TLS.clone(), name).map_err(|_| NetError::Tls)?;
    Ok(Box::new(rustls::StreamOwned::new(session, stream)))
}

pub struct Head {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    /// Bytes of the body that arrived together with the head.
    pub leftover: Vec<u8>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

pub fn send(conn: &mut dyn Conn, host_header: &str, method: &str, target: &str, headers: &[(&str, String)], body: &[u8]) -> io::Result<()> {
    let mut text = format!("{method} {target} HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n");
    for (name, value) in headers {
        if value.contains('\r') || value.contains('\n') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad header"));
        }
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    if !body.is_empty() || method == "POST" || method == "PUT" {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    conn.write_all(text.as_bytes())?;
    conn.write_all(body)?;
    conn.flush()
}

fn read_some(conn: &mut dyn Conn, buffer: &mut [u8]) -> io::Result<usize> {
    loop {
        match conn.read(buffer) {
            Ok(count) => return Ok(count),
            Err(problem) if problem.kind() == io::ErrorKind::Interrupted => continue,
            // a server that closes without the TLS goodbye has simply finished
            Err(problem) if problem.kind() == io::ErrorKind::UnexpectedEof => return Ok(0),
            Err(problem) => return Err(problem),
        }
    }
}

pub fn read_head(conn: &mut dyn Conn) -> Result<Head, NetError> {
    let mut data: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let mut slots = [httparse::EMPTY_HEADER; 96];
        let mut parsed = httparse::Response::new(&mut slots);
        match parsed.parse(&data) {
            Ok(httparse::Status::Complete(length)) => {
                let headers = parsed
                    .headers
                    .iter()
                    .map(|h| (h.name.to_string(), String::from_utf8_lossy(h.value).trim().to_string()))
                    .collect();
                return Ok(Head { status: parsed.code.unwrap_or(0), headers, leftover: data[length..].to_vec() });
            }
            Ok(httparse::Status::Partial) => {}
            Err(_) => return Err(NetError::Io),
        }
        if data.len() > 128 * 1024 {
            return Err(NetError::Io);
        }
        let count = read_some(conn, &mut chunk).map_err(|p| classify(&p))?;
        if count == 0 {
            return Err(NetError::Io);
        }
        data.extend_from_slice(&chunk[..count]);
    }
}

pub enum BodyError {
    TooBig,
    Slow,
    Net(NetError),
}

/// Reads the body that belongs to `head`: by Content-Length, chunked, or until the server closes.
pub fn read_body(conn: &mut dyn Conn, head: &Head, max: usize, deadline: Instant) -> Result<Vec<u8>, BodyError> {
    let chunked = head.header("transfer-encoding").map(|v| v.to_ascii_lowercase().contains("chunked")).unwrap_or(false);
    let length: Option<usize> = head.header("content-length").and_then(|v| v.trim().parse().ok());
    let mut body: Vec<u8> = Vec::new();
    let mut pending: Vec<u8> = head.leftover.clone();
    let mut chunk = vec![0u8; 65536];

    // More bytes from the connection into `pending`. false = the server closed.
    let mut more = |pending: &mut Vec<u8>, conn: &mut dyn Conn| -> Result<bool, BodyError> {
        if Instant::now() > deadline {
            return Err(BodyError::Slow);
        }
        let count = read_some(conn, &mut chunk).map_err(|p| match classify(&p) {
            NetError::Slow => BodyError::Slow,
            other => BodyError::Net(other),
        })?;
        pending.extend_from_slice(&chunk[..count]);
        Ok(count > 0)
    };

    if chunked {
        loop {
            // a line with the size of the next piece
            let line_end = loop {
                if let Some(at) = pending.windows(2).position(|w| w == b"\r\n") {
                    break at;
                }
                if !more(&mut pending, conn)? {
                    return Ok(body);
                }
            };
            let size_text = String::from_utf8_lossy(&pending[..line_end]).to_string();
            let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16).map_err(|_| BodyError::Net(NetError::Io))?;
            pending.drain(..line_end + 2);
            if size == 0 {
                return Ok(body);
            }
            if body.len() + size > max {
                return Err(BodyError::TooBig);
            }
            while pending.len() < size + 2 {
                if !more(&mut pending, conn)? {
                    body.extend_from_slice(&pending);
                    return Ok(body);
                }
            }
            body.extend_from_slice(&pending[..size]);
            pending.drain(..size + 2);
        }
    }

    body.extend_from_slice(&pending);
    if body.len() > max {
        return Err(BodyError::TooBig);
    }
    loop {
        if let Some(length) = length {
            if body.len() >= length {
                body.truncate(length);
                return Ok(body);
            }
        }
        let mut next = Vec::new();
        if !more(&mut next, conn)? {
            return Ok(body);
        }
        body.extend_from_slice(&next);
        if body.len() > max {
            return Err(BodyError::TooBig);
        }
    }
}

/// Splits `scheme://host[:port]/path?query` for the addresses that are fixed in the settings.
pub struct Target {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub target: String,
}

pub fn split_url(url: &str) -> Option<Target> {
    let (scheme, rest) = url.split_once("://")?;
    let https = match scheme.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || host.starts_with('[') => (host.to_string(), port.parse::<u16>().ok()?),
        _ => (authority.to_string(), if https { 443 } else { 80 }),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']').to_string();
    if host.is_empty() {
        return None;
    }
    let target = if tail.is_empty() { "/".to_string() } else if tail.starts_with('?') { format!("/{tail}") } else { tail.to_string() };
    Some(Target { https, host, port, target })
}

/// The addresses of a host name (or an address written out), without repeats.
pub fn lookup(host: &str, port: u16) -> io::Result<Vec<IpAddr>> {
    use std::net::ToSocketAddrs;
    let mut out: Vec<IpAddr> = Vec::new();
    for address in (host, port).to_socket_addrs()? {
        if !out.contains(&address.ip()) {
            out.push(address.ip());
        }
    }
    Ok(out)
}

/// A whole small exchange with an address that is fixed in the settings: connect, send, read head and body.
/// `timeout` is the silence allowed on the socket, the whole answer must arrive within twice that.
pub fn simple_request(
    url: &Target,
    method: &str,
    headers: &[(&str, String)],
    body: &[u8],
    timeout: Duration,
    max_bytes: usize,
) -> Result<(u16, Vec<(String, String)>, Vec<u8>), BodyError> {
    let addresses = lookup(&url.host, url.port).map_err(|p| BodyError::Net(classify(&p)))?;
    let stream = connect(&addresses, url.port, timeout).map_err(|p| match classify(&p) {
        NetError::Slow => BodyError::Slow,
        other => BodyError::Net(other),
    })?;
    let mut conn: Box<dyn Conn> = if url.https { tls(stream, &url.host).map_err(BodyError::Net)? } else { Box::new(stream) };
    let default_port = if url.https { 443 } else { 80 };
    let host_header = if url.port == default_port { url.host.clone() } else { format!("{}:{}", url.host, url.port) };
    let fail = |p: io::Error| match classify(&p) {
        NetError::Slow => BodyError::Slow,
        other => BodyError::Net(other),
    };
    send(&mut *conn, &host_header, method, &url.target, headers, body).map_err(fail)?;
    let head = read_head(&mut *conn).map_err(|e| match e {
        NetError::Slow => BodyError::Slow,
        other => BodyError::Net(other),
    })?;
    let data = read_body(&mut *conn, &head, max_bytes, Instant::now() + timeout * 2)?;
    Ok((head.status, head.headers, data))
}
