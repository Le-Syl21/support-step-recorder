//! PowerPoint rendering of a guide: a slide for each step, its screenshot as
//! large as it fits, and the words in the speaker notes: the slides are
//! shown, the presenter reads the steps. Or the words on the slide, under the
//! screenshot, for a file that is handed out and read alone; or both
//! ([`SlideText`]).
//!
//! Each slide has the step's title as its title, hidden: PowerPoint's outline,
//! its navigation and screen readers have it, the audience sees the picture.

use std::io::{self, Seek, Write};

use crate::export::{GuideView, SlideText};
use crate::i18n::Lang;
use crate::office::{locale, xml, Package, Pictures, ReadAsset, EMU_PER_CM};

/// A 16:9 slide, 33.867 × 19.05 cm.
const SLIDE_W: u64 = 12_192_000;
const SLIDE_H: u64 = 6_858_000;
/// Around a screenshot.
const MARGIN: u64 = EMU_PER_CM / 2;
/// Beside a title, and beside the words that go with it.
const SIDE: u64 = 1_000_000;
/// The title of a slide without a picture, over its words: two lines of it.
const TITLE_H: u64 = 1_200_000;
/// A typographic point.
const POINT: u64 = 12_700;
/// The words under a screenshot leave it most of the slide: at most this part
/// of the height, in hundredths.
const WORDS_SHARE: u64 = 38;
/// The sizes tried for these words, in points, from the most readable.
const WORDS_SIZES: [u32; 6] = [18, 16, 14, 12, 11, 10];

const NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
/// What every tree of shapes starts with.
const GROUP: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";
const COLOR_MAP: &str = "bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"";
const SAME_COLORS: &str = "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>";

/// A slide and what the presenter reads with it.
struct Slide {
    /// 1: title slide, 2: title only.
    layout: u8,
    shapes: String,
    /// The picture, by its number from 1.
    picture: Option<usize>,
    notes: Vec<String>,
}

/// Write the guide as a PowerPoint presentation.
pub fn write_guide_pptx<O: Write + Seek>(
    view: &GuideView<'_>,
    lang: Lang,
    read_asset: &dyn Fn(&str) -> io::Result<Vec<u8>>,
    out: O,
) -> io::Result<O> {
    let read_asset: ReadAsset<'_> = read_asset;
    let pictures = Pictures::new(view, read_asset)?;
    let slides = slides(view, &pictures, lang);

    let mut package = Package::new(out);
    presentation(&mut package, slides.len(), view.options.slide_text)?;
    master(&mut package)?;
    for (i, slide) in slides.iter().enumerate() {
        let n = i + 1;
        let part = format!("ppt/slides/slide{n}.xml");
        package.part(
            &part,
            "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
            &format!(
                "<p:sld {NS}><p:cSld><p:spTree>{GROUP}{}</p:spTree></p:cSld>{SAME_COLORS}</p:sld>",
                slide.shapes
            ),
        )?;
        let mut rels = vec![
            (
                "rId1".to_owned(),
                "slideLayout",
                format!("../slideLayouts/slideLayout{}.xml", slide.layout),
            ),
            (
                "rId2".to_owned(),
                "notesSlide",
                format!("../notesSlides/notesSlide{n}.xml"),
            ),
        ];
        if let Some(number) = slide.picture {
            let file = &pictures.list[number - 1].file;
            rels.push(("rId3".to_owned(), "image", format!("../media/{file}")));
        }
        package.rels(&part, &rels)?;

        let part = format!("ppt/notesSlides/notesSlide{n}.xml");
        package.part(
            &part,
            "application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml",
            &notes_slide(&slide.notes, lang),
        )?;
        package.rels(
            &part,
            &[
                (
                    "rId1".to_owned(),
                    "notesMaster",
                    "../notesMasters/notesMaster1.xml".to_owned(),
                ),
                (
                    "rId2".to_owned(),
                    "slide",
                    format!("../slides/slide{n}.xml"),
                ),
            ],
        )?;
    }
    package.pictures("ppt/media", &pictures, read_asset)?;
    package.finish(view, "ppt/presentation.xml")
}

fn slides(view: &GuideView<'_>, pictures: &Pictures, lang: Lang) -> Vec<Slide> {
    let place = view.options.slide_text;
    let in_notes = |words: Vec<String>| {
        if place.in_notes() {
            words
        } else {
            Vec::new()
        }
    };
    let mut slides = Vec::with_capacity(view.steps.len() + 1);
    let mut shapes = placeholder(
        2,
        "Title",
        "type=\"ctrTitle\"",
        Place::Layout,
        view.title,
        lang,
    );
    if let Some(summary) = view.summary(lang) {
        shapes.push_str(&placeholder(
            3,
            "Subtitle",
            "type=\"subTitle\" idx=\"1\"",
            Place::Layout,
            &summary,
            lang,
        ));
    }
    let introduction = lines(view.description);
    if place.on_slide() && !introduction.is_empty() {
        // Under the subtitle of the layout, and aligned with it.
        let top = 4_900_000;
        let words: Vec<Words> = introduction.iter().map(|l| Words::Text(l)).collect();
        let room = [SIDE, top, SLIDE_W - 2 * SIDE, SLIDE_H - MARGIN - top];
        shapes.push_str(&words_box(4, room, &words, lang));
    }
    slides.push(Slide {
        layout: 1,
        shapes,
        picture: None,
        notes: in_notes(introduction),
    });
    let alt = lang.pick(
        "Capture de l'étape",
        "Screenshot of step",
        "Captura del paso",
    );
    for step in view.steps {
        let heading = view.step_heading(step, lang);
        let picture = pictures.of(step);
        let mut shapes = String::new();
        let ctx = view.step_context(step);
        let typed = lines(&step.notes);
        // On the slide: the title when the layout does not show it already
        // (it does without a picture), the window, then the instructions.
        let mut words = Vec::new();
        if place.on_slide() {
            if picture.is_some() {
                words.push(Words::Heading(&heading));
            }
            if !ctx.is_empty() {
                words.push(Words::Context(&ctx));
            }
            if !typed.is_empty() && !words.is_empty() {
                words.push(Words::Text(""));
            }
            words.extend(typed.iter().map(|l| Words::Text(l)));
        }
        let width = SLIDE_W - 2 * MARGIN;
        match picture {
            Some((_, p)) => {
                // The words take what they need under the picture, which gets
                // the rest; the two are centred together.
                let (body, height) = words_fit(&words, width, SLIDE_H * WORDS_SHARE / 100);
                let under = if words.is_empty() { 0 } else { height + MARGIN };
                let (cx, cy) = p.fit(width, SLIDE_H - 2 * MARGIN - under);
                let (x, y) = ((SLIDE_W - cx) / 2, (SLIDE_H - cy - under) / 2);
                // The title is hidden, and under the picture for a program
                // that shows it all the same (LibreOffice).
                shapes.push_str(&placeholder(
                    2,
                    "Title",
                    "type=\"title\"",
                    Place::Behind([x, y, cx, cy]),
                    &heading,
                    lang,
                ));
                shapes.push_str(&format!(
                    "<p:pic><p:nvPicPr><p:cNvPr id=\"3\" name=\"{}\" descr=\"{}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId3\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                    p.file,
                    xml(&format!("{alt} {}", step.index)),
                ));
                if !words.is_empty() {
                    let place = [MARGIN, y + cy + MARGIN, width, height];
                    shapes.push_str(&words_shape(4, place, &words, body, lang));
                }
            }
            // Without a picture, the title is what the slide shows, where
            // the layout puts it: in the middle.
            None if words.is_empty() => shapes.push_str(&placeholder(
                2,
                "Title",
                "type=\"title\"",
                Place::Layout,
                &heading,
                lang,
            )),
            // With words, the title is over them and the two are centred
            // together, so that a long text has the height of the slide.
            None => {
                let width = SLIDE_W - 2 * SIDE;
                let most = SLIDE_H - 3 * MARGIN - TITLE_H;
                let (body, height) = words_fit(&words, width, most);
                let top = (SLIDE_H - TITLE_H - MARGIN - height) / 2;
                shapes.push_str(&placeholder(
                    2,
                    "Title",
                    "type=\"title\"",
                    Place::Over([SIDE, top, width, TITLE_H]),
                    &heading,
                    lang,
                ));
                let place = [SIDE, top + TITLE_H + MARGIN, width, height];
                shapes.push_str(&words_shape(4, place, &words, body, lang));
            }
        }
        let mut notes = vec![heading.clone()];
        if !ctx.is_empty() {
            notes.push(ctx.clone());
        }
        if !typed.is_empty() {
            notes.push(String::new());
            notes.extend(typed.iter().cloned());
        }
        slides.push(Slide {
            layout: 2,
            shapes,
            picture: picture.map(|(number, _)| number),
            notes: in_notes(notes),
        });
    }
    slides
}

fn lines(text: &str) -> Vec<String> {
    text.trim_end().lines().map(str::to_owned).collect()
}

/// A line of the words of a step on its slide.
#[derive(Clone, Copy)]
enum Words<'a> {
    /// The title of the step, in bold.
    Heading(&'a str),
    /// The window it happened in, smaller and paler.
    Context(&'a str),
    /// A line of the instructions; empty for a blank line.
    Text(&'a str),
}

impl Words<'_> {
    fn text(&self) -> &str {
        match self {
            Words::Heading(t) | Words::Context(t) | Words::Text(t) => t,
        }
    }

    /// Its size in points, when the instructions are set in `body`.
    fn size(&self, body: u32) -> u32 {
        match self {
            Words::Heading(_) => body + 2,
            Words::Context(_) => (body - 2).max(9),
            Words::Text(_) => body,
        }
    }

    /// The height it takes in a box `width` wide, in EMU. Nothing measures
    /// the letters here: the count is generous (a letter of Calibri is about
    /// half as wide as it is high, a bold one a little more), so that the text
    /// does not come out of its box.
    fn height(&self, body: u32, width: u64) -> u64 {
        let size = u64::from(self.size(body));
        let letter = match self {
            Words::Heading(_) => size * POINT * 58 / 100,
            _ => size * POINT * 53 / 100,
        };
        let per_line = (width / letter).max(1);
        let letters = self.text().chars().count() as u64;
        let rows = letters.div_ceil(per_line).max(1);
        rows * size * POINT * 12 / 10
    }
}

/// The size in points at which `words` fit in a box `width` wide and at most
/// `most` high, and the height they take: the largest of [`WORDS_SIZES`] that
/// fits, the smallest when none does.
fn words_fit(words: &[Words], width: u64, most: u64) -> (u32, u64) {
    let height = |body: u32| -> u64 { words.iter().map(|w| w.height(body, width)).sum() };
    let smallest = WORDS_SIZES[WORDS_SIZES.len() - 1];
    WORDS_SIZES
        .into_iter()
        .map(|body| (body, height(body)))
        .find(|(_, h)| *h <= most)
        .unwrap_or((smallest, height(smallest).min(most)))
}

/// The words of a step in a text box at `[x, y]`, `w` wide and at most `h`
/// high.
fn words_box(id: u32, [x, y, w, h]: [u64; 4], words: &[Words], lang: Lang) -> String {
    let (body, height) = words_fit(words, w, h);
    words_shape(id, [x, y, w, height], words, body, lang)
}

/// The text box itself, its instructions set in `body` points. Words that do
/// not fit even in small type are left to PowerPoint, which shrinks them to
/// the box.
fn words_shape(id: u32, [x, y, w, h]: [u64; 4], words: &[Words], body: u32, lang: Lang) -> String {
    let locale = locale(lang);
    let paragraphs: String = words
        .iter()
        .map(|line| {
            let size = line.size(body) * 100;
            let (bold, color) = match line {
                Words::Heading(_) => (" b=\"1\"", "tx1"),
                Words::Context(_) => ("", "tx2"),
                Words::Text(_) => ("", "tx1"),
            };
            if line.text().trim().is_empty() {
                return format!("<a:p><a:endParaRPr lang=\"{locale}\" sz=\"{size}\"/></a:p>");
            }
            format!(
                "<a:p><a:r><a:rPr lang=\"{locale}\" sz=\"{size}\"{bold}><a:solidFill><a:schemeClr val=\"{color}\"/></a:solidFill></a:rPr><a:t>{}</a:t></a:r></a:p>",
                xml(line.text().trim_end())
            )
        })
        .collect();
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Instructions\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\" anchor=\"t\"><a:normAutofit/></a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"
    )
}

/// Where a text shape of a slide goes, as `[x, y, width, height]`.
enum Place {
    /// Where its layout puts it.
    Layout,
    /// Hidden, at the place of the picture that covers it.
    Behind([u64; 4]),
    /// In this frame, its text at the bottom: over the words that follow.
    Over([u64; 4]),
}

/// A text shape that takes its look, and its place if no other is given,
/// from the layout.
fn placeholder(id: u32, name: &str, ph: &str, place: Place, text: &str, lang: Lang) -> String {
    let frame = |[x, y, w, h]: [u64; 4]| {
        format!(
            "<p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm></p:spPr>"
        )
    };
    let (hidden, frame, body) = match place {
        Place::Layout => ("", "<p:spPr/>".to_owned(), "<a:bodyPr/>"),
        Place::Behind(at) => (" hidden=\"1\"", frame(at), "<a:bodyPr/>"),
        Place::Over(at) => ("", frame(at), "<a:bodyPr anchor=\"b\"/>"),
    };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"{hidden}/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr>{frame}<p:txBody>{body}<a:lstStyle/>{}</p:txBody></p:sp>",
        text_paragraph(text, lang)
    )
}

fn text_paragraph(text: &str, lang: Lang) -> String {
    let lang = locale(lang);
    if text.trim().is_empty() {
        return format!("<a:p><a:endParaRPr lang=\"{lang}\"/></a:p>");
    }
    format!(
        "<a:p><a:r><a:rPr lang=\"{lang}\"/><a:t>{}</a:t></a:r></a:p>",
        xml(text.trim_end())
    )
}

fn notes_slide(notes: &[String], lang: Lang) -> String {
    let mut text: String = notes
        .iter()
        .map(|line| text_paragraph(line, lang))
        .collect();
    if text.is_empty() {
        text = text_paragraph("", lang);
    }
    format!(
        "<p:notes {NS}><p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{text}</p:txBody></p:sp></p:spTree></p:cSld>{SAME_COLORS}</p:notes>"
    )
}

fn presentation<O: Write + Seek>(
    package: &mut Package<O>,
    slides: usize,
    place: SlideText,
) -> io::Result<()> {
    // The identifiers of slides start at 256, that is in the format.
    let list: String = (0..slides)
        .map(|i| format!("<p:sldId id=\"{}\" r:id=\"rIdSlide{}\"/>", 256 + i, i + 1))
        .collect();
    package.part(
        "ppt/presentation.xml",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
        &format!(
            "<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rIdMaster\"/></p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id=\"rIdNotes\"/></p:notesMasterIdLst><p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx=\"{SLIDE_W}\" cy=\"{SLIDE_H}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>"
        ),
    )?;
    let mut rels = vec![
        (
            "rIdMaster".to_owned(),
            "slideMaster",
            "slideMasters/slideMaster1.xml".to_owned(),
        ),
        (
            "rIdNotes".to_owned(),
            "notesMaster",
            "notesMasters/notesMaster1.xml".to_owned(),
        ),
        (
            "rIdTheme".to_owned(),
            "theme",
            "theme/theme1.xml".to_owned(),
        ),
    ];
    rels.push((
        "rIdView".to_owned(),
        "viewProps",
        "viewProps.xml".to_owned(),
    ));
    rels.extend((1..=slides).map(|n| {
        (
            format!("rIdSlide{n}"),
            "slide",
            format!("slides/slide{n}.xml"),
        )
    }));
    package.rels("ppt/presentation.xml", &rels)?;
    // What PowerPoint opens the file on: the slide, with the notes under it.
    // They have the instructions, and PowerPoint hides them by default: the
    // slide gets 70 % of the height, and leaves the rest to them. With the
    // words on the slide alone, the notes are empty and stay closed.
    let slide = if place.in_notes() { 70_000 } else { 94_660 };
    package.part(
        "ppt/viewProps.xml",
        "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml",
        &format!(
            "<p:viewPr {NS} lastView=\"sldView\"><p:normalViewPr horzBarState=\"restored\"><p:restoredLeft sz=\"15000\"/><p:restoredTop sz=\"{slide}\"/></p:normalViewPr></p:viewPr>"
        ),
    )
}

/// A placeholder of a master or a layout, with its place on the page.
fn place(id: u32, name: &str, ph: &str, [x, y, w, h]: [u64; 4], body: &str) -> String {
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr>{body}</p:sp>"
    )
}

/// The two layouts, their master, the master of the notes, and the themes.
fn master<O: Write + Seek>(package: &mut Package<O>) -> io::Result<()> {
    const LAYOUT: &str =
        "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml";
    const THEME: &str = "application/vnd.openxmlformats-officedocument.theme+xml";
    const BACKGROUND: &str =
        "<p:bg><p:bgRef idx=\"1001\"><a:schemeClr val=\"bg1\"/></p:bgRef></p:bg>";
    let text = |anchor: &str, style: &str| {
        format!(
            "<p:txBody><a:bodyPr lIns=\"0\" rIns=\"0\" anchor=\"{anchor}\"><a:normAutofit/></a:bodyPr><a:lstStyle>{style}</a:lstStyle><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody>"
        )
    };
    let left = SIDE;
    let width = SLIDE_W - 2 * left;

    let title = place(
        2,
        "Title",
        "type=\"title\"",
        [left, 2_000_000, width, 2_858_000],
        &text("ctr", ""),
    );
    let master = "ppt/slideMasters/slideMaster1.xml";
    package.part(
        master,
        "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml",
        &format!(
            "<p:sldMaster {NS}><p:cSld>{BACKGROUND}<p:spTree>{GROUP}{title}</p:spTree></p:cSld><p:clrMap {COLOR_MAP}/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/><p:sldLayoutId id=\"2147483650\" r:id=\"rId2\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr algn=\"l\"><a:defRPr sz=\"3600\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mj-lt\"/></a:defRPr></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr algn=\"l\"><a:defRPr sz=\"2000\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>"
        ),
    )?;
    package.rels(
        master,
        &[
            (
                "rId1".to_owned(),
                "slideLayout",
                "../slideLayouts/slideLayout1.xml".to_owned(),
            ),
            (
                "rId2".to_owned(),
                "slideLayout",
                "../slideLayouts/slideLayout2.xml".to_owned(),
            ),
            ("rId3".to_owned(), "theme", "../theme/theme1.xml".to_owned()),
        ],
    )?;

    let title_slide = [
        place(
            2,
            "Title",
            "type=\"ctrTitle\"",
            [left, 1_600_000, width, 2_000_000],
            &text(
                "b",
                "<a:lvl1pPr><a:defRPr sz=\"4400\"><a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill></a:defRPr></a:lvl1pPr>",
            ),
        ),
        place(
            3,
            "Subtitle",
            "type=\"subTitle\" idx=\"1\"",
            [left, 3_760_000, width, 1_000_000],
            &text(
                "t",
                "<a:lvl1pPr marL=\"0\" indent=\"0\"><a:buNone/><a:defRPr sz=\"1800\"><a:solidFill><a:schemeClr val=\"tx2\"/></a:solidFill></a:defRPr></a:lvl1pPr>",
            ),
        ),
    ]
    .concat();
    let title_only =
        "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Title\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"title\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp>";
    for (n, kind, name, shapes) in [
        (1, "title", "Title Slide", title_slide.as_str()),
        (2, "titleOnly", "Step", title_only),
    ] {
        let part = format!("ppt/slideLayouts/slideLayout{n}.xml");
        package.part(
            &part,
            LAYOUT,
            &format!(
                "<p:sldLayout {NS} type=\"{kind}\" preserve=\"1\"><p:cSld name=\"{name}\"><p:spTree>{GROUP}{shapes}</p:spTree></p:cSld>{SAME_COLORS}</p:sldLayout>"
            ),
        )?;
        package.rels(
            &part,
            &[(
                "rId1".to_owned(),
                "slideMaster",
                "../slideMasters/slideMaster1.xml".to_owned(),
            )],
        )?;
    }

    let notes_master = "ppt/notesMasters/notesMaster1.xml";
    let picture = "<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x=\"685800\" y=\"1143000\"/><a:ext cx=\"5486400\" cy=\"3086100\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/><a:ln w=\"12700\"><a:solidFill><a:prstClr val=\"black\"/></a:solidFill></a:ln></p:spPr></p:sp>";
    let words = place(
        3,
        "Notes",
        "type=\"body\" sz=\"quarter\" idx=\"1\"",
        [685_800, 4_400_550, 5_486_400, 3_600_450],
        "<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody>",
    );
    package.part(
        notes_master,
        "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml",
        &format!(
            "<p:notesMaster {NS}><p:cSld>{BACKGROUND}<p:spTree>{GROUP}{picture}{words}</p:spTree></p:cSld><p:clrMap {COLOR_MAP}/><p:notesStyle><a:lvl1pPr algn=\"l\"><a:defRPr sz=\"1200\"><a:solidFill><a:schemeClr val=\"tx1\"/></a:solidFill><a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr></p:notesStyle></p:notesMaster>"
        ),
    )?;
    package.rels(
        notes_master,
        &[("rId1".to_owned(), "theme", "../theme/theme2.xml".to_owned())],
    )?;
    // A theme belongs to one master: the same one, twice.
    package.part("ppt/theme/theme1.xml", THEME, &theme())?;
    package.part("ppt/theme/theme2.xml", THEME, &theme())
}

fn theme() -> String {
    let colors: String = [
        ("dk1", "1A202C"),
        ("lt1", "FFFFFF"),
        ("dk2", "5F6773"),
        ("lt2", "E8ECF1"),
        ("accent1", "2B6CB0"),
        ("accent2", "D69E2E"),
        ("accent3", "2F855A"),
        ("accent4", "C53030"),
        ("accent5", "6B46C1"),
        ("accent6", "0987A0"),
        ("hlink", "2B6CB0"),
        ("folHlink", "6B46C1"),
    ]
    .iter()
    .map(|(name, rgb)| format!("<a:{name}><a:srgbClr val=\"{rgb}\"/></a:{name}>"))
    .collect();
    let font = "<a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>".repeat(3);
    let line: String = [6350, 12700, 19050]
        .iter()
        .map(|w| {
            format!(
                "<a:ln w=\"{w}\"><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></a:ln>"
            )
        })
        .collect();
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(
        "<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"SSR\"><a:themeElements><a:clrScheme name=\"SSR\">{colors}</a:clrScheme><a:fontScheme name=\"SSR\"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name=\"SSR\"><a:fillStyleLst>{fill}</a:fillStyleLst><a:lnStyleLst>{line}</a:lnStyleLst><a:effectStyleLst>{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u64 = SLIDE_W - 2 * MARGIN;
    const MOST: u64 = SLIDE_H * WORDS_SHARE / 100;

    /// A title and a line or two: the largest letters. More and more text:
    /// smaller ones, never past the part of the slide they may take.
    #[test]
    fn the_words_get_smaller_to_fit() {
        let short = [
            Words::Heading("1. Left click on Settings"),
            Words::Text("Top right."),
        ];
        let (size, height) = words_fit(&short, WIDTH, MOST);
        assert_eq!(size, 18);
        // Two lines: 20 and 18 points, with their leading.
        assert_eq!(height, (20 + 18) * POINT * 12 / 10);

        let line = "word ".repeat(40);
        let mut sizes = Vec::new();
        for lines in [1, 4, 8, 14, 22, 60] {
            let words: Vec<Words> = (0..lines).map(|_| Words::Text(&line)).collect();
            let (size, height) = words_fit(&words, WIDTH, MOST);
            assert!(height <= MOST, "{lines} lines");
            sizes.push(size);
        }
        assert!(sizes.is_sorted_by(|a, b| a >= b), "{sizes:?}");
        assert_eq!((sizes[0], sizes[5]), (18, 10));
    }

    /// A line longer than the box is counted as the rows it wraps on; a blank
    /// line takes its row.
    #[test]
    fn a_long_line_counts_for_its_rows() {
        let one = Words::Text("short").height(12, WIDTH);
        assert_eq!(Words::Text("").height(12, WIDTH), one);
        let long = "x".repeat(1000);
        assert!(Words::Text(&long).height(12, WIDTH) >= 5 * one);
        // The same text takes more rows in a narrow box, and in bold.
        assert!(Words::Text(&long).height(12, WIDTH / 2) > Words::Text(&long).height(12, WIDTH));
        assert!(Words::Heading(&long).height(12, WIDTH) > Words::Text(&long).height(12, WIDTH));
    }

    #[test]
    fn the_box_holds_every_line_as_valid_xml() {
        let words = [
            Words::Heading("1. Open <Settings> & wait"),
            Words::Context("demo · PID 42"),
            Words::Text(""),
            Words::Text("Use the gear icon."),
        ];
        let shape = words_box(4, [MARGIN, MARGIN, WIDTH, MOST], &words, Lang::Fr);
        assert_eq!(shape.matches("<a:p>").count(), 4);
        assert!(shape.contains("1. Open &lt;Settings&gt; &amp; wait"));
        assert!(shape.contains("sz=\"2000\" b=\"1\"") && shape.contains("sz=\"1600\""));
        assert!(shape.contains("lang=\"fr-FR\"") && shape.contains("<a:normAutofit/>"));
    }
}
