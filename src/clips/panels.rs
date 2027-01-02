//! The panels in the window for collected panels: cutting them out, their order, and which
//! comics' panels are used.

use super::collection::{Comic, Picked};
use crate::archive::ComicArchive;
use crate::cards::{self, Pick};
use crate::cutouts::to_color_image;
use crate::pins::{Part, Spot};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) struct Panel {
    pub(super) comic: Arc<Comic>,
    pub(super) page: usize,
    pick: Pick,
    pub(super) image: Arc<RgbaImage>,
    pub(super) texture: egui::TextureHandle,
}

impl Panel {
    pub(super) fn new(ctx: &egui::Context, cut: CutPanel) -> Self {
        let CutPanel {
            comic,
            page,
            pick,
            image,
        } = cut;
        let shrink = (160.0 / image.width().max(image.height()) as f32).min(1.0);
        let side = |v: u32| ((v as f32 * shrink) as u32).max(1);
        let (w, h) = (side(image.width()), side(image.height()));
        let small = to_color_image(&image::imageops::thumbnail(&image, w, h));
        Self {
            comic,
            page,
            pick,
            image: Arc::new(image),
            texture: ctx.load_texture("clip_panel", small, egui::TextureOptions::LINEAR),
        }
    }
}

impl Panel {
    /// What was picked for it.
    pub(super) fn picked(&self) -> Picked {
        Picked {
            comic: self.comic.clone(),
            page: self.page,
            pick: self.pick,
        }
    }

    /// Where it is in its comic.
    pub(super) fn spot(&self) -> Spot {
        Spot {
            comic: self.comic.path.clone(),
            id: self.comic.id.clone(),
            parts: vec![Part {
                page: self.page,
                area: self.pick.rect(),
            }],
        }
    }
}

/// All panels, and which of them are used. Panels are counted among the used ones.
#[derive(Default)]
pub(super) struct Panels {
    all: Vec<Panel>,
    /// The comics whose panels are left out for now.
    hidden: Vec<Arc<Comic>>,
}

impl Panels {
    pub(super) fn new(all: Vec<Panel>) -> Self {
        Self {
            all,
            hidden: Vec::new(),
        }
    }

    /// All panels, also those of comics that are left out for now.
    pub(super) fn picks(&self) -> Vec<Picked> {
        self.all.iter().map(Panel::picked).collect()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &Panel> {
        self.all.iter().filter(|panel| self.uses(&panel.comic))
    }

    pub(super) fn len(&self) -> usize {
        self.iter().count()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether panels are there, but all of them are left out.
    pub(super) fn all_hidden(&self) -> bool {
        self.is_empty() && !self.all.is_empty()
    }

    pub(super) fn uses(&self, comic: &Arc<Comic>) -> bool {
        !self.hidden.contains(comic)
    }

    /// The comics with how many panels are from each, also of those left out.
    pub(super) fn comics(&self) -> Vec<(Arc<Comic>, usize)> {
        let mut comics: Vec<(Arc<Comic>, usize)> = Vec::new();
        for panel in &self.all {
            match comics.iter_mut().find(|(comic, _)| *comic == panel.comic) {
                Some((_, count)) => *count += 1,
                None => comics.push((panel.comic.clone(), 1)),
            }
        }
        comics
    }

    /// Leaves out the panels of these comics and uses all others. Tells for each panel used
    /// until now which one it is after that.
    pub(super) fn hide(&mut self, hidden: Vec<Arc<Comic>>) -> Vec<Option<usize>> {
        let mut now = 0;
        let mut moved = Vec::new();
        for panel in &self.all {
            let place = (!hidden.contains(&panel.comic)).then_some(now);
            now += usize::from(place.is_some());
            if self.uses(&panel.comic) {
                moved.push(place);
            }
        }
        self.hidden = hidden;
        moved
    }

    fn place(&self, used: usize) -> Option<usize> {
        let mut places = (0..self.all.len()).filter(|i| self.uses(&self.all[*i].comic));
        places.nth(used)
    }

    pub(super) fn swap(&mut self, a: usize, b: usize) {
        if let (Some(a), Some(b)) = (self.place(a), self.place(b)) {
            self.all.swap(a, b);
        }
    }

    pub(super) fn remove(&mut self, used: usize) {
        if let Some(at) = self.place(used) {
            self.all.remove(at);
        }
    }

    /// Where the used panels are from: each comic with its first and last page.
    pub(super) fn citation(&self) -> String {
        use crate::cards::cited;
        let mut parts: Vec<(&Arc<Comic>, usize, usize)> = Vec::new();
        for panel in self.iter() {
            let page = panel.page + 1;
            match parts.iter_mut().find(|(comic, ..)| **comic == panel.comic) {
                Some((_, first, last)) => (*first, *last) = (page.min(*first), page.max(*last)),
                None => parts.push((&panel.comic, page, page)),
            }
        }
        let parts = parts.iter().map(|(comic, first, last)| {
            if first < last {
                cited(&comic.name, format!("{first}–{last}"))
            } else {
                cited(&comic.name, first)
            }
        });
        parts.collect::<Vec<_>>().join(", ")
    }
}

/// A panel picture and where it comes from.
pub(super) struct CutPanel {
    comic: Arc<Comic>,
    page: usize,
    pick: Pick,
    image: RgbaImage,
}

/// The panels that could be cut out, and why others could not.
#[derive(Default)]
pub(super) struct Cut {
    pub(super) panels: Vec<CutPanel>,
    pub(super) problem: Option<String>,
}

/// Cuts the picked panels out of pages as they are on screen. A comic that is gone does not
/// cost the panels of the others.
pub(super) fn cut_panels(picks: &[Picked]) -> Cut {
    // With where each comic is now.
    let mut archives: Vec<(&Path, PathBuf, Result<ComicArchive, String>)> = Vec::new();
    let mut last: Option<(&Path, usize, Result<RgbaImage, String>)> = None;
    let mut cut = Cut::default();
    let mut missing = 0;
    for Picked { comic, page, pick } in picks {
        let path = comic.path.as_path();
        if !archives.iter().any(|(known, ..)| *known == path) {
            let mut now = path.to_owned();
            let open =
                ComicArchive::open(path).or_else(|message| {
                    match crate::identity::renamed_to(path, &comic.id) {
                        Some(path) => {
                            now = path;
                            ComicArchive::open(&now)
                        }
                        None => Err(message),
                    }
                });
            archives.push((path, now, open));
        }
        let Some((_, now, archive)) = archives.iter().find(|(known, ..)| *known == path) else {
            continue;
        };
        if last
            .as_ref()
            .is_none_or(|(p, n, _)| *p != path || n != page)
        {
            let read = || {
                // How the page is cut is known once it was decoded, also for the finished one.
                let decoded = match archive {
                    Ok(archive) => archive.decode_page(*page),
                    Err(message) => Err(message.clone()),
                };
                match crate::retouch::finished(now, *page) {
                    Some(image) => Ok(image::DynamicImage::ImageRgb8(image)),
                    None => decoded,
                }
            };
            last = Some((path, *page, read().map(image::DynamicImage::into_rgba8)));
        }
        match &last {
            Some((_, _, Ok(image))) => cut.panels.push(CutPanel {
                comic: comic.clone(),
                page: *page,
                pick: *pick,
                image: cards::cut_panel(image, &pick.shown(now, *page)),
            }),
            Some((_, _, Err(message))) => {
                missing += 1;
                cut.problem = Some(format!(
                    "{missing} of {} panels could not be read. {}: {message}",
                    picks.len(),
                    comic.name
                ));
            }
            None => {}
        }
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::NormRect;

    fn comic(name: &str) -> Arc<Comic> {
        Arc::new(Comic {
            path: format!("{name}.cbz").into(),
            id: name.into(),
            name: name.into(),
        })
    }

    fn panels(from: &[(&Arc<Comic>, usize)]) -> Panels {
        let ctx = egui::Context::default();
        let panel = |(comic, page): &(&Arc<Comic>, usize)| {
            let cut = CutPanel {
                comic: (*comic).clone(),
                page: *page,
                pick: Pick::Panel(NormRect::FULL),
                image: RgbaImage::new(4, 4),
            };
            Panel::new(&ctx, cut)
        };
        Panels::new(from.iter().map(panel).collect())
    }

    fn pages(panels: &Panels) -> Vec<usize> {
        panels.iter().map(|panel| panel.page).collect()
    }

    #[test]
    fn only_the_panels_of_chosen_comics_are_used() {
        let (a, b) = (comic("A"), comic("B"));
        let mut panels = panels(&[(&a, 1), (&b, 2), (&a, 3), (&b, 4), (&a, 5)]);
        assert_eq!(panels.citation(), "A · p. 2–6, B · p. 3–5");
        let moved = panels.hide(vec![b.clone()]);
        assert_eq!(moved, [Some(0), None, Some(1), None, Some(2)]);
        assert_eq!(panels.citation(), "A · p. 2–6");
        // Those left out keep their places.
        panels.swap(0, 1);
        panels.remove(2);
        assert_eq!(pages(&panels), [3, 1]);
        assert_eq!(panels.hide(Vec::new()), [Some(0), Some(2)]);
        assert_eq!(pages(&panels), [3, 2, 1, 4]);
        assert_eq!(panels.comics(), [(a.clone(), 2), (b.clone(), 2)]);
        panels.hide(vec![a, b]);
        assert!(panels.is_empty() && panels.all_hidden());
    }

    #[test]
    fn a_comic_that_is_gone_does_not_cost_the_others() {
        use std::io::Write;
        let folder = std::env::temp_dir().join(format!("paneltrail-cut-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let comic = |name: &str, gray: Option<u8>| {
            let path = folder.join(format!("{name}.cbz"));
            if let Some(gray) = gray {
                let mut page = std::io::Cursor::new(Vec::new());
                image::RgbImage::from_pixel(40, 60, image::Rgb([gray; 3]))
                    .write_to(&mut page, image::ImageFormat::Png)
                    .unwrap();
                let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
                let options = zip::write::SimpleFileOptions::default();
                zip.start_file("1.png", options).unwrap();
                zip.write_all(page.get_ref()).unwrap();
                zip.finish().unwrap();
            }
            Arc::new(Comic {
                path,
                id: name.into(),
                name: name.into(),
            })
        };
        let picks = [("dark", Some(20)), ("gone", None), ("light", Some(200))];
        let picks = picks.map(|(name, gray)| Picked {
            comic: comic(name, gray),
            page: 0,
            pick: Pick::Area(NormRect::new(0.0, 0.0, 1.0, 0.5)),
        });
        let cut = cut_panels(&picks);
        let grays: Vec<u8> = (cut.panels.iter())
            .map(|panel| panel.image.get_pixel(5, 5).0[0])
            .collect();
        assert_eq!(grays, [20, 200]);
        let problem = cut.problem.unwrap();
        assert!(
            problem.starts_with("1 of 3") && problem.contains("gone"),
            "{problem}"
        );
        let _ = std::fs::remove_dir_all(folder);
    }
}
