//! Boucle de capture : sélectionne un backend d'entrées, consomme ses
//! événements dans un thread dédié et alimente la session.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use crate::capture::Screen;
use crate::hotkey::TakenKey;
use crate::i18n::Lang;
use crate::input::{self, Button, InputEvent, InputHandle, Keycode};
use crate::model::{ClickPhase, Modifier, WindowInfo};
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

/// The key that adds a screenshot as a step during a recording, without a
/// click: for a tooltip shown on hover, or the page a click leads to.
///
/// On Windows the key is kept from the application in front while the
/// recording lasts (see [`crate::hotkey`]): one that gets a key closes its
/// tooltip. Elsewhere the key is read, not taken, and the application gets it
/// too. F9 is the default on every system because it is the function key that
/// does the least there: F1 opens the help, F2 renames, F3 and F7 search or
/// check, F4 repeats or closes, F5 reloads, F6 and F10 move the focus (and the
/// tooltip is gone), F8 starts a selection mode in Office, F11 goes full
/// screen, F12 opens the developer tools or "Save as". F9 recalculates a
/// spreadsheet, and that is about all. On a Mac laptop it is typed with fn, as
/// any function key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureKey {
    /// No key: only the clicks take screenshots.
    Off,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    #[default]
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    Insert,
}

impl CaptureKey {
    pub const ALL: [Self; 17] = [
        Self::Off,
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::F13,
        Self::F14,
        Self::F15,
        Self::Insert,
    ];

    /// As it is written on the key. `None`: no key.
    pub fn label(self, lang: Lang) -> Option<&'static str> {
        Some(match self {
            Self::Off => return None,
            Self::F1 => "F1",
            Self::F2 => "F2",
            Self::F3 => "F3",
            Self::F4 => "F4",
            Self::F5 => "F5",
            Self::F6 => "F6",
            Self::F7 => "F7",
            Self::F8 => "F8",
            Self::F9 => "F9",
            Self::F10 => "F10",
            Self::F11 => "F11",
            Self::F12 => "F12",
            Self::F13 => "F13",
            Self::F14 => "F14",
            Self::F15 => "F15",
            Self::Insert => lang.pick("Inser", "Insert", "Insert"),
        })
    }

    fn keycode(self) -> Option<Keycode> {
        Some(match self {
            Self::Off => return None,
            Self::F1 => Keycode::F1,
            Self::F2 => Keycode::F2,
            Self::F3 => Keycode::F3,
            Self::F4 => Keycode::F4,
            Self::F5 => Keycode::F5,
            Self::F6 => Keycode::F6,
            Self::F7 => Keycode::F7,
            Self::F8 => Keycode::F8,
            Self::F9 => Keycode::F9,
            Self::F10 => Keycode::F10,
            Self::F11 => Keycode::F11,
            Self::F12 => Keycode::F12,
            Self::F13 => Keycode::F13,
            Self::F14 => Keycode::F14,
            Self::F15 => Keycode::F15,
            Self::Insert => Keycode::Insert,
        })
    }

    /// The key as Windows numbers it (its virtual-key code), to keep it from
    /// the application in front.
    fn virtual_key(self) -> Option<u32> {
        Some(match self {
            Self::Off => return None,
            Self::F1 => 0x70,
            Self::F2 => 0x71,
            Self::F3 => 0x72,
            Self::F4 => 0x73,
            Self::F5 => 0x74,
            Self::F6 => 0x75,
            Self::F7 => 0x76,
            Self::F8 => 0x77,
            Self::F9 => 0x78,
            Self::F10 => 0x79,
            Self::F11 => 0x7A,
            Self::F12 => 0x7B,
            Self::F13 => 0x7C,
            Self::F14 => 0x7D,
            Self::F15 => 0x7E,
            Self::Insert => 0x2D,
        })
    }
}

/// Poignée d'enregistrement : tant qu'elle vit, les événements sont capturés.
pub struct Recorder {
    /// Session partagée avec l'IHM (lecture seule côté IHM).
    pub session: Arc<Mutex<Session>>,
    backend_name: &'static str,
    // `None` après stop()/drop : sa destruction arrête le backend et ferme le canal.
    input: Option<InputHandle>,
    /// The capture key, kept from the application in front (Windows).
    taken_key: Option<TakenKey>,
    consumer: Option<JoinHandle<()>>,
    // File d'écriture asynchrone. Détruite APRÈS le consumer (cf. `shutdown`)
    // pour drainer les captures encore en attente d'encodage.
    writer: Option<Writer>,
}

impl Recorder {
    /// Démarre la capture dans le dossier `dir` (backend choisi automatiquement).
    ///
    /// `progress` reçoit l'action longue en cours (attente de capture, sauvegarde
    /// de l'image) pour affichage par l'IHM. `moment`: when a click takes its
    /// screenshot; `key`: the key that takes one without a click.
    pub fn start(
        dir: PathBuf,
        progress: Progress,
        lang: Lang,
        moment: CaptureMoment,
        key: CaptureKey,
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
        // The application in front closes its tooltip if it gets the key. When
        // another program has it as its own hot key, it is read all the same.
        let taken_key = key.virtual_key().and_then(TakenKey::take);

        let consumer = {
            let clicks = Clicks {
                session: session.clone(),
                progress,
                screen,
                jobs,
                lang,
                moment,
                capture_key: key.keycode(),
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
            taken_key,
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
        // The applications get the capture key again.
        self.taken_key = None;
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
            // The capture key is an order to us, not something typed.
            InputEvent::KeyDown(key) if Some(key) == clicks.capture_key => clicks.screenshot(),
            InputEvent::KeyUp(key) if Some(key) == clicks.capture_key => {}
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
    /// The key that takes a screenshot without a click.
    capture_key: Option<Keycode>,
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
        self.step(
            || self.screen.capture_for_click(pos),
            |s, info, name| s.record_click(button, phase, pos, info, name),
        );
    }

    /// The capture key: the window in front as the screen shows it now. No
    /// click is marked on the picture, and nothing takes the focus or moves: a
    /// tooltip stays where it is, and is on the picture.
    fn screenshot(&self) {
        if !self.session.lock().map(|s| s.recording).unwrap_or(false) {
            return;
        }
        self.step(
            || self.screen.capture_as_shown(),
            Session::record_screenshot,
        );
    }

    /// Takes the picture, then lets `record` add its step to the session.
    fn step(
        &self,
        capture: impl FnOnce() -> Option<(crate::writer::Pixels, Option<WindowInfo>)>,
        record: impl FnOnce(&mut Session, Option<WindowInfo>, Option<String>),
    ) {
        // Seule partie synchrone au clic : le snapshot de l'écran (grab xcap ou
        // dernière frame du portail). L'encodage est délégué au writer.
        self.progress.set(self.lang.msg_capturing());
        let capture = capture();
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
        record(&mut s, info, Some(name));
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
    use crate::model::Step;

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

    /// What the keys of a recording do, through the loop that reads them.
    fn after(key: CaptureKey, keys: &[Keycode]) -> (Vec<Step>, std::path::PathBuf) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ssr-key-{}-{n}", std::process::id()));
        let session = Arc::new(Mutex::new(Session::new(&dir, Lang::En).unwrap()));
        let progress = Progress::new();
        let writer = Writer::new(progress.clone(), Lang::En);
        let (tx, rx) = channel();
        let clicks = Clicks {
            session: session.clone(),
            progress,
            screen: Screen::Xcap,
            jobs: writer.sender(),
            lang: Lang::En,
            moment: CaptureMoment::Press,
            capture_key: key.keycode(),
            own_press: None,
        };
        for key in keys {
            tx.send(InputEvent::KeyDown(*key)).unwrap();
            tx.send(InputEvent::KeyUp(*key)).unwrap();
        }
        drop(tx);
        consume(rx, clicks);
        drop(writer); // the pictures are written
        let mut s = session.lock().unwrap();
        s.stop();
        (s.steps.clone(), dir)
    }

    /// The capture key adds a step with its picture, between what was typed
    /// before and after; it is not typed text, and the other function keys
    /// stay what they were.
    #[test]
    fn the_capture_key_takes_a_screenshot_without_a_click() {
        use crate::model::Action;
        use Keycode::{A, B, F8, F9};
        let (steps, dir) = after(CaptureKey::F9, &[A, F9, B, F8, F9]);
        let kinds: Vec<String> = steps
            .iter()
            .map(|s| match &s.action {
                Action::Text { content } => format!("typed {content}"),
                Action::Screenshot => "screenshot".to_owned(),
                Action::Click { .. } => "click".to_owned(),
            })
            .collect();
        assert_eq!(kinds, ["typed a", "screenshot", "typed b", "screenshot"]);
        // (of the window in front where the tests run on a desktop, of "the
        // active window" where there is none)
        let description = &steps[1].description;
        assert!(description.starts_with("Screenshot of "), "{description}");
        for step in [&steps[1], &steps[3]] {
            let picture = dir.join(step.screenshot.as_ref().expect("a picture"));
            assert!(picture.is_file(), "{} is written", picture.display());
        }
        let _ = std::fs::remove_dir_all(dir);

        // Without a key, F9 is a key like the others: nothing happens.
        let (steps, dir) = after(CaptureKey::Off, &[A, F9]);
        assert_eq!(steps.len(), 1);
        assert!(matches!(&steps[0].action, Action::Text { content } if content == "a"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Every choice has its key, and its name; "no key" has neither.
    #[test]
    fn every_capture_key_is_a_key() {
        for key in CaptureKey::ALL {
            let off = key == CaptureKey::Off;
            assert_eq!(key.keycode().is_none(), off, "{key:?}");
            assert_eq!(key.label(Lang::En).is_none(), off, "{key:?}");
            // Never a key of the typed text or of a click.
            if let Some(code) = key.keycode() {
                assert!(text::key_to_token(&code, false).is_none(), "{key:?}");
                assert!(Modifier::of(&code).is_none(), "{key:?}");
            }
        }
        assert_eq!(CaptureKey::default(), CaptureKey::F9);
        assert_eq!(serde_json::to_string(&CaptureKey::F9).unwrap(), "\"f9\"");
    }

    /// The numbers Windows gives the keys: VK_F1 to VK_F15, VK_INSERT.
    #[test]
    fn every_capture_key_has_its_number_for_windows() {
        let numbers: Vec<_> = CaptureKey::ALL.map(CaptureKey::virtual_key).into();
        let mut expected = vec![None];
        expected.extend((0x70..=0x7E).map(Some));
        expected.push(Some(0x2D));
        assert_eq!(numbers, expected);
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
