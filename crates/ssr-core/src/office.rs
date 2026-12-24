//! What Word and PowerPoint files share: a ZIP of XML parts, and pictures.

use std::io::{self, Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::assets::{convert_image, ImageKind};
use crate::export::{GuideView, ImageFormat};

/// English Metric Units: 914 400 to the inch, 360 000 to the centimetre.
pub(crate) const EMU_PER_CM: u64 = 360_000;

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const DOC_RELS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Reads an image of the guide by its name.
pub(crate) type ReadAsset<'a> = &'a dyn Fn(&str) -> io::Result<Vec<u8>>;

/// Text for an XML element or attribute. Control characters, which a typed
/// text can hold, are not allowed in XML at all, not even escaped.
pub(crate) fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(' '),
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// The language of the text, for the spelling checker.
pub(crate) fn locale(lang: crate::Lang) -> &'static str {
    lang.pick("fr-FR", "en-US", "es-ES")
}

/// The files of the package, written one after the other.
pub(crate) struct Package<W: Write + io::Seek> {
    zip: ZipWriter<W>,
    /// Part name and content type.
    types: Vec<(String, &'static str)>,
}

impl<W: Write + io::Seek> Package<W> {
    pub(crate) fn new(out: W) -> Self {
        Self {
            zip: ZipWriter::new(out),
            types: Vec::new(),
        }
    }

    /// Adds an XML part; `content` comes without the XML declaration.
    pub(crate) fn part(
        &mut self,
        name: &str,
        content_type: &'static str,
        content: &str,
    ) -> io::Result<()> {
        self.types.push((name.to_owned(), content_type));
        self.file(name, content)
    }

    fn file(&mut self, name: &str, content: &str) -> io::Result<()> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.zip
            .start_file(name, options)
            .map_err(io::Error::other)?;
        self.zip.write_all(XML.as_bytes())?;
        self.zip.write_all(content.as_bytes())
    }

    /// The relationships of `part`: `(id, type, target)`, the type without its
    /// common prefix.
    pub(crate) fn rels(&mut self, part: &str, rels: &[(String, &str, String)]) -> io::Result<()> {
        let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
        let mut content = format!("<Relationships xmlns=\"{RELS}\">");
        for (id, kind, target) in rels {
            let kind = if kind.contains("://") {
                (*kind).to_owned()
            } else {
                format!("{DOC_RELS}/{kind}")
            };
            content.push_str(&format!(
                "<Relationship Id=\"{id}\" Type=\"{kind}\" Target=\"{target}\"/>"
            ));
        }
        content.push_str("</Relationships>");
        let sep = if folder.is_empty() { "" } else { "/" };
        self.file(&format!("{folder}{sep}_rels/{name}.rels"), &content)
    }

    /// Adds the pictures to `folder`, one at a time in memory.
    pub(crate) fn pictures(
        &mut self,
        folder: &str,
        pictures: &Pictures,
        read_asset: ReadAsset<'_>,
    ) -> io::Result<()> {
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        for p in &pictures.list {
            let bytes = convert_image(read_asset(&p.asset)?, p.kind)?;
            self.zip
                .start_file(format!("{folder}/{}", p.file), options)
                .map_err(io::Error::other)?;
            self.zip.write_all(&bytes)?;
        }
        Ok(())
    }

    /// The document properties, the way in to `main`, and the content types.
    pub(crate) fn finish(mut self, view: &GuideView<'_>, main: &str) -> io::Result<W> {
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ");
        self.part(
            "docProps/core.xml",
            "application/vnd.openxmlformats-package.core-properties+xml",
            &format!(
                "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:title>{}</dc:title><dcterms:created xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{now}</dcterms:modified></cp:coreProperties>",
                xml(view.title)
            ),
        )?;
        self.part(
            "docProps/app.xml",
            "application/vnd.openxmlformats-officedocument.extended-properties+xml",
            "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Support Step Recorder</Application></Properties>",
        )?;
        self.rels(
            "",
            &[
                ("rId1".into(), "officeDocument", main.into()),
                (
                    "rId2".into(),
                    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
                    "docProps/core.xml".into(),
                ),
                ("rId3".into(), "extended-properties", "docProps/app.xml".into()),
            ],
        )?;
        let mut types = String::from(
            "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>",
        );
        for (name, content_type) in &self.types {
            types.push_str(&format!(
                "<Override PartName=\"/{name}\" ContentType=\"{content_type}\"/>"
            ));
        }
        types.push_str("</Types>");
        self.file("[Content_Types].xml", &types)?;
        self.zip.finish().map_err(io::Error::other)
    }
}

/// An image of the guide, as a file of the document.
pub(crate) struct Picture {
    asset: String,
    kind: ImageKind,
    /// `image1.png`.
    pub(crate) file: String,
    width: u64,
    height: u64,
}

impl Picture {
    /// The largest size in EMU that fits in a box without distortion.
    pub(crate) fn fit(&self, max_w: u64, max_h: u64) -> (u64, u64) {
        if self.width * max_h > self.height * max_w {
            (max_w, self.height * max_w / self.width)
        } else {
            (self.width * max_h / self.height, max_h)
        }
    }

    /// Its size in EMU at the usual 96 dpi.
    pub(crate) fn natural_width(&self) -> u64 {
        self.width * 914_400 / 96
    }
}

/// The images the steps show, each of them once.
pub(crate) struct Pictures {
    pub(crate) list: Vec<Picture>,
}

impl Pictures {
    pub(crate) fn new(view: &GuideView<'_>, read_asset: ReadAsset<'_>) -> io::Result<Self> {
        let mut list: Vec<Picture> = Vec::new();
        for asset in view.steps.iter().filter_map(|s| s.screenshot.as_ref()) {
            if list.iter().any(|p| p.asset == *asset) {
                continue;
            }
            let bytes = read_asset(asset)?;
            // Office reads PNG and JPEG, not WebP.
            let kind = match (view.options.images, ImageKind::sniff(&bytes)) {
                (ImageFormat::Jpeg, _) | (ImageFormat::Original, Some(ImageKind::Jpeg)) => {
                    ImageKind::Jpeg
                }
                _ => ImageKind::Png,
            };
            let (width, height) = image::ImageReader::new(Cursor::new(&bytes))
                .with_guessed_format()?
                .into_dimensions()
                .map_err(io::Error::other)?;
            list.push(Picture {
                asset: asset.clone(),
                kind,
                file: format!("image{}.{}", list.len() + 1, kind.ext()),
                width: u64::from(width.max(1)),
                height: u64::from(height.max(1)),
            });
        }
        Ok(Self { list })
    }

    /// The picture of a step, with its number from 1.
    pub(crate) fn of(&self, step: &crate::Step) -> Option<(usize, &Picture)> {
        let asset = step.screenshot.as_ref()?;
        let index = self.list.iter().position(|p| p.asset == *asset)?;
        Some((index + 1, &self.list[index]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_always_valid_xml() {
        assert_eq!(xml("a<b> & \"c\""), "a&lt;b&gt; &amp; &quot;c&quot;");
        assert_eq!(xml("esc\u{1b}ape\0\ttab"), "escape tab");
    }

    #[test]
    fn a_picture_fits_its_box() {
        let picture = |width, height| Picture {
            asset: String::new(),
            kind: ImageKind::Png,
            file: String::new(),
            width,
            height,
        };
        assert_eq!(picture(1920, 1080).fit(1600, 1600), (1600, 900));
        assert_eq!(picture(500, 1000).fit(1600, 900), (450, 900));
    }
}
