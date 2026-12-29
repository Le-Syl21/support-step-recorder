//! The start screen and the bands above the steps: the live recording
//! banner and the editor header with the project and export actions.

use eframe::egui;
use egui::{Margin, RichText, Stroke};
use ssr_core::{CaptureKey, CaptureMoment, Lang, Permissions};

use crate::app::{App, Intent, Status};
use crate::icons::{self, Icon};
use crate::steps;
use crate::theme::{self, pal};
use crate::widgets::{self, Kind};

/// Idle: what the tool does, the choices of a recording, and one obvious
/// Record button.
pub fn idle(app: &mut App, root: &mut egui::Ui) {
    let lang = app.lang;
    egui::CentralPanel::default().show(root, |ui| {
        let p = pal(ui.ctx());
        egui::ScrollArea::vertical().show(ui, |ui| {
            // Side by side when there is room: all of it shows without scrolling.
            let wide = ui.available_width() >= 980.0;
            let width = ui.available_width().min(if wide { 1060.0 } else { 590.0 });
            let spare = ui.available_height() - if wide { 500.0 } else { 820.0 };
            ui.add_space((spare / 2.0).clamp(12.0, 120.0));
            ui.vertical_centered(|ui| {
                ui.set_max_width(width);
                widgets::card(ui)
                    .inner_margin(Margin::same(28))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // The card reads left-aligned inside the centred column.
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            recovery(app, ui);
                            if wide {
                                let gap = 32.0;
                                let left = ((ui.available_width() - gap) * 0.43).floor();
                                // (the two columns and the gap between them are three items)
                                let between = 2.0 * ui.spacing().item_spacing.x;
                                let right = ui.available_width() - gap - left - between;
                                ui.horizontal_top(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(left);
                                        idle_intro(app, ui);
                                        ui.add_space(12.0);
                                        idle_note(app, ui);
                                    });
                                    ui.add_space(gap);
                                    ui.vertical(|ui| {
                                        ui.set_width(right);
                                        idle_actions(app, ui);
                                    });
                                });
                            } else {
                                idle_intro(app, ui);
                                ui.add_space(18.0);
                                idle_actions(app, ui);
                                ui.add_space(10.0);
                                idle_note(app, ui);
                            }
                            if let Status::StartFailed(err) | Status::OpenFailed(err) = &app.status
                            {
                                ui.add_space(12.0);
                                banner(
                                    ui,
                                    Icon::Warning,
                                    p.record,
                                    &format!(
                                        "{} {err}",
                                        lang.pick(
                                            "Impossible :",
                                            "Could not proceed:",
                                            "No se pudo continuar:"
                                        )
                                    ),
                                );
                            }
                        });
                    });
            });
        });
    });
}

/// What the tool does.
fn idle_intro(app: &App, ui: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(ui.ctx());
    widgets::eyebrow(
        ui,
        lang.pick("Nouvel enregistrement", "New recording", "Nueva grabación"),
    );
    ui.label(
        RichText::new(lang.pick(
            "Montrez ce qui se passe, clic par clic",
            "Show what happens, click by click",
            "Muestra lo que pasa, clic a clic",
        ))
        .size(theme::SIZE_TITLE)
        .strong()
        .color(p.text),
    );
    ui.label(RichText::new(lang.pick(
        "Support Step Recorder note chacune de vos actions pour que le support voie exactement ce qui s'est passé.",
        "Support Step Recorder notes each of your actions so support can see exactly what happened.",
        "Support Step Recorder anota cada una de tus acciones para que el soporte vea exactamente lo que ocurrió.",
    )).color(p.text_muted));
    ui.add_space(14.0);

    feature(
        ui,
        Icon::Mouse,
        lang.pick(
            "Chaque clic prend une capture de la fenêtre, avec le bouton et la position.",
            "Every click takes a screenshot of the window, with the button and the position.",
            "Cada clic captura la ventana, con el botón y la posición.",
        ),
    );
    feature(
        ui,
        Icon::Keyboard,
        lang.pick(
            "Le texte tapé entre deux clics est enregistré comme une étape.",
            "Text typed between two clicks is recorded as a step.",
            "El texto escrito entre dos clics se registra como un paso.",
        ),
    );
    feature(ui, Icon::Pencil, lang.pick(
        "À l'arrêt, vous arrivez dans l'éditeur : renommez, décrivez, réordonnez ou supprimez les étapes, et combinez plusieurs enregistrements.",
        "When you stop, you land in the editor: rename, describe, reorder or delete steps, and combine several recordings.",
        "Al detener la grabación, llegas al editor: renombra, describe, reordena o elimina pasos, y combina varias grabaciones.",
    ));
    feature(ui, Icon::Report, lang.pick(
        "Enregistrez le projet (.ssrproj) pour le reprendre plus tard, puis exportez un ZIP avec un rapport HTML à envoyer.",
        "Save the project (.ssrproj) to pick it up later, then export a ZIP with an HTML report to send.",
        "Guarda el proyecto (.ssrproj) para retomarlo más tarde y luego exporta un ZIP con un informe HTML para enviar.",
    ));
}

/// The choices of a recording, the Record button, and the files to open.
fn idle_actions(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang;
    recording_options(app, ui);
    ui.add_space(12.0);
    if widgets::big_button(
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
        app.request(Intent::NewRecording);
    }
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        if widgets::button(
            ui,
            Kind::Secondary,
            Some(Icon::Folder),
            lang.pick("Ouvrir un projet…", "Open project…", "Abrir un proyecto…"),
        )
        .on_hover_text(lang.pick(
            "Reprendre un guide enregistré (.ssrproj).",
            "Continue a saved guide (.ssrproj).",
            "Retomar una guía guardada (.ssrproj).",
        ))
        .clicked()
        {
            app.request(Intent::OpenProject);
        }
        if widgets::button(
            ui,
            Kind::Secondary,
            Some(Icon::Import),
            lang.pick(
                "Ouvrir un enregistrement…",
                "Open recording…",
                "Abrir una grabación…",
            ),
        )
        .on_hover_text(lang.pick(
            "Éditer un ZIP exporté plus tôt ; l'archive d'origine n'est pas modifiée.",
            "Edit a ZIP exported earlier; the original archive is not modified.",
            "Editar un ZIP exportado antes; el archivo original no se modifica.",
        ))
        .clicked()
        {
            app.request(Intent::OpenRecording);
        }
    });
}

/// Where the screenshots go.
fn idle_note(app: &App, ui: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(ui.ctx());
    ui.label(
        RichText::new(lang.pick(
            "Les captures restent sur cet ordinateur, dans un dossier privé, jusqu'à ce que vous enregistriez le projet ou exportiez le guide. Sous Wayland, le bureau vous demandera quelle fenêtre ou quel écran partager.",
            "Screenshots stay on this computer, in a private folder, until you save the project or export the guide. On Wayland, your desktop will ask which window or screen to share.",
            "Las capturas permanecen en este equipo, en una carpeta privada, hasta que guardes el proyecto o exportes la guía. En Wayland, el escritorio te preguntará qué ventana o pantalla compartir.",
        ))
        .size(theme::SIZE_SMALL)
        .color(p.text_faint),
    );
}

/// What a recording does with each click: shown wherever one can start, the
/// start screen and the dialog of a new recording from an open guide.
pub fn recording_options(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(ui.ctx());
    egui::Frame::new()
        .fill(p.tint(p.accent, 16))
        .stroke(Stroke::new(1.0, p.tint(p.accent, 70)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(lang.pick(
                    "Quand prendre la capture d'un clic ?",
                    "When does a click take its screenshot?",
                    "¿Cuándo se captura un clic?",
                ))
                .size(theme::SIZE_BODY + 1.0)
                .strong()
                .color(p.text),
            );
            ui.add_space(6.0);
            capture_moment(app, ui);
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    RichText::new(moment_help(app.prefs.capture_moment, lang))
                        .size(theme::SIZE_BODY)
                        .color(p.text),
                )
                .wrap(),
            );

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(lang.pick(
                        "Touche pour capturer sans cliquer :",
                        "Key to take a screenshot without a click:",
                        "Tecla para capturar sin hacer clic:",
                    ))
                    .size(theme::SIZE_BODY + 1.0)
                    .strong()
                    .color(p.text),
                );
                capture_key(app, ui);
            });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(key_help(app.prefs.capture_key, lang))
                        .size(theme::SIZE_BODY)
                        .color(p.text),
                )
                .wrap(),
            );
        });
}

/// The name of a capture key, "None" for none.
fn key_name(key: CaptureKey, lang: Lang) -> &'static str {
    key.label(lang)
        .unwrap_or(lang.pick("Aucune", "None", "Ninguna"))
}

/// The key that takes a screenshot without a click.
fn capture_key(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang;
    egui::ComboBox::from_id_salt("capture_key")
        .width(84.0)
        .selected_text(RichText::new(key_name(app.prefs.capture_key, lang)).strong())
        .show_ui(ui, |ui| {
            for key in CaptureKey::ALL {
                ui.selectable_value(&mut app.prefs.capture_key, key, key_name(key, lang));
            }
        });
}

/// What the capture key is for, and what to know before choosing another.
fn key_help(key: CaptureKey, lang: Lang) -> String {
    let Some(name) = key.label(lang) else {
        return lang
            .pick(
                "Aucune touche : seuls les clics prennent des captures.",
                "No key: only the clicks take screenshots.",
                "Ninguna tecla: solo los clics toman capturas.",
            )
            .to_owned();
    };
    let mut text = match lang {
        Lang::Fr => format!("Pendant l'enregistrement, {name} ajoute une capture comme étape, sans cliquer : une infobulle affichée au survol, ou la page où un clic vous a mené."),
        Lang::En => format!("While recording, {name} adds a screenshot as a step, without a click: a tooltip shown on hover, or the page a click led to."),
        Lang::Es => format!("Durante la grabación, {name} añade una captura como paso, sin hacer clic: un mensaje emergente al pasar el ratón, o la página a la que lleva un clic."),
    };
    // Windows keeps the key from the application in front, which would close
    // its tooltip (see `ssr_core::hotkey`); elsewhere it is only read.
    text += if cfg!(target_os = "windows") {
        lang.pick(
            " Tant que l'enregistrement dure, l'application au premier plan ne reçoit pas cette touche.",
            " As long as the recording lasts, the application in front does not get this key.",
            " Mientras dura la grabación, la aplicación en primer plano no recibe esta tecla.",
        )
    } else {
        lang.pick(
            " L'application au premier plan reçoit aussi cette touche : prenez-en une qu'elle n'utilise pas.",
            " The application in front gets this key too: pick one it does not use.",
            " La aplicación en primer plano también recibe esta tecla: elige una que no use.",
        )
    };
    if cfg!(target_os = "macos") && key != CaptureKey::Insert {
        text += lang.pick(
            " Sur un portable Mac, tenez aussi fn.",
            " On a Mac laptop, hold fn too.",
            " En un portátil Mac, mantén también fn.",
        );
    }
    text
}

/// When a click takes its screenshot.
fn capture_moment(app: &mut App, ui: &mut egui::Ui) {
    let lang = app.lang;
    let segs = CaptureMoment::ALL.map(|moment| {
        let (label, tip) = match moment {
            CaptureMoment::Press => (
                lang.pick("À l'appui", "On press", "Al pulsar"),
                lang.pick(
                    "Capturer quand le bouton de la souris est enfoncé",
                    "Take the screenshot when the mouse button goes down",
                    "Capturar al pulsar el botón del ratón",
                ),
            ),
            CaptureMoment::Release => (
                lang.pick("Au relâchement", "On release", "Al soltar"),
                lang.pick(
                    "Capturer quand le bouton de la souris est relâché",
                    "Take the screenshot when the mouse button is let go",
                    "Capturar al soltar el botón del ratón",
                ),
            ),
            CaptureMoment::Both => (
                lang.pick("Les deux", "Both", "Ambos"),
                lang.pick(
                    "Capturer à l'appui et au relâchement",
                    "Take a screenshot at both moments",
                    "Capturar en ambos momentos",
                ),
            ),
        };
        widgets::Seg {
            icon: None,
            label: Some(label),
            tip,
        }
    });
    let current = app.prefs.capture_moment;
    let selected = CaptureMoment::ALL
        .iter()
        .position(|m| *m == current)
        .unwrap_or(0);
    if let Some(i) = widgets::segmented_big(ui, &segs, selected) {
        app.prefs.capture_moment = CaptureMoment::ALL[i];
    }
}

/// The choice in use, as the banner of a recording says it.
fn moment_in_use(moment: CaptureMoment, lang: Lang) -> &'static str {
    match moment {
        CaptureMoment::Press => lang.pick(
            "Capture à l'appui",
            "Screenshot on press",
            "Captura al pulsar",
        ),
        CaptureMoment::Release => lang.pick(
            "Capture au relâchement",
            "Screenshot on release",
            "Captura al soltar",
        ),
        CaptureMoment::Both => lang.pick(
            "Capture à l'appui et au relâchement",
            "Screenshot on press and on release",
            "Captura al pulsar y al soltar",
        ),
    }
}

/// What the choice changes in the guide, in words: nobody knows it before
/// having been caught by it.
fn moment_help(moment: CaptureMoment, lang: Lang) -> &'static str {
    match moment {
        CaptureMoment::Press => lang.pick(
            "La capture est prise dès que vous appuyez sur le bouton de la souris, avant que l'application réagisse : on y voit ce que vous cliquez, avec son infobulle. Le bon choix pour la plupart des guides, surtout quand un clic change de page (site web, Power BI…).",
            "The screenshot is taken as soon as you press the mouse button, before the application reacts: it shows what you click, with its tooltip. The right choice for most guides, above all when a click changes the page (website, Power BI…).",
            "La captura se toma en cuanto pulsas el botón del ratón, antes de que la aplicación reaccione: muestra lo que pulsas, con su mensaje emergente. La mejor opción para la mayoría de las guías, sobre todo cuando un clic cambia de página (sitio web, Power BI…).",
        ),
        CaptureMoment::Release => lang.pick(
            "La capture est prise quand vous relâchez le bouton : on y voit où finit un glisser-déposer, ou ce que vous venez de sélectionner. Mais après un simple clic, l'application affiche peut-être déjà la page suivante.",
            "The screenshot is taken when you let the button go: it shows where a drag and drop ends, or what you just selected. But after a simple click, the application may already show its next page.",
            "La captura se toma al soltar el botón: muestra dónde termina un arrastrar y soltar, o lo que acabas de seleccionar. Pero tras un simple clic, la aplicación puede mostrar ya la página siguiente.",
        ),
        CaptureMoment::Both => lang.pick(
            "Deux captures par clic, donc deux étapes : l'appui, puis le relâchement. Rien ne manque, et un glisser-déposer montre son début et sa fin. À l'arrêt, supprimez dans l'éditeur les étapes dont vous n'avez pas besoin.",
            "Two screenshots for each click, so two steps: the press, then the release. Nothing is missed, and a drag and drop shows its start and its end. When you stop, delete the steps you do not need in the editor.",
            "Dos capturas por clic, es decir, dos pasos: al pulsar y al soltar. No falta nada, y un arrastrar y soltar muestra su principio y su final. Al detener la grabación, elimina en el editor los pasos que no necesites.",
        ),
    }
}

/// What is missing from the recording, and where macOS allows it.
fn permissions_help(allowed: Permissions, lang: Lang) -> String {
    let mut text = lang
        .pick(
            "macOS demande votre accord. Dans Réglages Système > Confidentialité et sécurité, activez « ssr » (ou « Terminal » s'il l'a lancé) dans ces listes, puis relancez l'application :",
            "macOS wants your permission. In System Settings > Privacy & Security, turn “ssr” on in these lists (or “Terminal”, if you started it from there), then start the application again:",
            "macOS pide tu permiso. En Ajustes del Sistema > Privacidad y seguridad, activa «ssr» (o «Terminal», si lo iniciaste desde allí) en estas listas y reinicia la aplicación:",
        )
        .to_owned();
    if !allowed.screen {
        text += lang.pick(
            "\n• Enregistrement de l'écran et des sons du système : sans lui, les captures ne montrent pas les fenêtres.",
            "\n• Screen & System Audio Recording: without it, the screenshots do not show the windows.",
            "\n• Grabación de pantalla y audio del sistema: sin ella, las capturas no muestran las ventanas.",
        );
    }
    if !allowed.typing {
        text += lang.pick(
            "\n• Surveillance de l'entrée : sans elle, vos clics sont enregistrés, mais pas le texte que vous tapez.",
            "\n• Input Monitoring: without it, your clicks are recorded, but not the text you type.",
            "\n• Monitorización de entrada: sin ella se graban tus clics, pero no el texto que escribes.",
        );
    }
    text
}

/// Guides left unsaved by a crash: recover or discard each.
fn recovery(app: &mut App, ui: &mut egui::Ui) {
    if app.recoverable.is_empty() {
        return;
    }
    let lang = app.lang;
    let p = pal(ui.ctx());
    let mut action = None;
    egui::Frame::new()
        .fill(p.tint(p.warning, 24))
        .stroke(Stroke::new(1.0, p.tint(p.warning, 80)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icons::icon(ui, Icon::Warning, 16.0, p.warning);
                ui.label(
                    RichText::new(lang.pick(
                        "Travail non enregistré retrouvé",
                        "Unsaved work found",
                        "Se encontró trabajo sin guardar",
                    ))
                    .strong()
                    .color(p.text),
                );
            });
            for r in &app.recoverable {
                ui.horizontal_wrapped(|ui| {
                    let when = chrono::DateTime::parse_from_rfc3339(&r.written_at)
                        .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                        .unwrap_or_default();
                    ui.label(
                        RichText::new(format!(
                            "« {} » · {} {} · {when}",
                            r.title,
                            r.step_count,
                            lang.pick("étape(s)", "step(s)", "paso(s)")
                        ))
                        .color(p.text),
                    );
                    if widgets::button(
                        ui,
                        Kind::Primary,
                        None,
                        lang.pick("Récupérer", "Recover", "Recuperar"),
                    )
                    .clicked()
                    {
                        action = Some((true, r.dir.clone()));
                    }
                    if widgets::button(
                        ui,
                        Kind::Ghost,
                        Some(Icon::Trash),
                        lang.pick("Supprimer", "Discard", "Descartar"),
                    )
                    .clicked()
                    {
                        action = Some((false, r.dir.clone()));
                    }
                });
            }
        });
    ui.add_space(14.0);
    match action {
        Some((true, dir)) => app.request(Intent::Recover(dir)),
        Some((false, dir)) => app.discard_recoverable(&dir),
        None => {}
    }
}

fn feature(ui: &mut egui::Ui, icon: Icon, text: &str) {
    let p = pal(ui.ctx());
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(30.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(8), p.tint(p.accent, 28));
        icon.paint(ui.painter(), rect.shrink(7.0), p.accent_text);
        ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
    });
    ui.add_space(2.0);
}

/// A tinted line with an icon: an error or a notice.
fn banner(ui: &mut egui::Ui, icon: Icon, color: egui::Color32, text: &str) {
    let p = pal(ui.ctx());
    egui::Frame::new()
        .fill(p.tint(color, 30))
        .stroke(Stroke::new(1.0, p.tint(color, 90)))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                icons::icon(ui, icon, 16.0, color);
                ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
            });
        });
}

/// Recording: a red band with the live state, elapsed time, step count and Stop.
pub fn recording_banner(app: &mut App, root: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(root.ctx());
    let (elapsed, count) = app
        .snapshot
        .as_ref()
        .map(|s| {
            let secs = (chrono::Local::now() - s.started_at).num_seconds().max(0) as u64;
            (secs, s.rows.len())
        })
        .unwrap_or((0, 0));
    let backend = app.backend_name().unwrap_or("");
    let moment = app.prefs.capture_moment;
    let key = app.prefs.capture_key;

    egui::Panel::top("stage_band")
        .frame(
            egui::Frame::new()
                .fill(p.tint(p.record, 26))
                .stroke(Stroke::new(1.0, p.tint(p.record, 80)))
                .inner_margin(Margin::symmetric(18, 12)),
        )
        .show(root, |ui| {
            egui::Sides::new().shrink_left().truncate().show(
                ui,
                |ui| {
                    widgets::live_dot(ui, 22.0, p.record);
                    ui.label(
                        RichText::new(lang.pick("Enregistrement", "Recording", "Grabación"))
                            .size(18.0)
                            .strong()
                            .color(p.record),
                    );
                    ui.add_space(8.0);
                    stat(ui, Icon::Clock, &steps::clock(elapsed), lang.pick("Durée", "Elapsed", "Duración"));
                    stat(
                        ui,
                        Icon::Camera,
                        &count.to_string(),
                        lang.pick("Étapes", "Steps", "Pasos"),
                    );
                    chip(ui, Icon::Mouse, moment_in_use(moment, lang))
                        .on_hover_text(moment_help(moment, lang));
                    if let Some(name) = key.label(lang) {
                        let text = match lang {
                            Lang::Fr => format!("{name} : capture sans clic"),
                            Lang::En => format!("{name}: screenshot without a click"),
                            Lang::Es => format!("{name}: captura sin clic"),
                        };
                        chip(ui, Icon::Camera, &text).on_hover_text(key_help(key, lang));
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(lang.pick(
                                "Utilisez l'application à documenter, puis revenez ici pour arrêter.",
                                "Use the application you want to document, then come back here to stop.",
                                "Usa la aplicación que quieres documentar y vuelve aquí para detener la grabación.",
                            ))
                            .size(theme::SIZE_SMALL)
                            .color(p.text_muted),
                        )
                        .truncate(),
                    )
                    .on_hover_text(format!(
                        "{} {backend}",
                        lang.pick("Capture des entrées :", "Input capture:", "Captura de entradas:")
                    ));
                },
                |ui| {
                    if widgets::big_button(
                        ui,
                        Kind::Record,
                        Some(Icon::Stop),
                        lang.pick("Arrêter", "Stop", "Detener"),
                    )
                    .clicked()
                    {
                        app.stop();
                    }
                },
            );
            if app.allowed != Permissions::ALL {
                ui.add_space(8.0);
                banner(
                    ui,
                    Icon::Warning,
                    p.warning,
                    &permissions_help(app.allowed, lang),
                );
            }
        });
}

/// A fact about the recording in progress, as easy to read as the rest.
fn chip(ui: &mut egui::Ui, icon: Icon, text: &str) -> egui::Response {
    let p = pal(ui.ctx());
    let response = egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(egui::CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                icons::icon(ui, icon, 15.0, p.text);
                ui.label(RichText::new(text).size(theme::SIZE_BODY).color(p.text));
            });
        })
        .response;
    ui.add_space(6.0);
    response
}

/// A figure with its icon and a caption in a tooltip.
fn stat(ui: &mut egui::Ui, icon: Icon, value: &str, caption: &str) {
    let p = pal(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        icons::icon(ui, icon, 16.0, p.text_muted);
        ui.label(
            RichText::new(value)
                .monospace()
                .size(16.0)
                .strong()
                .color(p.text),
        );
    })
    .response
    .on_hover_text(caption);
    ui.add_space(6.0);
}

/// Editor: the guide title, its saved / exported state, and the actions.
pub fn review_header(app: &mut App, root: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(root.ctx());
    let Some(doc) = &app.doc else { return };
    let title = doc.metadata().title.clone();
    let count = doc.steps().len();
    let undo = doc.can_undo();
    let redo = doc.can_redo();
    let editable = app.can_edit();
    // French labels are longer: fold the secondary actions into "More…"
    // sooner so Undo/Redo always stay visible.
    let compact = root.available_width()
        < match lang {
            ssr_core::Lang::Fr => 1320.0,
            ssr_core::Lang::En => 1180.0,
            ssr_core::Lang::Es => 1280.0,
        };

    #[derive(Clone, Copy, PartialEq)]
    enum Act {
        Undo,
        Redo,
        Import,
        AddImage,
        AddStep,
        Save,
        SaveAs,
        Export(ssr_core::export::ExportFormat),
        ExportOptions,
        Info,
        New,
        OpenProject,
        OpenRecording,
        Close,
    }
    let act: std::cell::Cell<Option<Act>> = std::cell::Cell::new(None);

    egui::Panel::top("stage_band")
        .frame(
            egui::Frame::new()
                .fill(p.bar)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::symmetric(18, 10)),
        )
        .show(root, |ui| {
            egui::Sides::new().shrink_left().truncate().show(
                ui,
                |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let steps_word = if count == 1 {
                            lang.pick("étape", "step", "paso")
                        } else {
                            lang.pick("étapes", "steps", "pasos")
                        };
                        ui.horizontal(|ui| {
                            widgets::eyebrow(
                                ui,
                                &format!(
                                    "{} · {count} {steps_word}",
                                    lang.pick("Guide", "Guide", "Guía")
                                ),
                            );
                            save_state(app, ui);
                        });
                        ui.horizontal(|ui| {
                            let r = ui.add(
                                egui::Label::new(
                                    RichText::new(&title).size(17.0).strong().color(p.text),
                                )
                                .truncate()
                                .sense(egui::Sense::click()),
                            );
                            if editable
                                && (r
                                    .on_hover_text(lang.pick(
                                        "Modifier le titre et l'introduction",
                                        "Edit the title and introduction",
                                        "Editar el título y la introducción",
                                    ))
                                    .clicked()
                                    || widgets::icon_button(
                                        ui,
                                        Icon::Pencil,
                                        lang.pick("Détails du guide…", "Guide details…", "Detalles de la guía…"),
                                    )
                                    .clicked())
                            {
                                act.set(Some(Act::Info));
                            }
                        });
                    });
                },
                |ui| {
                    ui.add_enabled_ui(!app.is_busy(), |ui| {
                        // Laid out right to left.
                        ui.menu_button(lang.pick("Plus…", "More…", "Más…"), |ui| {
                            let item = |ui: &mut egui::Ui, a: Act, label: &str| {
                                if ui.button(label).clicked() {
                                    act.set(Some(a));
                                    ui.close();
                                }
                            };
                            item(ui, Act::SaveAs, lang.pick("Enregistrer le projet sous…", "Save project as…", "Guardar el proyecto como…"));
                            item(ui, Act::Info, lang.pick("Détails du guide…", "Guide details…", "Detalles de la guía…"));
                            if compact {
                                ui.separator();
                                item(ui, Act::Import, lang.pick("Importer des étapes…", "Import steps…", "Importar pasos…"));
                                item(ui, Act::AddImage, lang.pick("Ajouter une image…", "Add image…", "Añadir imagen…"));
                                item(ui, Act::AddStep, lang.pick("Ajouter une étape rédigée", "Add written step", "Añadir un paso redactado"));
                                item(ui, Act::New, lang.pick("Nouvel enregistrement", "New recording", "Nueva grabación"));
                            }
                            ui.separator();
                            item(ui, Act::OpenProject, lang.pick("Ouvrir un projet…", "Open project…", "Abrir un proyecto…"));
                            item(ui, Act::OpenRecording, lang.pick("Ouvrir un enregistrement…", "Open recording…", "Abrir una grabación…"));
                            item(ui, Act::Close, lang.pick("Fermer le guide", "Close guide", "Cerrar la guía"));
                        })
                        .response
                        .on_hover_text(lang.pick("Plus d'actions", "More actions", "Más acciones"));
                        if !compact
                            && widgets::button(
                                ui,
                                Kind::Secondary,
                                Some(Icon::Record),
                                lang.pick("Nouvel enregistrement", "New recording", "Nueva grabación"),
                            )
                            .clicked()
                        {
                            act.set(Some(Act::New));
                        }
                        let export = widgets::button(
                            ui,
                            Kind::Secondary,
                            Some(Icon::Report),
                            lang.pick("Exporter le guide…", "Export guide…", "Exportar la guía…"),
                        )
                        .on_hover_text(lang.pick(
                            "Pour partager : ZIP (rapport HTML), PDF, Word, PowerPoint ou Markdown. Ctrl+E refait le dernier format. Ne remplace pas l'enregistrement du projet.",
                            "To share: ZIP (HTML report), PDF, Word, PowerPoint or Markdown. Ctrl+E repeats the last format. Does not replace saving the project.",
                            "Para compartir: ZIP (informe HTML), PDF, Word, PowerPoint o Markdown. Ctrl+E repite el último formato. No reemplaza el guardado del proyecto.",
                        ));
                        egui::Popup::menu(&export).show(|ui| {
                            use ssr_core::export::{ExportFormat, SlideText};
                            let item = |ui: &mut egui::Ui, f: ExportFormat, label: &str, hint: &str| {
                                if ui.button(label).on_hover_text(hint).clicked() {
                                    act.set(Some(Act::Export(f)));
                                    ui.close();
                                }
                            };
                            item(
                                ui,
                                ExportFormat::Zip,
                                lang.pick("ZIP avec rapport HTML…", "ZIP with HTML report…", "ZIP con informe HTML…"),
                                lang.pick(
                                    "Rapport HTML rejouable, guide.md, steps.json et captures, dans une seule archive.",
                                    "Replayable HTML report, guide.md, steps.json and screenshots, in one archive.",
                                    "Informe HTML reproducible, guide.md, steps.json y capturas, en un solo archivo.",
                                ),
                            );
                            item(
                                ui,
                                ExportFormat::Pdf,
                                lang.pick("PDF…", "PDF…", "PDF…"),
                                lang.pick(
                                    "Un seul fichier à imprimer ou à envoyer.",
                                    "One file to print or send.",
                                    "Un solo archivo para imprimir o enviar.",
                                ),
                            );
                            item(
                                ui,
                                ExportFormat::Word,
                                lang.pick("Word…", "Word…", "Word…"),
                                lang.pick(
                                    "Un document .docx à modifier, dans Word, LibreOffice ou Google Docs.",
                                    "A .docx document to edit, in Word, LibreOffice or Google Docs.",
                                    "Un documento .docx para editar en Word, LibreOffice o Google Docs.",
                                ),
                            );
                            item(
                                ui,
                                ExportFormat::PowerPoint,
                                lang.pick("PowerPoint…", "PowerPoint…", "PowerPoint…"),
                                match app.prefs.export_options.slide_text {
                                    SlideText::Notes => lang.pick(
                                        "Une capture par diapositive ; les titres et les consignes sont dans les notes de l'orateur. Pour les écrire sur la diapositive : Options.",
                                        "One screenshot per slide; the titles and the instructions are in the speaker notes. To write them on the slide: Options.",
                                        "Una captura por diapositiva; los títulos y las instrucciones están en las notas del orador. Para escribirlos en la diapositiva: Opciones.",
                                    ),
                                    SlideText::Slide => lang.pick(
                                        "Une capture par diapositive, avec le titre et les consignes en dessous (voir Options).",
                                        "One screenshot per slide, with the title and the instructions under it (see Options).",
                                        "Una captura por diapositiva, con el título y las instrucciones debajo (ver Opciones).",
                                    ),
                                    SlideText::Both => lang.pick(
                                        "Une capture par diapositive ; le titre et les consignes en dessous, et dans les notes de l'orateur (voir Options).",
                                        "One screenshot per slide; the title and the instructions under it, and in the speaker notes (see Options).",
                                        "Una captura por diapositiva; el título y las instrucciones debajo, y en las notas del orador (ver Opciones).",
                                    ),
                                },
                            );
                            item(
                                ui,
                                ExportFormat::Markdown,
                                lang.pick("Markdown…", "Markdown…", "Markdown…"),
                                lang.pick(
                                    "Pour un wiki : le fichier .md et ses images dans un dossier « nom_files » à côté.",
                                    "For a wiki: the .md file and its images in a \"name_files\" folder next to it.",
                                    "Para una wiki: el archivo .md y sus imágenes en una carpeta «nombre_files» al lado.",
                                ),
                            );
                            ui.separator();
                            if ui
                                .button(lang.pick("Options…", "Options…", "Opciones…"))
                                .on_hover_text(lang.pick(
                                    "Le format des images, et ce que le guide montre.",
                                    "The format of the images, and what the guide shows.",
                                    "El formato de las imágenes y lo que muestra la guía.",
                                ))
                                .clicked()
                            {
                                act.set(Some(Act::ExportOptions));
                                ui.close();
                            }
                        });
                        let kind = if app.is_dirty() { Kind::Primary } else { Kind::Secondary };
                        if widgets::button(
                            ui,
                            kind,
                            Some(Icon::Save),
                            lang.pick("Enregistrer le projet", "Save project", "Guardar el proyecto"),
                        )
                        .on_hover_text(lang.pick(
                            "Projet éditable .ssrproj, pour reprendre plus tard (Ctrl+S).",
                            "Editable .ssrproj project, to continue later (Ctrl+S).",
                            "Proyecto editable .ssrproj, para retomar más tarde (Ctrl+S).",
                        ))
                        .clicked()
                        {
                            act.set(Some(Act::Save));
                        }
                        if !compact {
                            ui.add_enabled_ui(editable, |ui| {
                                if widgets::button(
                                    ui,
                                    Kind::Ghost,
                                    Some(Icon::Image),
                                    lang.pick("Image…", "Image…", "Imagen…"),
                                )
                                .on_hover_text(lang.pick(
                                    "Ajouter une image PNG, JPEG ou WebP",
                                    "Add a PNG, JPEG or WebP image",
                                    "Añadir una imagen PNG, JPEG o WebP",
                                ))
                                .clicked()
                                {
                                    act.set(Some(Act::AddImage));
                                }
                                if widgets::button(
                                    ui,
                                    Kind::Ghost,
                                    Some(Icon::Plus),
                                    lang.pick("Étape", "Step", "Paso"),
                                )
                                .on_hover_text(lang.pick(
                                    "Ajouter une étape rédigée après la sélection",
                                    "Add a written step after the selection",
                                    "Añadir un paso redactado después de la selección",
                                ))
                                .clicked()
                                {
                                    act.set(Some(Act::AddStep));
                                }
                                if widgets::button(
                                    ui,
                                    Kind::Ghost,
                                    Some(Icon::Import),
                                    lang.pick("Importer…", "Import…", "Importar…"),
                                )
                                .on_hover_text(lang.pick(
                                    "Importer des étapes d'autres enregistrements (ZIP ou .ssrproj)",
                                    "Import steps from other recordings (ZIP or .ssrproj)",
                                    "Importar pasos de otras grabaciones (ZIP o .ssrproj)",
                                ))
                                .clicked()
                                {
                                    act.set(Some(Act::Import));
                                }
                            });
                        }
                        ui.add_space(6.0);
                        let redo_tip = match redo {
                            Some(k) => format!("{} {} (Ctrl+Shift+Z)", lang.pick("Rétablir :", "Redo:", "Rehacer:"), k.label(lang)),
                            None => lang.pick("Rien à rétablir", "Nothing to redo", "Nada que rehacer").into(),
                        };
                        ui.add_enabled_ui(editable && redo.is_some(), |ui| {
                            if widgets::icon_button(ui, Icon::Redo, &redo_tip).clicked() {
                                act.set(Some(Act::Redo));
                            }
                        });
                        let undo_tip = match undo {
                            Some(k) => format!("{} {} (Ctrl+Z)", lang.pick("Annuler :", "Undo:", "Deshacer:"), k.label(lang)),
                            None => lang.pick("Rien à annuler", "Nothing to undo", "Nada que deshacer").into(),
                        };
                        ui.add_enabled_ui(editable && undo.is_some(), |ui| {
                            if widgets::icon_button(ui, Icon::Undo, &undo_tip).clicked() {
                                act.set(Some(Act::Undo));
                            }
                        });
                    });
                },
            );
        });

    match act.get() {
        Some(Act::Undo) => app.undo(),
        Some(Act::Redo) => app.redo(),
        Some(Act::Import) => app.import_recordings(),
        Some(Act::AddImage) => app.add_image(),
        Some(Act::AddStep) => app.add_written_step(),
        Some(Act::Save) => {
            app.commit_draft();
            app.save_project(false);
        }
        Some(Act::SaveAs) => {
            app.commit_draft();
            app.save_project(true);
        }
        Some(Act::ExportOptions) => app.export_options_open = true,
        Some(Act::Export(format)) => {
            app.commit_draft();
            app.export_guide(format);
        }
        Some(Act::Info) => {
            if let Some(d) = &app.doc {
                app.guide_info =
                    Some((d.metadata().title.clone(), d.metadata().description.clone()));
            }
        }
        // The guide hides the start screen: the choices of a recording are asked here
        Some(Act::New) => app.new_recording_prompt = true,
        Some(Act::OpenProject) => app.request(Intent::OpenProject),
        Some(Act::OpenRecording) => app.request(Intent::OpenRecording),
        Some(Act::Close) => app.request(Intent::CloseGuide),
        None => {}
    }
}

/// The pill telling whether the guide is saved, and where; and whether the
/// current state was exported.
fn save_state(app: &App, ui: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(ui.ctx());
    let Some(doc) = &app.doc else { return };
    if app.is_busy() {
        widgets::pill(
            ui,
            None,
            lang.pick("En cours…", "Working…", "En curso…"),
            p.accent_text,
        );
        return;
    }
    match (doc.is_dirty(), doc.project_path()) {
        (false, Some(path)) => {
            widgets::pill(
                ui,
                Some(Icon::Check),
                lang.pick("Enregistré", "Saved", "Guardado"),
                p.success,
            )
            .on_hover_text(path.display().to_string());
        }
        (_, path) => {
            widgets::pill(
                ui,
                Some(Icon::Warning),
                lang.pick("Modifications non enregistrées", "Unsaved changes", "Cambios sin guardar"),
                p.warning,
            )
            .on_hover_text(match path {
                Some(p) => format!(
                    "{} {}",
                    lang.pick("Projet :", "Project:", "Proyecto:"),
                    p.display()
                ),
                None => lang
                    .pick(
                        "Ce guide n'a pas encore de fichier projet : enregistrez-le pour le reprendre plus tard.",
                        "This guide has no project file yet: save it to continue later.",
                        "Esta guía aún no tiene archivo de proyecto: guárdala para retomarla más tarde.",
                    )
                    .into(),
            });
        }
    }
    if let Some(path) = doc.export_path() {
        let (text, color) = if doc.is_exported() {
            (lang.pick("Exporté", "Exported", "Exportado"), p.success)
        } else {
            (
                lang.pick(
                    "Export à refaire",
                    "Export outdated",
                    "Exportación desactualizada",
                ),
                p.text_faint,
            )
        };
        widgets::pill(ui, Some(Icon::Report), text, color)
            .on_hover_text(path.display().to_string());
    }
    if let Status::ExportFailed(err) | Status::SaveFailed(err) = &app.status {
        widgets::pill(
            ui,
            Some(Icon::Warning),
            lang.pick("Échec", "Failed", "Error"),
            p.record,
        )
        .on_hover_text(err);
    }
}
