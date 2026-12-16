//! One installed Aidoku source: its program, run in a WebAssembly sandbox, and what it says about
//! itself. A source is not to leave the thread that loaded it.

use super::error::{OnlineError, Result};
use super::host::{self, DefaultValue, StoreItem, UserDefaults, WasmEnv};
use super::types::{
    Chapter, FilterValue, Listing, Manga, MangaPageResult, Page, PageContext, SourceId,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use wasmer::{FunctionEnv, Instance, Module, Store, Value};

/// What `source.json` says about a source.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct SourceFile {
    pub info: SourceInfo,
    pub listings: Vec<StaticListing>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceInfo {
    pub id: SourceId,
    pub name: String,
    pub version: i64,
    pub url: Option<String>,
    pub urls: Option<Vec<String>>,
    pub languages: Vec<String>,
    pub content_rating: Option<i64>,
    pub config: Option<SourceConfig>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SourceConfig {
    pub language_select_type: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct StaticListing {
    pub id: String,
    pub name: String,
}

impl SourceInfo {
    pub fn base_url(&self) -> Option<&str> {
        self.url
            .as_deref()
            .or_else(|| self.urls.as_ref()?.first().map(String::as_str))
    }

    /// The setting a source reads its languages from, if it has more than one.
    pub fn language_key(&self) -> Option<&'static str> {
        if self.languages.len() < 2 {
            return None;
        }
        let single = self
            .config
            .as_ref()
            .and_then(|c| c.language_select_type.as_deref())
            == Some("single");
        Some(if single { "language" } else { "languages" })
    }
}

pub fn read_source_file(folder: &Path) -> Result<SourceFile> {
    let text = std::fs::read_to_string(folder.join("source.json"))
        .map_err(|e| OnlineError::File(format!("Cannot read source.json: {e}")))?;
    serde_json::from_str(&text)
        .map_err(|e| OnlineError::Unreadable(format!("Broken source.json: {e}")))
}

/// The settings of a source as they start out: the defaults in its `settings.json`, then the
/// languages, then what the user changed.
pub fn starting_settings(
    folder: &Path,
    info: &SourceInfo,
    changed: &BTreeMap<String, serde_json::Value>,
) -> BTreeMap<String, serde_json::Value> {
    let mut settings = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string(folder.join("settings.json"))
        && let Ok(serde_json::Value::Array(items)) = serde_json::from_str(&text)
    {
        collect_defaults(&items, &mut settings);
    }
    if let Some(key) = info.language_key() {
        let language = if info.languages.iter().any(|l| l == "en") {
            "en".to_string()
        } else {
            info.languages[0].clone()
        };
        let value = if key == "language" {
            serde_json::Value::String(language)
        } else {
            serde_json::json!([language])
        };
        settings.insert(key.to_string(), value);
    }
    for (key, value) in changed {
        settings.insert(key.clone(), value.clone());
    }
    settings
}

fn collect_defaults(items: &[serde_json::Value], out: &mut BTreeMap<String, serde_json::Value>) {
    for item in items {
        if let Some(children) = item.get("items").and_then(|i| i.as_array()) {
            collect_defaults(children, out);
        }
        let Some(key) = item.get("key").and_then(|k| k.as_str()) else {
            continue;
        };
        let kind = item.get("type").and_then(|t| t.as_str()).unwrap_or("");
        let value = item.get("default").cloned().or_else(|| {
            // A list to pick from starts at its first entry.
            matches!(kind, "select" | "picker")
                .then(|| item.get("values")?.as_array()?.first().cloned())
                .flatten()
        });
        if let Some(value) = value {
            out.insert(key.to_string(), value);
        }
    }
}

fn to_default(value: &serde_json::Value) -> Option<DefaultValue> {
    use serde_json::Value as J;
    Some(match value {
        J::Bool(b) => DefaultValue::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => DefaultValue::Int(i32::try_from(i).ok()?),
            None => DefaultValue::Float(n.as_f64()? as f32),
        },
        J::String(s) => DefaultValue::String(s.clone()),
        J::Array(items) => DefaultValue::StringArray(
            items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect(),
        ),
        _ => return None,
    })
}

/// A request for a picture, as a source wants it sent.
#[derive(Clone, Debug)]
pub struct ImageRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

pub fn plain_request(info: &SourceInfo, url: &str) -> ImageRequest {
    let mut headers = vec![(
        "User-Agent".to_string(),
        host::libs::DEFAULT_USER_AGENT.to_string(),
    )];
    if let Some(base) = info.base_url() {
        headers.push((
            "Referer".to_string(),
            format!("{}/", base.trim_end_matches('/')),
        ));
    }
    ImageRequest {
        url: url.to_string(),
        headers,
    }
}

/// A title as a person writes it: sites often leave line breaks and runs of spaces around it.
fn tidy(text: &mut String) {
    if text.contains(char::is_whitespace) {
        *text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    }
}

fn tidy_page(mut page: MangaPageResult) -> MangaPageResult {
    for manga in &mut page.entries {
        tidy(&mut manga.title);
    }
    page
}

pub struct Source {
    pub file: SourceFile,
    folder: std::path::PathBuf,
    store: Store,
    env: FunctionEnv<WasmEnv>,
    instance: Instance,
}

impl Source {
    pub fn load(folder: &Path, settings: &BTreeMap<String, serde_json::Value>) -> Result<Self> {
        let file = read_source_file(folder)?;
        let bytes = std::fs::read(folder.join("main.wasm"))
            .map_err(|e| OnlineError::File(format!("Cannot read main.wasm: {e}")))?;
        let mut store = Store::default();
        let module = Module::new(&store, bytes)
            .map_err(|e| OnlineError::Unreadable(format!("Not a source: {e}")))?;
        let mut defaults = UserDefaults::new();
        for (key, value) in settings {
            if let Some(value) = to_default(value) {
                defaults.set(key.clone(), value);
            }
        }
        let env = FunctionEnv::new(
            &mut store,
            WasmEnv {
                defaults,
                ..WasmEnv::new()
            },
        );
        let mut imports = host::generate_imports(&mut store, &env);
        host::fill_missing(&mut store, &module, &mut imports);
        let instance = Instance::new(&mut store, &module, &imports)
            .map_err(|e| OnlineError::Source(format!("Cannot start the source: {e}")))?;
        let memory = instance
            .exports
            .get_memory("memory")
            .map_err(|e| OnlineError::Source(format!("The source has no memory: {e}")))?
            .clone();
        env.as_mut(&mut store).memory = Some(memory);
        let mut source = Self {
            file,
            folder: folder.to_path_buf(),
            store,
            env,
            instance,
        };
        if source.has("start") {
            source.call_raw("start", &[])?;
        }
        Ok(source)
    }

    pub fn has(&self, name: &str) -> bool {
        self.instance.exports.get_function(name).is_ok()
    }

    fn call_raw(&mut self, name: &str, args: &[Value]) -> Result<Box<[Value]>> {
        let function = self
            .instance
            .exports
            .get_function(name)
            .map_err(|_| OnlineError::Source(format!("The source cannot do {name}")))?
            .clone();
        function.call(&mut self.store, args).map_err(|e| {
            let said = self.env.as_ref(&self.store).stdout.trim().to_string();
            let said = said.lines().last().unwrap_or_default().to_string();
            OnlineError::Source(if said.is_empty() {
                format!("The source failed: {e}")
            } else {
                format!("The source failed: {said}")
            })
        })
    }

    /// Calls a function that answers with a packed result, and unpacks it.
    fn call<T: serde::de::DeserializeOwned>(&mut self, name: &str, args: &[Value]) -> Result<T> {
        let bytes = self.call_bytes(name, args)?;
        postcard::from_bytes(&bytes)
            .map_err(|e| OnlineError::Source(format!("Cannot read what {name} gave: {e}")))
    }

    /// Calls a function that answers with a packed result, and gives the packed bytes.
    fn call_bytes(&mut self, name: &str, args: &[Value]) -> Result<Vec<u8>> {
        let answer = self.call_raw(name, args)?;
        let Some(Value::I32(pointer)) = answer.first().cloned() else {
            return Err(OnlineError::Source(format!("{name} gave no answer")));
        };
        if pointer < 0 {
            return Err(OnlineError::Source(self.error_text(pointer)));
        }
        let bytes = self.read_result(pointer as u32);
        if self.has("free_result") {
            let _ = self.call_raw("free_result", &[Value::I32(pointer)]);
        }
        bytes
    }

    fn read_result(&self, pointer: u32) -> Result<Vec<u8>> {
        let env = self.env.as_ref(&self.store);
        let len = env
            .read_u32(&self.store, pointer)
            .map_err(OnlineError::Source)? as i32;
        if len == -1 {
            let message_len = env
                .read_u32(&self.store, pointer + 8)
                .map_err(OnlineError::Source)?;
            let message = message_len
                .checked_sub(12)
                .map(|n| env.read_bytes(&self.store, pointer + 12, n))
                .transpose()
                .map_err(OnlineError::Source)?
                .unwrap_or_default();
            return Err(OnlineError::Source(
                String::from_utf8_lossy(&message).into_owned(),
            ));
        }
        let len = u32::try_from(len)
            .ok()
            .and_then(|l| l.checked_sub(8))
            .ok_or_else(|| OnlineError::Source("A broken answer".into()))?;
        env.read_bytes(&self.store, pointer + 8, len)
            .map_err(OnlineError::Source)
    }

    fn error_text(&self, code: i32) -> String {
        let said = self.env.as_ref(&self.store).stdout.trim().to_string();
        match said.lines().last() {
            Some(line) if !line.is_empty() => line.to_string(),
            _ => format!("The source answered with error {code}"),
        }
    }

    fn put(&mut self, item: StoreItem) -> i32 {
        self.env.as_mut(&mut self.store).store.store(item)
    }

    fn put_packed<T: serde::Serialize>(&mut self, value: &T) -> Result<i32> {
        let bytes = postcard::to_allocvec(value).map_err(|e| OnlineError::Source(e.to_string()))?;
        Ok(self.put(StoreItem::Encoded(bytes)))
    }

    fn drop_item(&mut self, rid: i32) {
        self.env.as_mut(&mut self.store).store.remove(rid);
    }

    pub fn search(
        &mut self,
        query: &str,
        page: i32,
        filters: &[FilterValue],
    ) -> Result<MangaPageResult> {
        let query = self.put(StoreItem::String(query.to_string()));
        let filters = self.put_packed(&filters)?;
        let result = self.call(
            "get_search_manga_list",
            &[Value::I32(query), Value::I32(page), Value::I32(filters)],
        );
        self.drop_item(query);
        self.drop_item(filters);
        result.map(tidy_page)
    }

    /// The filters the source offers for its search: those in its `filters.json`, then those it
    /// gives itself. A source that cannot give its own still has the first.
    pub fn filters(&mut self) -> Vec<super::filters::Filter> {
        let mut list = std::fs::read(self.folder.join("filters.json"))
            .map(|bytes| super::filters::from_json(&bytes))
            .unwrap_or_default();
        if self.has("get_filters")
            && let Ok(bytes) = self.call_bytes("get_filters", &[])
            && let Ok(more) = super::filters::from_packed(&bytes)
        {
            super::filters::merge(&mut list, more);
        }
        list
    }

    /// The lists of manga the source offers, such as "Popular".
    pub fn listings(&mut self) -> Vec<Listing> {
        let mut listings: Vec<Listing> = self
            .file
            .listings
            .iter()
            .map(|l| Listing {
                id: l.id.clone(),
                name: l.name.clone(),
                ..Default::default()
            })
            .collect();
        if self.has("get_listings")
            && let Ok(more) = self.call::<Vec<Listing>>("get_listings", &[])
        {
            for listing in more {
                if !listings.iter().any(|l| l.id == listing.id) {
                    listings.push(listing);
                }
            }
        }
        if !self.has("get_manga_list") {
            listings.clear();
        }
        listings
    }

    pub fn manga_list(&mut self, listing: &Listing, page: i32) -> Result<MangaPageResult> {
        let rid = self.put_packed(listing)?;
        let result = self.call("get_manga_list", &[Value::I32(rid), Value::I32(page)]);
        self.drop_item(rid);
        result.map(tidy_page)
    }

    /// The manga with its details and chapters filled in.
    pub fn manga_details(&mut self, manga: &Manga) -> Result<Manga> {
        let rid = self.put_packed(manga)?;
        let result = self.call::<Manga>(
            "get_manga_update",
            &[Value::I32(rid), Value::I32(1), Value::I32(1)],
        );
        self.drop_item(rid);
        let mut filled = manga.clone();
        let mut got = result?;
        tidy(&mut got.title);
        tidy(&mut filled.title);
        filled.title = if got.title.is_empty() {
            filled.title
        } else {
            got.title
        };
        filled.cover = got.cover.or(filled.cover);
        filled.authors = got.authors.or(filled.authors);
        filled.artists = got.artists.or(filled.artists);
        filled.description = got.description.or(filled.description);
        filled.url = got.url.or(filled.url);
        filled.tags = got.tags.or(filled.tags);
        filled.status = got.status;
        filled.content_rating = got.content_rating;
        filled.viewer = got.viewer;
        filled.chapters = got.chapters.or(filled.chapters);
        Ok(filled)
    }

    pub fn pages(&mut self, manga: &Manga, chapter: &Chapter) -> Result<Vec<Page>> {
        let mut bare = manga.clone();
        bare.chapters = None;
        let manga_rid = self.put_packed(&bare)?;
        let chapter_rid = self.put_packed(chapter)?;
        let result = self.call(
            "get_page_list",
            &[Value::I32(manga_rid), Value::I32(chapter_rid)],
        );
        self.drop_item(manga_rid);
        self.drop_item(chapter_rid);
        result
    }

    /// How to ask for a picture: as the source wants it, or plainly with its site as referer.
    pub fn image_request(&mut self, url: &str, context: Option<&PageContext>) -> ImageRequest {
        let fallback = plain_request(&self.file.info, url);
        let plain = || fallback.clone();
        if !self.has("get_image_request") {
            return plain();
        }
        let Ok(url_rid) = self.put_packed(&url.to_string()) else {
            return plain();
        };
        let context_rid = match context.map(|c| self.put_packed(c)) {
            Some(Ok(rid)) => rid,
            _ => -1,
        };
        let result = self.call::<i32>(
            "get_image_request",
            &[Value::I32(url_rid), Value::I32(context_rid)],
        );
        self.drop_item(url_rid);
        if context_rid >= 0 {
            self.drop_item(context_rid);
        }
        let Ok(request_rid) = result else {
            return plain();
        };
        let env = self.env.as_mut(&mut self.store);
        let request = env
            .store
            .get_mut(request_rid)
            .and_then(|item| item.as_request())
            .map(|r| ImageRequest {
                url: r.url.as_ref().map_or(url.to_string(), |u| u.to_string()),
                headers: r
                    .headers
                    .iter()
                    .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_string())))
                    .collect(),
            });
        env.store.remove(request_rid);
        let mut request = request.unwrap_or_else(plain);
        if let Some(base) = self.file.info.base_url()
            && !request
                .headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("referer"))
        {
            request.headers.push((
                "Referer".to_string(),
                format!("{}/", base.trim_end_matches('/')),
            ));
        }
        if !request
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
        {
            request.headers.push((
                "User-Agent".to_string(),
                host::libs::DEFAULT_USER_AGENT.to_string(),
            ));
        }
        request
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up site on this computer, for the mock source in `testdata`.
    fn serve_mock_site() -> u16 {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut line = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let _ = reader.read_line(&mut line);
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) <= 2 {
                        break;
                    }
                }
                let path = line.split_whitespace().nth(1).unwrap_or("/").to_string();
                let html = |body: &str| (b"text/html".as_slice(), body.as_bytes().to_vec());
                let (kind, body) = if path.starts_with("/search") || path.starts_with("/popular") {
                    html(
                        r#"<a class="m" data-key="1" data-cover="/cover.png">Tom &amp; Jerry</a>
                        <a class="m" data-key="2">Other</a><a class="next" href="?">Next</a>"#,
                    )
                } else if path == "/m/1" {
                    html(
                        r#"<p class="desc">A cat and a mouse.</p><span class="author">Ann</span>
                        <ul><li class="c" data-key="c1" data-num="1">The Start</li></ul>"#,
                    )
                } else if path == "/c/c1" {
                    html(r#"<img class="p" src="/p/1.png"><img class="p" src="/p/2.png">"#)
                } else if path.starts_with("/p/") {
                    let mut png = Vec::new();
                    image::RgbaImage::from_pixel(8, 12, image::Rgba([200, 30, 30, 255]))
                        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                        .unwrap();
                    (b"image/png".as_slice(), png)
                } else {
                    (b"text/plain".as_slice(), b"missing".to_vec())
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    String::from_utf8_lossy(kind),
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        port
    }

    fn mock_folder() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/online/testdata/mock-source")
    }

    #[test]
    fn imports_not_offered_answer_with_an_error() {
        let wat = r#"(module
            (import "canvas" "new_context" (func $ctx (param f32 f32) (result i32)))
            (memory (export "memory") 1)
            (func (export "try") (result i32) (call $ctx (f32.const 1) (f32.const 2))))"#;
        let mut store = Store::default();
        let module = Module::new(&store, wat).unwrap();
        let env = FunctionEnv::new(&mut store, WasmEnv::new());
        let mut imports = host::generate_imports(&mut store, &env);
        host::fill_missing(&mut store, &module, &mut imports);
        let instance = Instance::new(&mut store, &module, &imports).unwrap();
        let answer = instance
            .exports
            .get_function("try")
            .unwrap()
            .call(&mut store, &[])
            .unwrap();
        assert_eq!(answer[0], Value::I32(-1));
    }

    #[test]
    fn settings_start_from_the_defaults() {
        let folder = mock_folder();
        let info = read_source_file(&folder).unwrap().info;
        assert_eq!(info.id, "en.mock");
        let settings = starting_settings(&folder, &info, &BTreeMap::new());
        assert_eq!(settings["url"], "http://127.0.0.1:1");
        let mut changed = BTreeMap::new();
        changed.insert("url".to_string(), serde_json::json!("http://x"));
        assert_eq!(
            starting_settings(&folder, &info, &changed)["url"],
            "http://x"
        );
    }

    #[test]
    fn runs_a_source_from_search_to_saved_chapter() {
        let port = serve_mock_site();
        let folder = mock_folder();
        let info = read_source_file(&folder).unwrap().info;
        let mut changed = BTreeMap::new();
        changed.insert(
            "url".to_string(),
            serde_json::json!(format!("http://127.0.0.1:{port}")),
        );
        let settings = starting_settings(&folder, &info, &changed);
        let mut source = Source::load(&folder, &settings).unwrap();

        let listings = source.listings();
        assert_eq!(listings.len(), 1);
        let popular = source.manga_list(&listings[0], 1).unwrap();
        assert_eq!(popular.entries.len(), 2);

        let found = source.search("tom", 1, &[]).unwrap();
        assert!(found.has_next_page);
        let manga = &found.entries[0];
        assert_eq!(manga.title, "Tom & Jerry");
        assert_eq!(
            manga.cover.as_deref(),
            Some(format!("http://127.0.0.1:{port}/cover.png").as_str())
        );

        let manga = source.manga_details(manga).unwrap();
        assert_eq!(manga.description.as_deref(), Some("A cat and a mouse."));
        assert_eq!(manga.authors, Some(vec!["Ann".to_string()]));
        let chapters = manga.chapters.clone().unwrap();
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].label(), "Ch. 1 - The Start");

        let pages = source.pages(&manga, &chapters[0]).unwrap();
        assert_eq!(pages.len(), 2);

        let out = std::env::temp_dir().join(format!("pt-mock-{}", std::process::id()));
        let saved =
            crate::online::fetch::save_chapter(&mut source, &manga, &chapters[0], &out, &|_, _| {})
                .unwrap();
        assert_eq!(saved, out.join("Tom & Jerry").join("Ch. 1 - The Start.cbz"));
        let archive = crate::archive::ComicArchive::open(&saved).unwrap();
        assert_eq!(archive.page_count(), 2);
        assert_eq!(archive.load_page(1).unwrap().dimensions(), (8, 12));
        let info = archive.comic_info().unwrap();
        assert_eq!(info.series.as_deref(), Some("Tom & Jerry"));
        assert_eq!(info.number.as_deref(), Some("1"));
        let _ = std::fs::remove_dir_all(&out);

        // Read while it arrives: the reader opens the chapter before its pages are in.
        let streamed_out = out.with_extension("stream");
        let (sender, receiver) = std::sync::mpsc::channel::<std::path::PathBuf>();
        let reader = std::thread::spawn(move || {
            let path = receiver.recv().unwrap();
            let archive = crate::archive::ComicArchive::open(&path).unwrap();
            assert_eq!(archive.page_count(), 2);
            assert_eq!(
                archive.comic_info().unwrap().series.as_deref(),
                Some("Tom & Jerry")
            );
            archive.load_page(1).unwrap().dimensions()
        });
        let stop = std::sync::atomic::AtomicBool::new(false);
        let saved = crate::online::fetch::stream_chapter(
            &mut source,
            "en.mock-test",
            &manga,
            &chapters[0],
            &streamed_out,
            &stop,
            &|path| sender.send(path).unwrap(),
            &|_, _| {},
        )
        .unwrap()
        .expect("not stopped");
        assert_eq!(reader.join().unwrap(), (8, 12));
        assert_eq!(
            crate::archive::ComicArchive::open(&saved)
                .unwrap()
                .page_count(),
            2
        );
        let _ = std::fs::remove_dir_all(&streamed_out);
    }

    /// Runs an unpacked source against its site:
    /// `PANELTRAIL_TEST_SOURCE=<Payload folder> cargo test real_source -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a source and the network"]
    fn real_source() {
        let Some(folder) = std::env::var_os("PANELTRAIL_TEST_SOURCE") else {
            return;
        };
        let folder = std::path::PathBuf::from(folder);
        let info = read_source_file(&folder).unwrap().info;
        let settings = starting_settings(&folder, &info, &BTreeMap::new());
        let mut source = Source::load(&folder, &settings).unwrap();
        let listings = source.listings();
        println!(
            "listings: {:?}",
            listings.iter().map(|l| &l.name).collect::<Vec<_>>()
        );
        let query = std::env::var("PANELTRAIL_TEST_QUERY").unwrap_or_else(|_| "girl".into());
        let found = source.search(&query, 1, &[]).unwrap();
        println!(
            "found {} (more: {})",
            found.entries.len(),
            found.has_next_page
        );
        let manga = found.entries.first().expect("nothing found");
        println!("first: {} ({})", manga.title, manga.key);
        let manga = source.manga_details(manga).unwrap();
        let chapters = manga.chapters.clone().unwrap_or_default();
        println!("chapters: {}", chapters.len());
        let chapter = chapters.iter().find(|c| !c.locked).expect("no chapter");
        println!("chapter: {}", chapter.label());
        let folder = std::env::temp_dir().join("pt-real-source");
        let saved = super::super::fetch::save_chapter(
            &mut source,
            &manga,
            chapter,
            &folder,
            &|done, all| {
                println!("{done}/{all}");
            },
        )
        .unwrap();
        println!("saved {}", saved.display());
        let archive = crate::archive::ComicArchive::open(&saved).unwrap();
        assert!(archive.page_count() > 0);
        archive.load_page(0).unwrap();
    }
}
