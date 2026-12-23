//! Talks to a real server on this computer, as a browser would.

use super::*;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

struct Rig {
    root: PathBuf,
    server: Arc<Server>,
    access: Access,
    reached: Receiver<Reached>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.server.stop();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn guiding() -> Guiding {
    Guiding::of(&crate::state::AppSettings::default())
}

fn write_comic(path: &Path, pages: usize) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for page in 0..pages {
        zip.start_file(format!("{page:02}.png"), stored).unwrap();
        let picture = image::RgbImage::from_pixel(400, 600, image::Rgb([page as u8 * 40, 90, 160]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        zip.write_all(bytes.get_ref()).unwrap();
    }
    zip.finish().unwrap();
}

impl Rig {
    fn new(name: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("paneltrail-lan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (shared, private) = (root.join("shared"), root.join("private"));
        std::fs::create_dir_all(&shared).unwrap();
        std::fs::create_dir_all(&private).unwrap();
        write_comic(&shared.join(format!("{name} 1.cbz")), 4);
        write_comic(&shared.join(format!("{name} 2.cbz")), 2);
        write_comic(&private.join(format!("{name} secret.cbz")), 3);
        let access = Access {
            // Far from the usual one, which may be in use on this computer.
            port: 18_420,
            ..Access::default()
        };
        let (send, reached) = channel();
        let history = History::default();
        let homes = [Ipv4Addr::LOCALHOST];
        let server =
            Server::start(&homes, access.clone(), history, guiding(), send, || {}).unwrap();
        server.share(
            LibrarySettings {
                folders: vec![shared, private.clone()],
                private: vec![private],
                stacks: false,
                ..LibrarySettings::default()
            }
            .shared(),
        );
        Self {
            root,
            server,
            access,
            reached,
        }
    }

    fn address(&self) -> SocketAddr {
        self.server.addresses()[0]
    }

    /// The head and the body of the answer.
    fn send(&self, request: &str) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(self.address()).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8(answer[..end].to_vec()).unwrap();
        (head, answer[end + 4..].to_vec())
    }

    fn get(&self, path: &str, cookie: &str) -> (String, Vec<u8>) {
        let host = self.address();
        self.send(&format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nCookie: {cookie}\r\n\r\n"
        ))
    }

    fn post(&self, path: &str, cookie: &str, body: &str) -> (String, Vec<u8>) {
        let (host, length) = (self.address(), body.len());
        self.send(&format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
             Cookie: {cookie}\r\nContent-Length: {length}\r\n\r\n{body}"
        ))
    }

    fn pair(&self) -> String {
        let (head, _) = self.post("/pair", "", &self.access.code);
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        let cookie = head.split("Set-Cookie: ").nth(1).unwrap();
        cookie.split(';').next().unwrap().to_owned()
    }

    /// The list of comics, once the folders are looked through.
    fn library(&self, cookie: &str) -> serde_json::Value {
        for _ in 0..200 {
            let (_, body) = self.get("/library", cookie);
            let shelf: serde_json::Value = serde_json::from_slice(&body).unwrap();
            if shelf.get("looking").is_none() {
                return shelf;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the library is never ready");
    }
}

#[test]
fn a_comic_is_picked_and_read() {
    let rig = Rig::new("Picked");
    let cookie = rig.pair();
    let shelf = rig.library(&cookie);
    assert_eq!(shelf["total"], 2);
    assert_eq!(shelf["entries"][0]["title"], "Picked 1");
    let id = shelf["entries"][0]["id"].as_str().unwrap();

    let (_, body) = rig.get(&format!("/comic/{id}"), &cookie);
    let comic: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!((&comic["pages"], &comic["page"]), (&4.into(), &0.into()));
    assert_eq!(comic["next"]["title"], "Picked 2");

    let (head, body) = rig.get(&format!("/comic/{id}/1?w=200&h=0&as=webp"), &cookie);
    assert!(
        head.contains("image/webp") && head.contains("max-age"),
        "{head}"
    );
    let page = image::load_from_memory(&body).unwrap();
    assert_eq!((page.width(), page.height()), (200, 300));
    let (head, _) = rig.get(&format!("/comic/{id}/9?w=200&h=0"), &cookie);
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    // A page of one color is a single stop.
    let (_, body) = rig.get(&format!("/comic/{id}/1/stops"), &cookie);
    let found: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(found["stops"], json!([[0.0, 0.0, 1.0, 1.0]]));
    let part = "part=0.5,0,1,0.5";
    let (_, body) = rig.get(&format!("/comic/{id}/1?w=1920&h=1080&{part}"), &cookie);
    let panel = image::load_from_memory(&body).unwrap();
    assert_eq!((panel.width(), panel.height()), (200, 300));

    let (head, _) = rig.post(&format!("/place/{id}"), &cookie, "1");
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    let reached = rig.reached.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((reached.page, reached.pages, reached.hidden), (1, 4, false));
    let shelf = rig.library(&cookie);
    assert_eq!(shelf["begun"][0]["title"], "Picked 1");
    assert_eq!(rig.server.devices().len(), 1);
}

#[test]
fn strangers_get_nothing() {
    let rig = Rig::new("Strangers");
    let cookie = rig.pair();
    rig.library(&cookie);
    for path in [
        "/library",
        "/cover/1",
        "/comic/1",
        "/comic/1/0",
        "/comic/1/0/stops",
    ] {
        let (head, _) = rig.get(path, "paneltrail=0000");
        assert!(head.starts_with("HTTP/1.1 401"), "{path}: {head}");
    }
    let (head, _) = rig.post("/pair", "", "not it");
    assert!(head.starts_with("HTTP/1.1 403"), "{head}");
    // Another name for this address, and a page of another site.
    let (head, _) = rig.send("GET / HTTP/1.1\r\nHost: evil.example\r\n\r\n");
    assert!(head.starts_with("HTTP/1.1 403"), "{head}");
    let (host, code) = (rig.address(), &rig.access.code);
    let (head, _) = rig.send(&format!(
        "POST /pair HTTP/1.1\r\nHost: {host}\r\nOrigin: http://evil.example\r\n\
         Content-Length: 6\r\n\r\n{code}"
    ));
    assert!(head.starts_with("HTTP/1.1 403"), "{head}");
    // A comic in a folder that is not shared, even if its id is known.
    let private = rig.root.join("private").join("Strangers secret.cbz");
    let id = identity::comic_id(&private);
    let (head, _) = rig.get(&format!("/comic/{id}"), &cookie);
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    rig.server.renew();
    let (head, _) = rig.get("/library", &cookie);
    assert!(head.starts_with("HTTP/1.1 401"), "{head}");
}

#[test]
fn the_port_is_free_again_after_stopping() {
    let rig = Rig::new("Port");
    let address = rig.address();
    rig.server.stop();
    assert!(rig.server.is_stopped());
    // The system may give the port to another test for a moment.
    let start = std::time::Instant::now();
    while let Err(e) = TcpListener::bind(address) {
        assert!(start.elapsed().as_secs() < 10, "{e}");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Serves a real library for trying the page out in a browser on this computer:
/// `PANELTRAIL_TEST_LIBRARY=path/to/comics cargo test serve_a_library -- --ignored --nocapture`
#[test]
#[ignore]
fn serve_a_library() {
    let Some(folder) = std::env::var_os("PANELTRAIL_TEST_LIBRARY") else {
        return;
    };
    let access = Access::default();
    let (send, reached) = channel();
    let homes = [Ipv4Addr::LOCALHOST];
    let history = History::default();
    let server = Server::start(&homes, access.clone(), history, guiding(), send, || {}).unwrap();
    server.share(LibrarySettings {
        folders: vec![folder.into()],
        by_folder: true,
        ..LibrarySettings::default()
    });
    println!(
        "http://{}/#k={} or {}",
        server.addresses()[0],
        access.key,
        access.code
    );
    while let Ok(place) = reached.recv_timeout(Duration::from_secs(600)) {
        println!("{place:?}");
    }
}

/// Odd and hostile requests from a device that was let in get an answer, and the server goes on
/// answering after them.
#[test]
fn odd_requests_do_no_harm() {
    let rig = Rig::new("Odd");
    let cookie = rig.pair();
    let shelf = rig.library(&cookie);
    let id = shelf["entries"][0]["id"].as_str().unwrap().to_owned();
    let paths = [
        format!("/comic/{id}/18446744073709551615"),
        format!("/comic/{id}/-1"),
        format!("/comic/{id}/99999999999999999999999"),
        format!("/comic/{id}/0?w=18446744073709551615&h=18446744073709551615"),
        format!("/comic/{id}/0?w=-5&h=abc&as=gif&look=x"),
        format!("/comic/{id}/0?part=NaN,0,1,1"),
        format!("/comic/{id}/0?part=inf,0,1,1"),
        format!("/comic/{id}/0?part=1e30,-1e30,-7,3"),
        format!("/comic/{id}/0?part=1,1,1,1"),
        format!("/comic/{id}/0?part=0.5,0.5,0.5,0.5&w=1&h=1"),
        format!("/comic/{id}/0?part=,,,"),
        format!("/comic/{id}/0?part=%00%ff%"),
        format!("/comic/{id}/99/stops?rtl=yes"),
        "/comic/../../../etc/passwd".to_owned(),
        "/cover/..%2F..%2Fsecret".to_owned(),
        "/library?at=..%2F..%2F&from=18446744073709551615&find=%".to_owned(),
        "/library?at=C:%5CWindows&stack=%ff%fe".to_owned(),
        "/comic//".to_owned(),
        "//".to_owned(),
        format!("/comic/{id}/0/stops/more"),
    ];
    for path in &paths {
        let (head, _) = rig.get(path, &cookie);
        assert!(head.starts_with("HTTP/1.1 "), "{path}: {head}");
        assert!(!head.starts_with("HTTP/1.1 5"), "{path}: {head}");
    }
    for body in [
        "",
        "-1",
        "18446744073709551615",
        "99999999999999999999",
        "x",
    ] {
        let (head, _) = rig.post(&format!("/place/{id}"), &cookie, body);
        assert!(head.starts_with("HTTP/1.1 "), "{body}: {head}");
    }
    // Requests that are not HTTP, or stop in the middle: the server just hangs up.
    for garbage in [
        "\r\n\r\n",
        "GET\r\n\r\n",
        "\u{0}\u{1}\u{2}\r\n\r\n",
        "GET / HTTP/1.1\r\nHost",
    ] {
        let mut stream = TcpStream::connect(rig.address()).unwrap();
        stream.write_all(garbage.as_bytes()).unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
    }
    // A head that never ends is cut off.
    let mut stream = TcpStream::connect(rig.address()).unwrap();
    let endless = format!("GET / HTTP/1.1\r\nX: {}\r\n", "a".repeat(64 * 1024));
    let _ = stream.write_all(endless.as_bytes());
    drop(stream);

    let (head, _) = rig.get(&format!("/comic/{id}/0?w=200&h=0"), &cookie);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
}
