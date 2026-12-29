use std::fs;

use ssr_core::export;
use ssr_core::model::WindowInfo;
use ssr_core::session::Session;
use ssr_core::text::{key_to_token, KeyToken, Keycode};
use ssr_core::{Button, Lang};

fn unique_dir(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("ssr-test-{tag}-{nanos}"))
}

#[test]
fn keys_translate_with_shift() {
    assert!(matches!(key_to_token(&Keycode::A, false), Some(KeyToken::Insert(s)) if s == "a"));
    assert!(matches!(key_to_token(&Keycode::A, true), Some(KeyToken::Insert(s)) if s == "A"));
    assert!(matches!(key_to_token(&Keycode::Key1, true), Some(KeyToken::Insert(s)) if s == "!"));
    assert!(matches!(
        key_to_token(&Keycode::Backspace, false),
        Some(KeyToken::Backspace)
    ));
    assert!(key_to_token(&Keycode::F5, false).is_none());
}

#[test]
fn records_text_then_click_and_exports() {
    let dir = unique_dir("flow");
    let mut session = Session::new(&dir, Lang::Fr).unwrap();

    // Saisie « Bonjour » : Maj+b puis « onjour ».
    session.apply_key(KeyToken::Insert("B".into()));
    for c in "onjour".chars() {
        session.apply_key(KeyToken::Insert(c.to_string()));
    }

    let window = Some(WindowInfo {
        title: "Éditeur".into(),
        app_name: "demo".into(),
        pid: 42,
        x: 100,
        y: 50,
        width: 800,
        height: 600,
    });

    // Un clic vide d'abord le texte (étape Text), puis crée l'étape Click.
    session.record_click(Button::Left, None, Some((260, 130)), window, None);
    session.stop();

    assert_eq!(session.steps.len(), 2, "une étape Text + une étape Click");
    assert!(matches!(
        session.steps[0].action,
        ssr_core::Action::Text { .. }
    ));
    if let ssr_core::Action::Click { rel_x, rel_y, .. } = session.steps[1].action {
        assert_eq!(
            (rel_x, rel_y),
            (Some(160), Some(80)),
            "coords relatives à la fenêtre"
        );
    } else {
        panic!("la 2e étape doit être un clic");
    }

    // Export complet.
    let zip = dir.with_extension("zip");
    export::export_zip(&session, &zip, &ssr_core::Progress::new(), Lang::Fr).unwrap();
    assert!(zip.exists(), "l'archive ZIP doit être créée");
    assert!(dir.join("report.html").exists());
    assert!(dir.join("steps.json").exists());

    let html = fs::read_to_string(dir.join("report.html")).unwrap();
    assert!(html.contains("Bonjour"));
    assert!(html.contains("Support Step Recorder"));

    // Même session, rapport en espagnol.
    export::write_report(&session, Lang::Es).unwrap();
    let html_es = fs::read_to_string(dir.join("report.html")).unwrap();
    assert!(html_es.contains("lang=\"es\""));
    assert!(html_es.contains("Paso"));

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_file(&zip);
}

/// Both halves of a click recorded: two steps, that say which one they show,
/// also in the guide read back from its JSON.
#[test]
fn the_press_and_the_release_are_two_steps() {
    use ssr_core::ClickPhase::{Press, Release};
    let dir = unique_dir("halves");
    let mut session = Session::new(&dir, Lang::En).unwrap();
    session.record_click(Button::Left, Some(Press), Some((1, 2)), None, None);
    session.record_click(Button::Left, Some(Release), Some((9, 2)), None, None);
    session.record_click(Button::Left, None, Some((9, 2)), None, None);
    let titles: Vec<_> = session
        .steps
        .iter()
        .map(|s| s.auto_title(Lang::En))
        .collect();
    assert_eq!(
        titles,
        [
            "Left click (pressed) on the active window",
            "Left click (released) on the active window",
            "Left click on the active window",
        ]
    );
    let json = serde_json::to_string(&session.steps).unwrap();
    assert_eq!(json.matches("\"phase\"").count(), 2);
    let back: Vec<ssr_core::Step> = serde_json::from_str(&json).unwrap();
    assert_eq!(back[1].auto_title(Lang::En), titles[1]);
    let _ = fs::remove_dir_all(&dir);
}

/// The text goes with the window clicked before it, not with the next one.
#[test]
fn text_belongs_to_the_window_it_was_typed_in() {
    let dir = unique_dir("typed-in");
    let mut session = Session::new(&dir, Lang::En).unwrap();
    let window = |title: &str| {
        Some(WindowInfo {
            title: title.into(),
            ..Default::default()
        })
    };
    let typed = |session: &mut Session, text: &str| {
        session.apply_key(KeyToken::Insert(text.into()));
    };
    typed(&mut session, "a");
    session.record_click(Button::Left, None, None, window("Form"), None);
    typed(&mut session, "b");
    session.record_click(Button::Left, None, None, window("Mail"), None);
    typed(&mut session, "c");
    session.stop();
    let texts: Vec<_> = session
        .steps
        .iter()
        .filter(|s| matches!(s.action, ssr_core::Action::Text { .. }))
        .map(|s| s.description.as_str())
        .collect();
    assert_eq!(
        texts,
        [
            "Typed “a” in « Form »",
            "Typed “b” in « Form »",
            "Typed “c” in « Mail »"
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}

/// Ctrl + click: the keys held are in the step, in its title in the three
/// languages, and in its JSON; a guide made before knew nothing of them.
#[test]
fn a_click_says_the_keys_held() {
    use ssr_core::Modifier::{Cmd, Ctrl, Shift};
    let dir = unique_dir("held");
    let mut session = Session::new(&dir, Lang::En).unwrap();
    session.record_click(Button::Left, None, Some((1, 2)), None, None);
    session.hold(Shift, true);
    session.hold(Ctrl, true);
    session.hold(Ctrl, true);
    session.record_click(Button::Left, None, Some((1, 2)), None, None);
    session.hold(Shift, false);
    session.record_click(
        Button::Right,
        Some(ssr_core::ClickPhase::Press),
        Some((1, 2)),
        None,
        None,
    );
    session.hold(Ctrl, false);
    session.hold(Cmd, true);
    session.record_click(Button::Left, None, Some((1, 2)), None, None);

    let titles =
        |lang| -> Vec<String> { session.steps.iter().map(|s| s.auto_title(lang)).collect() };
    assert_eq!(
        titles(Lang::En),
        [
            "Left click on the active window",
            "Ctrl + Shift + left click on the active window",
            "Ctrl + right click (pressed) on the active window",
            "Cmd + left click on the active window",
        ]
    );
    assert_eq!(
        titles(Lang::Fr)[1..3],
        [
            "Ctrl + Maj + clic gauche sur la fenêtre active",
            "Ctrl + clic droit (appui) sur la fenêtre active",
        ]
    );
    assert_eq!(
        titles(Lang::Es)[1],
        "Ctrl + Mayús + clic izquierdo en la ventana activa"
    );
    // What was built at the recording, in its language, says it too.
    assert_eq!(session.steps[1].description, titles(Lang::En)[1]);

    let json = serde_json::to_string(&session.steps).unwrap();
    assert_eq!(json.matches("\"modifiers\"").count(), 3);
    assert!(json.contains(r#""modifiers":["ctrl","shift"]"#));
    let back: Vec<ssr_core::Step> = serde_json::from_str(&json).unwrap();
    assert_eq!(back[1].auto_title(Lang::En), titles(Lang::En)[1]);

    // A step of an earlier version: no keys, the same title as before.
    let old = r#"{"index":1,"timestamp_ms":1,"elapsed_ms":1,"action":{"type":"click","button":"left","x":1,"y":2},"description":"x"}"#;
    let old: ssr_core::Step = serde_json::from_str(old).unwrap();
    assert_eq!(old.auto_title(Lang::En), "Left click on the active window");
    let _ = fs::remove_dir_all(&dir);
}

/// Each system has its own names for the same keys.
#[test]
fn modifier_keys_are_known_left_and_right() {
    use ssr_core::Modifier;
    assert_eq!(Modifier::of(&Keycode::LControl), Some(Modifier::Ctrl));
    assert_eq!(Modifier::of(&Keycode::RControl), Some(Modifier::Ctrl));
    assert_eq!(Modifier::of(&Keycode::RShift), Some(Modifier::Shift));
    assert_eq!(Modifier::of(&Keycode::RAlt), Some(Modifier::Alt));
    assert_eq!(Modifier::of(&Keycode::ROption), Some(Modifier::Option));
    assert_eq!(Modifier::of(&Keycode::Command), Some(Modifier::Cmd));
    let meta = if cfg!(target_os = "windows") {
        Modifier::Win
    } else {
        Modifier::Super
    };
    assert_eq!(Modifier::of(&Keycode::LMeta), Some(meta));
    assert_eq!(Modifier::of(&Keycode::A), None);
    assert_eq!(Modifier::of(&Keycode::F9), None);
}

/// A screenshot asked with the capture key: a step of its own, after the text
/// typed before it, that a guide keeps and names in the three languages.
#[test]
fn a_screenshot_without_a_click_is_a_step() {
    let dir = unique_dir("screenshot");
    let mut session = Session::new(&dir, Lang::Fr).unwrap();
    let window = Some(WindowInfo {
        title: "Ventes".into(),
        app_name: "pbidesktop.exe".into(),
        ..Default::default()
    });
    session.record_click(Button::Left, None, Some((1, 2)), window.clone(), None);
    session.apply_key(KeyToken::Insert("abc".into()));
    session.record_screenshot(window, Some("step-0002.webp".into()));
    session.apply_key(KeyToken::Insert("d".into()));
    session.stop();

    let titles: Vec<_> = session
        .steps
        .iter()
        .map(|s| s.description.as_str())
        .collect();
    assert_eq!(
        titles,
        [
            "Clic gauche sur « Ventes » (pbidesktop.exe)",
            "Saisie « abc » dans « Ventes » (pbidesktop.exe)",
            "Capture de « Ventes » (pbidesktop.exe)",
            "Saisie « d » dans « Ventes » (pbidesktop.exe)",
        ]
    );
    let shot = &session.steps[2];
    assert_eq!(shot.screenshot.as_deref(), Some("step-0002.webp"));
    assert_eq!(
        shot.auto_title(Lang::En),
        "Screenshot of « Ventes » (pbidesktop.exe)"
    );
    assert_eq!(
        shot.auto_title(Lang::Es),
        "Captura de « Ventes » (pbidesktop.exe)"
    );
    let json = serde_json::to_string(shot).unwrap();
    assert!(json.contains(r#""action":{"type":"screenshot"}"#), "{json}");
    let back: ssr_core::Step = serde_json::from_str(&json).unwrap();
    assert!(matches!(back.action, ssr_core::Action::Screenshot));
    let _ = fs::remove_dir_all(&dir);
}
