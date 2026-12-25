//! A place in a comic that may not be open: where a pin, a collected panel or a cut-out is from.

use super::Part;
use crate::geometry::NormRect;
use crate::trim;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub comic: PathBuf,
    /// Finds the comic if its file was renamed.
    pub id: String,
    /// As they are on the pages in the file.
    pub parts: Vec<Part>,
}

impl Spot {
    /// `area` is measured on the page as it is shown.
    pub fn shown(comic: &Path, id: &str, page: usize, area: NormRect) -> Self {
        let area = trim::in_file(comic, page, area);
        Self {
            comic: comic.to_owned(),
            id: id.to_owned(),
            parts: vec![Part { page, area }],
        }
    }

    pub fn page(&self) -> usize {
        self.parts.iter().map(|part| part.page).min().unwrap_or(0)
    }
}
