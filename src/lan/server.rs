//! Answers the browsers in the home network, for as long as the window on this computer is open.

use super::access::{Access, Answer, Guesses};
use super::http::{Reply, Request, Timed, device_name};
use super::network::is_home;
use super::pages::{Format, Look, Pages, Wish};
use super::panels::Guiding;
use crate::geometry::NormRect;
use crate::history::History;
use crate::identity;
use crate::library::LibrarySettings;
use crate::library::catalog::{self, Catalog, Place};
use crate::series::order::next_in_folder;
use serde_json::json;
use std::io::BufReader;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const MOST_CONNECTIONS: usize = 64;
/// One device must not take them all. Browsers open 6 at a time.
const MOST_OF_ONE: usize = 16;
/// How long a whole question may take to come in, and a whole answer to go out.
const ASKING: Duration = Duration::from_secs(15);
const ANSWERING: Duration = Duration::from_secs(3 * 60);
/// Nobody reads any more.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A device that asked for something not longer ago is shown as reading.
const PRESENT: Duration = Duration::from_secs(5 * 60);
const LOOK_FOR_CALLERS: Duration = Duration::from_millis(10);
/// The folders are looked through again after this, once somebody opens the library.
const LOOK_AGAIN: Duration = Duration::from_secs(3 * 60);
const DAY: u32 = 24 * 60 * 60;

/// The page a comic was read to on a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reached {
    pub path: PathBuf,
    pub page: usize,
    pub pages: usize,
    /// Read while this computer was incognito.
    pub hidden: bool,
    pub at: Instant,
}

struct Device {
    key: String,
    name: &'static str,
    /// The comic it opened last.
    comic: Option<String>,
    seen: Instant,
}

enum Books {
    /// The folders are being looked through.
    Looking,
    Found(Box<Catalog>),
    Failed(String),
}

pub(super) struct Server {
    access: Mutex<Access>,
    guesses: Mutex<Guesses>,
    books: Mutex<Books>,
    /// What `books` were or are being made from, and since when.
    shared: Mutex<Option<(LibrarySettings, Instant)>>,
    pages: Pages,
    /// A copy that is kept up to date from both sides.
    history: Mutex<History>,
    incognito: AtomicBool,
    guiding: Mutex<Guiding>,
    reached: Mutex<Sender<Reached>>,
    /// Draws the window again.
    wake: Box<dyn Fn() + Send + Sync>,
    devices: Mutex<Vec<Device>>,
    addresses: Vec<SocketAddr>,
    /// Threads that still hold the port.
    listening: AtomicUsize,
    /// The devices at the other ends of the open connections.
    connections: Mutex<Vec<IpAddr>>,
    last_asked: Mutex<Instant>,
    stopped: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Server {
    /// Listens at these addresses only, on the usual port or else on the next one that is free
    /// at all of them.
    pub(super) fn start(
        homes: &[Ipv4Addr],
        access: Access,
        history: History,
        guiding: Guiding,
        reached: Sender<Reached>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Arc<Self>, String> {
        if homes.is_empty() {
            return Err("This computer is not in a home network.".into());
        }
        let first = access.port;
        let listen = |port: u16| -> Option<Vec<TcpListener>> {
            let bind = |ip: &Ipv4Addr| {
                let listener = TcpListener::bind((*ip, port)).ok()?;
                listener.set_nonblocking(true).ok()?;
                Some(listener)
            };
            homes.iter().map(bind).collect()
        };
        let listeners = (first..first.saturating_add(10)).find_map(listen);
        let listeners = listeners
            .ok_or_else(|| format!("Port {first} and the next ones are used by other programs."))?;
        let addresses = listeners.iter().map(TcpListener::local_addr);
        let addresses = addresses
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        let server = Arc::new(Self {
            access: Mutex::new(access),
            guesses: Mutex::default(),
            books: Mutex::new(Books::Looking),
            shared: Mutex::default(),
            pages: Pages::default(),
            history: Mutex::new(history),
            incognito: AtomicBool::new(false),
            guiding: Mutex::new(guiding),
            reached: Mutex::new(reached),
            wake: Box::new(wake),
            devices: Mutex::default(),
            addresses,
            listening: AtomicUsize::new(listeners.len()),
            connections: Mutex::default(),
            last_asked: Mutex::new(Instant::now()),
            stopped: AtomicBool::new(false),
        });
        for listener in listeners {
            let server = server.clone();
            std::thread::spawn(move || {
                server.listen(&listener);
                drop(listener);
                server.listening.fetch_sub(1, Ordering::Relaxed);
            });
        }
        let watched = Arc::downgrade(&server);
        std::thread::spawn(move || {
            while let Some(server) = watched.upgrade() {
                if server.is_stopped() {
                    break;
                }
                if lock(&server.last_asked).elapsed() > IDLE {
                    server.stop();
                }
                drop(server);
                std::thread::sleep(Duration::from_secs(20));
            }
        });
        Ok(server)
    }

    /// Looks for callers again and again instead of waiting for one: a listener whose network is
    /// gone would wait forever and keep the port.
    fn listen(self: &Arc<Self>, listener: &TcpListener) {
        while !self.is_stopped() {
            let Ok((stream, caller)) = listener.accept() else {
                std::thread::sleep(LOOK_FOR_CALLERS);
                continue;
            };
            let Some(connection) = Connection::begin(self, caller.ip()) else {
                continue;
            };
            std::thread::spawn(move || {
                // The device may hang up at any time.
                let _ = connection.server.serve(stream);
            });
        }
    }

    pub(super) fn stop(&self) {
        if self.stopped.swap(true, Ordering::Relaxed) {
            return;
        }
        // The next server may want the same port.
        for _ in 0..50 {
            if self.listening.load(Ordering::Relaxed) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        (self.wake)();
    }

    pub(super) fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    pub(super) fn addresses(&self) -> &[SocketAddr] {
        &self.addresses
    }

    /// Shares what is in these folders from now on.
    pub(super) fn share(self: &Arc<Self>, settings: LibrarySettings) {
        *lock(&self.books) = Books::Looking;
        self.look_through(settings);
    }

    /// Looks through the folders in the background. Until that is done the old list stays.
    fn look_through(self: &Arc<Self>, settings: LibrarySettings) {
        let since = Instant::now();
        *lock(&self.shared) = Some((settings.clone(), since));
        let server = self.clone();
        std::thread::spawn(move || {
            let found = Catalog::read(settings);
            let unsure = found.as_ref().map(Catalog::unsure).unwrap_or_default();
            if !server.replace(since, found) {
                return;
            }
            for (id, path) in unsure {
                if server.is_stopped() || !server.is_current(since) {
                    return;
                }
                if catalog::cover_of(&path, &id).is_ok()
                    && let Books::Found(catalog) = &mut *lock(&server.books)
                {
                    catalog.prove(id);
                }
            }
        });
    }

    /// Whether nothing else was shared since then.
    fn is_current(&self, since: Instant) -> bool {
        let shared = lock(&self.shared);
        shared.as_ref().is_some_and(|(_, last)| *last == since)
    }

    fn replace(&self, since: Instant, found: Result<Catalog, String>) -> bool {
        // Held until the list is there, so that a newer one does not come in between.
        let shared = lock(&self.shared);
        if shared.as_ref().is_none_or(|(_, last)| *last != since) {
            return false;
        }
        *lock(&self.books) = match found {
            Ok(catalog) => Books::Found(Box::new(catalog)),
            Err(message) => Books::Failed(message),
        };
        true
    }

    /// Comics may have been added since the folders were looked through.
    fn look_again(self: &Arc<Self>) {
        let old = lock(&self.shared).clone();
        if let Some((settings, _)) = old.filter(|(_, since)| since.elapsed() > LOOK_AGAIN) {
            self.look_through(settings);
        }
    }

    /// Takes over what was read on this computer, and its settings.
    pub(super) fn follow(&self, history: &History, incognito: bool, guiding: &Guiding) {
        lock(&self.guiding).clone_from(guiding);
        lock(&self.history).clone_from(history);
        self.incognito.store(incognito, Ordering::Relaxed);
    }

    /// The devices that read right now, each with its comic.
    pub(super) fn devices(&self) -> Vec<(&'static str, Option<String>)> {
        let devices = lock(&self.devices);
        let present = devices.iter().filter(|d| d.seen.elapsed() < PRESENT);
        present.map(|d| (d.name, d.comic.clone())).collect()
    }

    /// Locks out every device until it gives the new code.
    pub(super) fn renew(&self) -> Access {
        let mut access = lock(&self.access);
        access.renew();
        access.save();
        lock(&self.devices).clear();
        access.clone()
    }

    fn serve(self: &Arc<Self>, stream: TcpStream) -> std::io::Result<()> {
        if !is_home(stream.peer_addr()?.ip()) {
            return Ok(());
        }
        // On Windows it takes after its listener.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        let address = stream.local_addr()?.to_string();
        let mut reader = BufReader::new(Timed::new(stream.try_clone()?, ASKING));
        let Some(request) = Request::read(&mut reader)? else {
            return Ok(());
        };
        if self.is_stopped() {
            // The code it was let in with may not hold any more.
            return Ok(());
        }
        let mut out = Timed::new(stream, ANSWERING);
        if !request.is_for(&address) {
            return Reply::text("403 Forbidden", "no").send(&mut out);
        }
        let reply = match &*request.method {
            "GET" => self.get(&request),
            "POST" if request.is_from_our_page() => {
                let body = request.body(&mut reader)?;
                self.post(&request, &body)
            }
            _ => Reply::text("403 Forbidden", "no"),
        };
        out.start_over();
        reply.send(&mut out)
    }

    fn get(self: &Arc<Self>, request: &Request) -> Reply {
        match &*request.path {
            "/" => return Reply::new("text/html; charset=utf-8", include_str!("web/page.html")),
            "/page.css" => {
                return Reply::new("text/css; charset=utf-8", include_str!("web/page.css"));
            }
            "/library.js" => {
                return Reply::new("text/javascript", include_str!("web/library.js"));
            }
            "/reader.js" => {
                return Reply::new("text/javascript", include_str!("web/reader.js"));
            }
            _ => {}
        }
        if !self.meets(request) {
            return Reply::text("401 Unauthorized", "pair");
        }
        let parts: Vec<&str> = request.path.split('/').skip(1).collect();
        let answer = match parts[..] {
            ["library"] => self.library(request),
            ["cover", id] => self.cover(id),
            ["comic", id] => self.comic(id, request),
            ["comic", id, page, "stops"] => self.stops(id, page, request),
            ["comic", id, page] => self.page(id, page, request),
            _ => Err("There is nothing here.".into()),
        };
        answer.unwrap_or_else(|message| Reply::text("404 Not Found", &message))
    }

    fn post(&self, request: &Request, body: &str) -> Reply {
        if request.path == "/pair" {
            return self.pair(request, body);
        }
        if !self.meets(request) {
            return Reply::text("401 Unauthorized", "pair");
        }
        let id = request.path.strip_prefix("/place/");
        match id.map(|id| self.keep_place(id, body)) {
            Some(Ok(())) => Reply::text("200 OK", "yes"),
            Some(Err(message)) => Reply::text("404 Not Found", &message),
            None => Reply::text("404 Not Found", "There is nothing here."),
        }
    }

    /// Whether the device was let in. Notes that it is there.
    fn meets(&self, request: &Request) -> bool {
        let Some(key) = request.key().filter(|key| lock(&self.access).knows(key)) else {
            return false;
        };
        let now = Instant::now();
        *lock(&self.last_asked) = now;
        let mut devices = lock(&self.devices);
        match devices.iter_mut().find(|device| device.key == key) {
            Some(device) => device.seen = now,
            None => {
                devices.push(Device {
                    key: key.to_owned(),
                    name: device_name(request.header("user-agent")),
                    comic: None,
                    seen: now,
                });
                drop(devices);
                (self.wake)();
            }
        }
        true
    }

    fn pair(&self, request: &Request, given: &str) -> Reply {
        let mut access = lock(&self.access);
        match lock(&self.guesses).check(&access, given, Instant::now()) {
            Answer::Right => {}
            Answer::Wrong => return Reply::text("403 Forbidden", "wrong"),
            Answer::Wait => return Reply::text("429 Too Many Requests", "wait"),
        }
        // A device that is known already keeps its key.
        let known = request.key().filter(|key| access.knows(key));
        let key = match known {
            Some(key) => key.to_owned(),
            None => {
                let key = access.let_in();
                access.save();
                key
            }
        };
        let mut reply = Reply::text("200 OK", "yes");
        reply.cookie = Some(format!(
            "paneltrail={key}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Strict"
        ));
        reply
    }

    fn library(self: &Arc<Self>, request: &Request) -> Result<Reply, String> {
        self.look_again();
        let stack = request.value("stack");
        let place = Place {
            at: request.folder("at"),
            stack: (!stack.is_empty()).then_some(stack),
            find: request.value("find"),
            unread: request.value("show") == "unread",
            from: request.number("from"),
        };
        match &mut *lock(&self.books) {
            Books::Looking => Ok(Reply::json(&json!({ "looking": true }))),
            Books::Failed(message) => Err(message.clone()),
            Books::Found(catalog) => Ok(Reply::json(&catalog.shelf(&place, &lock(&self.history)))),
        }
    }

    /// The file and the title of a shared comic.
    fn find(&self, id: &str) -> Result<(PathBuf, String), String> {
        match &*lock(&self.books) {
            Books::Found(catalog) => catalog
                .find(id)
                .ok_or_else(|| "This comic is not in the library any more.".into()),
            Books::Looking => Err("The library is not ready yet.".into()),
            Books::Failed(message) => Err(message.clone()),
        }
    }

    fn cover(&self, id: &str) -> Result<Reply, String> {
        let (path, _) = self.find(id)?;
        let cover = catalog::cover_of(&path, id)?;
        Ok(Reply::new("image/jpeg", cover).kept(DAY))
    }

    fn comic(&self, id: &str, request: &Request) -> Result<Reply, String> {
        let (path, title) = self.find(id)?;
        let archive = self.pages.open(&path)?;
        identity::meet(&path);
        let info = archive.comic_info();
        let next = next_in_folder(&path).and_then(|next| match &*lock(&self.books) {
            Books::Found(catalog) => catalog.at_path(&next),
            _ => None,
        });
        let pages = archive.page_count();
        let page = lock(&self.history).start_of(&path).min(pages.max(1) - 1);
        let device = request.key().unwrap_or_default();
        let mut devices = lock(&self.devices);
        if let Some(device) = devices.iter_mut().find(|d| d.key == device) {
            device.comic = Some(title.clone());
        }
        drop(devices);
        (self.wake)();
        Ok(Reply::json(&json!({
            "id": id,
            "title": title,
            "pages": pages,
            "page": page,
            "rtl": info.is_some_and(|info| info.right_to_left),
            "strip": info.is_some_and(|info| info.long_strip),
            // Goes into the addresses of pages, which the device keeps.
            "version": crate::trim::code(),
            "next": next.map(|(id, title)| json!({ "id": id, "title": title })),
        })))
    }

    fn page(&self, id: &str, page: &str, request: &Request) -> Result<Reply, String> {
        let (path, _) = self.find(id)?;
        let page = page.parse().map_err(|_| "There is no such page.")?;
        let look = match &*request.value("look") {
            "paper" => Look::Paper,
            _ => Look::Color,
        };
        let format = match &*request.value("as") {
            "jpeg" => Format::Jpeg,
            _ => Format::WebP,
        };
        let wish = Wish::new(request.number("w"), request.number("h"), look, format);
        let wish = match part_of(&request.value("part")) {
            Some(part) => wish.cut_to(part),
            None => wish,
        };
        let picture = self.pages.picture(&path, page, wish)?;
        Ok(Reply::new(format.mime(), picture.to_vec()).kept(DAY))
    }

    /// Where the guided view stops on a page.
    fn stops(&self, id: &str, page: &str, request: &Request) -> Result<Reply, String> {
        let (path, _) = self.find(id)?;
        let page = page.parse().map_err(|_| "There is no such page.")?;
        let rtl = request.value("rtl") == "yes";
        let guiding = lock(&self.guiding).clone();
        let (stops, problem) = self.pages.stops(&path, page, &guiding, rtl)?;
        let stops: Vec<[f32; 4]> = stops.iter().map(|s| [s.x0, s.y0, s.x1, s.y1]).collect();
        Ok(Reply::json(&json!({ "stops": stops, "problem": problem })))
    }

    fn keep_place(&self, id: &str, page: &str) -> Result<(), String> {
        let (path, _) = self.find(id)?;
        let pages = self.pages.open(&path)?.page_count();
        let page: usize = page.parse().map_err(|_| "There is no such page.")?;
        let reached = Reached {
            page: page.min(pages.max(1) - 1),
            path,
            pages,
            hidden: self.incognito.load(Ordering::Relaxed),
            at: Instant::now(),
        };
        lock(&self.history).visit(&reached.path, reached.page, pages, reached.hidden);
        let _ = lock(&self.reached).send(reached);
        (self.wake)();
        Ok(())
    }
}

/// A connection that counts as open until this is dropped, also when answering it went wrong.
struct Connection {
    server: Arc<Server>,
    from: IpAddr,
}

impl Connection {
    /// Nothing if there are too many already.
    fn begin(server: &Arc<Server>, from: IpAddr) -> Option<Self> {
        let mut open = lock(&server.connections);
        let own = open.iter().filter(|other| **other == from).count();
        if open.len() >= MOST_CONNECTIONS || own >= MOST_OF_ONE {
            return None;
        }
        open.push(from);
        let server = server.clone();
        Some(Self { server, from })
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut open = lock(&self.server.connections);
        if let Some(at) = open.iter().position(|other| *other == self.from) {
            open.swap_remove(at);
        }
    }
}

/// The part of a page a device asks for, as four numbers from 0 to 1.
fn part_of(text: &str) -> Option<NormRect> {
    let numbers: Result<Vec<f32>, _> = text.split(',').map(str::parse).collect();
    match numbers.ok()?[..] {
        [x0, y0, x1, y1] if [x0, y0, x1, y1].iter().all(|v| v.is_finite()) => {
            Some(NormRect::new(x0, y0, x1, y1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests;
