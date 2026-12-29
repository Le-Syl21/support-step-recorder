//! Boucle de capture : sélectionne un backend d'entrées, consomme ses
//! événements dans un thread dédié et alimente la session.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::capture::Screen;
use crate::i18n::Lang;
use crate::input::{self, Button, InputEvent, InputHandle, Keycode};
use crate::model::{ClickPhase, Modifier};
use crate::progress::Progress;
use crate::session::Session;
use crate::text;
use crate::writer::{Job, Writer};

/// When a click takes its screenshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMoment {
    /// As the button goes down, before the application reacts: what was
    /// clicked is on the picture, with its tooltip.
    #[default]
    Press,
    /// As it is let go: the end of a drag and drop. An application acts at
    /// that moment, and may already show its next page.
    Release,
    /// Both, as two steps.
    Both,
}

impl CaptureMoment {
    pub const ALL: [Self; 3] = [Self::Press, Self::Release, Self::Both];

    /// Whether this half of a click is recorded, and how its step says it.
    fn records(self, half: ClickPhase) -> Option<Option<ClickPhase>> {
        match (self, half) {
            (Self::Press, ClickPhase::Press) | (Self::Release, ClickPhase::Release) => Some(None),
            (Self::Both, _) => Some(Some(half)),
            _ => None,
        }
    }
}

/// Poignée d'enregistrement : tant qu'elle vit, les événements sont capturés.
pub struct Recorder {
    /// Session partagée avec l'IHM (lecture seule côté IHM).
    pub session: Arc<Mutex<Session>>,
    backend_name: &'static str,
    // `None` après stop()/drop : sa destruction arrête le backend et ferme le canal.
    input: Option<InputHandle>,
    consumer: Option<JoinHandle<()>>,
    // File d'écriture asynchrone. Détruite APRÈS le consumer (cf. `shutdown`)
    // pour drainer les captures encore en attente d'encodage.
    writer: Option<Writer>,
}

impl Recorder {
    /// Démarre la capture dans le dossier `dir` (backend choisi automatiquement).
    ///
    /// `progress` reçoit l'action longue en cours (attente de capture, sauvegarde
    /// de l'image) pour affichage par l'IHM.
    pub fn start(
        dir: PathBuf,
        progress: Progress,
        lang: Lang,
        moment: CaptureMoment,
    ) -> std::io::Result<Self> {
        let session = Arc::new(Mutex::new(Session::new(dir, lang)?));
        let backend = input::select();
        let backend_name = backend.name();

        // Source de capture d'écran (sous Wayland : dialogue de consentement du
        // portail à cet instant).
        let screen = Screen::new();

        // File d'écriture asynchrone : encodage WebP + sauvegarde hors du chemin
        // du clic.
        let writer = Writer::new(progress.clone(), lang);
        let jobs = writer.sender();

        let (tx, rx) = channel::<InputEvent>();
        let input = backend.start(tx, lang)?;

        let consumer = {
            let clicks = Clicks {
                session: session.clone(),
                progress,
                screen,
                jobs,
                lang,
                moment,
                own_press: None,
            };
            std::thread::Builder::new()
                .name("ssr-consumer".into())
                .spawn(move || consume(rx, clicks))
                .map_err(std::io::Error::other)?
        };

        Ok(Self {
            session,
            backend_name,
            input: Some(input),
            consumer: Some(consumer),
            writer: Some(writer),
        })
    }

    /// Nom du backend d'entrées actif (diagnostic).
    pub fn backend_name(&self) -> &'static str {
        self.backend_name
    }

    /// Arrête la capture et renvoie la session figée.
    pub fn stop(mut self) -> Arc<Mutex<Session>> {
        // Marque l'arrêt AVANT de drainer les événements restants : ainsi le clic
        // sur « Arrêter » (encore en vol dans le canal) n'est pas capturé.
        if let Ok(mut s) = self.session.lock() {
            s.recording = false;
        }
        self.shutdown();
        if let Ok(mut s) = self.session.lock() {
            s.stop();
        }
        self.session.clone()
    }

    fn shutdown(&mut self) {
        // Détruire la poignée ferme le canal -> le consumer sort de sa boucle.
        self.input = None;
        if let Some(c) = self.consumer.take() {
            let _ = c.join();
        }
        // Le consumer est arrêté : plus aucun job ne sera émis. On détruit le
        // writer, ce qui draine les captures restantes puis joint son thread.
        self.writer = None;
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Boucle du thread consommateur : applique chaque événement à la session.
fn consume(rx: Receiver<InputEvent>, mut clicks: Clicks) {
    while let Ok(event) = rx.recv() {
        match event {
            InputEvent::MouseDown { button, pos } => clicks.on(ClickPhase::Press, button, pos),
            InputEvent::MouseUp { button, pos } => clicks.on(ClickPhase::Release, button, pos),
            InputEvent::KeyDown(key) => on_key_down(&clicks.session, key),
            InputEvent::KeyUp(key) => on_key_up(&clicks.session, key),
        }
    }
}

/// Turns clicks into steps, with their screenshots.
struct Clicks {
    session: Arc<Mutex<Session>>,
    progress: Progress,
    screen: Screen,
    jobs: Sender<Job>,
    lang: Lang,
    moment: CaptureMoment,
    /// The button that went down on one of our own windows: its release is
    /// not a step either, wherever it happens.
    own_press: Option<Button>,
}

impl Clicks {
    fn on(&mut self, half: ClickPhase, button: Button, pos: Option<(i32, i32)>) {
        // Court-circuit si l'enregistrement est déjà terminé : évite une capture
        // inutile (notamment le clic sur « Arrêter »).
        if !self.session.lock().map(|s| s.recording).unwrap_or(false) {
            return;
        }
        // A click on the recorder itself (Stop, the steps list...) is not a step.
        let own = crate::capture::click_on_own_window(pos);
        match half {
            ClickPhase::Press if own => {
                self.own_press = Some(button);
                return;
            }
            ClickPhase::Press => self.own_press = None,
            ClickPhase::Release if self.own_press == Some(button) => {
                self.own_press = None;
                return;
            }
            ClickPhase::Release if own => return,
            ClickPhase::Release => {}
        }
        if let Some(phase) = self.moment.records(half) {
            self.record(button, phase, pos);
        }
    }

    fn record(&self, button: Button, phase: Option<ClickPhase>, pos: Option<(i32, i32)>) {
        // Seule partie synchrone au clic : le snapshot de l'écran (grab xcap ou
        // dernière frame du portail). L'encodage est délégué au writer.
        self.progress.set(self.lang.msg_capturing());
        let capture = self.screen.capture_for_click(pos);
        self.progress.clear();

        let Some((pixels, info)) = capture else {
            return;
        };

        // Enregistre l'étape (avec le nom de fichier réservé) et met la capture en
        // file d'écriture. La session reste à jour dans l'ordre ; le fichier .webp
        // apparaîtra un court instant plus tard.
        let Ok(mut s) = self.session.lock() else {
            return;
        };
        if !s.recording {
            return;
        }
        let name = s.next_screenshot_name();
        let path = s.dir.join(&name);
        s.record_click(button, phase, pos, info, Some(name));
        drop(s);

        let _ = self.jobs.send(Job {
            pixels,
            path,
            quality: 55.0,
        });
    }
}

fn on_key_down(session: &Arc<Mutex<Session>>, key: Keycode) {
    let mut s = match session.lock() {
        Ok(s) => s,
        Err(_) => return,
    };
    if !s.recording {
        return;
    }
    // Held for the next click (Ctrl + click); Shift also makes capitals.
    if let Some(modifier) = Modifier::of(&key) {
        s.hold(modifier, true);
    }
    if text::is_shift(&key) {
        s.shift_down = true;
        return;
    }
    if let Some(token) = text::key_to_token(&key, s.shift_down) {
        s.apply_key(token);
    }
}

fn on_key_up(session: &Arc<Mutex<Session>>, key: Keycode) {
    let Ok(mut s) = session.lock() else {
        return;
    };
    if let Some(modifier) = Modifier::of(&key) {
        s.hold(modifier, false);
    }
    if text::is_shift(&key) {
        s.shift_down = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ctrl and Shift held, a letter typed, a click, then the keys let go.
    #[test]
    fn the_keys_held_go_with_the_click_and_shift_still_types_capitals() {
        use crate::model::Action;
        let dir = std::env::temp_dir().join(format!("ssr-held-{}", std::process::id()));
        let session = Arc::new(Mutex::new(Session::new(&dir, Lang::En).unwrap()));
        for key in [Keycode::RControl, Keycode::LShift, Keycode::A] {
            on_key_down(&session, key);
        }
        on_key_up(&session, Keycode::A);
        let held = |s: &Session| s.held.clone();
        assert_eq!(
            held(&session.lock().unwrap()),
            [Modifier::Ctrl, Modifier::Shift]
        );
        {
            let mut s = session.lock().unwrap();
            s.record_click(crate::input::Button::Left, None, Some((1, 2)), None, None);
            // The capital typed before the click, then the click with its keys.
            assert!(matches!(&s.steps[0].action, Action::Text { content } if content == "A"));
            assert!(matches!(
                &s.steps[1].action,
                Action::Click { modifiers, .. } if modifiers == &[Modifier::Ctrl, Modifier::Shift]
            ));
        }
        on_key_up(&session, Keycode::LShift);
        on_key_up(&session, Keycode::RControl);
        on_key_down(&session, Keycode::B);
        let mut s = session.lock().unwrap();
        assert!(s.held.is_empty() && !s.shift_down);
        s.record_click(crate::input::Button::Left, None, Some((1, 2)), None, None);
        assert!(matches!(&s.steps[2].action, Action::Text { content } if content == "b"));
        assert!(
            matches!(&s.steps[3].action, Action::Click { modifiers, .. } if modifiers.is_empty())
        );
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn each_moment_records_its_half_of_a_click() {
        use ClickPhase::{Press, Release};
        let recorded = |moment: CaptureMoment| [Press, Release].map(|half| moment.records(half));
        // One step for a click: nothing says which half it is.
        assert_eq!(recorded(CaptureMoment::Press), [Some(None), None]);
        assert_eq!(recorded(CaptureMoment::Release), [None, Some(None)]);
        // Two steps: each says its own.
        assert_eq!(
            recorded(CaptureMoment::Both),
            [Some(Some(Press)), Some(Some(Release))]
        );
    }
}
