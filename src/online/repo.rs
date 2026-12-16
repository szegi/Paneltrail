//! Repositories of Aidoku sources: a list on the web, `index.min.json`, that names the sources and
//! where their packages (`.aix`, a zip with a `Payload` folder) are. Paneltrail brings none along;
//! the user adds the addresses of those they trust.

use super::error::{OnlineError, Result};
use super::types::SourceId;
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};

/// A source as a repository lists it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Listed {
    pub id: SourceId,
    pub name: String,
    pub version: i64,
    #[serde(rename = "iconURL")]
    pub icon_url: Option<String>,
    #[serde(rename = "downloadURL")]
    pub download_url: Option<String>,
    pub languages: Option<Vec<String>>,
    pub content_rating: Option<i64>,
    #[serde(rename = "baseURL")]
    pub base_url: Option<String>,
    // Older lists.
    pub lang: Option<String>,
    pub nsfw: Option<i64>,
    pub file: Option<String>,
}

impl Listed {
    pub fn languages(&self) -> Vec<String> {
        self.languages
            .clone()
            .or_else(|| self.lang.clone().map(|l| vec![l]))
            .unwrap_or_default()
    }

    /// 0 for all ages, 1 for some suggestive content, 2 for adults only.
    pub fn rating(&self) -> i64 {
        self.content_rating.or(self.nsfw).unwrap_or(0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Repo {
    pub name: String,
    /// The address the paths in the list are taken from.
    base: String,
    pub sources: Vec<Listed>,
}

impl Repo {
    /// Where the package of a source is.
    pub fn package_url(&self, source: &Listed) -> Option<String> {
        let path = match (&source.download_url, &source.file) {
            (Some(url), _) => url.clone(),
            (None, Some(file)) => format!("sources/{file}"),
            (None, None) => return None,
        };
        join(&self.base, &path)
    }
}

#[derive(Deserialize)]
struct NamedList {
    name: String,
    sources: Vec<Listed>,
}

fn join(base: &str, path: &str) -> Option<String> {
    let base = url::Url::parse(base).ok()?;
    base.join(path).ok().map(|u| u.to_string())
}

fn get(url: &str) -> Result<Vec<u8>> {
    let mut response = super::host::agent()
        .get(url)
        .call()
        .map_err(|e| OnlineError::Network(format!("Cannot reach {url}: {e}")))?;
    if !response.status().is_success() {
        return Err(OnlineError::Network(format!(
            "{url} answered {}",
            response.status()
        )));
    }
    response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| OnlineError::Network(format!("Cannot read {url}: {e}")))
}

/// Reads a repository. Its address may be that of the list itself or of the folder it is in.
pub fn fetch(url: &str) -> Result<Repo> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(OnlineError::Unreadable(
            "A repository address starts with https://".into(),
        ));
    }
    let is_file = url
        .rsplit('/')
        .next()
        .is_some_and(|last| last.ends_with(".json"));
    let (list_url, bytes) = if is_file {
        (url.to_string(), get(url)?)
    } else {
        let list_url = format!("{}/index.min.json", url.trim_end_matches('/'));
        let bytes = get(&list_url)?;
        (list_url, bytes)
    };
    parse(url, &list_url, &bytes)
}

fn parse(url: &str, list_url: &str, bytes: &[u8]) -> Result<Repo> {
    let (name, sources) = if let Ok(list) = serde_json::from_slice::<NamedList>(bytes) {
        (list.name, list.sources)
    } else {
        let sources: Vec<Listed> = serde_json::from_slice(bytes).map_err(|e| {
            OnlineError::Unreadable(format!("{list_url} is not a list of Aidoku sources: {e}"))
        })?;
        (url.to_string(), sources)
    };
    let sources = sources.into_iter().filter(|s| valid_id(&s.id)).collect();
    Ok(Repo {
        name,
        base: list_url.to_string(),
        sources,
    })
}

/// Ids name folders, so they may only hold plain letters, digits, dots, dashes and underscores.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// The folder that installed sources are kept in.
pub fn sources_dir() -> PathBuf {
    crate::state::data_dir().join("sources")
}

/// Downloads a source and puts it in its folder, in place of an older version.
pub fn install(repo: &Repo, source: &Listed) -> Result<PathBuf> {
    let url = repo
        .package_url(source)
        .ok_or_else(|| OnlineError::Unreadable(format!("{} has no package", source.name)))?;
    let bytes = get(&url)?;
    unpack(&bytes, &sources_dir(), &source.id)
}

fn unpack(bytes: &[u8], root: &Path, id: &str) -> Result<PathBuf> {
    if !valid_id(id) {
        return Err(OnlineError::Unreadable(format!(
            "{id} is not a usable source id"
        )));
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| OnlineError::Unreadable(format!("Not a source package: {e}")))?;
    let staging = root.join(format!(".{id}.new"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(OnlineError::file)?;
    let mut has_program = false;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| OnlineError::Unreadable(e.to_string()))?;
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        let Ok(inner) = path.strip_prefix("Payload") else {
            continue;
        };
        if entry.is_dir() || inner.as_os_str().is_empty() {
            continue;
        }
        let target = staging.join(inner);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(OnlineError::file)?;
        }
        let mut data = Vec::new();
        entry
            .by_ref()
            .take(64 * 1024 * 1024)
            .read_to_end(&mut data)
            .map_err(OnlineError::file)?;
        std::fs::write(&target, data).map_err(OnlineError::file)?;
        has_program |= inner == Path::new("main.wasm");
    }
    if !has_program {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(OnlineError::Unreadable(
            "The package holds no source program".into(),
        ));
    }
    let folder = root.join(id);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::rename(&staging, &folder).map_err(OnlineError::file)?;
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_kind_they_are() {
        let ftp = fetch("ftp://x.org/r");
        assert!(matches!(ftp, Err(OnlineError::Unreadable(_))));
        assert_eq!(
            ftp.unwrap_err().to_string(),
            "A repository address starts with https://"
        );
        let list = parse("https://x.org/r", "https://x.org/r/list.json", b"not json");
        assert!(matches!(list, Err(OnlineError::Unreadable(_))));
        let root = std::env::temp_dir();
        let package = unpack(b"not a zip", &root, "en.nothing");
        assert!(matches!(package, Err(OnlineError::Unreadable(_))));
    }

    #[test]
    fn reads_both_kinds_of_lists() {
        let named = br#"{"name":"Mine","sources":[{"id":"en.a","name":"A","version":2,
            "downloadURL":"sources/en.a-v2.aix","languages":["en"],"contentRating":1}]}"#;
        let repo = parse("https://x.org/r", "https://x.org/r/index.min.json", named).unwrap();
        assert_eq!(repo.name, "Mine");
        assert_eq!(
            repo.package_url(&repo.sources[0]).unwrap(),
            "https://x.org/r/sources/en.a-v2.aix"
        );
        assert_eq!(repo.sources[0].rating(), 1);

        let old =
            br#"[{"id":"en.b","name":"B","version":1,"file":"en.b-v1.aix","lang":"en","nsfw":0},
            {"id":"../bad","name":"Bad","version":1}]"#;
        let repo = parse("https://x.org/r", "https://x.org/r/index.min.json", old).unwrap();
        assert_eq!(repo.sources.len(), 1);
        assert_eq!(
            repo.package_url(&repo.sources[0]).unwrap(),
            "https://x.org/r/sources/en.b-v1.aix"
        );
        assert_eq!(repo.sources[0].languages(), vec!["en"]);
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        assert!(valid_id("multi.mangadex"));
        assert!(!valid_id("../x"));
        assert!(!valid_id("a/b"));
        assert!(!valid_id(""));
        assert!(!valid_id(".hidden"));
    }

    #[test]
    fn unpacks_only_the_payload() {
        use std::io::Write;
        let mut bytes = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("Payload/main.wasm", options).unwrap();
            zip.write_all(b"\0asm").unwrap();
            zip.start_file("Payload/source.json", options).unwrap();
            zip.write_all(b"{}").unwrap();
            zip.start_file("other.txt", options).unwrap();
            zip.write_all(b"x").unwrap();
            zip.finish().unwrap();
        }
        let root = std::env::temp_dir().join(format!("pt-unpack-{}", std::process::id()));
        let folder = unpack(&bytes, &root, "en.test").unwrap();
        assert!(folder.join("main.wasm").is_file());
        assert!(folder.join("source.json").is_file());
        assert!(!folder.join("other.txt").exists());
        assert!(unpack(&bytes, &root, "../x").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
