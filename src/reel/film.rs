//! A reel in one size: the camera's way, the pages and their backdrops, and writing it out.

use super::camera::{Lens, Path};
use super::render::{self, Page};
use super::{Container, ReelSettings, Shape, Shot, chosen_shots};
use crate::cards::{self, Format};
use crate::clips::{Progress, Recording};
use crate::geometry::NormRect;
use image::RgbaImage;
use std::collections::HashSet;
use std::sync::Arc;

pub const FRAMES_PER_SECOND: u32 = 30;
/// Distance between the nearest and the farthest layer at full strength, as a share of the
/// frame's shorter side; a little more than on screen, where the pointer moves it.
const MOST_SHIFT: f32 = 0.025;
/// Seconds of one sway of the depth effect.
const SWAY_SECONDS: f32 = 6.0;

/// The pages of a comic, loaded for a reel.
pub struct Source {
    pub pages: Vec<Page>,
    pub numbers: Vec<usize>,
    pub stops: Vec<Vec<NormRect>>,
    /// Small pictures of the stops, one of the page if it has none.
    pub thumbs: Vec<Vec<RgbaImage>>,
    pub rtl: bool,
}

pub struct Reel {
    source: Arc<Source>,
    /// One for each page, as large as the frame.
    backs: Vec<RgbaImage>,
    path: Path,
    settings: ReelSettings,
    line: Option<(cards::Line, cards::Spot)>,
    size: [u32; 2],
    /// How far near things sway, in frame pixels; 0 without the depth effect.
    sway: f32,
}

impl Reel {
    pub fn new(
        source: Arc<Source>,
        skipped: &HashSet<(usize, usize)>,
        size: [u32; 2],
        settings: &ReelSettings,
        strength: f32,
        line: Option<(cards::Line, cards::Spot)>,
        end: Option<Shot>,
    ) -> Self {
        let [w, h] = size;
        let lens = Lens {
            frame: [w as f32, h as f32],
            scale: w as f32 / settings.shape.size()[0] as f32,
            rtl: source.rtl,
        };
        let mut shots = chosen_shots(&source.stops, skipped, settings.overview);
        let end = end.and_then(|end| shots.iter().position(|shot| *shot == end));
        if let Some(end) = end {
            shots.truncate(end + 1);
        }
        let sizes: Vec<[f32; 2]> = source.pages.iter().map(Page::size).collect();
        let path = Path::new(&shots, &sizes, lens, settings.seconds as f32, end.is_some());
        // Only the pages the reel gets to need a backdrop.
        let used = path.shots().last().map_or(0, |shot| shot.page + 1);
        let backs = source.pages[..used]
            .iter()
            .map(|page| cards::backdrop(&page.image, w, h))
            .collect();
        let sway = if settings.depth {
            MOST_SHIFT * w.min(h) as f32 * strength.clamp(0.1, 1.0) * 2.0
        } else {
            0.0
        };
        Self {
            source,
            backs,
            path,
            settings: settings.clone(),
            line,
            size,
            sway,
        }
    }

    pub fn seconds(&self) -> f32 {
        self.path.seconds()
    }

    /// The pages of the comic the reel shows, counted from 1.
    pub fn page_numbers(&self) -> Option<(usize, usize)> {
        let shots = self.path.shots();
        let number = |shot: &Shot| self.source.numbers[shot.page] + 1;
        Some((number(shots.first()?), number(shots.last()?)))
    }

    /// The shots the reel has shown by then, with the one it is on.
    pub fn shown_until(&self, time: f32) -> &[Shot] {
        &self.path.shots()[..self.path.shots_until(time)]
    }

    pub fn shots(&self) -> usize {
        self.path.shots().len()
    }

    /// Near things go round slowly; the first frame is the page as it is.
    fn shift(&self, time: f32) -> [f32; 2] {
        let turn = std::f32::consts::TAU * time / SWAY_SECONDS;
        [self.sway * turn.sin(), self.sway * 0.5 * (1.0 - turn.cos())]
    }

    pub fn frame(&self, time: f32) -> RgbaImage {
        let moment = self.path.moment(time);
        let shift = self.shift(time);
        let draw = |page: usize, view| {
            render::draw(&self.source.pages[page], &self.backs[page], view, shift)
        };
        let mut frame = draw(moment.page, moment.view);
        if let Some((page, view, share)) = moment.fading_in {
            render::blend(&mut frame, &draw(page, view), share);
        }
        if let Some((line, spot)) = &self.line {
            let format = match self.settings.shape {
                Shape::Tall => Format::Tall,
                Shape::Wide => Format::Wide,
            };
            let scale = self.size[0] as f32 / self.settings.shape.size()[0] as f32;
            cards::write_line(&mut frame, line, format, *spot, scale, None);
        }
        frame
    }
}

impl Recording for Reel {
    fn write(&self, path: &std::path::Path, progress: &Progress) -> Result<bool, String> {
        let [w, h] = self.size;
        let frames = (self.seconds() * FRAMES_PER_SECOND as f32).round() as usize;
        let at = |i: usize| i as f32 / FRAMES_PER_SECOND as f32;
        macro_rules! film {
            ($video:expr) => {{
                let mut video = $video;
                for i in 0..frames {
                    if !progress.go_on(i, frames) {
                        return Ok(false);
                    }
                    video.add(&self.frame(at(i)))?;
                }
                video.finish()?;
            }};
        }
        match self.settings.container {
            Container::Mp4 => film!(crate::clips::video::File::create(
                path,
                w,
                h,
                FRAMES_PER_SECOND
            )?),
            Container::Webm => {
                film!(crate::clips::ffmpeg::File::create(
                    path,
                    w,
                    h,
                    FRAMES_PER_SECOND
                )?)
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::write_file;

    fn source() -> Arc<Source> {
        let page = |color: [u8; 3]| {
            let [r, g, b] = color;
            let image = RgbaImage::from_fn(600, 900, |_, y| {
                let shade = if y < 450 { 1.0 } else { 0.5 };
                let c = |v: u8| (f32::from(v) * shade) as u8;
                image::Rgba([c(r), c(g), c(b), 255])
            });
            Page::new(image, None)
        };
        let top = NormRect::new(0.05, 0.05, 0.95, 0.48);
        let bottom = NormRect::new(0.05, 0.52, 0.95, 0.95);
        Arc::new(Source {
            pages: vec![page([250, 20, 20]), page([20, 20, 250])],
            numbers: vec![4, 5],
            thumbs: Vec::new(),
            stops: vec![vec![top, bottom], vec![top, bottom]],
            rtl: false,
        })
    }

    #[test]
    fn the_reel_goes_from_page_to_page() {
        let settings = ReelSettings {
            seconds: 15,
            citation: false,
            ..ReelSettings::default()
        };
        let none = HashSet::new();
        let reel = Reel::new(source(), &none, [108, 192], &settings, 0.5, None, None);
        assert!((reel.seconds() - 15.0).abs() < 0.01);
        assert_eq!(reel.page_numbers(), Some((5, 6)));
        let red = |frame: &RgbaImage| frame.get_pixel(54, 96).0[0] > 100;
        assert!(red(&reel.frame(0.0)));
        assert!(!red(&reel.frame(14.9)));
        // Without the first page it begins on the second.
        let skipped = HashSet::from([(0, 0), (0, 1)]);
        let reel = Reel::new(source(), &skipped, [108, 192], &settings, 0.5, None, None);
        assert_eq!(reel.page_numbers(), Some((6, 6)));
        assert!(!red(&reel.frame(0.0)));
    }

    #[test]
    fn the_reel_ends_where_it_was_told_to() {
        let source = source();
        let settings = ReelSettings::default();
        let ends = crate::reel::ends(&crate::reel::shots(&source.stops, true), 30.0);
        let places: Vec<usize> = ends.iter().map(|end| end.page).collect();
        assert_eq!(
            places,
            [0, 0, 1, 1],
            "not on the whole of a page it goes into"
        );
        let none = HashSet::new();
        let reel = |end| Reel::new(source.clone(), &none, [108, 192], &settings, 0.5, None, end);
        let short = reel(Some(ends[1]));
        assert_eq!((short.shots(), short.page_numbers()), (3, Some((5, 5))));
        assert!(short.seconds() < reel(None).seconds());
        assert_eq!(short.shown_until(1000.0).last(), Some(&ends[1]));
        assert_eq!(short.shown_until(0.0).len(), 1);
    }

    #[test]
    fn a_webm_is_written_when_ffmpeg_is_there() {
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            return;
        }
        let settings = ReelSettings {
            seconds: 15,
            container: Container::Webm,
            depth: true,
            citation: false,
            ..ReelSettings::default()
        };
        let none = HashSet::new();
        let reel = Reel::new(source(), &none, [108, 192], &settings, 0.5, None, None);
        let path =
            std::env::temp_dir().join(format!("paneltrail-reel-{}.webm", std::process::id()));
        let written = write_file(&reel, &path, &Progress::default())
            .unwrap()
            .unwrap();
        assert!(written.1 > 1000);
        std::fs::remove_file(&path).unwrap();
    }
}
