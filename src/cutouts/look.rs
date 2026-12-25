//! What can be done to the picture of an object: a white rim like that of a sticker, turning it,
//! rubbing parts out and bringing them back, and leaving out loose pieces.

use image::RgbaImage;

/// The picture on a white shape that reaches `rim` pixels beyond it, larger by that on every side.
pub(super) fn with_rim(picture: &RgbaImage, rim: u32) -> RgbaImage {
    let (w, h) = (picture.width() + 2 * rim, picture.height() + 2 * rim);
    let mut out = RgbaImage::new(w, h);
    let mut away = vec![f32::MAX; (w * h) as usize];
    for (x, y, p) in picture.enumerate_pixels() {
        if p.0[3] > 100 {
            away[((y + rim) * w + x + rim) as usize] = 0.0;
        }
    }
    squared_distances(&mut away, w as usize);
    for (away, p) in away.iter().zip(out.pixels_mut()) {
        // Half a pixel of softness at the edge.
        let cover = (rim as f32 + 0.5 - away.sqrt()).clamp(0.0, 1.0);
        *p = image::Rgba([255, 255, 255, (cover * 255.0) as u8]);
    }
    image::imageops::overlay(&mut out, picture, rim.into(), rim.into());
    out
}

/// Turns zeros and very large numbers into the squared distances to the nearest zero: along
/// the rows first, and then along the columns.
fn squared_distances(field: &mut [f32], width: usize) {
    if width == 0 {
        return;
    }
    for row in field.chunks_exact_mut(width) {
        let line = nearest(row);
        row.copy_from_slice(&line);
    }
    for x in 0..width {
        let column: Vec<f32> = field.iter().skip(x).step_by(width).copied().collect();
        for (y, value) in nearest(&column).into_iter().enumerate() {
            field[y * width + x] = value;
        }
    }
}

/// The lower envelope of parabolas that stand on each place.
fn nearest(line: &[f32]) -> Vec<f32> {
    let mut stands: Vec<(usize, f32)> = Vec::new();
    for (q, &height) in line.iter().enumerate() {
        if height == f32::MAX {
            continue;
        }
        let mut from = f32::NEG_INFINITY;
        while let Some(&(p, before)) = stands.last() {
            let (a, b) = (p as f32, q as f32);
            from = ((height + b * b) - (line[p] + a * a)) / (2.0 * (b - a));
            if from > before {
                break;
            }
            stands.pop();
            from = f32::NEG_INFINITY;
        }
        stands.push((q, from));
    }
    let mut out = vec![f32::MAX; line.len()];
    let mut at = 0;
    for (x, value) in out.iter_mut().enumerate() {
        while stands.get(at + 1).is_some_and(|next| next.1 < x as f32) {
            at += 1;
        }
        if let Some((p, _)) = stands.get(at) {
            let far = x as f32 - *p as f32;
            *value = far * far + line[*p];
        }
    }
    out
}

/// Turns the picture clockwise around its middle. The result is large enough for its corners.
pub(super) fn turned(picture: &RgbaImage, degrees: f32) -> RgbaImage {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let wide = (w * cos.abs() + h * sin.abs() - 0.01).ceil().max(1.0);
    let high = (w * sin.abs() + h * cos.abs() - 0.01).ceil().max(1.0);
    let at = |x: i64, y: i64| -> [f32; 4] {
        let inside = x >= 0 && y >= 0 && x < w as i64 && y < h as i64;
        if !inside {
            return [0.0; 4];
        }
        let p = picture.get_pixel(x as u32, y as u32).0.map(f32::from);
        // Clear pixels must not give their color to their neighbours.
        let cover = p[3] / 255.0;
        [p[0] * cover, p[1] * cover, p[2] * cover, p[3]]
    };
    RgbaImage::from_fn(wide as u32, high as u32, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - wide / 2.0, y as f32 + 0.5 - high / 2.0);
        let u = dx * cos + dy * sin + w / 2.0 - 0.5;
        let v = dy * cos - dx * sin + h / 2.0 - 0.5;
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let corners = [
            (at(x0, y0), (1.0 - fx) * (1.0 - fy)),
            (at(x0 + 1, y0), fx * (1.0 - fy)),
            (at(x0, y0 + 1), (1.0 - fx) * fy),
            (at(x0 + 1, y0 + 1), fx * fy),
        ];
        let sum = |i: usize| corners.iter().map(|(p, share)| p[i] * share).sum::<f32>();
        let alpha = sum(3);
        let color = |i: usize| {
            if alpha > 0.0 {
                (sum(i) * 255.0 / alpha).round().min(255.0) as u8
            } else {
                0
            }
        };
        image::Rgba([color(0), color(1), color(2), alpha.round() as u8])
    })
}

/// Rubs out what is around a point, or brings it back. Says whether that changed anything.
pub(super) fn brush(
    picture: &mut RgbaImage,
    [cx, cy]: [f32; 2],
    radius: f32,
    bring_back: bool,
) -> bool {
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let from = |v: f32| (v - radius - 1.0).max(0.0) as u32;
    let to = |v: f32, size: f32| (v + radius + 2.0).clamp(0.0, size) as u32;
    let mut changed = false;
    for y in from(cy)..to(cy, h) {
        for x in from(cx)..to(cx, w) {
            let away = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let cover = ((radius - away + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            let alpha = &mut picture.get_pixel_mut(x, y).0[3];
            let new = if bring_back {
                (*alpha).max(cover)
            } else {
                (*alpha).min(255 - cover)
            };
            changed |= new != *alpha;
            *alpha = new;
        }
    }
    changed
}

/// Keeps the largest connected piece and those that are at least `least` of its size. Says
/// whether there were others.
pub(super) fn leave_out_pieces(picture: &mut RgbaImage, least: f32) -> bool {
    let width = picture.width() as usize;
    let mut mask: Vec<bool> = picture.pixels().map(|p| p.0[3] > 0).collect();
    if !crate::extract::drop_islands(&mut mask, width, least) {
        return false;
    }
    for (p, kept) in picture.pixels_mut().zip(mask) {
        if !kept {
            p.0[3] = 0;
        }
    }
    true
}

/// The picture for a file: nothing is left of what was rubbed out.
pub(super) fn cleared(mut picture: RgbaImage) -> RgbaImage {
    for p in picture.pixels_mut().filter(|p| p.0[3] == 0) {
        p.0 = [0; 4];
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const RED: Rgba<u8> = Rgba([200, 0, 0, 255]);

    #[test]
    fn a_rim_is_equally_wide_all_around() {
        let mut picture = RgbaImage::new(30, 30);
        for (x, y, p) in picture.enumerate_pixels_mut() {
            if (10..20).contains(&x) && (10..20).contains(&y) {
                *p = RED;
            }
        }
        let out = with_rim(&picture, 5);
        assert_eq!(out.dimensions(), (40, 40));
        let alpha = |x: u32, y: u32| out.get_pixel(x, y).0[3];
        assert_eq!(*out.get_pixel(20, 20), RED);
        assert_eq!((alpha(20, 11), alpha(11, 20), alpha(20, 8)), (255, 255, 0));
        // Round at the corners.
        assert_eq!(alpha(11, 11), 0);
        assert!(alpha(12, 12) > 200);
    }

    #[test]
    fn a_quarter_turn_moves_the_corners() {
        let mut picture = RgbaImage::from_pixel(20, 10, Rgba([0, 0, 200, 255]));
        picture.put_pixel(0, 0, RED);
        let out = turned(&picture, 90.0);
        assert_eq!(out.dimensions(), (10, 20));
        assert!(out.get_pixel(9, 0).0[0] > 190);
        assert_eq!(turned(&picture, 0.0), picture);
    }

    #[test]
    fn what_was_rubbed_out_can_come_back() {
        let mut picture = RgbaImage::from_pixel(20, 20, RED);
        assert!(brush(&mut picture, [10.0, 10.0], 4.0, false));
        assert_eq!(picture.get_pixel(10, 10).0, [200, 0, 0, 0]);
        assert_eq!(*picture.get_pixel(1, 1), RED);
        assert!(brush(&mut picture, [10.0, 10.0], 6.0, true));
        assert_eq!(*picture.get_pixel(10, 10), RED);
        assert!(!brush(&mut picture, [90.0, 10.0], 6.0, true));
    }
}
