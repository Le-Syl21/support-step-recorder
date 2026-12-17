//! Screenshot editing: crop, highlight a region, mask a region.
//!
//! An edit never touches the original image: it renders a new one, stored as
//! a new asset, so Undo simply points the step back at the old asset.

use image::{Rgba, RgbaImage};

/// A rectangle in image pixels (top-left corner and size).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl PixelRect {
    /// The rectangle between two corners, in any order.
    pub fn from_corners(a: (u32, u32), b: (u32, u32)) -> Self {
        let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
        let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
        Self {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        }
    }

    /// The part of the rectangle inside a `width` × `height` image, or `None`
    /// if nothing of it is.
    pub fn clamped(self, width: u32, height: u32) -> Option<Self> {
        let x0 = self.x.min(width);
        let y0 = self.y.min(height);
        let x1 = self.x.saturating_add(self.w).min(width);
        let y1 = self.y.saturating_add(self.h).min(height);
        (x1 > x0 && y1 > y0).then_some(Self {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        })
    }
}

/// A mark drawn on the screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A red frame around the part the reader should look at.
    Highlight(PixelRect),
    /// A solid patch over something that must not be shown (a name, an
    /// address…). Solid, not blurred: a blur of text can sometimes be undone.
    Mask(PixelRect),
}

/// Everything done to one screenshot, in image pixels of the original.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImageEdits {
    /// Keep only this part of the image.
    pub crop: Option<PixelRect>,
    /// Drawn in order, before the crop.
    pub marks: Vec<Mark>,
}

impl ImageEdits {
    /// Whether applying these edits to a `width` × `height` image changes it.
    pub fn changes(&self, width: u32, height: u32) -> bool {
        let full = PixelRect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        };
        let crops = self
            .crop
            .and_then(|c| c.clamped(width, height))
            .is_some_and(|c| c != full);
        let marks = self.marks.iter().any(|m| match m {
            Mark::Highlight(r) | Mark::Mask(r) => r.clamped(width, height).is_some(),
        });
        crops || marks
    }
}

/// Highlight colour: the red of the click marker.
pub const HIGHLIGHT: Rgba<u8> = Rgba([235, 30, 30, 255]);

/// Frame thickness for an image of this size: visible on a 4K screenshot,
/// not heavy on a small one.
pub fn highlight_thickness(width: u32, height: u32) -> u32 {
    (width.min(height) / 250).clamp(3, 12)
}

/// Render `edits` on `image`: marks first, then the crop.
pub fn apply(mut image: RgbaImage, edits: &ImageEdits) -> RgbaImage {
    let (w, h) = image.dimensions();
    for mark in &edits.marks {
        match *mark {
            Mark::Highlight(r) => {
                if let Some(r) = r.clamped(w, h) {
                    draw_frame(&mut image, r, highlight_thickness(w, h));
                }
            }
            Mark::Mask(r) => {
                if let Some(r) = r.clamped(w, h) {
                    fill_mask(&mut image, r);
                }
            }
        }
    }
    match edits.crop.and_then(|c| c.clamped(w, h)) {
        Some(c) => image::imageops::crop_imm(&image, c.x, c.y, c.w, c.h).to_image(),
        None => image,
    }
}

/// A frame drawn inside `r` (so it stays visible after a crop to `r`).
fn draw_frame(image: &mut RgbaImage, r: PixelRect, thickness: u32) {
    let t = thickness.min(r.w.div_ceil(2)).min(r.h.div_ceil(2)).max(1);
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            let edge = x < r.x + t || x >= r.x + r.w - t || y < r.y + t || y >= r.y + r.h - t;
            if edge {
                image.put_pixel(x, y, HIGHLIGHT);
            }
        }
    }
}

/// Cover `r` with the average colour of its border, so the patch blends in
/// with the background while hiding everything inside.
fn fill_mask(image: &mut RgbaImage, r: PixelRect) {
    let mut sum = [0u64; 3];
    let mut n = 0u64;
    let mut add = |p: &Rgba<u8>| {
        for c in 0..3 {
            sum[c] += u64::from(p[c]);
        }
        n += 1;
    };
    for x in r.x..r.x + r.w {
        add(image.get_pixel(x, r.y));
        add(image.get_pixel(x, r.y + r.h - 1));
    }
    for y in r.y..r.y + r.h {
        add(image.get_pixel(r.x, y));
        add(image.get_pixel(r.x + r.w - 1, y));
    }
    let avg = |c: usize| (sum[c] / n.max(1)) as u8;
    let fill = Rgba([avg(0), avg(1), avg(2), 255]);
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            image.put_pixel(x, y, fill);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: u32, y: u32, w: u32, h: u32) -> PixelRect {
        PixelRect { x, y, w, h }
    }

    fn gradient(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            Rgba([(x % 256) as u8, (y % 256) as u8, 50, 255])
        })
    }

    #[test]
    fn corners_in_any_order() {
        assert_eq!(
            PixelRect::from_corners((30, 5), (10, 25)),
            rect(10, 5, 20, 20)
        );
    }

    #[test]
    fn clamping_keeps_the_inside_part() {
        assert_eq!(
            rect(90, 90, 50, 50).clamped(100, 100),
            Some(rect(90, 90, 10, 10))
        );
        assert_eq!(rect(100, 0, 5, 5).clamped(100, 100), None);
        assert_eq!(rect(10, 10, 0, 5).clamped(100, 100), None);
    }

    #[test]
    fn crop_keeps_the_selected_pixels() {
        let img = gradient(100, 80);
        let out = apply(
            img.clone(),
            &ImageEdits {
                crop: Some(rect(20, 10, 30, 40)),
                marks: vec![],
            },
        );
        assert_eq!(out.dimensions(), (30, 40));
        assert_eq!(out.get_pixel(0, 0), img.get_pixel(20, 10));
        assert_eq!(out.get_pixel(29, 39), img.get_pixel(49, 49));
    }

    #[test]
    fn highlight_draws_a_frame_and_leaves_the_inside() {
        let img = gradient(200, 200);
        let out = apply(
            img.clone(),
            &ImageEdits {
                crop: None,
                marks: vec![Mark::Highlight(rect(50, 50, 100, 60))],
            },
        );
        assert_eq!(*out.get_pixel(50, 50), HIGHLIGHT);
        assert_eq!(*out.get_pixel(149, 109), HIGHLIGHT);
        assert_eq!(out.get_pixel(100, 80), img.get_pixel(100, 80));
        assert_eq!(out.get_pixel(10, 10), img.get_pixel(10, 10));
    }

    #[test]
    fn mask_hides_everything_inside() {
        let img = gradient(200, 200);
        let r = rect(40, 40, 60, 30);
        let out = apply(
            img,
            &ImageEdits {
                crop: None,
                marks: vec![Mark::Mask(r)],
            },
        );
        let first = *out.get_pixel(r.x, r.y);
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                assert_eq!(*out.get_pixel(x, y), first);
            }
        }
    }

    #[test]
    fn marks_are_drawn_before_the_crop() {
        let out = apply(
            gradient(200, 200),
            &ImageEdits {
                crop: Some(rect(50, 50, 100, 100)),
                marks: vec![Mark::Highlight(rect(50, 50, 100, 100))],
            },
        );
        assert_eq!(*out.get_pixel(0, 0), HIGHLIGHT);
        assert_eq!(*out.get_pixel(99, 99), HIGHLIGHT);
    }

    #[test]
    fn detects_edits_that_change_nothing() {
        let none = ImageEdits::default();
        assert!(!none.changes(100, 100));
        let full = ImageEdits {
            crop: Some(rect(0, 0, 100, 100)),
            marks: vec![],
        };
        assert!(!full.changes(100, 100));
        let outside = ImageEdits {
            crop: None,
            marks: vec![Mark::Mask(rect(200, 200, 10, 10))],
        };
        assert!(!outside.changes(100, 100));
        let crop = ImageEdits {
            crop: Some(rect(0, 0, 50, 100)),
            marks: vec![],
        };
        assert!(crop.changes(100, 100));
    }
}
