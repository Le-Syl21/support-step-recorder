//! Screenshot editor: crop, highlight and mask, over the whole window.
//!
//! The user draws rectangles on the screenshot; nothing touches the guide
//! until "Apply", which makes one undoable edit with everything drawn.

use egui::{pos2, vec2, Color32, Id, Pos2, Rect, RichText, Sense, Stroke, StrokeKind};
use ssr_core::image_edit::{ImageEdits, Mark, PixelRect};
use uuid::Uuid;

use crate::app::App;
use crate::icons::Icon;
use crate::theme::{self, pal};
use crate::widgets::{self, Kind, Seg};

/// Drags shorter than this (in image pixels) are taken as a stray click.
const MIN_SIDE: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Crop,
    Highlight,
    Mask,
}

/// One thing drawn, in the order it was drawn (for "Undo last").
#[derive(Clone, Copy, Debug)]
enum Op {
    Crop(PixelRect),
    Mark(Mark),
}

pub struct ImageEditor {
    pub step: Uuid,
    pub asset: String,
    tool: Tool,
    ops: Vec<Op>,
    /// Where the current drag started, in image pixels.
    drag_from: Option<(u32, u32)>,
    error: Option<String>,
}

impl ImageEditor {
    pub fn new(step: Uuid, asset: String) -> Self {
        Self {
            step,
            asset,
            tool: Tool::Crop,
            ops: Vec::new(),
            drag_from: None,
            error: None,
        }
    }

    /// The edits to apply: the last crop drawn, every mark.
    fn edits(&self) -> ImageEdits {
        let mut edits = ImageEdits::default();
        for op in &self.ops {
            match *op {
                Op::Crop(r) => edits.crop = Some(r),
                Op::Mark(m) => edits.marks.push(m),
            }
        }
        edits
    }
}

/// Image pixel under a screen point, clamped to the image.
fn to_image(p: Pos2, shown: Rect, img: (u32, u32)) -> (u32, u32) {
    let fx = ((p.x - shown.min.x) / shown.width()).clamp(0.0, 1.0);
    let fy = ((p.y - shown.min.y) / shown.height()).clamp(0.0, 1.0);
    (
        (fx * img.0 as f32).round() as u32,
        (fy * img.1 as f32).round() as u32,
    )
}

/// Screen rectangle of an image rectangle.
fn to_screen(r: PixelRect, shown: Rect, img: (u32, u32)) -> Rect {
    let sx = shown.width() / img.0.max(1) as f32;
    let sy = shown.height() / img.1.max(1) as f32;
    Rect::from_min_size(
        shown.min + vec2(r.x as f32 * sx, r.y as f32 * sy),
        vec2(r.w as f32 * sx, r.h as f32 * sy),
    )
}

fn paint_op(painter: &egui::Painter, op: Op, shown: Rect, img: (u32, u32), ppp: f32) {
    match op {
        Op::Crop(r) => {
            // Darken what the crop leaves out.
            let keep = to_screen(r, shown, img);
            let shade = Color32::from_black_alpha(150);
            for part in [
                Rect::from_min_max(shown.min, pos2(shown.max.x, keep.min.y)),
                Rect::from_min_max(pos2(shown.min.x, keep.max.y), shown.max),
                Rect::from_min_max(pos2(shown.min.x, keep.min.y), pos2(keep.min.x, keep.max.y)),
                Rect::from_min_max(pos2(keep.max.x, keep.min.y), pos2(shown.max.x, keep.max.y)),
            ] {
                painter.rect_filled(part, 0.0, shade);
            }
            painter.rect_stroke(
                keep,
                0.0,
                Stroke::new(1.5, Color32::WHITE),
                StrokeKind::Outside,
            );
        }
        Op::Mark(Mark::Highlight(r)) => {
            let scale = shown.width() / img.0.max(1) as f32;
            let t = ssr_core::image_edit::highlight_thickness(img.0, img.1) as f32 * scale;
            painter.rect_stroke(
                to_screen(r, shown, img),
                0.0,
                Stroke::new(t.max(1.0 / ppp), Color32::from_rgb(235, 30, 30)),
                StrokeKind::Inside,
            );
        }
        Op::Mark(Mark::Mask(r)) => {
            let rect = to_screen(r, shown, img);
            painter.rect_filled(rect, 0.0, Color32::from_gray(128));
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, Color32::from_gray(90)),
                StrokeKind::Inside,
            );
        }
    }
}

/// The editor over the whole window, while `app.image_editor` is set.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut ed) = app.image_editor.take() else {
        return;
    };
    let Some(snap) = app.snapshot.clone() else {
        return;
    };
    let Some(tex) = app.textures.full(ctx, &snap.dir, &ed.asset) else {
        return;
    };
    let lang = app.lang;
    let p = pal(ctx);
    let img = (tex.resolution()[0] as u32, tex.resolution()[1] as u32);
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut apply = false;

    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("image_editor"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.painter().rect_filled(screen, 0.0, p.bg);
            let inner = screen.shrink(12.0);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            let ui = &mut child;

            ui.horizontal_wrapped(|ui| {
                let segs = [
                    Seg {
                        icon: Some(Icon::Crop),
                        label: Some(lang.pick("Recadrer", "Crop", "Recortar")),
                        tip: lang.pick(
                            "Tracez la partie à garder",
                            "Draw the part to keep",
                            "Dibuja la parte que se conserva",
                        ),
                    },
                    Seg {
                        icon: Some(Icon::Highlight),
                        label: Some(lang.pick("Encadrer", "Highlight", "Resaltar")),
                        tip: lang.pick(
                            "Tracez un cadre rouge autour de ce qu'il faut regarder",
                            "Draw a red frame around what to look at",
                            "Dibuja un marco rojo alrededor de lo que hay que mirar",
                        ),
                    },
                    Seg {
                        icon: Some(Icon::Mask),
                        label: Some(lang.pick("Masquer", "Hide", "Ocultar")),
                        tip: lang.pick(
                            "Tracez la zone à cacher (nom, adresse…) : elle est recouverte",
                            "Draw the area to hide (a name, an address…): it is covered",
                            "Dibuja la zona que se oculta (nombre, dirección…): queda cubierta",
                        ),
                    },
                ];
                let tools = [Tool::Crop, Tool::Highlight, Tool::Mask];
                let current = tools.iter().position(|t| *t == ed.tool).unwrap_or(0);
                if let Some(i) = widgets::segmented(ui, &segs, current) {
                    ed.tool = tools[i];
                }
                ui.add_space(8.0);
                ui.add_enabled_ui(!ed.ops.is_empty(), |ui| {
                    if widgets::button(
                        ui,
                        Kind::Ghost,
                        Some(Icon::Undo),
                        lang.pick("Annuler le dernier tracé", "Undo last", "Deshacer el último"),
                    )
                    .clicked()
                    {
                        ed.ops.pop();
                        ed.error = None;
                    }
                });
                ui.add_space(8.0);
                let has_edits = ed.edits().changes(img.0, img.1);
                ui.add_enabled_ui(has_edits, |ui| {
                    if widgets::button(
                        ui,
                        Kind::Primary,
                        Some(Icon::Check),
                        lang.pick("Appliquer", "Apply", "Aplicar"),
                    )
                    .on_hover_text(lang.pick(
                        "Remplace la capture de l'étape (Ctrl+Z pour revenir à l'originale)",
                        "Replaces the step's screenshot (Ctrl+Z brings the original back)",
                        "Reemplaza la captura del paso (Ctrl+Z recupera la original)",
                    ))
                    .clicked()
                    {
                        apply = true;
                    }
                });
                if widgets::button(ui, Kind::Secondary, None, lang.pick("Annuler", "Cancel", "Cancelar"))
                    .on_hover_text(lang.pick("Échap", "Esc", "Esc"))
                    .clicked()
                {
                    close = true;
                }
            });
            let hint = match &ed.error {
                Some(e) => RichText::new(e).color(p.record),
                None => RichText::new(lang.pick(
                    "Tracez un rectangle sur la capture avec la souris. Les tracés s'ajoutent ; un nouveau recadrage remplace le précédent.",
                    "Drag a rectangle on the screenshot. Marks add up; a new crop replaces the previous one.",
                    "Arrastra un rectángulo sobre la captura. Las marcas se suman; un nuevo recorte reemplaza al anterior.",
                ))
                .size(theme::SIZE_SMALL)
                .color(p.text_faint),
            };
            ui.add(egui::Label::new(hint).wrap());
            ui.add_space(6.0);

            // The canvas: the whole screenshot, fitted, never upscaled past 2×.
            let avail = ui.available_size().max(vec2(40.0, 40.0));
            let (canvas, resp) = ui.allocate_exact_size(avail, Sense::drag());
            let size = tex.resolution_vec2();
            let scale = (canvas.width() / size.x).min(canvas.height() / size.y).min(2.0);
            let shown = Rect::from_center_size(canvas.center(), size * scale);
            let painter = ui.painter_at(canvas);
            painter.rect_filled(canvas, theme::RADIUS_SMALL, p.canvas);
            painter.image(
                tex.id(),
                shown,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            let ppp = ctx.pixels_per_point();
            for op in &ed.ops {
                paint_op(&painter, *op, shown, img, ppp);
            }

            if resp.drag_started() {
                ed.drag_from = resp.interact_pointer_pos().map(|p| to_image(p, shown, img));
            }
            let current = match (ed.drag_from, resp.interact_pointer_pos()) {
                (Some(from), Some(now)) => {
                    let r = PixelRect::from_corners(from, to_image(now, shown, img));
                    (r.w >= MIN_SIDE && r.h >= MIN_SIDE).then_some(match ed.tool {
                        Tool::Crop => Op::Crop(r),
                        Tool::Highlight => Op::Mark(Mark::Highlight(r)),
                        Tool::Mask => Op::Mark(Mark::Mask(r)),
                    })
                }
                _ => None,
            };
            if let Some(op) = current {
                paint_op(&painter, op, shown, img, ppp);
            }
            if resp.drag_stopped() {
                if let Some(op) = current {
                    ed.ops.push(op);
                    ed.error = None;
                }
                ed.drag_from = None;
            }
            resp.on_hover_cursor(egui::CursorIcon::Crosshair);
        });

    if apply {
        let edits = ed.edits();
        let step = ed.step;
        if app.edit(|d| d.edit_screenshot(step, &edits)).is_some() {
            return;
        }
        ed.error = Some(
            lang.pick(
                "La capture n'a pas pu être modifiée.",
                "The screenshot could not be edited.",
                "No se pudo editar la captura.",
            )
            .to_string(),
        );
    }
    if !close {
        app.image_editor = Some(ed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_image_coordinates_round_trip() {
        let shown = Rect::from_min_size(pos2(100.0, 50.0), vec2(400.0, 300.0));
        let img = (800, 600);
        assert_eq!(to_image(pos2(100.0, 50.0), shown, img), (0, 0));
        assert_eq!(to_image(pos2(500.0, 350.0), shown, img), (800, 600));
        assert_eq!(to_image(pos2(0.0, 1000.0), shown, img), (0, 600), "clamped");
        let r = PixelRect {
            x: 200,
            y: 100,
            w: 400,
            h: 200,
        };
        let s = to_screen(r, shown, img);
        assert_eq!(
            s,
            Rect::from_min_size(pos2(200.0, 100.0), vec2(200.0, 100.0))
        );
    }

    #[test]
    fn the_last_crop_wins_and_marks_add_up() {
        let mut ed = ImageEditor::new(Uuid::nil(), String::new());
        let a = PixelRect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let b = PixelRect {
            x: 5,
            y: 5,
            w: 10,
            h: 10,
        };
        ed.ops = vec![
            Op::Crop(a),
            Op::Mark(Mark::Mask(a)),
            Op::Crop(b),
            Op::Mark(Mark::Highlight(b)),
        ];
        let e = ed.edits();
        assert_eq!(e.crop, Some(b));
        assert_eq!(e.marks, vec![Mark::Mask(a), Mark::Highlight(b)]);
    }
}
