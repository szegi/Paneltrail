//! Drawing the frames of the reel: the page as the camera sees it, on a blurred copy of itself,
//! with near things moved against far ones when the page has a depth map. The movement is the
//! one of the depth effect on screen (`parallax.rs`), done on the processor.

use super::View;
use crate::depth::DepthMap;
use crate::retouch::by_rows;
use image::RgbaImage;
use std::sync::Arc;

/// Below this zoom the camera looks at the page in half size, which keeps fine lines calm.
const HALF_BELOW: f32 = 0.55;
/// Layers of depth looked through, as in the shader.
const LAYERS: usize = 24;

/// A page ready to be filmed.
pub struct Page {
    pub image: Arc<RgbaImage>,
    half: Arc<RgbaImage>,
    pub depth: Option<Arc<DepthMap>>,
}

impl Page {
    pub fn new(image: RgbaImage, depth: Option<DepthMap>) -> Self {
        let (w, h) = image.dimensions();
        let half = crate::cards::resize(image.clone(), (w / 2).max(1), (h / 2).max(1));
        Self {
            image: Arc::new(image),
            half: Arc::new(half),
            depth: depth.map(Arc::new),
        }
    }

    pub fn size(&self) -> [f32; 2] {
        [self.image.width() as f32, self.image.height() as f32]
    }
}

/// Bilinear value of a channel of a picture at a point given in its pixels.
fn sample(picture: &RgbaImage, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let data = picture.as_raw();
    let x = (x - 0.5).clamp(0.0, w as f32 - 1.0);
    let y = (y - 0.5).clamp(0.0, h as f32 - 1.0);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut out = [0.0; 3];
    for (c, value) in out.iter_mut().enumerate() {
        let at = |x: usize, y: usize| f32::from(data[(y * w + x) * 4 + c]);
        let upper = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
        let lower = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
        *value = upper + (lower - upper) * fy;
    }
    out
}

/// Nearness and looseness of a depth map at a point of the page (0..1 both ways).
fn depth_at(map: &DepthMap, u: f32, v: f32) -> (f32, f32) {
    let x = (u * map.width as f32 - 0.5).clamp(0.0, map.width as f32 - 1.0);
    let y = (v * map.height as f32 - 0.5).clamp(0.0, map.height as f32 - 1.0);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(map.width - 1), (y0 + 1).min(map.height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mix = |values: &[u8]| {
        let at = |x: usize, y: usize| f32::from(values[y * map.width + x]);
        let upper = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
        let lower = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
        (upper + (lower - upper) * fy) / 255.0
    };
    (mix(&map.near), mix(&map.loose))
}

/// Draws the page as `view` sees it over `back`, which has the size of the frame. `shift` is
/// how far, in frame pixels, the nearest things move against the farthest ones.
pub fn draw(page: &Page, back: &RgbaImage, view: View, shift: [f32; 2]) -> RgbaImage {
    let (source, zoom) = if view.zoom < HALF_BELOW {
        (&*page.half, view.zoom * 2.0)
    } else {
        (&*page.image, view.zoom)
    };
    let (sw, sh) = (source.width() as f32, source.height() as f32);
    let mut frame = back.clone();
    let (fw, fh) = (frame.width() as f32, frame.height() as f32);
    let row = frame.width() as usize * 4;
    // The point of the picture under a point of the frame, in the picture's pixels.
    let to_source = |x: f32, y: f32| {
        (
            (x - fw / 2.0) / zoom + view.x * sw,
            (y - fh / 2.0) / zoom + view.y * sh,
        )
    };
    let depth = page.depth.as_deref().filter(|_| shift != [0.0, 0.0]);
    by_rows(&mut frame, row, |y, line| {
        let fy = y as f32 + 0.5;
        for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
            let fx = x as f32 + 0.5;
            let (mut px, mut py) = to_source(fx, fy);
            if let Some(map) = depth {
                let depth = |x: f32, y: f32| {
                    let (px, py) = to_source(x, y);
                    depth_at(map, px / sw, py / sh)
                };
                let loose = depth(fx, fy).1;
                let (dx, dy) = (shift[0] * loose, shift[1] * loose);
                if dx * dx + dy * dy >= 0.0004 {
                    // From the nearest layer to the farthest: the first with something in it
                    // at its shifted place is what is seen.
                    let near =
                        |layer: f32| depth(fx - dx * (layer - 0.5), fy - dy * (layer - 0.5)).0;
                    let mut before = 1.0;
                    let mut above = near(1.0) - 1.0;
                    let mut layer = 1.0;
                    for i in 1..=LAYERS {
                        if above >= 0.0 {
                            break;
                        }
                        layer = 1.0 - i as f32 / LAYERS as f32;
                        let here = near(layer) - layer;
                        if here >= 0.0 {
                            layer = before + (layer - before) * (above / (above - here).min(-1e-5));
                            break;
                        }
                        before = layer;
                        above = here;
                    }
                    (px, py) = to_source(fx - dx * (layer - 0.5), fy - dy * (layer - 0.5));
                }
            }
            // How much of the frame pixel the page covers, so that its sides glide.
            let cover = |v: f32, size: f32| ((v.min(size - v)) * zoom + 0.5).clamp(0.0, 1.0);
            let share = cover(px, sw) * cover(py, sh);
            if share <= 0.0 {
                continue;
            }
            let color = sample(source, px, py);
            for (value, new) in pixel.iter_mut().zip(color) {
                *value = (f32::from(*value) * (1.0 - share) + new * share + 0.5) as u8;
            }
        }
    });
    frame
}

/// Puts `over` on `frame` with a share `share` of it.
pub fn blend(frame: &mut RgbaImage, over: &RgbaImage, share: f32) {
    let row = frame.width() as usize * 4;
    let data = over.as_raw();
    by_rows(frame, row, |y, line| {
        for (x, value) in line.iter_mut().enumerate() {
            let (old, new) = (f32::from(*value), f32::from(data[y * row + x]));
            *value = (old + (new - old) * share + 0.5) as u8;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(w: u32, h: u32) -> Page {
        // Red on the left half, blue on the right.
        let image = RgbaImage::from_fn(w, h, |x, _| {
            if x < w / 2 {
                image::Rgba([250, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 250, 255])
            }
        });
        Page::new(image, None)
    }

    #[test]
    fn the_view_decides_what_is_in_the_middle() {
        let page = page(400, 400);
        let back = RgbaImage::from_pixel(100, 100, image::Rgba([0, 250, 0, 255]));
        let left = draw(
            &page,
            &back,
            View {
                x: 0.25,
                y: 0.5,
                zoom: 1.0,
            },
            [0.0, 0.0],
        );
        assert!(left.get_pixel(50, 50).0[0] > 200);
        let right = draw(
            &page,
            &back,
            View {
                x: 0.75,
                y: 0.5,
                zoom: 1.0,
            },
            [0.0, 0.0],
        );
        assert!(right.get_pixel(50, 50).0[2] > 200);
        // Far away, the page is small in the middle and the backdrop shows around it.
        let far = draw(
            &page,
            &back,
            View {
                x: 0.5,
                y: 0.5,
                zoom: 0.1,
            },
            [0.0, 0.0],
        );
        assert!(far.get_pixel(2, 2).0[1] > 200 && far.get_pixel(45, 50).0[0] > 200);
    }

    #[test]
    fn near_things_move_and_borders_stay() {
        let mut map = DepthMap {
            width: 40,
            height: 40,
            near: vec![0; 1600],
            loose: vec![255; 1600],
        };
        // A near square in the middle of a far page.
        for y in 15..25 {
            for x in 15..25 {
                map.near[y * 40 + x] = 255;
            }
        }
        let image = RgbaImage::from_fn(400, 400, |x, y| {
            let inside = (150..250).contains(&x) && (150..250).contains(&y);
            image::Rgba(if inside {
                [250, 250, 250, 255]
            } else {
                [0, 0, 0, 255]
            })
        });
        let page = Page::new(image, Some(map));
        let back = RgbaImage::new(400, 400);
        let view = View {
            x: 0.5,
            y: 0.5,
            zoom: 1.0,
        };
        let still = draw(&page, &back, view, [0.0, 0.0]);
        let moved = draw(&page, &back, view, [40.0, 0.0]);
        // Just right of the square, the near square has moved over the far page.
        assert!(still.get_pixel(255, 200).0[0] < 50);
        assert!(moved.get_pixel(255, 200).0[0] > 200);
        let mut fixed = page;
        if let Some(depth) = fixed.depth.as_mut() {
            Arc::make_mut(depth).loose.fill(0);
        }
        let held = draw(&fixed, &back, view, [40.0, 0.0]);
        assert_eq!(held.get_pixel(255, 200), still.get_pixel(255, 200));
    }
}
