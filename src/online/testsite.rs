//! A made-up site on this computer, for tests of reading online: the pages of the mock source
//! in `testdata`, and a server that answers with whatever a test wants.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

/// What the site answers to one request.
pub(super) struct Reply {
    pub(super) status: u16,
    pub(super) kind: &'static str,
    pub(super) body: Vec<u8>,
    pub(super) headers: Vec<(&'static str, String)>,
}

impl Reply {
    pub(super) fn html(body: &str) -> Self {
        Self::ok("text/html", body.as_bytes().to_vec())
    }

    pub(super) fn picture(width: u32, height: u32) -> Self {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("a picture in memory");
        Self::ok("image/png", png)
    }

    pub(super) fn status(status: u16) -> Self {
        Self {
            status,
            kind: "text/plain",
            body: b"no".to_vec(),
            headers: Vec::new(),
        }
    }

    pub(super) fn text(body: &str) -> Self {
        Self::ok("text/plain", body.as_bytes().to_vec())
    }

    fn ok(kind: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            kind,
            body,
            headers: Vec::new(),
        }
    }
}

/// Starts a site on a free port that answers each request path with `answer`, and tells the port.
pub(super) fn serve(answer: impl Fn(&str) -> Reply + Send + 'static) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = listener.local_addr().expect("an address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let path = read_path(&stream);
            write_reply(stream, &answer(&path));
        }
    });
    port
}

fn read_path(stream: &std::net::TcpStream) -> String {
    let mut line = String::new();
    let Ok(clone) = stream.try_clone() else {
        return line;
    };
    let mut reader = BufReader::new(clone);
    let _ = reader.read_line(&mut line);
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) <= 2 {
            break;
        }
    }
    line.split_whitespace().nth(1).unwrap_or("/").to_string()
}

fn write_reply(mut stream: std::net::TcpStream, reply: &Reply) {
    let mut head = format!(
        "HTTP/1.1 {} Reply\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.kind,
        reply.body.len()
    );
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&reply.body);
}

/// What the mock source finds on the site of `serve_mock_site`.
pub(super) fn mock_answer(path: &str) -> Reply {
    if path.starts_with("/search") || path.starts_with("/popular") {
        Reply::html(
            r#"<a class="m" data-key="1" data-cover="/cover.png">Tom &amp; Jerry</a>
            <a class="m" data-key="2">Other</a><a class="next" href="?">Next</a>"#,
        )
    } else if path == "/m/1" {
        Reply::html(
            r#"<p class="desc">A cat and a mouse.</p><span class="author">Ann</span>
            <ul><li class="c" data-key="c1" data-num="1">The Start</li></ul>"#,
        )
    } else if path == "/c/c1" {
        Reply::html(r#"<img class="p" src="/p/1.png"><img class="p" src="/p/2.png">"#)
    } else if path.starts_with("/p/") {
        Reply::picture(8, 12)
    } else {
        Reply::text("missing")
    }
}

/// The site the mock source reads, with a cat, a mouse and a chapter of two pages.
pub(super) fn serve_mock_site() -> u16 {
    serve(mock_answer)
}

pub(super) fn mock_folder() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/online/testdata/mock-source")
}

/// The mock source, set to read the site on `port`.
pub(super) fn load_mock(port: u16) -> super::source::Source {
    use super::source::{Source, read_source_file, starting_settings};
    let folder = mock_folder();
    let info = read_source_file(&folder).expect("the mock source").info;
    let mut changed = std::collections::BTreeMap::new();
    changed.insert(
        "url".to_string(),
        serde_json::json!(format!("http://127.0.0.1:{port}")),
    );
    let settings = starting_settings(&folder, &info, &changed);
    Source::load(&folder, &settings).expect("the mock source loads")
}
