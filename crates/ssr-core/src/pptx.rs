//! PowerPoint rendering of a guide: a slide for each step, its screenshot as
//! large as it fits, and all the words in the speaker notes. The slides are
//! shown, the presenter reads the steps.
//!
//! Each slide has the step's title as its title, hidden: PowerPoint's outline,
//! its navigation and screen readers have it, the audience sees the picture.

use std::io::{self, Seek, Write};

use crate::export::GuideView;
use crate::i18n::Lang;
use crate::office::{locale, xml, Package, Pictures, ReadAsset, EMU_PER_CM};

/// A 16:9 slide, 33.867 × 19.05 cm.
const SLIDE_W: u64 = 12_192_000;
const SLIDE_H: u64 = 6_858_000;
/// Around a screenshot.
const MARGIN: u64 = EMU_PER_CM / 2;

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
    presentation(&mut package, slides.len())?;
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
    let mut slides = Vec::with_capacity(view.steps.len() + 1);
    let mut shapes = placeholder(2, "Title", "type=\"ctrTitle\"", false, view.title, lang);
    if let Some(summary) = view.summary(lang) {
        shapes.push_str(&placeholder(
            3,
            "Subtitle",
            "type=\"subTitle\" idx=\"1\"",
            false,
            &summary,
            lang,
        ));
    }
    slides.push(Slide {
        layout: 1,
        shapes,
        picture: None,
        notes: lines(view.description),
    });
    let alt = lang.pick(
        "Capture de l'étape",
        "Screenshot of step",
        "Captura del paso",
    );
    for step in view.steps {
        let heading = view.step_heading(step, lang);
        let picture = pictures.of(step);
        // Without a picture, the title is what the slide shows.
        let mut shapes = placeholder(
            2,
            "Title",
            "type=\"title\"",
            picture.is_some(),
            &heading,
            lang,
        );
        if let Some((_, p)) = picture {
            let (cx, cy) = p.fit(SLIDE_W - 2 * MARGIN, SLIDE_H - 2 * MARGIN);
            let (x, y) = ((SLIDE_W - cx) / 2, (SLIDE_H - cy) / 2);
            shapes.push_str(&format!(
                "<p:pic><p:nvPicPr><p:cNvPr id=\"3\" name=\"{}\" descr=\"{}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId3\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                p.file,
                xml(&format!("{alt} {}", step.index)),
            ));
        }
        let mut notes = vec![heading];
        let ctx = view.step_context(step);
        if !ctx.is_empty() {
            notes.push(ctx);
        }
        let typed = lines(&step.notes);
        if !typed.is_empty() {
            notes.push(String::new());
            notes.extend(typed);
        }
        slides.push(Slide {
            layout: 2,
            shapes,
            picture: picture.map(|(number, _)| number),
            notes,
        });
    }
    slides
}

fn lines(text: &str) -> Vec<String> {
    text.trim_end().lines().map(str::to_owned).collect()
}

/// A text shape that takes its place and its look from the layout.
fn placeholder(id: u32, name: &str, ph: &str, hidden: bool, text: &str, lang: Lang) -> String {
    let hidden = if hidden { " hidden=\"1\"" } else { "" };
    format!(
        "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"{hidden}/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {ph}/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody></p:sp>",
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

fn presentation<O: Write + Seek>(package: &mut Package<O>, slides: usize) -> io::Result<()> {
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
    // slide gets 70 % of the height, and leaves the rest to them.
    package.part(
        "ppt/viewProps.xml",
        "application/vnd.openxmlformats-officedocument.presentationml.viewProps+xml",
        &format!(
            "<p:viewPr {NS} lastView=\"sldView\"><p:normalViewPr horzBarState=\"restored\"><p:restoredLeft sz=\"15000\"/><p:restoredTop sz=\"70000\"/></p:normalViewPr></p:viewPr>"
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
    let left = 1_000_000;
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
