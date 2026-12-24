//! The "About" window: the project, its community, and its updates.
//!
//! A newer release is looked up once, when the app starts, and offered. It is
//! never installed without a click.

use app_update::{Release, State, Updater};
use eframe::egui;
use egui::{Id, RichText};

use crate::app::App;
use crate::dialogs;
use crate::icons::Icon;
use crate::theme::pal;
use crate::widgets::{self, Kind};

const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");
/// Opens the #support-step-recorder channel.
pub const DISCORD: &str = "https://discord.gg/g3ewgXVFXA";

pub struct About {
    pub updater: Updater,
    pub open: bool,
}

impl About {
    /// Starts looking for a newer release.
    pub fn new(ctx: &egui::Context) -> Self {
        let app = app_update::App::new("Le-Syl21/support-step-recorder", env!("CARGO_PKG_VERSION"))
            .asset(release_file())
            .binary("ssr");
        let ctx = ctx.clone();
        let updater = Updater::new(app, move || ctx.request_repaint());
        updater.check();
        Self {
            updater,
            open: false,
        }
    }

    /// The version that can be had, for the way in to this window.
    pub fn newer(&self) -> Option<String> {
        self.updater.state().release().map(|r| r.version.clone())
    }
}

/// The file of a release this build comes from.
fn release_file() -> String {
    let arch = std::env::consts::ARCH;
    // Set by packaging/rhel/build-rhel10.sh.
    if option_env!("SSR_RELEASE") == Some("rhel10") {
        return format!("ssr-{{version}}-rhel10-{arch}.tar.gz");
    }
    match (std::env::consts::OS, arch) {
        ("macos", "aarch64") => "ssr-macos-arm64.tar.gz".into(),
        ("windows", _) => format!("ssr-windows-{arch}.zip"),
        (os, _) => format!("ssr-{os}-{arch}.tar.gz"),
    }
}

pub fn show(app: &mut App, ctx: &egui::Context) {
    if !app.about.open {
        return;
    }
    let lang = app.lang;
    let p = pal(ctx);
    let mut close = false;
    let modal = egui::Modal::new(Id::unique("about"))
        .frame(dialogs::card_frame(ctx).inner_margin(egui::Margin::same(22)))
        .show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(
                RichText::new("Support Step Recorder")
                    .size(18.0)
                    .strong()
                    .color(p.text),
            );
            ui.label(
                RichText::new(format!(
                    "{} {} · {} {}",
                    lang.pick("version", "version", "versión"),
                    env!("CARGO_PKG_VERSION"),
                    lang.pick("licence", "license", "licencia"),
                    env!("CARGO_PKG_LICENSE")
                ))
                .color(p.text_muted),
            );
            ui.add_space(8.0);
            ui.hyperlink_to(
                lang.pick(
                    "Le projet sur GitHub",
                    "The project on GitHub",
                    "El proyecto en GitHub",
                ),
                PROJECT,
            );
            ui.hyperlink_to(
                lang.pick(
                    "Questions et idées, sur Discord",
                    "Questions and ideas, on Discord",
                    "Preguntas e ideas, en Discord",
                ),
                DISCORD,
            );
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            update(app, ui);
            ui.add_space(14.0);
            close = widgets::button(
                ui,
                Kind::Secondary,
                None,
                lang.pick("Fermer", "Close", "Cerrar"),
            )
            .clicked();
        });
    if close || modal.should_close() {
        app.about.open = false;
    }
}

fn update(app: &App, ui: &mut egui::Ui) {
    let lang = app.lang;
    let p = pal(ui.ctx());
    let updater = &app.about.updater;
    let spinning = |ui: &mut egui::Ui, text: String| {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            ui.label(text);
        });
    };
    match updater.state() {
        State::Idle | State::Checking => spinning(
            ui,
            lang.pick(
                "Recherche d'une nouvelle version…",
                "Looking for a newer version…",
                "Buscando una versión más reciente…",
            )
            .into(),
        ),
        State::UpToDate => {
            ui.label(lang.pick(
                "C'est la dernière version.",
                "This is the latest version.",
                "Esta es la última versión.",
            ));
        }
        State::CheckFailed(error) => {
            ui.label(lang.pick(
                "GitHub ne répond pas, impossible de savoir s'il existe une version plus récente.",
                "GitHub does not answer, so it is not known whether there is a newer version.",
                "GitHub no responde, no se sabe si hay una versión más reciente.",
            ))
            .on_hover_text(error);
            if widgets::button(
                ui,
                Kind::Secondary,
                None,
                lang.pick("Réessayer", "Try again", "Reintentar"),
            )
            .clicked()
            {
                updater.check();
            }
        }
        State::Available(release) => {
            ui.label(RichText::new(out(lang, &release.version)).strong());
            offer(app, ui, &release);
        }
        State::Downloading(release, share) => {
            ui.label(format!(
                "{} {}…",
                lang.pick(
                    "Téléchargement de la version",
                    "Downloading version",
                    "Descargando la versión"
                ),
                release.version
            ));
            let bar = egui::ProgressBar::new(share.unwrap_or(0.0));
            ui.add(match share {
                Some(_) => bar.show_percentage(),
                None => bar.animate(true),
            });
        }
        State::Installing(release) => spinning(
            ui,
            format!(
                "{} {}…",
                lang.pick(
                    "Installation de la version",
                    "Installing version",
                    "Instalando la versión"
                ),
                release.version
            ),
        ),
        State::Installed(release) => {
            ui.label(format!(
                "{} {}. {}",
                lang.pick(
                    "Mise à jour faite : version",
                    "Updated to version",
                    "Actualizado a la versión"
                ),
                release.version,
                lang.pick(
                    "Elle servira au prochain démarrage.",
                    "It runs from the next start.",
                    "Se usará en el próximo inicio.",
                )
            ));
            // Not with a guide open: the window would ask to save it while the
            // new version is already there.
            if app.stage() == crate::app::Stage::Idle
                && widgets::button(
                    ui,
                    Kind::Primary,
                    None,
                    lang.pick("Redémarrer maintenant", "Restart now", "Reiniciar ahora"),
                )
                .clicked()
            {
                match updater.restart() {
                    Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    // In place all the same: the next start is the new one.
                    Err(e) => eprintln!("restart: {e}"),
                }
            }
        }
        State::InstallFailed(release, error) => {
            ui.colored_label(
                p.record,
                format!(
                    "{} {error}",
                    lang.pick(
                        "La mise à jour a échoué, rien n'a été modifié :",
                        "The update did not go through, nothing was changed:",
                        "La actualización ha fallado, no se ha cambiado nada:",
                    )
                ),
            );
            offer(app, ui, &release);
        }
    }
}

/// "Version 0.7.0 is out".
pub fn out(lang: ssr_core::Lang, version: &str) -> String {
    match lang.pick("fr", "en", "es") {
        "fr" => format!("La version {version} est sortie"),
        "es" => format!("Ha salido la versión {version}"),
        _ => format!("Version {version} is out"),
    }
}

/// Install it here, or get it from its page when that cannot work (a folder of
/// the administrator, no file for this system).
fn offer(app: &App, ui: &mut egui::Ui, release: &Release) {
    let lang = app.lang;
    ui.horizontal_wrapped(|ui| {
        if release.installable {
            if widgets::button(
                ui,
                Kind::Primary,
                Some(Icon::Import),
                lang.pick("Mettre à jour", "Update", "Actualizar"),
            )
            .clicked()
            {
                app.about.updater.install();
            }
            ui.hyperlink_to(
                lang.pick("Nouveautés", "What's new", "Novedades"),
                &release.page,
            );
        } else {
            ui.hyperlink_to(
                lang.pick("La télécharger", "Download it", "Descargarla"),
                &release.page,
            );
        }
    });
}
