//! Just enough HTTP for the page in the browser: one request for each connection.

use std::io::{BufRead as _, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// A connection that has so much time for all that goes over it: one that sends or takes a byte
/// now and then does not hold it forever.
pub(super) struct Timed {
    stream: TcpStream,
    time: Duration,
    until: Instant,
}

impl Timed {
    pub(super) fn new(stream: TcpStream, time: Duration) -> Self {
        Self {
            stream,
            time,
            until: Instant::now() + time,
        }
    }

    /// Gives it all the time again.
    pub(super) fn start_over(&mut self) {
        self.until = Instant::now() + self.time;
    }

    fn left(&self) -> std::io::Result<Option<Duration>> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        Ok(Some(left))
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.stream.flush()
    }
}

const MOST_HEAD: u64 = 16 * 1024;

pub(super) struct Request {
    pub(super) method: String,
    pub(super) path: String,
    query: String,
    headers: Vec<(String, String)>,
}

impl Request {
    /// The next request, or nothing if the other side sends something else.
    pub(super) fn read<R: Read>(reader: &mut BufReader<R>) -> std::io::Result<Option<Self>> {
        let mut lines = Vec::new();
        let mut head = reader.take(MOST_HEAD);
        loop {
            let mut line = String::new();
            if head.read_line(&mut line)? == 0 {
                return Ok(None);
            }
            let line = line.trim_end().to_owned();
            if line.is_empty() {
                break;
            }
            lines.push(line);
        }
        let mut first = lines.first().map_or("", |l| l).split(' ');
        let (Some(method), Some(path)) = (first.next(), first.next()) else {
            return Ok(None);
        };
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let headers = lines[1..].iter().filter_map(|line| line.split_once(':'));
        Ok(Some(Self {
            method: method.to_owned(),
            path: path.to_owned(),
            query: query.to_owned(),
            headers: headers
                .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
                .collect(),
        }))
    }

    pub(super) fn header(&self, name: &str) -> &str {
        let mut headers = self.headers.iter();
        let found = headers.find(|(n, _)| n.eq_ignore_ascii_case(name));
        found.map_or("", |(_, value)| value)
    }

    /// The key a device was given when it was let in.
    pub(super) fn key(&self) -> Option<&str> {
        let mut cookies = self.header("cookie").split(';');
        cookies.find_map(|cookie| cookie.trim().strip_prefix("paneltrail="))
    }

    /// Whether it was sent to this address, and not through a name that some other site made
    /// up for it.
    pub(super) fn is_for(&self, address: &str) -> bool {
        self.header("host") == address
    }

    /// Whether the page that asks came from here, and not from some other site that the device
    /// has open.
    pub(super) fn is_from_our_page(&self) -> bool {
        let host = self.header("host");
        !host.is_empty() && self.header("origin").strip_prefix("http://") == Some(host)
    }

    /// A value behind the question mark; empty if it is not there.
    pub(super) fn value(&self, name: &str) -> String {
        let mut values = self
            .query
            .split('&')
            .filter_map(|part| part.split_once('='));
        let found = values.find(|(n, _)| *n == name);
        found.map_or_else(String::new, |(_, value)| decoded(value))
    }

    pub(super) fn number(&self, name: &str) -> usize {
        self.value(name).parse().unwrap_or(0)
    }

    /// A short text sent along, such as the code.
    pub(super) fn body<R: Read>(&self, reader: &mut BufReader<R>) -> std::io::Result<String> {
        const MOST: usize = 64;
        let length: usize = self.header("content-length").parse().unwrap_or(0);
        let mut body = vec![0; length.min(MOST)];
        reader.read_exact(&mut body)?;
        Ok(String::from_utf8_lossy(&body).trim().to_owned())
    }

    pub(super) fn folder(&self, name: &str) -> PathBuf {
        PathBuf::from(self.value(name))
    }
}

/// Undoes what `encodeURIComponent` does.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%');
        let code = code.and_then(|code| std::str::from_utf8(code).ok());
        match code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What is sent back.
pub(super) struct Reply {
    pub(super) status: &'static str,
    kind: &'static str,
    /// Seconds the device may keep it.
    keep: u32,
    pub(super) cookie: Option<String>,
    body: Vec<u8>,
}

impl Reply {
    pub(super) fn new(kind: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: "200 OK",
            kind,
            keep: 0,
            cookie: None,
            body: body.into(),
        }
    }

    pub(super) fn text(status: &'static str, text: &str) -> Self {
        Self {
            status,
            ..Self::new("text/plain; charset=utf-8", text)
        }
    }

    pub(super) fn json(value: &impl serde::Serialize) -> Self {
        match serde_json::to_vec(value) {
            Ok(body) => Self::new("application/json", body),
            Err(e) => Self::text("500 Internal Server Error", &e.to_string()),
        }
    }

    pub(super) fn kept(self, seconds: u32) -> Self {
        Self {
            keep: seconds,
            ..self
        }
    }

    pub(super) fn send(&self, out: &mut impl Write) -> std::io::Result<()> {
        let keep = match self.keep {
            0 => "no-store".to_owned(),
            seconds => format!("private, max-age={seconds}"),
        };
        let cookie = self.cookie.as_ref();
        let cookie = cookie.map_or_else(String::new, |c| format!("Set-Cookie: {c}\r\n"));
        write!(
            out,
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nCache-Control: {keep}\r\n{cookie}\
             X-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n\
             Referrer-Policy: no-referrer\r\n\
             Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' \
             'unsafe-inline'; img-src 'self' data:; connect-src 'self'\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.status,
            self.kind,
            self.body.len()
        )?;
        out.write_all(&self.body)?;
        out.flush()
    }
}

/// A short name from what a browser says about itself.
pub(super) fn device_name(agent: &str) -> &'static str {
    let has = |words: &[&str]| words.iter().any(|word| agent.contains(word));
    if has(&["Tizen", "Web0S", "SMART-TV", "SmartTV", "BRAVIA", "AFT"]) {
        "TV"
    } else if has(&["Kindle", "Kobo", "PocketBook", "Tolino", "tolino", "BOOX"]) {
        "E-reader"
    } else if has(&["iPad"]) {
        "iPad"
    } else if has(&["iPhone"]) {
        "iPhone"
    } else if has(&["Android"]) && has(&["Mobile"]) {
        "Android phone"
    } else if has(&["Android"]) {
        "Android tablet or TV"
    } else if has(&["Windows"]) {
        "Windows computer"
    } else if has(&["Macintosh"]) {
        "Mac or iPad"
    } else if has(&["Linux"]) {
        "Linux computer"
    } else {
        "A device"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> Request {
        let mut reader = BufReader::new(text.as_bytes());
        Request::read(&mut reader).unwrap().unwrap()
    }

    #[test]
    fn a_device_that_sends_a_byte_now_and_then_is_hung_up_on() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut device = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (stream, _) = listener.accept().unwrap();
        std::thread::spawn(move || {
            while device.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let start = Instant::now();
        let mut reader = BufReader::new(Timed::new(stream, Duration::from_millis(200)));
        assert!(Request::read(&mut reader).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn other_sites_are_turned_away() {
        let from = |origin: &str| {
            request(&format!(
                "POST /pair HTTP/1.1\r\nHost: 192.168.1.5:8420\r\nOrigin: {origin}\r\n\r\n"
            ))
        };
        assert!(from("http://192.168.1.5:8420").is_from_our_page());
        assert!(!from("http://example.com").is_from_our_page());
        assert!(!request("POST /pair HTTP/1.1\r\nHost: a\r\n\r\n").is_from_our_page());
        assert!(!request("POST /pair HTTP/1.1\r\n\r\n").is_from_our_page());
        assert!(from("x").is_for("192.168.1.5:8420"));
        assert!(
            !request("GET / HTTP/1.1\r\nHost: evil.example:8420\r\n\r\n")
                .is_for("192.168.1.5:8420")
        );
    }

    #[test]
    fn values_and_cookies_are_found() {
        let request = request(
            "GET /library?at=Nowo%C5%9Bci%2FDC%201&from=60&bad=%zz HTTP/1.1\r\n\
             cookie: a=b; paneltrail=12ab; c=d\r\n\r\n",
        );
        assert_eq!(request.path, "/library");
        assert_eq!(request.value("at"), "Nowości/DC 1");
        assert_eq!(request.number("from"), 60);
        assert_eq!(request.value("bad"), "%zz");
        assert_eq!(request.value("none"), "");
        assert_eq!(request.key(), Some("12ab"));
    }

    /// Whatever is sent, reading it and asking about it does not panic.
    #[test]
    fn noise_is_not_a_request_that_breaks_anything() {
        let pieces: [&[u8]; 18] = [
            b"GET ",
            b"POST ",
            b"/",
            b"?",
            b"&",
            b"=",
            b"%",
            b"%f",
            b"%zz",
            b"%ff",
            b":",
            b";",
            b"\r\n",
            b"\n",
            b" ",
            b"\xff\xfe",
            b"\0",
            b"paneltrail=",
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut roll = |sides: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % sides as u64) as usize
        };
        for _ in 0..5_000 {
            let mut text = Vec::new();
            for _ in 0..roll(60) {
                text.extend_from_slice(pieces[roll(pieces.len())]);
            }
            text.extend_from_slice(b"\r\n\r\n");
            let mut reader = BufReader::new(text.as_slice());
            let Ok(Some(request)) = Request::read(&mut reader) else {
                continue;
            };
            for name in ["", "a", "b", "at", "part"] {
                request.value(name);
                request.number(name);
                request.folder(name);
            }
            request.key();
            request.is_from_our_page();
            request.is_for("1.2.3.4:5");
            let _ = request.body(&mut reader);
        }
    }
}
