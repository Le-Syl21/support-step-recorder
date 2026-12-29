//! Modal layers: the unsaved-changes question, the privacy notice, the
//! guide details, "replace or insert?" for an added image, warnings, the
//! background-work progress and the enlarged screenshot.

use eframe::egui;
use egui::{Id, Margin, RichText, Sense};

use crate::app::{App, Intent};
use crate::icons::{self, Icon};
use crate::theme::{self, pal};
use crate::widgets::{self, Kind};

/// A modal card with an icon, a title and a message; `buttons` fills the row.
fn modal<R>(
    ctx: &egui::Context,
    id: &str,
    icon: Icon,
    tone: egui::Color32,
    title: &str,
    message: &str,
    buttons: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let p = pal(ctx);
    egui::Modal::new(Id::unique(id))
        .frame(card_frame(ctx).inner_margin(Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(34.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, egui::CornerRadius::same(9), p.tint(tone, 36));
                icon.paint(ui.painter(), rect.shrink(8.0), tone);
                ui.label(RichText::new(title).size(18.0).strong().color(p.text));
            });
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(message).color(p.text_muted)).wrap());
            ui.add_space(14.0);
            ui.horizontal_wrapped(buttons).inner
        })
        .inner
}

pub fn card_frame(ctx: &egui::Context) -> egui::Frame {
    let p = pal(ctx);
    egui::Frame::new()
        .fill(p.surface)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS))
        .shadow(ctx.global_style().visuals.window_shadow)
}

/// "Save changes?" before something replaces or closes the guide.
pub fn unsaved_changes(app: &mut App, ctx: &egui::Context) {
    let Some(intent) = app.pending.clone() else {
        return;
    };
    let lang = app.lang;
    let p = pal(ctx);
    let what = match intent {
        Intent::NewRecording => lang.pick(
            "Un nouvel enregistrement fermera ce guide.",
            "A new recording will close this guide.",
            "Una nueva grabación cerrará esta guía.",
        ),
        Intent::OpenProject | Intent::OpenRecording | Intent::Recover(_) => lang.pick(
            "Ouvrir un autre guide fermera celui-ci.",
            "Opening another guide will close this one.",
            "Abrir otra guía cerrará esta.",
        ),
        Intent::CloseGuide => lang.pick(
            "Ce guide va être fermé.",
            "This guide will be closed.",
            "Esta guía se va a cerrar.",
        ),
        Intent::Quit => lang.pick(
            "L'application va se fermer.",
            "The application is about to close.",
            "La aplicación se va a cerrar.",
        ),
    };
    let message = format!(
        "{what} {}",
        lang.pick(
            "Ses modifications ne sont pas enregistrées dans un projet (un export ZIP ne suffit pas pour reprendre l'édition).",
            "Its changes are not saved to a project (an exported ZIP is not enough to keep editing).",
            "Sus cambios no están guardados en un proyecto (un ZIP exportado no basta para seguir editando).",
        )
    );
    #[derive(PartialEq)]
    enum Choice {
        None,
        Save,
        Discard,
        Cancel,
    }
    let choice = modal(
        ctx,
        "unsaved_changes",
        Icon::Warning,
        p.warning,
        lang.pick(
            "Enregistrer les modifications ?",
            "Save changes?",
            "¿Guardar los cambios?",
        ),
        &message,
        |ui| {
            if widgets::button(
                ui,
                Kind::Primary,
                Some(Icon::Save),
                lang.pick(
                    "Enregistrer le projet…",
                    "Save project…",
                    "Guardar proyecto…",
                ),
            )
            .clicked()
            {
                return Choice::Save;
            }
            if widgets::button(
                ui,
                Kind::Secondary,
                Some(Icon::Trash),
                lang.pick("Ne pas enregistrer", "Don't save", "No guardar"),
            )
            .clicked()
            {
                return Choice::Discard;
            }
            if widgets::button(
                ui,
                Kind::Ghost,
                None,
                lang.pick("Annuler", "Cancel", "Cancelar"),
            )
            .clicked()
            {
                return Choice::Cancel;
            }
            Choice::None
        },
    );
    let choice = if choice == Choice::None && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        Choice::Cancel
    } else {
        choice
    };
    match choice {
        Choice::Save => app.save_then(intent),
        Choice::Discard => app.perform(intent),
        Choice::Cancel => app.pending = None,
        Choice::None => {}
    }
}

/// Before the first recording: what is captured, and where it stays.
pub fn privacy(app: &mut App, ctx: &egui::Context) {
    if !app.privacy_prompt {
        return;
    }
    let lang = app.lang;
    let p = pal(ctx);
    let mut choice = 0;
    modal(
        ctx,
        "privacy",
        Icon::Keyboard,
        p.warning,
        lang.pick("Avant d'enregistrer", "Before recording", "Antes de grabar"),
        lang.pick(
            "L'enregistreur capture une image de la fenêtre à chaque clic et le texte que vous tapez entre deux clics — y compris un mot de passe tapé par erreur. Rien ne quitte cet ordinateur. Après l'arrêt, relisez les étapes : vous pouvez masquer un texte saisi, retirer une capture ou supprimer une étape avant d'exporter. Sur un poste géré, vérifiez que la capture clavier est autorisée.",
            "The recorder takes a picture of the window at each click and keeps the text you type between clicks — including a password typed by mistake. Nothing leaves this computer. After stopping, review the steps: you can redact typed text, remove a screenshot or delete a step before exporting. On a managed workstation, check that keyboard capture is allowed.",
            "El grabador captura una imagen de la ventana en cada clic y el texto que escribes entre clics, incluida una contraseña escrita por error. Nada sale de este equipo. Al detener la grabación, revisa los pasos: puedes ocultar un texto introducido, quitar una captura o eliminar un paso antes de exportar. En un equipo administrado, comprueba que se permite la captura del teclado.",
        ),
        |ui| {
            if widgets::button(
                ui,
                Kind::Record,
                Some(Icon::Record),
                lang.pick(
                    "J'ai compris, enregistrer",
                    "I understand, record",
                    "Entendido, grabar",
                ),
            )
            .clicked()
            {
                choice = 1;
            }
            if widgets::button(ui, Kind::Ghost, None, lang.pick("Annuler", "Cancel", "Cancelar")).clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                choice = 2;
            }
        },
    );
    match choice {
        1 => app.accept_privacy(),
        2 => app.privacy_prompt = false,
        _ => {}
    }
}

/// The guide's title and introduction.
/// "New recording" from an open guide: the start screen is not there to show
/// when a click takes its screenshot, so this does, before anything starts.
pub fn new_recording(app: &mut App, ctx: &egui::Context) {
    if !app.new_recording_prompt {
        return;
    }
    let lang = app.lang;
    let p = pal(ctx);
    let mut choice = 0;
    let modal = egui::Modal::new(Id::unique("new_recording"))
        .frame(card_frame(ctx).inner_margin(Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_width(520.0);
            ui.label(
                RichText::new(lang.pick(
                    "Nouvel enregistrement",
                    "New recording",
                    "Nueva grabación",
                ))
                .size(18.0)
                .strong()
                .color(p.text),
            );
            ui.add_space(10.0);
            crate::screens::recording_options(app, ui);
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::button(
                    ui,
                    Kind::Record,
                    Some(Icon::Record),
                    lang.pick(
                        "Démarrer l'enregistrement",
                        "Start recording",
                        "Iniciar la grabación",
                    ),
                )
                .clicked()
                {
                    choice = 1;
                }
                if widgets::button(
                    ui,
                    Kind::Ghost,
                    None,
                    lang.pick("Annuler", "Cancel", "Cancelar"),
                )
                .clicked()
                {
                    choice = 2;
                }
            });
        });
    if choice == 1 {
        app.new_recording_prompt = false;
        app.request(Intent::NewRecording);
    } else if choice == 2 || modal.should_close() {
        app.new_recording_prompt = false;
    }
}

pub fn guide_info(app: &mut App, ctx: &egui::Context) {
    let Some((mut title, mut intro)) = app.guide_info.take() else {
        return;
    };
    let lang = app.lang;
    let p = pal(ctx);
    let mut choice = 0;
    egui::Modal::new(Id::unique("guide_info"))
        .frame(card_frame(ctx).inner_margin(Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(
                RichText::new(lang.pick(
                    "Détails du guide",
                    "Guide details",
                    "Detalles de la guía",
                ))
                .size(18.0)
                .strong()
                .color(p.text),
            );
            ui.add_space(8.0);
            widgets::eyebrow(ui, lang.pick("Titre", "Title", "Título"));
            ui.add(egui::TextEdit::singleline(&mut title).desired_width(f32::INFINITY));
            ui.add_space(6.0);
            widgets::eyebrow(
                ui,
                lang.pick(
                    "Introduction (facultative)",
                    "Introduction (optional)",
                    "Introducción (opcional)",
                ),
            );
            ui.add(
                egui::TextEdit::multiline(&mut intro)
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if widgets::button(
                    ui,
                    Kind::Primary,
                    Some(Icon::Check),
                    lang.pick("Valider", "Apply", "Aplicar"),
                )
                .clicked()
                {
                    choice = 1;
                }
                if widgets::button(
                    ui,
                    Kind::Ghost,
                    None,
                    lang.pick("Annuler", "Cancel", "Cancelar"),
                )
                .clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    choice = 2;
                }
            });
        });
    match choice {
        1 => {
            app.edit(|d| d.set_guide_info(title, intro));
        }
        2 => {}
        _ => app.guide_info = Some((title, intro)),
    }
}

/// An image was added while a step is selected: replace its screenshot, or
/// make a new step?
pub fn image_choice(app: &mut App, ctx: &egui::Context) {
    let Some(pending) = app.pending_image.clone() else {
        return;
    };
    let lang = app.lang;
    let p = pal(ctx);
    let number = app
        .doc
        .as_ref()
        .and_then(|d| d.position(pending.target))
        .map(|i| i + 1)
        .unwrap_or(0);
    let has_shot = app
        .doc
        .as_ref()
        .and_then(|d| d.step(pending.target))
        .is_some_and(|s| s.screenshot.is_some());
    let mut choice = 0;
    modal(
        ctx,
        "image_choice",
        Icon::Image,
        p.accent_text,
        lang.pick(
            "Utiliser cette image pour…",
            "Use this image for…",
            "Usar esta imagen para…",
        ),
        lang.pick(
            "Le fichier d'origine n'est pas modifié : une copie est ajoutée au guide.",
            "The original file is not modified: a copy is added to the guide.",
            "El archivo original no se modifica: se añade una copia a la guía.",
        ),
        |ui| {
            let replace = if has_shot {
                format!(
                    "{} {number}",
                    lang.pick(
                        "Remplacer la capture de l'étape",
                        "Replace the screenshot of step",
                        "Reemplazar la captura del paso"
                    )
                )
            } else {
                format!(
                    "{} {number}",
                    lang.pick(
                        "L'ajouter à l'étape",
                        "Attach it to step",
                        "Añadirla al paso",
                    )
                )
            };
            if widgets::button(ui, Kind::Primary, Some(Icon::Image), &replace).clicked() {
                choice = 1;
            }
            if widgets::button(
                ui,
                Kind::Secondary,
                Some(Icon::Plus),
                &format!(
                    "{} {number}",
                    lang.pick(
                        "Nouvelle étape après l'étape",
                        "New step after step",
                        "Nuevo paso después del paso",
                    )
                ),
            )
            .clicked()
            {
                choice = 2;
            }
            if widgets::button(
                ui,
                Kind::Ghost,
                None,
                lang.pick("Annuler", "Cancel", "Cancelar"),
            )
            .clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                choice = 3;
            }
        },
    );
    match choice {
        1 => {
            app.pending_image = None;
            app.edit(|d| d.attach_screenshot(pending.target, pending.asset));
        }
        2 => {
            app.pending_image = None;
            let title = app.t("Nouvelle étape", "New step", "Nuevo paso");
            if let Some(id) = app.edit(|d| {
                let pos = d
                    .position(pending.target)
                    .map(|p| p + 1)
                    .unwrap_or(d.steps().len());
                d.add_manual_step(pos, title, Some(pending.asset))
            }) {
                app.select(id);
            }
        }
        3 => app.pending_image = None,
        _ => {}
    }
}

/// A list of warnings to acknowledge.
pub fn notice(app: &mut App, ctx: &egui::Context) {
    let Some((title, lines)) = app.notice.clone() else {
        return;
    };
    let p = pal(ctx);
    let mut close = false;
    egui::Modal::new(Id::unique("notice"))
        .frame(card_frame(ctx).inner_margin(Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.horizontal(|ui| {
                icons::icon(ui, Icon::Warning, 20.0, p.warning);
                ui.label(RichText::new(&title).size(18.0).strong().color(p.text));
            });
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for l in &lines {
                        ui.add(egui::Label::new(RichText::new(l).color(p.text_muted)).wrap());
                    }
                });
            ui.add_space(12.0);
            if widgets::button(ui, Kind::Primary, None, "OK").clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter))
            {
                close = true;
            }
        });
    if close {
        app.notice = None;
    }
}

/// A save, export, open or import running in the background.
pub fn job_progress(app: &App, ctx: &egui::Context, activity: Option<&str>) {
    let Some((fr, en, es)) = app.job_title() else {
        return;
    };
    let lang = app.lang;
    let p = pal(ctx);
    egui::Modal::new(Id::unique("job_progress"))
        .frame(card_frame(ctx).inner_margin(Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(22.0).color(p.accent));
                ui.label(
                    RichText::new(lang.pick(fr, en, es))
                        .size(18.0)
                        .strong()
                        .color(p.text),
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(activity.unwrap_or(lang.pick(
                    "Préparation…",
                    "Preparing…",
                    "Preparando…",
                )))
                .color(p.text_muted),
            );
            if let Some(dest) = app.job_dest() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Save, 14.0, p.text_faint);
                    ui.add(
                        egui::Label::new(
                            RichText::new(dest.display().to_string())
                                .size(theme::SIZE_SMALL)
                                .color(p.text_faint),
                        )
                        .truncate(),
                    );
                });
            }
        });
}

/// The selected screenshot over the whole window (Esc or the close button).
pub fn enlarged(app: &mut App, ctx: &egui::Context) {
    let Some(mut viewer) = app.enlarged.take() else {
        return;
    };
    let Some(snap) = app.snapshot.clone() else {
        return;
    };
    let row = snap.current(app.selected).map(|i| &snap.rows[i]);
    let Some(name) = row.and_then(|r| r.screenshot.clone()) else {
        return;
    };
    let Some(tex) = app.textures.full(ctx, &snap.dir, &name) else {
        return;
    };
    let lang = app.lang;
    let p = pal(ctx);
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));

    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("enlarged"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.set_min_size(screen.size());
            ui.painter().rect_filled(screen, 0.0, p.bg);
            let inner = screen.shrink(12.0);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            child.horizontal(|ui| {
                if widgets::button(
                    ui,
                    Kind::Secondary,
                    None,
                    lang.pick("Fermer", "Close", "Cerrar"),
                )
                .on_hover_text(lang.pick("Échap", "Esc", "Esc"))
                .clicked()
                {
                    close = true;
                }
                if let Some(row) = row {
                    ui.label(
                        RichText::new(format!(
                            "{} {} · {}",
                            lang.pick("Étape", "Step", "Paso"),
                            row.index,
                            row.description(lang)
                        ))
                        .color(p.text_muted),
                    );
                }
            });
            child.add_space(4.0);
            viewer.show(&mut child, &tex, lang, false);
        });
    if !close {
        app.enlarged = Some(viewer);
    }
}

/// What an exported guide shows, and the format of its images. Kept in the
/// preferences, for every format.
pub fn export_options(app: &mut App, ctx: &egui::Context) {
    use ssr_core::export::{ImageFormat, SlideText};
    if !app.export_options_open {
        return;
    }
    let lang = app.lang;
    let p = pal(ctx);
    let options = &mut app.prefs.export_options;
    let mut close = false;
    let modal = egui::Modal::new(Id::unique("export_options"))
        .frame(card_frame(ctx).inner_margin(Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(
                RichText::new(lang.pick(
                    "Options d'export",
                    "Export options",
                    "Opciones de exportación",
                ))
                .size(18.0)
                .strong()
                .color(p.text),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(lang.pick(
                        "Pour tous les formats. Elles sont gardées d'une fois sur l'autre.",
                        "For every format. They are kept from one time to the next.",
                        "Para todos los formatos. Se conservan de una vez a otra.",
                    ))
                    .color(p.text_muted),
                )
                .wrap(),
            );
            ui.add_space(12.0);

            widgets::eyebrow(
                ui,
                lang.pick(
                    "Format des images",
                    "Format of the images",
                    "Formato de las imágenes",
                ),
            );
            ui.add_space(4.0);
            let segs = [
                (
                    "WebP",
                    lang.pick(
                        "Telles quelles : les fichiers les plus légers",
                        "As they are: the smallest files",
                        "Tal cual: los archivos más ligeros",
                    ),
                ),
                (
                    "PNG",
                    lang.pick(
                        "Lu partout, sans perte",
                        "Read everywhere, nothing lost",
                        "Se lee en todas partes, sin pérdida",
                    ),
                ),
                (
                    "JPG",
                    lang.pick(
                        "Lu partout, plus léger que PNG",
                        "Read everywhere, lighter than PNG",
                        "Se lee en todas partes, más ligero que PNG",
                    ),
                ),
            ]
            .map(|(label, tip)| widgets::Seg {
                icon: None,
                label: Some(label),
                tip,
            });
            let selected = ImageFormat::ALL
                .iter()
                .position(|f| *f == options.images)
                .unwrap_or(0);
            if let Some(i) = widgets::segmented(ui, &segs, selected) {
                options.images = ImageFormat::ALL[i];
            }
            ui.add(
                egui::Label::new(
                    RichText::new(lang.pick(
                        "Google Docs et d'anciens logiciels ne lisent pas le WebP. Un export Word ou PowerPoint reçoit du PNG à la place.",
                        "Google Docs and older programs do not read WebP. A Word or PowerPoint export gets PNG in its place.",
                        "Google Docs y programas antiguos no leen WebP. Una exportación a Word o PowerPoint recibe PNG en su lugar.",
                    ))
                    .size(theme::SIZE_SMALL)
                    .color(p.text_muted),
                )
                .wrap(),
            );
            ui.add_space(12.0);

            widgets::eyebrow(ui, lang.pick("Montrer", "Show", "Mostrar"));
            ui.add_space(4.0);
            for (value, label, tip) in [
                (
                    &mut options.app_name,
                    lang.pick(
                        "Le nom de l'application",
                        "The application's name",
                        "El nombre de la aplicación",
                    ),
                    lang.pick(
                        "Et son numéro de processus (PID), sous le titre de l'étape.",
                        "And its process number (PID), under the title of the step.",
                        "Y su número de proceso (PID), bajo el título del paso.",
                    ),
                ),
                (
                    &mut options.window_size,
                    lang.pick(
                        "La taille de la fenêtre",
                        "The size of the window",
                        "El tamaño de la ventana",
                    ),
                    "1920×1080",
                ),
                (
                    &mut options.descriptions,
                    lang.pick(
                        "Les descriptions automatiques (« Clic gauche sur… »)",
                        "The automatic descriptions (“Left click on…”)",
                        "Las descripciones automáticas («Clic izquierdo en…»)",
                    ),
                    lang.pick(
                        "Sans elles, une étape sans titre s'appelle « Étape 3 ». Les titres que vous avez écrits restent toujours.",
                        "Without them, a step with no title is called \"Step 3\". The titles you wrote always stay.",
                        "Sin ellas, un paso sin título se llama «Paso 3». Los títulos que escribiste siempre se quedan.",
                    ),
                ),
                (
                    &mut options.summary,
                    lang.pick(
                        "Le nombre d'étapes et la date",
                        "The number of steps and the date",
                        "El número de pasos y la fecha",
                    ),
                    lang.pick(
                        "La ligne sous le titre du guide.",
                        "The line under the title of the guide.",
                        "La línea bajo el título de la guía.",
                    ),
                ),
                (
                    &mut options.footer,
                    lang.pick(
                        "Le pied de page",
                        "The page footer",
                        "El pie de página",
                    ),
                    lang.pick(
                        "Le titre et le numéro de page, en PDF et en Word.",
                        "The title and the page number, in PDF and Word.",
                        "El título y el número de página, en PDF y Word.",
                    ),
                ),
            ] {
                ui.checkbox(value, label).on_hover_text(tip);
            }
            ui.add_space(12.0);

            widgets::eyebrow(
                ui,
                lang.pick(
                    "PowerPoint : les titres et les consignes",
                    "PowerPoint: the titles and the instructions",
                    "PowerPoint: los títulos y las instrucciones",
                ),
            );
            ui.add_space(4.0);
            let segs = [
                (
                    lang.pick("Dans les notes", "In the notes", "En las notas"),
                    lang.pick(
                        "La diapositive montre la capture seule ; l'orateur lit le reste dans ses notes",
                        "The slide shows the screenshot alone; the presenter reads the rest in the notes",
                        "La diapositiva muestra solo la captura; el orador lee el resto en sus notas",
                    ),
                ),
                (
                    lang.pick("Sur la diapositive", "On the slide", "En la diapositiva"),
                    lang.pick(
                        "Sous la capture : un fichier à envoyer, qui se lit sans orateur",
                        "Under the screenshot: a file to send, read without a presenter",
                        "Bajo la captura: un archivo para enviar, que se lee sin orador",
                    ),
                ),
                (
                    lang.pick("Les deux", "Both", "Ambos"),
                    lang.pick(
                        "Sur la diapositive et dans les notes",
                        "On the slide and in the notes",
                        "En la diapositiva y en las notas",
                    ),
                ),
            ]
            .map(|(label, tip)| widgets::Seg {
                icon: None,
                label: Some(label),
                tip,
            });
            let selected = SlideText::ALL
                .iter()
                .position(|s| *s == options.slide_text)
                .unwrap_or(0);
            if let Some(i) = widgets::segmented(ui, &segs, selected) {
                options.slide_text = SlideText::ALL[i];
            }
            ui.add(
                egui::Label::new(
                    RichText::new(match options.slide_text {
                        SlideText::Notes => lang.pick(
                            "Une capture par diapositive, aussi grande que possible. Le titre de l'étape et vos consignes sont dans les notes de l'orateur, que PowerPoint affiche sous la diapositive.",
                            "One screenshot per slide, as large as it fits. The title of the step and your instructions are in the speaker notes, which PowerPoint shows under the slide.",
                            "Una captura por diapositiva, lo más grande posible. El título del paso y tus instrucciones están en las notas del orador, que PowerPoint muestra bajo la diapositiva.",
                        ),
                        SlideText::Slide => lang.pick(
                            "Le titre de l'étape et vos consignes sont écrits sous la capture, sur la diapositive : le fichier se lit seul, comme un mode d'emploi. Un long texte est écrit plus petit.",
                            "The title of the step and your instructions are written under the screenshot, on the slide: the file reads by itself, like a manual. A long text is set smaller.",
                            "El título del paso y tus instrucciones se escriben bajo la captura, en la diapositiva: el archivo se lee solo, como un manual. Un texto largo se escribe más pequeño.",
                        ),
                        SlideText::Both => lang.pick(
                            "Le titre de l'étape et vos consignes sont sous la capture, sur la diapositive, et aussi dans les notes de l'orateur.",
                            "The title of the step and your instructions are under the screenshot, on the slide, and in the speaker notes as well.",
                            "El título del paso y tus instrucciones están bajo la captura, en la diapositiva, y también en las notas del orador.",
                        ),
                    })
                    .size(theme::SIZE_SMALL)
                    .color(p.text_muted),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui.add(
                egui::Label::new(
                    RichText::new(lang.pick(
                        "Dans le ZIP, steps.json garde tout : c'est lui que l'application rouvre.",
                        "In the ZIP, steps.json keeps everything: it is what the application opens again.",
                        "En el ZIP, steps.json lo conserva todo: es lo que la aplicación vuelve a abrir.",
                    ))
                    .size(theme::SIZE_SMALL)
                    .color(p.text_muted),
                )
                .wrap(),
            );
            ui.add_space(14.0);
            close = widgets::button(
                ui,
                Kind::Primary,
                None,
                lang.pick("Fermer", "Close", "Cerrar"),
            )
            .clicked();
        });
    if close || modal.should_close() {
        app.export_options_open = false;
    }
}
