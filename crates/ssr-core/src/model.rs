//! Modèle de données d'une session de capture.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::i18n::Lang;
use crate::input::{Button, Keycode};

/// Informations sur la fenêtre active au moment d'une action.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WindowInfo {
    pub title: String,
    pub app_name: String,
    pub pid: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// The half of a click a step shows, when both are recorded
/// ([`crate::recorder::CaptureMoment::Both`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClickPhase {
    Press,
    Release,
}

/// A key held during a click, under the name the keyboard of the recording
/// gives it: a guide recorded on a Mac says "Cmd" wherever it is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Ctrl,
    Alt,
    /// The Alt of a Mac.
    Option,
    Shift,
    /// The Windows key.
    Win,
    /// The Command key of a Mac.
    Cmd,
    /// The Windows key, under Linux.
    Super,
}

impl Modifier {
    /// The modifier a key is, if it is one. Left and right are the same.
    pub fn of(key: &Keycode) -> Option<Self> {
        use Keycode::*;
        Some(match key {
            LControl | RControl => Self::Ctrl,
            LShift | RShift => Self::Shift,
            LAlt | RAlt => Self::Alt,
            LOption | ROption => Self::Option,
            Command | RCommand => Self::Cmd,
            LMeta | RMeta if cfg!(target_os = "windows") => Self::Win,
            LMeta | RMeta => Self::Super,
            _ => return None,
        })
    }

    /// As it is written on the key.
    pub fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::Alt => "Alt",
            Self::Option => lang.pick("Option", "Option", "Opción"),
            Self::Shift => lang.pick("Maj", "Shift", "Mayús"),
            Self::Win => "Win",
            Self::Cmd => "Cmd",
            Self::Super => "Super",
        }
    }
}

/// "Ctrl + Maj", or nothing.
pub fn modifiers_label(modifiers: &[Modifier], lang: Lang) -> String {
    let held: Vec<&str> = modifiers.iter().map(|m| m.label(lang)).collect();
    held.join(" + ")
}

/// Nature d'une étape enregistrée.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    /// Clic souris. Coordonnées globales et relatives à la fenêtre — `None`
    /// quand la plateforme ne les fournit pas (Wayland/evdev).
    Click {
        button: Button,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rel_x: Option<i32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rel_y: Option<i32>,
        /// Absent when the step stands for the whole click.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase: Option<ClickPhase>,
        /// The keys held during the click (Ctrl + click), in the order of
        /// [`Modifier`]. Absent when there is none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        modifiers: Vec<Modifier>,
    },
    /// Texte saisi au clavier (agrégé entre deux clics).
    Text { content: String },
    /// A screenshot asked with the capture key, nothing clicked: a tooltip
    /// shown on hover, or the page a click led to.
    Screenshot,
}

/// Origine d'une étape : capturée par l'enregistreur, ou rédigée à la main
/// dans l'éditeur (pas de clic inventé).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    #[default]
    Captured,
    Manual,
}

impl StepKind {
    fn is_captured(&self) -> bool {
        *self == StepKind::Captured
    }
}

/// D'où vient une étape importée depuis un autre enregistrement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSource {
    /// Nom de l'archive source (ex. `network-setup.zip`).
    pub source_label: String,
    /// SHA-256 (hex) de l'archive source.
    pub source_digest: String,
    /// Numéro de l'étape dans la source.
    pub original_index: usize,
    /// Identifiant de l'étape dans la source, s'il existait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_step_id: Option<String>,
}

/// Une étape de la session : une action, son contexte et sa capture éventuelle.
///
/// Les champs ajoutés par l'éditeur (`id`, `title_override`, `notes`,
/// `source`, `kind`) ont tous une valeur par défaut : un `steps.json` de la
/// v0.2.0 se relit tel quel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    /// Identifiant stable dans le guide (l'ordre, lui, est donné par `index`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    pub index: usize,
    /// Horodatage absolu (ms depuis l'epoch Unix).
    pub timestamp_ms: u128,
    /// Temps écoulé depuis le début de la session (ms).
    pub elapsed_ms: u128,
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowInfo>,
    /// Nom du fichier WebP de la capture, relatif au dossier de session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenshot: Option<String>,
    /// Description lisible de l'étape, façon MS PSR (dans la langue de la session).
    /// Toujours le texte généré à la capture ; un titre saisi dans l'éditeur
    /// va dans `title_override`.
    pub description: String,
    /// Titre saisi dans l'éditeur ; vide ou absent = titre généré.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_override: Option<String>,
    /// Consigne détaillée (texte brut, retours à la ligne conservés).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Enregistrement d'origine, pour une étape importée.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<StepSource>,
    #[serde(default, skip_serializing_if = "StepKind::is_captured")]
    pub kind: StepKind,
}

impl Step {
    /// Une étape vide rédigée à la main (sans action enregistrée).
    pub fn manual(title: impl Into<String>, screenshot: Option<String>) -> Self {
        let title = title.into();
        Self {
            id: Some(Uuid::new_v4()),
            index: 0,
            timestamp_ms: crate::session::now_ms(),
            elapsed_ms: 0,
            action: Action::Text {
                content: String::new(),
            },
            window: None,
            screenshot,
            description: String::new(),
            title_override: Some(title).filter(|t| !t.trim().is_empty()),
            notes: String::new(),
            source: None,
            kind: StepKind::Manual,
        }
    }

    /// Le titre saisi dans l'éditeur, s'il n'est pas vide.
    pub fn custom_title(&self) -> Option<&str> {
        self.title_override
            .as_deref()
            .filter(|t| !t.trim().is_empty())
    }

    /// Le titre généré, dans la langue donnée. Une fenêtre sans titre (fréquent
    /// sous X11) est nommée d'après son application plutôt que « «  » ».
    pub fn auto_title(&self, lang: Lang) -> String {
        if self.kind == StepKind::Manual {
            return lang
                .pick("Étape sans titre", "Untitled step", "Paso sin título")
                .to_string();
        }
        let window = self.window.as_ref().map(|w| {
            if w.title.is_empty() && !w.app_name.is_empty() {
                WindowInfo {
                    title: w.app_name.clone(),
                    app_name: String::new(),
                    ..w.clone()
                }
            } else {
                w.clone()
            }
        });
        Self::build_description(&self.action, window.as_ref(), lang)
    }

    /// Le titre affiché : celui de l'éditeur, sinon le titre généré.
    pub fn display_title(&self, lang: Lang) -> String {
        self.custom_title()
            .map(str::to_owned)
            .unwrap_or_else(|| self.auto_title(lang))
    }

    /// Construit la description lisible à partir de l'action et du contexte,
    /// dans la langue donnée.
    pub fn build_description(action: &Action, window: Option<&WindowInfo>, lang: Lang) -> String {
        let target = window
            .map(|w| {
                if w.app_name.is_empty() {
                    format!("« {} »", w.title)
                } else {
                    format!("« {} » ({})", w.title, w.app_name)
                }
            })
            .unwrap_or_else(|| match lang {
                Lang::Fr => "la fenêtre active".to_string(),
                Lang::En => "the active window".to_string(),
                Lang::Es => "la ventana activa".to_string(),
            });

        match action {
            Action::Click {
                button,
                phase,
                modifiers,
                ..
            } => {
                let click = click_title(*button, modifiers, *phase, lang);
                match lang {
                    Lang::Fr => format!("{click} sur {target}"),
                    Lang::En => format!("{click} on {target}"),
                    Lang::Es => format!("{click} en {target}"),
                }
            }
            Action::Screenshot => match lang {
                Lang::Fr => format!("Capture de {target}"),
                Lang::En => format!("Screenshot of {target}"),
                Lang::Es => format!("Captura de {target}"),
            },
            Action::Text { content } => {
                let shown = content.replace('\n', "⏎");
                match lang {
                    Lang::Fr => format!("Saisie « {shown} » dans {target}"),
                    Lang::En => format!("Typed “{shown}” in {target}"),
                    Lang::Es => format!("Escribió «{shown}» en {target}"),
                }
            }
        }
    }
}

/// "Left click", or "Left click (pressed)" and "Left click (released)" when
/// both halves are recorded. With keys held: "Ctrl + left click".
pub fn click_title(
    button: Button,
    modifiers: &[Modifier],
    phase: Option<ClickPhase>,
    lang: Lang,
) -> String {
    let b = button.label(lang);
    let click = match lang {
        Lang::Fr | Lang::Es => format!("clic {b}"),
        Lang::En => format!("{b} click"),
    };
    let click = if modifiers.is_empty() {
        capitalize(&click)
    } else {
        format!("{} + {click}", modifiers_label(modifiers, lang))
    };
    let half = match phase {
        None => return click,
        Some(ClickPhase::Press) => lang.pick("appui", "pressed", "al pulsar"),
        Some(ClickPhase::Release) => lang.pick("relâchement", "released", "al soltar"),
    };
    format!("{click} ({half})")
}

/// Met la première lettre en majuscule (« left » → « Left »).
fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
