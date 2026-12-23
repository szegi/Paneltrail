//! Decides which pages are kept ready in graphics memory: those on screen, and every page the
//! reader can jump to from there.

use crate::loader::{Event, Opened, PageId, PageLoader, Stamp, Wish};
use crate::scale::{self, Fit, Picture, Reserve};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const PAGES_AHEAD: usize = 4;
pub const PAGES_BEHIND: usize = 2;
/// Places the reader pointed at that are remembered.
const POINTED_KEPT: usize = 4;
/// How long the pointer rests on something before it is loaded.
const POINTED_AFTER: f64 = 0.08;
/// Graphics memory for pages that are only kept in advance. The pages on screen and the ones
/// next to them are kept whatever they take.
const BUDGET: u64 = 640 * 1024 * 1024;
/// Pages not decoded yet are taken to be as large as a usual scan, 2000 by 3000.
const USUAL_PAGE: u64 = texture_bytes([2000, 3000]);
/// How close to the end the next comic is opened if its whole archive has to be read for it.
const NEAR_THE_END: usize = 5;
/// How long zoom and window stay as they are before the pages on screen are made anew for them.
const SETTLED_AFTER: f64 = 0.15;

/// With the smaller copies for zooming out, which add a third.
const fn texture_bytes(size: [usize; 2]) -> u64 {
    (size[0] * size[1] * 4) as u64 * 4 / 3
}

/// Where the reader is.
pub struct Place {
    pub comic: Arc<Path>,
    pub total: usize,
    /// The first page on screen.
    pub page: usize,
    /// Pages next to each other.
    pub step: usize,
    /// Pages the bird's-eye view shows in full size.
    pub sharp: Vec<usize>,
    /// The room for each page on screen.
    pub fits: Vec<(usize, Fit)>,
    /// The room for a page that is turned to.
    pub usual: Fit,
    /// Pages that were improved and are not to be read from the file again.
    pub improved: HashSet<usize>,
}

impl Place {
    fn fit(&self, page: usize) -> Fit {
        let fit = self.fits.iter().find(|(other, _)| *other == page);
        let sharp = self.sharp.contains(&page);
        match fit {
            Some((_, fit)) if sharp => fit.in_full(),
            Some((_, fit)) => *fit,
            None if sharp => Fit::FULL,
            None => self.usual,
        }
    }
}

/// The pages to keep, the most important ones first, and how many of them are on screen.
/// `elsewhere` are pages of other comics.
fn plan(
    place: &Place,
    pointed: &VecDeque<PageId>,
    elsewhere: Vec<PageId>,
    bytes: impl Fn(&PageId) -> Option<u64>,
) -> (Vec<PageId>, usize) {
    let Place {
        total, page, step, ..
    } = *place;
    let of_comic = |pages: std::ops::Range<usize>| {
        let pages = pages.start..pages.end.min(total);
        pages.map(|page| PageId {
            comic: place.comic.clone(),
            page,
        })
    };
    let mut pages: Vec<PageId> = Vec::new();
    let mut add = |more: &mut dyn Iterator<Item = PageId>| {
        for id in more {
            if !pages.contains(&id) {
                pages.push(id);
            }
        }
        pages.len()
    };
    let sharp = place.sharp.iter().flat_map(|&p| of_comic(p..p + 1));
    let on_screen = add(&mut of_comic(page..page + step).chain(sharp));
    add(&mut of_comic(page + step..page + 2 * step));
    let needed = add(&mut of_comic(page.saturating_sub(step)..page));
    add(&mut pointed.iter().take(1).cloned());
    add(&mut of_comic(page + 1..page + 1 + PAGES_AHEAD));
    add(&mut of_comic(page.saturating_sub(PAGES_BEHIND)..page));
    add(&mut elsewhere.into_iter());
    add(&mut pointed.iter().skip(1).cloned());
    let last = total.saturating_sub(1) / step * step;
    add(&mut of_comic(last..total));
    add(&mut of_comic(0..step));

    let mut used = 0;
    let mut place = 0;
    pages.retain(|id| {
        used += bytes(id).unwrap_or(USUAL_PAGE);
        place += 1;
        place <= needed || used <= BUDGET
    });
    (pages, on_screen)
}

pub struct Shelf {
    loader: PageLoader,
    /// Comics whose archive was opened before.
    known: HashMap<Arc<Path>, Opened>,
    following: HashMap<Arc<Path>, PathBuf>,
    /// Pages of comics that are not the open one.
    spare: HashMap<PageId, egui::TextureHandle>,
    /// Pages whose pictures could be larger, and those of a PDF that were drawn larger.
    reserves: HashMap<PageId, Reserve>,
    /// The room for the pages on screen, and since when it is like this.
    fits: (Vec<(usize, Fit)>, f64),
    /// Not tried again: comics that did not open and pages of other comics that did not decode.
    broken_comics: HashSet<Arc<Path>>,
    broken_pages: HashSet<PageId>,
    pointing: Option<PageId>,
    pointed_since: Option<(PageId, f64)>,
    /// What the pointer rested on, the latest first.
    pointed: VecDeque<PageId>,
    /// Where the reader was in the comic read before.
    previous: Option<PageId>,
    /// Everything kept or loading at the moment.
    planned: HashSet<PageId>,
}

impl Shelf {
    pub fn new(ctx: egui::Context) -> Self {
        Self {
            loader: PageLoader::spawn(ctx),
            known: HashMap::new(),
            following: HashMap::new(),
            spare: HashMap::new(),
            reserves: HashMap::new(),
            fits: (Vec::new(), 0.0),
            broken_comics: HashSet::new(),
            broken_pages: HashSet::new(),
            pointing: None,
            pointed_since: None,
            pointed: VecDeque::new(),
            previous: None,
            planned: HashSet::new(),
        }
    }

    /// The pointer is on something that leads to this page. To be called in every frame.
    pub fn point_at(&mut self, comic: &Path, page: usize) {
        self.pointing = Some(PageId {
            comic: comic.into(),
            page,
        });
    }

    /// What was finished since the last frame. Pages of other comics are put aside here.
    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        open: Option<&Path>,
        on_screen: impl Fn(&PageId) -> bool,
    ) -> Vec<Event> {
        let (events, more) = self.loader.poll(on_screen);
        if more {
            ctx.request_repaint();
        }
        let mut rest = Vec::new();
        for event in events {
            match event {
                Event::Following(comic, next) => {
                    self.following.insert(comic, next);
                }
                Event::Page(id, image) if open != Some(&*id.comic) => match image {
                    Ok(image) if self.planned.contains(&id) => {
                        self.note_size(&id, &image);
                        let texture = upload(ctx, &id, image);
                        self.spare.insert(id, texture);
                    }
                    Ok(_) => {}
                    Err(_) => {
                        self.broken_pages.insert(id);
                    }
                },
                // The reader went on before it was ready.
                Event::Page(id, Ok(_)) if !self.planned.contains(&id) => {}
                Event::Page(id, Ok(image)) => {
                    self.note_size(&id, &image);
                    rest.push(Event::Page(id, Ok(image)));
                }
                Event::Opened(comic, opened) => {
                    self.known.insert(comic.clone(), opened.clone());
                    rest.push(Event::Opened(comic, opened));
                }
                Event::OpenError(comic, message) => {
                    self.broken_comics.insert(comic.clone());
                    rest.push(Event::OpenError(comic, message));
                }
                event => rest.push(event),
            }
        }
        rest
    }

    fn note_size(&mut self, id: &PageId, picture: &Picture) {
        if picture.reserve == Reserve::NONE {
            self.reserves.remove(id);
        } else {
            self.reserves.insert(id.clone(), picture.reserve);
        }
    }

    /// Turns to another comic. Gives its pages that are there already, and what is known about
    /// it if it was opened before and its file is still the same.
    pub fn open(
        &mut self,
        comic: &Path,
        stamp: &Stamp,
        left: Option<(PageId, HashMap<usize, egui::TextureHandle>)>,
    ) -> (HashMap<usize, egui::TextureHandle>, Option<Opened>) {
        self.broken_comics.remove(comic);
        self.broken_pages.retain(|id| *id.comic != *comic);
        if let Some((id, textures)) = left
            && *id.comic != *comic
        {
            for (page, texture) in textures {
                let comic = id.comic.clone();
                self.spare.insert(PageId { comic, page }, texture);
            }
            self.previous = Some(id);
        }
        let same = |opened: &&Opened| opened.stamp == *stamp;
        let known = self.known.get(comic).filter(same).cloned();
        if known.is_none() {
            self.known.remove(comic);
            self.spare.retain(|id, _| *id.comic != *comic);
            self.loader.forget(comic);
        }
        let here = self.spare.extract_if(|id, _| *id.comic == *comic);
        (here.map(|(id, tex)| (id.page, tex)).collect(), known)
    }

    /// Forgets all pages, because they are to look different from now on.
    pub fn renew(&mut self, ctx: &egui::Context) {
        // A new loader, so that nothing it is working on arrives any more.
        self.loader = PageLoader::spawn(ctx.clone());
        self.spare.clear();
        self.reserves.clear();
        self.planned.clear();
        self.broken_pages.clear();
    }

    pub fn following(&self, comic: &Path) -> Option<&Path> {
        self.following.get(comic).map(PathBuf::as_path)
    }

    /// Asks for a page of a comic that is not open yet, and nothing else.
    pub fn want_first(&mut self, comic: &Path, page: usize, fit: Fit) {
        let comic: Arc<Path> = comic.into();
        if self.broken_comics.contains(&comic) {
            return;
        }
        let id = PageId { comic, page };
        self.planned = HashSet::from([id.clone()]);
        let there = self.spare.contains_key(&id) || self.broken_pages.contains(&id);
        self.loader.want(
            if there {
                vec![]
            } else {
                vec![Wish { id, fit }]
            },
            1,
        );
    }

    /// Drops pages that are no longer needed and has the missing ones loaded. `next` is the
    /// page at which the next comic would open.
    pub fn arrange(
        &mut self,
        ctx: &egui::Context,
        now: f64,
        place: &Place,
        next: Option<usize>,
        textures: &mut HashMap<usize, egui::TextureHandle>,
        errors: &mut HashMap<usize, String>,
    ) {
        self.notice_pointer(ctx, now);
        let mut elsewhere = Vec::new();
        if let (Some(page), Some(path)) = (next, self.following.get(&place.comic))
            && (is_quick_to_open(path) || place.page + NEAR_THE_END >= place.total)
        {
            let comic: Arc<Path> = path.as_path().into();
            elsewhere.extend((page..page + place.step).map(|page| PageId {
                comic: comic.clone(),
                page,
            }));
        }
        elsewhere.extend(self.previous.clone());
        let bytes = |id: &PageId| {
            let texture = if id.comic == place.comic {
                textures.get(&id.page)
            } else {
                self.spare.get(id)
            };
            texture.map(|t| texture_bytes(t.size()))
        };
        let (mut pages, on_screen) = plan(place, &self.pointed, elsewhere, bytes);
        self.planned = pages.iter().cloned().collect();

        let here = |page: usize| PageId {
            comic: place.comic.clone(),
            page,
        };
        textures.retain(|&page, _| self.planned.contains(&here(page)));
        errors.retain(|&page, _| self.planned.contains(&here(page)));
        self.spare.retain(|id, _| self.planned.contains(id));
        self.reserves.retain(|id, _| self.planned.contains(id));

        if self.fits.0 != place.fits {
            self.fits = (place.fits.clone(), now);
        }
        let unsettled = SETTLED_AFTER - (now - self.fits.1);
        // Pages on screen that are there, but made for another zoom or window.
        let unfit = |id: &PageId, texture: &egui::TextureHandle| {
            let reserve = self.reserves.get(id).copied().unwrap_or(Reserve::NONE);
            !place.improved.contains(&id.page)
                && !scale::fits(texture.size(), reserve, place.fit(id.page))
        };
        let mut waiting = false;

        let mut urgent = 0;
        let mut position = 0;
        pages.retain(|id| {
            let missing = if id.comic == place.comic {
                let unfit = position < on_screen
                    && textures
                        .get(&id.page)
                        .is_some_and(|texture| unfit(id, texture));
                waiting |= unfit && unsettled > 0.0;
                (!textures.contains_key(&id.page) || unfit && unsettled <= 0.0)
                    && !errors.contains_key(&id.page)
            } else {
                let known = self.known.get(&id.comic);
                !self.spare.contains_key(id)
                    && !self.broken_pages.contains(id)
                    && !self.broken_comics.contains(&id.comic)
                    && known.is_none_or(|comic| id.page < comic.total_pages)
            };
            urgent += usize::from(missing && position < on_screen);
            position += 1;
            missing
        });
        if waiting {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(unsettled));
        }
        let wish = |id: PageId| {
            let here = id.comic == place.comic;
            let fit = if here {
                place.fit(id.page)
            } else {
                place.usual
            };
            Wish { id, fit }
        };
        self.loader
            .want(pages.into_iter().map(wish).collect(), urgent);
    }

    fn notice_pointer(&mut self, ctx: &egui::Context, now: f64) {
        let Some(id) = self.pointing.take() else {
            self.pointed_since = None;
            return;
        };
        match &self.pointed_since {
            Some((before, since)) if *before == id => {
                let left = POINTED_AFTER - (now - since);
                if left > 0.0 {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
                } else if self.pointed.front() != Some(&id) {
                    self.pointed.retain(|other| *other != id);
                    self.pointed.push_front(id);
                    self.pointed.truncate(POINTED_KEPT);
                }
            }
            _ => {
                self.pointed_since = Some((id, now));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(POINTED_AFTER));
            }
        }
    }
}

/// Zip archives have a table of contents; others may have to be unpacked from the start.
fn is_quick_to_open(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str());
    extension.is_some_and(|e| {
        ["cbz", "zip", "epub"]
            .iter()
            .any(|z| e.eq_ignore_ascii_case(z))
    })
}

pub fn upload(ctx: &egui::Context, id: &PageId, picture: Picture) -> egui::TextureHandle {
    ctx.load_texture(
        format!("page_{}", id.page),
        picture.image,
        egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(comic: &str, page: usize) -> PageId {
        PageId {
            comic: Path::new(comic).into(),
            page,
        }
    }

    fn place(page: usize, step: usize) -> Place {
        Place {
            comic: Path::new("a").into(),
            total: 40,
            page,
            step,
            sharp: Vec::new(),
            fits: Vec::new(),
            usual: Fit::FULL,
            improved: HashSet::new(),
        }
    }

    fn pages(list: &[PageId]) -> Vec<usize> {
        list.iter().map(|id| id.page).collect()
    }

    #[test]
    fn every_jump_has_its_page() {
        let pointed = VecDeque::from([id("a", 30), id("c", 4)]);
        let (list, on_screen) = plan(&place(10, 1), &pointed, vec![id("b", 0)], |_| Some(1));
        assert_eq!(on_screen, 1);
        assert_eq!(pages(&list), [10, 11, 9, 30, 12, 13, 14, 8, 0, 4, 39, 0]);
        assert_eq!(list[8], id("b", 0));
        assert_eq!(list[9], id("c", 4));

        let (list, on_screen) = plan(&place(10, 2), &VecDeque::new(), vec![], |_| Some(1));
        assert_eq!(on_screen, 2);
        assert_eq!(pages(&list), [10, 11, 12, 13, 8, 9, 14, 38, 39, 0, 1]);
    }

    #[test]
    fn the_edges_of_a_comic_are_no_problem() {
        let (list, _) = plan(&place(0, 1), &VecDeque::new(), vec![], |_| Some(1));
        assert_eq!(pages(&list), [0, 1, 2, 3, 4, 39]);
        let (list, _) = plan(&place(39, 1), &VecDeque::new(), vec![], |_| Some(1));
        assert_eq!(pages(&list), [39, 38, 37, 0]);
    }

    #[test]
    fn huge_pages_do_not_fill_the_graphics_memory() {
        let (list, _) = plan(&place(10, 1), &VecDeque::new(), vec![], |_| {
            Some(BUDGET / 4)
        });
        assert_eq!(pages(&list), [10, 11, 9, 12]);
        // What is next to the page on screen stays in any case.
        let (list, _) = plan(&place(10, 2), &VecDeque::new(), vec![], |_| Some(BUDGET));
        assert_eq!(pages(&list), [10, 11, 12, 13, 8, 9]);
    }
}
