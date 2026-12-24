//! Markdown rendering of a guide, for wikis and documentation sites.
//!
//! Plain CommonMark: a title, the introduction, one `##` section per step and
//! relative image links. Text typed by the user or captured from the screen is
//! escaped, so a window title like `*draft*` stays literal.

use crate::export::GuideView;
use crate::i18n::Lang;

/// Render the guide. `image_dir` is prefixed to every image link (empty when
/// the images sit next to the Markdown file, `"name_files/"` otherwise).
pub fn render_guide_markdown(view: &GuideView<'_>, lang: Lang, image_dir: &str) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", inline(view.title)));
    if let Some(summary) = view.summary(lang) {
        out.push_str(&format!("*{summary}*\n\n"));
    }
    if !view.description.trim().is_empty() {
        out.push_str(&block(view.description.trim_end()));
        out.push_str("\n\n");
    }
    let alt = lang.pick(
        "Capture de l'étape",
        "Screenshot of step",
        "Captura del paso",
    );
    for step in view.steps {
        match view.step_title(step, lang) {
            Some(title) => out.push_str(&format!("## {}. {}\n\n", step.index, inline(&title))),
            None => out.push_str(&format!("## {}\n\n", view.step_heading(step, lang))),
        }
        let ctx = view.step_context(step);
        if !ctx.is_empty() {
            out.push_str(&format!("*{}*\n\n", inline(&ctx)));
        }
        if !step.notes.trim().is_empty() {
            out.push_str(&block(step.notes.trim_end()));
            out.push_str("\n\n");
        }
        if let Some(name) = &step.screenshot {
            out.push_str(&format!(
                "![{alt} {}]({})\n\n",
                step.index,
                link_target(&format!("{image_dir}{name}"))
            ));
        }
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    out
}

/// A relative link that every Markdown flavour reads: the characters that
/// would end or break the destination are percent-encoded.
fn link_target(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '%' => out.push_str("%25"),
            _ => out.push(c),
        }
    }
    out
}

/// Escape one line of text so that Markdown shows it literally: inline
/// syntax characters anywhere, and what would open a heading, list or quote
/// at the start of the line.
fn inline(s: &str) -> String {
    let s = s.replace(['\n', '\r'], " ");
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '|' | '~'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    let lead = out.len() - out.trim_start().len();
    let rest = &out[lead..];
    if rest.starts_with(['#', '+', '-', '=']) {
        out.insert(lead, '\\');
    } else {
        let digits = rest.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && rest[digits..].starts_with(['.', ')']) {
            out.insert(lead + digits, '\\');
        }
    }
    out
}

/// Escape multi-line text, keeping its line breaks (hard breaks) and its
/// blank lines (new paragraphs).
fn block(s: &str) -> String {
    let lines: Vec<&str> = s.lines().collect();
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        out.push_str(&inline(line.trim_end()));
        let next_blank = lines.get(i + 1).is_some_and(|l| l.trim().is_empty());
        if i + 1 < lines.len() {
            if !line.trim().is_empty() && !next_blank {
                out.push('\\'); // CommonMark hard line break
            }
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_markdown_syntax() {
        assert_eq!(inline("*draft* [v2] #1"), "\\*draft\\* \\[v2\\] #1");
        assert_eq!(inline("# not a title"), "\\# not a title");
        assert_eq!(inline("1. not a list"), "1\\. not a list");
        assert_eq!(inline("v1.2 (beta)!"), "v1.2 (beta)!");
        assert_eq!(inline("a_b"), "a\\_b");
    }

    #[test]
    fn link_targets_survive_spaces_and_parentheses() {
        assert_eq!(
            link_target("My guide (v2)_files/a.webp"),
            "My%20guide%20%28v2%29_files/a.webp"
        );
    }

    #[test]
    fn keeps_line_breaks_and_paragraphs() {
        assert_eq!(block("one\ntwo\n\nthree"), "one\\\ntwo\n\nthree");
    }
}
