//! The library's settings: its folders and how comics are ordered and shown.

use crate::translate::Reader;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    Name,
    /// From Z to A.
    NameBack,
    Newest,
    LastRead,
    /// By the ending of the file name.
    Kind,
    KindBack,
    Largest,
    Smallest,
    /// By when the file was changed, the latest first.
    Changed,
    ChangedBack,
}

impl Order {
    /// Those offered with the covers; a list has headings for the others.
    pub(super) const ALL: [Self; 4] = [Self::Name, Self::NameBack, Self::Newest, Self::LastRead];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Name => "By name A–Z",
            Self::NameBack => "By name Z–A",
            Self::Newest => "Newest first",
            Self::LastRead => "Last read first",
            Self::Kind => "By type A–Z",
            Self::KindBack => "By type Z–A",
            Self::Largest => "Largest first",
            Self::Smallest => "Smallest first",
            Self::Changed => "Changed last first",
            Self::ChangedBack => "Changed longest ago first",
        }
    }

    pub(super) fn is_by_name(self) -> bool {
        matches!(self, Self::Name | Self::NameBack)
    }

    /// How two names follow each other in an order by name.
    pub(super) fn compare(self, a: &str, b: &str) -> std::cmp::Ordering {
        let order = natord::compare_ignore_case(a, b);
        if self == Self::NameBack {
            order.reverse()
        } else {
            order
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LibrarySettings {
    /// There was only one `folder` up to version 0.3.0.
    #[serde(alias = "folder", deserialize_with = "one_or_many")]
    pub folders: Vec<PathBuf>,
    /// Those of them that other devices do not get to see.
    pub private: Vec<PathBuf>,
    pub order: Order,
    /// A list of files instead of the covers.
    pub list: bool,
    /// Height of the covers on screen.
    pub height: f32,
    /// Shows one folder at a time instead of all comics at once.
    pub by_folder: bool,
    /// Comics of one series lie on a stack.
    pub stacks: bool,
    /// Names of a series that are written in different ways count as one.
    pub join_names: bool,
    /// So do names that a small model finds alike.
    pub like_names: bool,
    /// Stacks go by the series names a language model found.
    pub model_names: bool,
    /// The service and model that are asked for them.
    pub namer: Reader,
    pub namer_model: String,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            private: Vec::new(),
            order: Order::Name,
            list: false,
            height: 220.0,
            by_folder: false,
            stacks: true,
            join_names: true,
            like_names: false,
            model_names: false,
            namer: Reader::OpenAiCompatible,
            namer_model: Reader::OpenAiCompatible.default_model().into(),
        }
    }
}

fn one_or_many<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Folders {
        Many(Vec<PathBuf>),
        One(Option<PathBuf>),
    }
    Ok(match Folders::deserialize(from)? {
        Folders::Many(folders) => folders,
        Folders::One(folder) => folder.into_iter().collect(),
    })
}

impl LibrarySettings {
    /// The library as other devices see it.
    pub fn shared(&self) -> Self {
        let mut shared = self.clone();
        shared.folders.retain(|f| !self.private.contains(f));
        shared.list = false;
        shared
    }

    /// Whether series lie on stacks. A list has every file in a row of its own.
    pub(super) fn has_stacks(&self) -> bool {
        self.stacks && !self.list
    }

    /// Adds a folder. One inside another is not kept, because it is looked through anyway;
    /// the answer says so if that is the new one.
    pub fn add_folder(&mut self, folder: PathBuf) -> Option<String> {
        if let Some(known) = self.folders.iter().find(|known| folder.starts_with(known)) {
            let (known_path, new, known) = (known.as_path(), folder.display(), known.display());
            return Some(if folder.as_path() == known_path {
                format!("{new} is in the library already.")
            } else {
                format!("{new} is in the library already, as a part of {known}.")
            });
        }
        self.folders.retain(|known| !known.starts_with(&folder));
        self.folders.push(folder);
        None
    }
}

/// What the folders of the library are called in it, each differently.
pub(super) fn names_of(folders: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for folder in folders {
        // A drive has no name.
        let name = |path: &Path| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().replace(['/', '\\'], "")
        };
        let own = name(folder);
        let above = folder.parent().map(name).unwrap_or_default();
        let with_above = format!("{own} ({above})");
        let numbered = (2..).map(|n| format!("{own} {n}"));
        let mut choices = [own.clone(), with_above].into_iter().chain(numbered);
        let free = choices.find(|choice| {
            let taken = |name: &String| name.to_lowercase() == choice.to_lowercase();
            !names.iter().any(taken)
        });
        names.extend(free);
    }
    names
}
