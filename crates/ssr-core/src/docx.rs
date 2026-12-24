//! Word rendering of a guide: the same content as the PDF, to be edited.
//!
//! The steps are headings, so Word's navigation pane lists them, and every
//! look comes from a style: changing "Heading 1" changes all the steps.

use std::io::{self, Seek, Write};

use crate::export::GuideView;
use crate::i18n::Lang;
use crate::office::{locale, xml, Package, Picture, Pictures, ReadAsset, EMU_PER_CM};

/// A4 less 2 cm on each side.
const TEXT_W: u64 = 17 * EMU_PER_CM;
/// A step (title, notes, image) normally fits on one page.
const MAX_IMAGE_H: u64 = 16 * EMU_PER_CM;

const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

/// Write the guide as a Word document.
pub fn write_guide_docx<O: Write + Seek>(
    view: &GuideView<'_>,
    lang: Lang,
    read_asset: &dyn Fn(&str) -> io::Result<Vec<u8>>,
    out: O,
) -> io::Result<O> {
    let read_asset: ReadAsset<'_> = read_asset;
    let pictures = Pictures::new(view, read_asset)?;
    let mut body = String::new();
    paragraph(&mut body, "Title", view.title);
    if let Some(summary) = view.summary(lang) {
        paragraph(&mut body, "Subtitle", &summary);
    }
    paragraphs(&mut body, view.description);
    let alt = lang.pick(
        "Capture de l'étape",
        "Screenshot of step",
        "Captura del paso",
    );
    for step in view.steps {
        paragraph(&mut body, "Heading1", &view.step_heading(step, lang));
        let ctx = view.step_context(step);
        if !ctx.is_empty() {
            paragraph(&mut body, "StepContext", &ctx);
        }
        paragraphs(&mut body, &step.notes);
        if let Some((number, picture)) = pictures.of(step) {
            image(
                &mut body,
                number,
                picture,
                step.index,
                &format!("{alt} {}", step.index),
            );
        }
    }
    let footer_ref = if view.options.footer {
        "<w:footerReference w:type=\"default\" r:id=\"rIdFooter\"/>"
    } else {
        ""
    };
    let document = format!(
        "<w:document {W} xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><w:body>{body}<w:sectPr>{footer_ref}<w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"567\" w:footer=\"567\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    );

    let mut package = Package::new(out);
    package.part(
        "word/document.xml",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
        &document,
    )?;
    package.part(
        "word/styles.xml",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
        &styles(lang),
    )?;
    let mut rels = vec![("rIdStyles".to_owned(), "styles", "styles.xml".to_owned())];
    if view.options.footer {
        package.part(
            "word/footer1.xml",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml",
            &footer(view.title.trim()),
        )?;
        rels.push(("rIdFooter".to_owned(), "footer", "footer1.xml".to_owned()));
    }
    for (i, p) in pictures.list.iter().enumerate() {
        rels.push((
            format!("rIdImage{}", i + 1),
            "image",
            format!("media/{}", p.file),
        ));
    }
    package.rels("word/document.xml", &rels)?;
    package.pictures("word/media", &pictures, read_asset)?;
    package.finish(view, "word/document.xml")
}

fn paragraph(out: &mut String, style: &str, text: &str) {
    out.push_str(&format!(
        "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr>{}</w:p>",
        run(text)
    ));
}

fn run(text: &str) -> String {
    format!(
        "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
        xml(text.trim_end())
    )
}

/// A typed text: a paragraph for each block of lines, the line breaks kept.
fn paragraphs(out: &mut String, text: &str) {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    for block in lines.split(|line| line.trim().is_empty()) {
        if block.is_empty() {
            continue;
        }
        let runs: Vec<String> = block.iter().map(|line| run(line)).collect();
        out.push_str(&format!(
            "<w:p><w:pPr><w:pStyle w:val=\"StepText\"/></w:pPr>{}</w:p>",
            runs.join("<w:r><w:br/></w:r>")
        ));
    }
}

/// `number` is the picture's, `id` one of its own for each place it is shown.
fn image(out: &mut String, number: usize, picture: &Picture, id: usize, alt: &str) {
    let (cx, cy) = picture.fit(TEXT_W.min(picture.natural_width()), MAX_IMAGE_H);
    let file = &picture.file;
    out.push_str(&format!(
        "<w:p><w:pPr><w:pStyle w:val=\"StepImage\"/></w:pPr><w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{id}\" name=\"{file}\" descr=\"{alt}\"/><wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></wp:cNvGraphicFramePr><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{id}\" name=\"{file}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rIdImage{number}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:ln w=\"6350\"><a:solidFill><a:srgbClr val=\"C8CDD5\"/></a:solidFill></a:ln></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
        alt = xml(alt)
    ));
}

/// "Title — 2 / 5", kept up to date by Word.
fn footer(title: &str) -> String {
    let field = |name: &str| {
        format!("<w:fldSimple w:instr=\" {name} \"><w:r><w:t>1</w:t></w:r></w:fldSimple>")
    };
    format!(
        "<w:ftr {W}><w:p><w:pPr><w:pStyle w:val=\"Footer\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{} — </w:t></w:r>{}<w:r><w:t xml:space=\"preserve\"> / </w:t></w:r>{}</w:p></w:ftr>",
        xml(title),
        field("PAGE"),
        field("NUMPAGES")
    )
}

fn styles(lang: Lang) -> String {
    let style = |id: &str, name: &str, paragraph: &str, run: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr>{paragraph}</w:pPr><w:rPr>{run}</w:rPr></w:style>"
        )
    };
    let mut s = format!(
        "<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:szCs w:val=\"22\"/><w:lang w:val=\"{}\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"120\" w:line=\"264\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>",
        locale(lang)
    );
    s.push_str(&style(
        "Title",
        "Title",
        "<w:spacing w:after=\"40\" w:line=\"240\" w:lineRule=\"auto\"/>",
        "<w:color w:val=\"2B6CB0\"/><w:sz w:val=\"44\"/><w:szCs w:val=\"44\"/>",
    ));
    s.push_str(&style(
        "Subtitle",
        "Subtitle",
        "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"6\" w:color=\"2B6CB0\"/></w:pBdr><w:spacing w:after=\"240\"/>",
        "<w:color w:val=\"5F6773\"/><w:sz w:val=\"18\"/><w:szCs w:val=\"18\"/>",
    ));
    s.push_str(&style(
        "Heading1",
        "heading 1",
        "<w:keepNext/><w:keepLines/><w:spacing w:before=\"360\" w:after=\"40\"/><w:outlineLvl w:val=\"0\"/>",
        "<w:b/><w:bCs/><w:color w:val=\"1A202C\"/><w:sz w:val=\"26\"/><w:szCs w:val=\"26\"/>",
    ));
    s.push_str(&style(
        "StepContext",
        "Step context",
        "<w:keepNext/><w:spacing w:after=\"80\"/>",
        "<w:color w:val=\"5F6773\"/><w:sz w:val=\"17\"/><w:szCs w:val=\"17\"/>",
    ));
    s.push_str(&style("StepText", "Step text", "<w:keepNext/>", ""));
    s.push_str(&style(
        "StepImage",
        "Step image",
        "<w:spacing w:before=\"80\" w:after=\"160\" w:line=\"240\" w:lineRule=\"auto\"/>",
        "",
    ));
    s.push_str(&style(
        "Footer",
        "footer",
        "<w:spacing w:after=\"0\"/><w:jc w:val=\"center\"/>",
        "<w:color w:val=\"5F6773\"/><w:sz w:val=\"16\"/><w:szCs w:val=\"16\"/>",
    ));
    s.push_str("</w:styles>");
    s
}
