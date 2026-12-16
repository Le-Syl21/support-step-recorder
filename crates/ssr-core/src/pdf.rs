//! PDF rendering of a guide: the same content as the HTML report (title,
//! introduction, numbered steps with their notes and screenshots), laid out on
//! A4 pages with a bookmark per step.
//!
//! Text is set in the Ubuntu font egui already ships, so the PDF needs no
//! system font and the binary carries no extra font. Screenshots are scaled
//! down to print resolution and stored as JPEG to keep the file small.

use std::io;

use image::imageops::FilterType;
use image::ImageReader;
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, TextDirection};
use krilla::Document;
use skrifa::instance::{LocationRef, Size as FontSize};
use skrifa::{FontRef, MetadataProvider};

use crate::export::{step_context, subtitle, GuideView};
use crate::i18n::Lang;
use crate::model::{Action, Step, StepKind};

const PAGE_W: f32 = 595.0; // A4, in points
const PAGE_H: f32 = 842.0;
const MARGIN: f32 = 48.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;
const TOP: f32 = MARGIN;
const BOTTOM: f32 = PAGE_H - MARGIN;
/// A screenshot never takes more than this share of the usable height, so
/// a step (title, notes, image) normally fits on one page.
const MAX_IMAGE_H: f32 = (BOTTOM - TOP) * 0.62;
/// Widest screenshot kept, in pixels: about 220 dpi across the text column.
const MAX_IMAGE_PX: u32 = 1600;
const JPEG_QUALITY: u8 = 88;

const STEP_INDENT: f32 = 30.0;
const BADGE_R: f32 = 10.0;

const ACCENT: (u8, u8, u8) = (0x2b, 0x6c, 0xb0);
const TYPED: (u8, u8, u8) = (0xd6, 0x9e, 0x2e);
const TEXT: (u8, u8, u8) = (0x1a, 0x20, 0x2c);
const MUTED: (u8, u8, u8) = (0x5f, 0x67, 0x73);
const RULE: (u8, u8, u8) = (0xc8, 0xcd, 0xd5);

/// Text measurement with the same font the PDF embeds.
struct Typeface {
    font: Font,
    data: &'static [u8],
}

impl Typeface {
    fn new() -> io::Result<Self> {
        let data = epaint_default_fonts::UBUNTU_LIGHT;
        let font = Font::new(data.to_vec().into(), 0)
            .ok_or_else(|| io::Error::other("embedded font unreadable"))?;
        Ok(Self { font, data })
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let Ok(f) = FontRef::new(self.data) else {
            return text.chars().count() as f32 * size * 0.5;
        };
        let charmap = f.charmap();
        let metrics = f.glyph_metrics(FontSize::new(size), LocationRef::default());
        text.chars()
            .map(|c| {
                let gid = charmap.map(c).unwrap_or_default();
                metrics.advance_width(gid).unwrap_or(size * 0.5)
            })
            .sum()
    }

    /// Greedy word wrap; a word wider than the line is cut between characters.
    /// Explicit line breaks are kept, blank lines included.
    fn wrap(&self, text: &str, size: f32, width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.lines() {
            let mut line = String::new();
            for word in para.split_whitespace() {
                let candidate = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if self.width(&candidate, size) <= width {
                    line = candidate;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                for c in word.chars() {
                    line.push(c);
                    if self.width(&line, size) > width && line.chars().count() > 1 {
                        line.pop();
                        lines.push(std::mem::take(&mut line));
                        line.push(c);
                    }
                }
            }
            lines.push(line);
        }
        lines
    }
}

/// One thing to draw, positioned relative to the top of its block.
enum Item {
    Text {
        x: f32,
        /// Baseline, from the top of the block.
        y: f32,
        size: f32,
        color: (u8, u8, u8),
        text: String,
    },
    Badge {
        y: f32,
        number: usize,
        color: (u8, u8, u8),
    },
    Rule {
        y: f32,
    },
    Image {
        y: f32,
        w: f32,
        h: f32,
        image: Image,
    },
}

/// A run of items that is kept on one page when it fits.
struct Block {
    height: f32,
    items: Vec<Item>,
    /// Bookmark title, for a step.
    outline: Option<String>,
}

struct BlockBuilder<'a> {
    tf: &'a Typeface,
    y: f32,
    items: Vec<Item>,
}

impl<'a> BlockBuilder<'a> {
    fn new(tf: &'a Typeface) -> Self {
        Self {
            tf,
            y: 0.0,
            items: Vec::new(),
        }
    }

    fn paragraph(&mut self, text: &str, x: f32, size: f32, color: (u8, u8, u8)) {
        let leading = size * 1.4;
        for line in self.tf.wrap(text, size, CONTENT_W - x) {
            self.y += leading;
            if !line.is_empty() {
                self.items.push(Item::Text {
                    x,
                    y: self.y - leading * 0.28,
                    size,
                    color,
                    text: line,
                });
            }
        }
    }

    fn gap(&mut self, h: f32) {
        self.y += h;
    }

    fn finish(self, outline: Option<String>) -> Block {
        Block {
            height: self.y,
            items: self.items,
            outline,
        }
    }
}

/// Decode, scale down to print size and re-encode as JPEG.
fn load_image(bytes: &[u8]) -> io::Result<Image> {
    let img = ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()?
        .decode()
        .map_err(io::Error::other)?;
    let img = if img.width() > MAX_IMAGE_PX {
        img.resize(MAX_IMAGE_PX, u32::MAX, FilterType::CatmullRom)
    } else {
        img
    };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode_image(&img.to_rgb8())
        .map_err(io::Error::other)?;
    Image::from_jpeg(jpeg.into(), true).map_err(io::Error::other)
}

fn header_block(tf: &Typeface, view: &GuideView<'_>, lang: Lang) -> Block {
    let mut b = BlockBuilder::new(tf);
    b.paragraph(view.title, 0.0, 20.0, ACCENT);
    b.gap(2.0);
    let meta = format!(
        "{} {} {}",
        view.steps.len(),
        subtitle(view.show_elapsed, lang),
        view.date
    );
    b.paragraph(&meta, 0.0, 9.0, MUTED);
    b.gap(8.0);
    b.items.push(Item::Rule { y: b.y });
    b.gap(14.0);
    if !view.description.trim().is_empty() {
        b.paragraph(view.description.trim_end(), 0.0, 10.5, TEXT);
        b.gap(14.0);
    }
    b.finish(None)
}

fn step_block(
    tf: &Typeface,
    step: &Step,
    lang: Lang,
    show_elapsed: bool,
    read_asset: &dyn Fn(&str) -> io::Result<Vec<u8>>,
) -> io::Result<Block> {
    let typed = matches!(step.action, Action::Text { .. }) && step.kind == StepKind::Captured;
    let title = step.display_title(lang);
    let mut b = BlockBuilder::new(tf);
    b.items.push(Item::Badge {
        y: BADGE_R + 1.0,
        number: step.index,
        color: if typed { TYPED } else { ACCENT },
    });
    b.gap(2.0);
    b.paragraph(&title, STEP_INDENT, 12.5, TEXT);
    // The badge is taller than a single title line.
    b.y = b.y.max(2.0 * BADGE_R + 2.0);
    let ctx = step_context(step, show_elapsed);
    if !ctx.is_empty() {
        b.paragraph(&ctx, STEP_INDENT, 8.5, MUTED);
    }
    if !step.notes.trim().is_empty() {
        b.gap(4.0);
        b.paragraph(step.notes.trim_end(), STEP_INDENT, 10.5, TEXT);
    }
    if let Some(name) = &step.screenshot {
        let image = load_image(&read_asset(name)?)?;
        let (pw, ph) = image.size();
        let max_w = CONTENT_W - STEP_INDENT;
        let scale = (max_w / pw as f32).min(MAX_IMAGE_H / ph as f32);
        let (w, h) = (pw as f32 * scale, ph as f32 * scale);
        b.gap(8.0);
        b.items.push(Item::Image {
            y: b.y,
            w,
            h,
            image,
        });
        b.gap(h);
    }
    b.gap(22.0);
    Ok(b.finish(Some(format!("{}. {title}", step.index))))
}

fn fill(color: (u8, u8, u8)) -> Fill {
    Fill {
        paint: rgb::Color::new(color.0, color.1, color.2).into(),
        ..Default::default()
    }
}

fn circle(cx: f32, cy: f32, r: f32) -> Option<krilla::geom::Path> {
    // Four cubic arcs; 0.5523 is the usual control-point ratio for a circle.
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(cx + r, cy);
    pb.cubic_to(cx + r, cy + k, cx + k, cy + r, cx, cy + r);
    pb.cubic_to(cx - k, cy + r, cx - r, cy + k, cx - r, cy);
    pb.cubic_to(cx - r, cy - k, cx - k, cy - r, cx, cy - r);
    pb.cubic_to(cx + k, cy - r, cx + r, cy - k, cx + r, cy);
    pb.close();
    pb.finish()
}

fn draw_text(
    s: &mut Surface<'_>,
    tf: &Typeface,
    x: f32,
    y: f32,
    size: f32,
    c: (u8, u8, u8),
    text: &str,
) {
    s.set_fill(Some(fill(c)));
    s.draw_text(
        Point::from_xy(x, y),
        tf.font.clone(),
        size,
        text,
        false,
        TextDirection::Auto,
    );
}

fn draw_item(s: &mut Surface<'_>, tf: &Typeface, top: f32, item: &Item) {
    match item {
        Item::Text {
            x,
            y,
            size,
            color,
            text,
        } => draw_text(s, tf, MARGIN + x, top + y, *size, *color, text),
        Item::Badge { y, number, color } => {
            let (cx, cy) = (MARGIN + BADGE_R, top + y);
            if let Some(path) = circle(cx, cy, BADGE_R) {
                s.set_stroke(None);
                s.set_fill(Some(fill(*color)));
                s.draw_path(&path);
            }
            let label = number.to_string();
            let size = if label.len() > 2 { 7.5 } else { 9.5 };
            let w = tf.width(&label, size);
            draw_text(
                s,
                tf,
                cx - w / 2.0,
                cy + size * 0.35,
                size,
                (255, 255, 255),
                &label,
            );
        }
        Item::Rule { y } => {
            if let Some(r) = Rect::from_xywh(MARGIN, top + y, CONTENT_W, 0.8) {
                let mut pb = PathBuilder::new();
                pb.push_rect(r);
                if let Some(path) = pb.finish() {
                    s.set_stroke(None);
                    s.set_fill(Some(fill(ACCENT)));
                    s.draw_path(&path);
                }
            }
        }
        Item::Image { y, w, h, image } => {
            let (x, y) = (MARGIN + STEP_INDENT, top + y);
            if let Some(size) = Size::from_wh(*w, *h) {
                s.push_transform(&Transform::from_translate(x, y));
                s.draw_image(image.clone(), size);
                s.pop();
            }
            if let Some(r) = Rect::from_xywh(x, y, *w, *h) {
                let mut pb = PathBuilder::new();
                pb.push_rect(r);
                if let Some(path) = pb.finish() {
                    s.set_fill(None);
                    s.set_stroke(Some(Stroke {
                        paint: rgb::Color::new(RULE.0, RULE.1, RULE.2).into(),
                        width: 0.6,
                        ..Default::default()
                    }));
                    s.draw_path(&path);
                    s.set_stroke(None);
                }
            }
        }
    }
}

/// Where each block lands: page index and top offset.
fn paginate(blocks: &[Block]) -> Vec<(usize, f32)> {
    let mut out = Vec::with_capacity(blocks.len());
    let (mut page, mut y) = (0usize, TOP);
    for b in blocks {
        // Move a block that does not fit to the next page, unless it is
        // already alone at the top of one (it would never fit then).
        if y + b.height > BOTTOM && y > TOP {
            page += 1;
            y = TOP;
        }
        out.push((page, y));
        y += b.height;
    }
    out
}

/// Render the guide as a PDF document.
pub fn render_guide_pdf(
    view: &GuideView<'_>,
    lang: Lang,
    read_asset: &dyn Fn(&str) -> io::Result<Vec<u8>>,
) -> io::Result<Vec<u8>> {
    let tf = Typeface::new()?;
    let mut blocks = vec![header_block(&tf, view, lang)];
    for step in view.steps {
        blocks.push(step_block(&tf, step, lang, view.show_elapsed, read_asset)?);
    }
    let places = paginate(&blocks);
    let pages = places.last().map_or(1, |(p, _)| p + 1);

    let mut doc = Document::new();
    let mut outline = Outline::new();
    let footer_title = view.title.trim();
    for page_idx in 0..pages {
        let settings =
            PageSettings::from_wh(PAGE_W, PAGE_H).ok_or_else(|| io::Error::other("page size"))?;
        let mut page = doc.start_page_with(settings);
        let mut s = page.surface();
        for (b, &(p, top)) in blocks.iter().zip(&places) {
            if p != page_idx {
                continue;
            }
            for item in &b.items {
                draw_item(&mut s, &tf, top, item);
            }
            if let Some(title) = &b.outline {
                outline.push_child(OutlineNode::new(
                    title.clone(),
                    XyzDestination::new(page_idx, Point::from_xy(MARGIN, top)),
                ));
            }
        }
        let footer = format!("{footer_title} — {} / {pages}", page_idx + 1);
        let w = tf.width(&footer, 8.0);
        draw_text(
            &mut s,
            &tf,
            (PAGE_W - w) / 2.0,
            PAGE_H - MARGIN / 2.0,
            8.0,
            MUTED,
            &footer,
        );
        s.finish();
        page.finish();
    }
    doc.set_outline(outline);
    doc.set_metadata(
        Metadata::new()
            .title(view.title.to_owned())
            .language(lang.code().to_owned())
            .creator("Support Step Recorder".to_owned()),
    );
    doc.finish().map_err(|e| io::Error::other(format!("{e:?}")))
}
