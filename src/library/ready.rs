//! What a scan of the library found, prepared for the window.

use super::covers::Job;
use super::scan::Found;
use super::{Comic, stacks};
use crate::series::Named;
use std::collections::{HashMap, HashSet, VecDeque};

/// What was found, with all that takes long in a large library done before the window gets it.
pub(super) struct Ready {
    pub(super) comics: Vec<Comic>,
    pub(super) problems: Vec<String>,
    pub(super) joined: HashMap<String, Named>,
    pub(super) unsure: HashSet<String>,
    /// Those that have a cover, so they are comics.
    pub(super) proven: Vec<String>,
    /// The covers that are still to be made.
    pub(super) covers: VecDeque<Job>,
}

impl Ready {
    /// `made` are the ids of the comics that have a cover. Looking for each file by itself
    /// would keep the disk and the window busy each time the library is opened.
    pub(super) fn new(Found { comics, problems }: Found, made: &HashSet<String>) -> Self {
        let has_cover = |c: &&Comic| made.contains(&c.id);
        let job = |c: &Comic| Job {
            id: c.id.clone(),
            path: c.path.clone(),
            show: false,
        };
        let missing = || comics.iter().filter(|c| !has_cover(c));
        // What may not be a comic comes first: it is not listed before that is known.
        let covers = missing().filter(|c| c.unsure);
        let covers = covers.chain(missing().filter(|c| !c.unsure));
        let unsure = || comics.iter().filter(|c| c.unsure);
        Self {
            joined: stacks::join(&comics),
            unsure: unsure().map(|c| c.id.clone()).collect(),
            proven: unsure().filter(has_cover).map(|c| c.id.clone()).collect(),
            covers: covers.map(job).collect(),
            problems,
            comics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::scan::scan;
    use super::*;

    #[test]
    fn only_missing_covers_are_made() {
        let folder = std::env::temp_dir().join(format!("paneltrail-ready-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a.cbz", "b.cbz", "c.pdf", "d.zip"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        let found = scan(std::slice::from_ref(&folder)).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        let id = |title: &str| {
            let comic = found.comics.iter().find(|c| c.title == title);
            comic.unwrap().id.clone()
        };
        let ids = ["a", "b", "c", "d"].map(id);
        let made = [ids[0].clone(), ids[2].clone(), "of no comic here".into()];
        let ready = Ready::new(found, &made.into());
        // First the archive that may not be a comic.
        let missing: Vec<_> = ready.covers.iter().map(|job| &job.id).collect();
        assert_eq!(missing, [&ids[3], &ids[1]]);
        assert_eq!(ready.proven, [ids[2].clone()]);
        assert_eq!(ready.unsure.len(), 2);
    }
}
