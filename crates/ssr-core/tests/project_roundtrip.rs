//! `.ssrproj` save/reopen and the exported guide ZIP.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use ssr_core::editor::EditorDocument;
use ssr_core::import::{import_recording, ImportError, ImportLimits};
use ssr_core::{export, Lang, Progress, Step};

fn merged_guide(scratch: &Scratch) -> EditorDocument {
    let (alpha, beta) = (alpha(&scratch.0), beta(&scratch.0));
    let mut doc = new_doc(scratch);
    let limits = ImportLimits::default();
    let a = import_recording(&alpha, doc.assets(), &limits).unwrap();
    doc.import_steps(0, &a, &[0, 1]).unwrap();
    let b = import_recording(&beta, doc.assets(), &limits).unwrap();
    doc.import_steps(2, &b, &[0, 1]).unwrap();
    doc
}

/// A11 + A21: everything edited survives a save and a reopen in another
/// workspace, which is private.
#[test]
fn a11_project_round_trip() {
    let scratch = Scratch::new("a11");
    let mut doc = merged_guide(&scratch);
    doc.set_guide_info("Network setup".into(), "Follow these steps.".into())
        .unwrap();
    let ids: Vec<_> = doc.steps().iter().map(|s| s.id.unwrap()).collect();
    doc.set_title(ids[0], Some("Open Settings".into())).unwrap();
    doc.set_notes(ids[0], "Use the gear icon.\nTop right.".into())
        .unwrap();
    doc.detach_screenshot(ids[2]).unwrap();
    doc.move_step(ids[3], 0).unwrap();
    let expected: Vec<Step> = doc.steps().to_vec();

    let path = scratch.path("guide.ssrproj");
    doc.save_project(&path).unwrap();
    assert!(!doc.is_dirty());
    doc.close();

    let (reopened, warnings) =
        EditorDocument::open_project(&path, workspace(&scratch), &ImportLimits::default())
            .map_err(|(e, _)| e)
            .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(!reopened.is_dirty(), "a freshly opened project is clean");
    assert_eq!(reopened.project_path(), Some(path.as_path()));
    assert_eq!(reopened.metadata().title, "Network setup");
    assert_eq!(reopened.metadata().description, "Follow these steps.");
    assert_eq!(reopened.metadata().sources.len(), 2);
    assert_eq!(reopened.steps().len(), expected.len());
    for (a, b) in reopened.steps().iter().zip(&expected) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.index, b.index);
        assert_eq!(a.title_override, b.title_override);
        assert_eq!(a.notes, b.notes);
        assert_eq!(a.screenshot, b.screenshot);
        assert_eq!(a.source, b.source);
        assert_eq!(
            a.timestamp_ms, b.timestamp_ms,
            "A22: capture time preserved"
        );
        if let Some(r) = &a.screenshot {
            assert!(reopened.assets().contains(r));
        }
    }
    // Only referenced images are in the project.
    let names = zip_names(&path);
    let assets_in_zip = names.iter().filter(|n| n.starts_with("assets/")).count();
    let referenced: std::collections::HashSet<_> = expected
        .iter()
        .filter_map(|s| s.screenshot.clone())
        .collect();
    assert_eq!(assets_in_zip, referenced.len());
    assert!(
        !names.iter().any(|n| n.ends_with(".html")),
        "no HTML in a project"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = std::fs::metadata(reopened.workspace_dir())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(m & 0o777, 0o700);
    }
    reopened.close();
}

/// A12 + A03 + A19: the exported guide has the report, numbered steps with
/// the edits, only the images still referenced, escaped text.
#[test]
fn a12_export_contains_only_what_is_referenced() {
    let scratch = Scratch::new("a12");
    let mut doc = merged_guide(&scratch);
    let ids: Vec<_> = doc.steps().iter().map(|s| s.id.unwrap()).collect();
    let detached = doc.step(ids[2]).unwrap().screenshot.clone().unwrap();
    doc.detach_screenshot(ids[2]).unwrap();
    doc.set_title(
        ids[0],
        Some("<script>alert(1)</script> & \"quotes\" 'x'".into()),
    )
    .unwrap();
    doc.set_notes(ids[0], "<img src=x onerror=alert(1)>\nline 2".into())
        .unwrap();
    doc.set_guide_info("Guide <b>bold</b>".into(), String::new())
        .unwrap();
    doc.delete_step(ids[1]).unwrap();

    let zip = scratch.path("guide.zip");
    let snap = doc.snapshot();
    export::export_guide(
        &snap,
        &zip,
        &ssr_core::export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap();

    let names = zip_names(&zip);
    assert!(names.contains(&"report.html".into()));
    assert!(names.contains(&"steps.json".into()));
    assert!(!names.contains(&detached), "orphan image excluded");
    let steps: Vec<Step> = serde_json::from_slice(&zip_member(&zip, "steps.json")).unwrap();
    assert_eq!(steps.len(), 3);
    for (i, s) in steps.iter().enumerate() {
        assert_eq!(s.index, i + 1);
        if let Some(r) = &s.screenshot {
            assert!(names.contains(r), "every reference is in the archive");
        }
    }
    let html = String::from_utf8(zip_member(&zip, "report.html")).unwrap();
    assert!(!html.contains("<script>alert"), "title escaped");
    assert!(!html.contains("<img src=x"), "notes escaped");
    assert!(!html.contains("<b>bold"), "guide title escaped");
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("&#39;x&#39;"));
    assert!(html.contains("line 2"));
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "offline"
    );
    // Every <img src> of the report is in the archive.
    for part in html.split("<img src=\"").skip(1) {
        let src = &part[..part.find('"').unwrap()];
        assert!(
            names.contains(&src.to_string()),
            "{src} missing from the ZIP"
        );
    }
    // A22: a merged guide does not claim a global elapsed time.
    assert!(!html.contains("⏱"));
    // A legacy reader (v0.2.0 fields only) still parses the export.
    let raw: Vec<serde_json::Value> =
        serde_json::from_slice(&zip_member(&zip, "steps.json")).unwrap();
    for v in raw {
        for key in [
            "index",
            "timestamp_ms",
            "elapsed_ms",
            "action",
            "description",
        ] {
            assert!(v.get(key).is_some(), "{key}");
        }
    }
    doc.close();
}

/// An exported guide can itself be reopened as a recording, edits included.
#[test]
fn exported_guide_reimports_with_its_edits() {
    let scratch = Scratch::new("reimport");
    let mut doc = merged_guide(&scratch);
    let id = doc.steps()[0].id.unwrap();
    doc.set_title(id, Some("Custom".into())).unwrap();
    let zip = scratch.path("guide.zip");
    export::export_guide(
        &doc.snapshot(),
        &zip,
        &export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap();
    let rec = import_recording(&zip, doc.assets(), &ImportLimits::default()).unwrap();
    assert_eq!(rec.steps[0].step.title_override.as_deref(), Some("Custom"));
    assert!(rec.steps.iter().all(|s| s.image_warning.is_none()));
    doc.close();
}

/// A17: an empty guide exports without trouble (and the replay script
/// guards against zero steps).
#[test]
fn a17_empty_guide_exports() {
    let scratch = Scratch::new("a17");
    let doc = new_doc(&scratch);
    let zip = scratch.path("empty.zip");
    export::export_guide(
        &doc.snapshot(),
        &zip,
        &ssr_core::export::ExportOptions::default(),
        &Progress::new(),
        Lang::Fr,
    )
    .unwrap();
    let html = String::from_utf8(zip_member(&zip, "report.html")).unwrap();
    assert!(html.contains("n === 0"));
    let steps: Vec<Step> = serde_json::from_slice(&zip_member(&zip, "steps.json")).unwrap();
    assert!(steps.is_empty());
    doc.close();
}

/// An empty guide exported in Spanish carries `lang="es"` and Spanish UI text.
#[test]
fn export_in_spanish() {
    let scratch = Scratch::new("export_es");
    let doc = new_doc(&scratch);
    let zip = scratch.path("es.zip");
    export::export_guide(
        &doc.snapshot(),
        &zip,
        &ssr_core::export::ExportOptions::default(),
        &Progress::new(),
        Lang::Es,
    )
    .unwrap();
    let html = String::from_utf8(zip_member(&zip, "report.html")).unwrap();
    assert!(html.contains("<html lang=\"es\">"));
    assert!(html.contains("Modo de reproducción"));
    assert!(html.contains("Siguiente"));
    assert!(!html.contains("Mode relecture"));
    doc.close();
}

/// A15: exporting to a place that cannot be written fails cleanly, and an
/// earlier export at the same path is left intact.
#[test]
fn a15_failed_export_keeps_previous_file() {
    let scratch = Scratch::new("a15");
    let doc = merged_guide(&scratch);
    let bad = scratch.path("no/such/dir/guide.zip");
    assert!(export::export_guide(
        &doc.snapshot(),
        &bad,
        &ssr_core::export::ExportOptions::default(),
        &Progress::new(),
        Lang::En
    )
    .is_err());

    // A previous good export, then a failing one (an image vanished).
    let zip = scratch.path("guide.zip");
    export::export_guide(
        &doc.snapshot(),
        &zip,
        &export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap();
    let before = sha(&zip);
    let snap = doc.snapshot();
    let victim = snap
        .steps
        .iter()
        .find_map(|s| s.screenshot.clone())
        .unwrap();
    std::fs::remove_file(snap.assets.path_of(&victim).unwrap()).unwrap();
    let err = export::export_guide(
        &snap,
        &zip,
        &ssr_core::export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap_err();
    assert!(matches!(err, ssr_core::project::SaveError::MissingAsset(_)));
    assert_eq!(sha(&zip), before, "previous export intact");
    let leftovers: Vec<_> = std::fs::read_dir(&scratch.0)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "no temporary file left behind");
    doc.close();
}

/// A save over an existing project replaces it only once complete.
#[test]
fn failed_save_keeps_previous_project() {
    let scratch = Scratch::new("atomic-save");
    let mut doc = merged_guide(&scratch);
    let path = scratch.path("guide.ssrproj");
    doc.save_project(&path).unwrap();
    let before = sha(&path);
    let victim = doc
        .steps()
        .iter()
        .find_map(|s| s.screenshot.clone())
        .unwrap();
    std::fs::remove_file(doc.assets().path_of(&victim).unwrap()).unwrap();
    let id = doc.steps()[0].id.unwrap();
    doc.set_notes(id, "changed".into()).unwrap();
    assert!(doc.save_project(&path).is_err());
    assert_eq!(sha(&path), before);
    assert!(doc.is_dirty());
    doc.close();
}

/// US-11: a project from a newer format is refused and left untouched.
#[test]
fn future_schema_is_refused() {
    let scratch = Scratch::new("future");
    let path = scratch.path("future.ssrproj");
    write_zip(
        &path,
        &[
            (
                "project.json",
                br#"{"schema_version": 2, "title": "x", "created_at": "", "modified_at": ""}"#,
            ),
            ("steps.json", b"[]"),
        ],
    );
    let before = sha(&path);
    let err = EditorDocument::open_project(&path, workspace(&scratch), &ImportLimits::default())
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(err.0, ImportError::UnsupportedVersion(2)),
        "{:?}",
        err.0
    );
    assert!(err.0.message(Lang::En).contains("newer version"));
    err.1.discard();
    assert_eq!(sha(&path), before);
}

/// A project image whose bytes do not match its name is not trusted.
#[test]
fn tampered_project_image_is_dropped_with_a_warning() {
    let scratch = Scratch::new("tamper");
    let mut doc = merged_guide(&scratch);
    let path = scratch.path("guide.ssrproj");
    doc.save_project(&path).unwrap();
    doc.close();
    // Rewrite the project with one image swapped for other bytes.
    let names = zip_names(&path);
    let target = names
        .iter()
        .find(|n| n.starts_with("assets/"))
        .unwrap()
        .clone();
    let other = webp(12, 12, [0, 0, 0]);
    let members: Vec<(String, Vec<u8>)> = names
        .iter()
        .map(|n| {
            let data = if *n == target {
                other.clone()
            } else {
                zip_member(&path, n)
            };
            (n.clone(), data)
        })
        .collect();
    let refs: Vec<(&str, &[u8])> = members
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    let tampered = scratch.path("tampered.ssrproj");
    write_zip(&tampered, &refs);
    let (doc, warnings) =
        EditorDocument::open_project(&tampered, workspace(&scratch), &ImportLimits::default())
            .map_err(|(e, _)| e)
            .unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(doc.is_dirty());
    assert!(!doc
        .steps()
        .iter()
        .any(|s| s.screenshot.as_deref() == Some(target.as_str())));
    doc.close();
}

/// The legacy session export still works and is atomic too.
#[test]
fn legacy_session_export_still_works() {
    let scratch = Scratch::new("legacy-export");
    let dir = scratch.path("session");
    let mut session = ssr_core::Session::new(&dir, Lang::En).unwrap();
    session.record_click(ssr_core::Button::Left, None, Some((1, 2)), None, None);
    session.stop();
    let zip = scratch.path("s.zip");
    export::export_zip(&session, &zip, &Progress::new(), Lang::En).unwrap();
    let html = String::from_utf8(zip_member(&zip, "report.html")).unwrap();
    assert!(
        html.contains("⏱"),
        "a single session keeps its elapsed time"
    );
}

/// Every image link of a Markdown export, decoded back to a relative path.
fn markdown_images(md: &str) -> Vec<String> {
    md.lines()
        .filter_map(|l| l.strip_prefix("!["))
        .filter_map(|l| l.split_once("](").map(|(_, rest)| rest))
        .map(|rest| rest.trim_end_matches(')').replace("%20", " "))
        .collect()
}

/// Markdown export: one `.md` plus a `<name>_files/` folder holding exactly
/// the images it links to.
#[test]
fn markdown_export_links_to_its_images() {
    let scratch = Scratch::new("md");
    let doc = merged_guide(&scratch);
    let md_path = scratch.path("My guide.md");
    export::export_guide_as(
        &doc.snapshot(),
        &md_path,
        export::ExportFormat::Markdown,
        &export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap();
    let md = std::fs::read_to_string(&md_path).unwrap();
    assert!(md.starts_with("# "));
    assert!(md.contains("\n## 1. "));
    let links = markdown_images(&md);
    let with_image = doc
        .steps()
        .iter()
        .filter(|s| s.screenshot.is_some())
        .count();
    assert_eq!(links.len(), with_image);
    for link in &links {
        assert!(link.starts_with("My guide_files/"), "{link}");
        assert!(scratch.path(link).is_file(), "{link} missing");
    }
    let mut on_disk: Vec<_> = std::fs::read_dir(scratch.path("My guide_files"))
        .unwrap()
        .flatten()
        .map(|e| format!("My guide_files/{}", e.file_name().to_string_lossy()))
        .collect();
    on_disk.sort();
    let mut linked = links.clone();
    linked.sort();
    linked.dedup();
    assert_eq!(on_disk, linked);
    doc.close();
}

/// The ZIP export carries the same Markdown, its links pointing at members.
#[test]
fn zip_export_carries_markdown() {
    let scratch = Scratch::new("zip_md");
    let doc = merged_guide(&scratch);
    let zip = scratch.path("guide.zip");
    export::export_guide(
        &doc.snapshot(),
        &zip,
        &export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap();
    let names = zip_names(&zip);
    let md = String::from_utf8(zip_member(&zip, "guide.md")).unwrap();
    let links = markdown_images(&md);
    assert!(!links.is_empty());
    for link in links {
        assert!(names.contains(&link), "{link} not in the archive");
    }
    doc.close();
}

/// PDF export: a complete file with one page per screen of content, written
/// atomically like the other formats.
#[test]
fn pdf_export_writes_a_pdf() {
    let scratch = Scratch::new("pdf");
    let doc = merged_guide(&scratch);
    let pdf = scratch.path("guide.pdf");
    export::export_guide_as(
        &doc.snapshot(),
        &pdf,
        export::ExportFormat::Pdf,
        &export::ExportOptions::default(),
        &Progress::new(),
        Lang::Fr,
    )
    .unwrap();
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.trim_ascii_end().ends_with(b"%%EOF"));

    // A missing image fails the export and leaves no partial file behind.
    let snap = doc.snapshot();
    let victim = snap
        .steps
        .iter()
        .find_map(|s| s.screenshot.clone())
        .unwrap();
    std::fs::remove_file(snap.assets.path_of(&victim).unwrap()).unwrap();
    let other = scratch.path("other.pdf");
    let err = export::export_guide_as(
        &snap,
        &other,
        export::ExportFormat::Pdf,
        &export::ExportOptions::default(),
        &Progress::new(),
        Lang::En,
    )
    .unwrap_err();
    assert!(matches!(err, ssr_core::project::SaveError::MissingAsset(_)));
    assert!(!other.exists());
    doc.close();
}

/// Exports the guide to a file next to the others and returns its path.
fn export_as(
    scratch: &Scratch,
    doc: &EditorDocument,
    name: &str,
    format: export::ExportFormat,
    options: &export::ExportOptions,
) -> PathBuf {
    let path = scratch.path(name);
    export::export_guide_as(
        &doc.snapshot(),
        &path,
        format,
        options,
        &Progress::new(),
        Lang::En,
    )
    .unwrap();
    path
}

fn member_text(zip: &Path, name: &str) -> String {
    String::from_utf8(zip_member(zip, name)).unwrap()
}

/// Word and PowerPoint: every step is there, its picture in a format Office
/// reads, and every relationship leads to a file of the package.
#[test]
fn office_exports_are_complete_packages() {
    use export::ExportFormat::{PowerPoint, Word};
    let scratch = Scratch::new("office");
    let mut doc = merged_guide(&scratch);
    let id = doc.steps()[0].id.unwrap();
    doc.set_title(id, Some("Open <Settings> & wait".into()))
        .unwrap();
    doc.set_notes(id, "First line\nsecond \u{1b}line\n\nLast".into())
        .unwrap();
    let options = export::ExportOptions::default();
    let steps = doc.steps().len();
    for (format, media) in [(Word, "word/media/"), (PowerPoint, "ppt/media/")] {
        let name = format!("guide.{}", format.ext());
        let file = export_as(&scratch, &doc, &name, format, &options);
        let names = zip_names(&file);
        let mut pictures = 0;
        for n in names.iter().filter(|n| n.starts_with(media)) {
            let bytes = zip_member(&file, n);
            assert!(bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0xFF, 0xD8]));
            pictures += 1;
        }
        assert!(pictures > 0);
        for rels in names.iter().filter(|n| n.ends_with(".rels")) {
            // `ppt/slides/_rels/slide1.xml.rels` is relative to `ppt/slides`.
            let base = rels.split("_rels/").next().unwrap().trim_end_matches('/');
            for target in member_text(&file, rels).split("Target=\"").skip(1) {
                let mut path: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
                for part in target.split('"').next().unwrap().split('/') {
                    if part == ".." {
                        path.pop();
                    } else {
                        path.push(part);
                    }
                }
                let path = path.join("/");
                assert!(names.contains(&path), "{rels} leads to {path}");
            }
        }
    }

    let word = member_text(&scratch.path("guide.docx"), "word/document.xml");
    assert!(word.contains("1. Open &lt;Settings&gt; &amp; wait"));
    assert!(word.contains(">second line<"));
    assert_eq!(word.matches("w:val=\"Heading1\"").count(), steps);

    let deck = scratch.path("guide.pptx");
    let slides = zip_names(&deck)
        .iter()
        .filter(|n| n.starts_with("ppt/slides/slide"))
        .count();
    assert_eq!(slides, steps + 1, "a title, then a slide for each step");
    let notes = member_text(&deck, "ppt/notesSlides/notesSlide2.xml");
    assert!(notes.contains("1. Open &lt;Settings&gt; &amp; wait"));
    assert!(notes.contains(">First line<") && notes.contains(">Last<"));
    // PowerPoint opens it with the notes under the slide.
    let view = member_text(&deck, "ppt/viewProps.xml");
    assert!(view.contains("<p:restoredTop sz=\"70000\"/>"));
    doc.close();
}

/// The place and the size of the shapes of a slide, in the order of the file:
/// `[x, y, width, height]` in EMU. (The first frame of a slide is the one of
/// its tree of shapes, which is empty.)
fn frames(slide: &str) -> Vec<[u64; 4]> {
    let number = |text: &str, name: &str| -> u64 {
        let from = text.find(&format!("{name}=\"")).unwrap() + name.len() + 2;
        text[from..].split('"').next().unwrap().parse().unwrap()
    };
    slide
        .split("<a:off ")
        .skip(2)
        .map(|shape| {
            let size = &shape[shape.find("<a:ext ").unwrap()..];
            [
                number(shape, "x"),
                number(shape, "y"),
                number(size, "cx"),
                number(size, "cy"),
            ]
        })
        .collect()
}

/// PowerPoint: the words of a step in the notes (as before), on the slide
/// under its screenshot, or both. On the slide, the screenshot leaves them
/// room, and a long text gets smaller letters instead of leaving the slide.
#[test]
fn powerpoint_puts_the_words_where_asked() {
    use export::SlideText::{Both, Notes, Slide};
    const SLIDE: [u64; 2] = [12_192_000, 6_858_000];
    let scratch = Scratch::new("slide-text");
    let mut doc = merged_guide(&scratch);
    doc.set_guide_info("Network setup".into(), "Read this first.".into())
        .unwrap();
    let step = doc
        .steps()
        .iter()
        .position(|s| s.screenshot.is_some())
        .unwrap();
    let id = doc.steps()[step].id.unwrap();
    doc.set_title(id, Some("Open <Settings>".into())).unwrap();
    doc.set_notes(id, "Use the gear icon.\n\nTop right.".into())
        .unwrap();
    let deck = |doc: &EditorDocument, slide_text| {
        let options = export::ExportOptions {
            slide_text,
            ..Default::default()
        };
        export_as(
            &scratch,
            doc,
            "words.pptx",
            export::ExportFormat::PowerPoint,
            &options,
        )
    };
    let (slide_n, notes_n) = (
        format!("ppt/slides/slide{}.xml", step + 2),
        format!("ppt/notesSlides/notesSlide{}.xml", step + 2),
    );

    let mut pictures = Vec::new();
    for place in [Notes, Slide, Both] {
        let (on_slide, in_notes) = (place != Notes, place != Slide);
        let file = deck(&doc, place);
        let slide = member_text(&file, &slide_n);
        let notes = member_text(&file, &notes_n);
        for words in [
            ">Use the gear icon.<",
            ">Top right.<",
            "Open &lt;Settings&gt;<",
        ] {
            assert_eq!(notes.contains(words), in_notes, "{place:?}: {words}");
        }
        for words in [">Use the gear icon.<", ">Top right.<"] {
            assert_eq!(slide.contains(words), on_slide, "{place:?}: {words}");
        }
        assert_eq!(slide.contains("name=\"Instructions\""), on_slide);
        // The title of the outline is there in every case, hidden by the picture.
        assert!(slide.contains("name=\"Title\" hidden=\"1\""));
        // The introduction of the guide follows, on the first slide.
        let first = member_text(&file, "ppt/slides/slide1.xml");
        let first_notes = member_text(&file, "ppt/notesSlides/notesSlide1.xml");
        assert_eq!(first.contains(">Read this first.<"), on_slide);
        assert_eq!(first_notes.contains(">Read this first.<"), in_notes);
        // The notes open under the slide when they have something to say.
        let view = member_text(&file, "ppt/viewProps.xml");
        assert_eq!(view.contains("<p:restoredTop sz=\"70000\"/>"), in_notes);

        // The hidden title, the picture over it, then the words.
        let shapes = frames(&slide);
        assert_eq!(shapes.len(), 2 + usize::from(on_slide));
        let picture = shapes[1];
        assert_eq!(shapes[0], picture, "the hidden title is under the picture");
        if on_slide {
            let words = shapes[2];
            assert!(
                words[1] >= picture[1] + picture[3],
                "the words are under the picture"
            );
            assert!(words[0] + words[2] <= SLIDE[0] && words[1] + words[3] <= SLIDE[1]);
        }
        pictures.push(picture);
    }
    assert!(
        pictures[1][3] < pictures[0][3],
        "the picture leaves room to the words"
    );
    assert_eq!(pictures[1], pictures[2]);

    // A page of instructions: smaller letters, and the picture keeps most of the slide.
    let long = "Then read all of this before you go on, word after word. ".repeat(40);
    doc.set_notes(id, long).unwrap();
    let slide = member_text(&deck(&doc, Slide), &slide_n);
    let shapes = frames(&slide);
    assert!(slide.contains("sz=\"1000\"") && !slide.contains("sz=\"1800\""));
    assert!(shapes[2][1] + shapes[2][3] <= SLIDE[1]);
    assert!(
        shapes[1][3] * 2 > SLIDE[1],
        "the picture keeps most of the slide"
    );

    // A step without a picture: its title is the slide, the rest under it.
    let typed = doc
        .steps()
        .iter()
        .position(|s| s.screenshot.is_none())
        .unwrap();
    let id = doc.steps()[typed].id.unwrap();
    doc.set_notes(id, "Without a typo.".into()).unwrap();
    let slide = member_text(
        &deck(&doc, Slide),
        &format!("ppt/slides/slide{}.xml", typed + 2),
    );
    assert!(slide.contains(">Without a typo.<") && !slide.contains("hidden=\"1\""));
    // The title, then the words under it, with the same margin over and under.
    let shapes = frames(&slide);
    assert_eq!(shapes.len(), 2);
    assert!(shapes[1][1] >= shapes[0][1] + shapes[0][3]);
    assert!(shapes[0][1].abs_diff(SLIDE[1] - shapes[1][1] - shapes[1][3]) <= 1);
    assert_eq!(shapes[0][0], shapes[1][0]);
    // Without words on the slide, the title stays where the layout puts it.
    let slide = member_text(
        &deck(&doc, Notes),
        &format!("ppt/slides/slide{}.xml", typed + 2),
    );
    assert!(frames(&slide).is_empty());
    doc.close();
}

/// Preferences written before an option existed still load, with its default.
#[test]
fn options_of_an_earlier_version_still_load() {
    let old = r#"{"images":"jpeg","app_name":false,"window_size":true,"descriptions":true,"summary":false,"footer":true}"#;
    let options: export::ExportOptions = serde_json::from_str(old).unwrap();
    assert_eq!(options.images, export::ImageFormat::Jpeg);
    assert!(!options.app_name && !options.summary);
    assert_eq!(options.slide_text, export::SlideText::Notes);
    let json = serde_json::to_string(&export::ExportOptions {
        slide_text: export::SlideText::Both,
        ..options
    })
    .unwrap();
    assert!(json.contains(r#""slide_text":"both""#), "{json}");
}

/// The images of a ZIP and of a Markdown export, in the format asked for.
#[test]
fn images_are_exported_in_the_format_asked_for() {
    let scratch = Scratch::new("images");
    let doc = merged_guide(&scratch);
    for (images, ext, magic) in [
        (export::ImageFormat::Png, ".png", &b"\x89PNG"[..]),
        (export::ImageFormat::Jpeg, ".jpg", &[0xFF, 0xD8, 0xFF][..]),
    ] {
        let options = export::ExportOptions {
            images,
            ..Default::default()
        };
        let zip = export_as(&scratch, &doc, "g.zip", export::ExportFormat::Zip, &options);
        let names = zip_names(&zip);
        let html = member_text(&zip, "report.html");
        let assets: Vec<_> = names.iter().filter(|n| n.starts_with("assets/")).collect();
        assert!(!assets.is_empty());
        for a in assets {
            assert!(a.ends_with(ext), "{a}");
            assert!(zip_member(&zip, a).starts_with(magic));
            assert!(html.contains(a.as_str()), "{a} not shown");
        }
        // What was exported opens again.
        let again = import_recording(&zip, doc.assets(), &ImportLimits::default()).unwrap();
        assert_eq!(again.steps.len(), doc.steps().len());

        let md = export_as(
            &scratch,
            &doc,
            "g.md",
            export::ExportFormat::Markdown,
            &options,
        );
        for link in markdown_images(&std::fs::read_to_string(md).unwrap()) {
            assert!(std::fs::read(scratch.path(&link))
                .unwrap()
                .starts_with(magic));
        }
        std::fs::remove_dir_all(scratch.path("g_files")).unwrap();
    }
    doc.close();
}

/// What the options leave out is nowhere in what people read, in any format.
/// Titles written by hand stay.
#[test]
fn the_options_leave_things_out() {
    let scratch = Scratch::new("options");
    let mut doc = merged_guide(&scratch);
    let id = doc.steps()[0].id.unwrap();
    doc.set_title(id, Some("Written by hand".into())).unwrap();
    let nothing = export::ExportOptions {
        images: export::ImageFormat::Original,
        app_name: false,
        window_size: false,
        descriptions: false,
        summary: false,
        footer: false,
        slide_text: export::SlideText::Notes,
    };
    let all = export::ExportOptions::default();
    let texts = |options: &export::ExportOptions| -> Vec<String> {
        let zip = export_as(&scratch, &doc, "o.zip", export::ExportFormat::Zip, options);
        let word = export_as(
            &scratch,
            &doc,
            "o.docx",
            export::ExportFormat::Word,
            options,
        );
        let deck = export_as(
            &scratch,
            &doc,
            "o.pptx",
            export::ExportFormat::PowerPoint,
            options,
        );
        let mut slides = String::new();
        for n in zip_names(&deck).iter().filter(|n| n.contains("lides/")) {
            slides.push_str(&member_text(&deck, n));
        }
        vec![
            member_text(&zip, "report.html"),
            member_text(&zip, "guide.md"),
            member_text(&word, "word/document.xml"),
            slides,
        ]
    };
    for (shown, hidden) in texts(&all).iter().zip(texts(&nothing)) {
        for word in ["PID", "click on", "guide created on"] {
            assert!(shown.contains(word), "{word}");
            assert!(!hidden.contains(word), "{word} still in {hidden}");
        }
        assert!(hidden.contains("Written by hand"));
    }
    let footer = "word/footer1.xml".to_string();
    assert!(!zip_names(&scratch.path("o.docx")).contains(&footer));
    // The application alone, or the size alone.
    let options = export::ExportOptions {
        app_name: false,
        ..all
    };
    let html = texts(&options).remove(0);
    assert!(!html.contains("PID") && html.contains("×"));
    doc.close();
}
