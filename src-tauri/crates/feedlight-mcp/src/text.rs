//! Turns stored article HTML into plain text an assistant can read.

use scraper::{ElementRef, Html, Node};

const BLOCKS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "li",
    "blockquote",
    "pre",
    "figure",
    "figcaption",
    "table",
    "tr",
    "ul",
    "ol",
];
const SKIP: &[&str] = &["script", "style", "noscript", "template", "svg"];

/// Plain text from an HTML fragment: block elements become paragraphs, list
/// items get a bullet, scripts and styles are dropped, whitespace is collapsed.
pub fn html_to_text(html: &str) -> String {
    let doc = Html::parse_fragment(html);
    let mut out = String::new();
    walk(doc.root_element(), &mut out);
    tidy(&out)
}

fn walk(el: ElementRef<'_>, out: &mut String) {
    for child in el.children() {
        if let Node::Text(t) = child.value() {
            out.push_str(t);
            continue;
        }
        let Some(child) = ElementRef::wrap(child) else {
            continue;
        };
        let name = child.value().name();
        if SKIP.contains(&name) {
            continue;
        }
        if name == "br" {
            out.push('\n');
            continue;
        }
        let block = BLOCKS.contains(&name);
        if block {
            out.push_str("\n\n");
        }
        if name == "li" {
            out.push_str("• ");
        }
        walk(child, out);
        if block {
            out.push_str("\n\n");
        }
    }
}

/// Collapses runs of spaces inside lines and keeps at most one blank line
/// between paragraphs.
fn tidy(raw: &str) -> String {
    let mut out = String::new();
    let mut blank_run = 0;
    for line in raw.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank_run += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank_run > 0 { "\n\n" } else { "\n" });
        }
        blank_run = 0;
        out.push_str(&line);
    }
    out
}

/// The first `max` characters of `text`, cut at a word boundary, with "…"
/// when something was cut.
pub fn truncate(text: &str, max: usize) -> (String, bool) {
    if text.chars().count() <= max {
        return (text.to_string(), false);
    }
    let cut: String = text.chars().take(max).collect();
    let cut = match cut.rfind(char::is_whitespace) {
        Some(i) if i > max / 2 => &cut[..i],
        _ => &cut[..],
    };
    (format!("{}…", cut.trim_end()), true)
}

/// Up to `max` characters of `text` starting at character `offset`, cut at a
/// word boundary when more follows. Returns the piece and, if text remains,
/// the offset to continue from.
pub fn window(text: &str, offset: usize, max: usize) -> (String, Option<usize>) {
    let rest: String = text.chars().skip(offset).collect();
    if rest.chars().count() <= max {
        return (rest, None);
    }
    let cut: String = rest.chars().take(max).collect();
    match cut.rfind(char::is_whitespace) {
        // Resume after the space so the next piece starts on a word.
        Some(i) if i > cut.len() / 2 => {
            let piece = cut[..i].to_string();
            let consumed = piece.chars().count() + 1;
            (piece, Some(offset + consumed))
        }
        _ => (cut, Some(offset + max)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_paragraphs_and_drops_markup() {
        let html = "<h2>Title</h2><p>Hello <b>bold</b>   world.</p><p>Second<br>line</p>";
        assert_eq!(
            html_to_text(html),
            "Title\n\nHello bold world.\n\nSecond\nline"
        );
    }

    #[test]
    fn bullets_list_items_and_skips_scripts() {
        let html = "<ul><li>One</li><li>Two</li></ul><script>alert(1)</script><style>p{}</style>";
        assert_eq!(html_to_text(html), "• One\n\n• Two");
    }

    #[test]
    fn plain_text_passes_through() {
        assert_eq!(html_to_text("  just  text \n"), "just text");
        assert_eq!(html_to_text(""), "");
    }

    #[test]
    fn decodes_entities() {
        assert_eq!(
            html_to_text("<p>Tom &amp; Jerry &lt;3</p>"),
            "Tom & Jerry <3"
        );
    }

    #[test]
    fn windows_page_through_text_without_losing_words() {
        let text = "alpha beta gamma delta epsilon";
        assert_eq!(window(text, 0, 100), (text.to_string(), None));
        let (first, next) = window(text, 0, 13);
        assert_eq!((first.as_str(), next), ("alpha beta", Some(11)));
        let (second, next) = window(text, 11, 13);
        assert_eq!((second.as_str(), next), ("gamma delta", Some(23)));
        assert_eq!(window(text, 23, 13), ("epsilon".to_string(), None));
        // A word longer than the window is cut mid-word rather than looping.
        assert_eq!(window("abcdefgh", 0, 3), ("abc".to_string(), Some(3)));
    }

    #[test]
    fn truncates_at_a_word_boundary() {
        assert_eq!(truncate("short", 10), ("short".into(), false));
        assert_eq!(
            truncate("the quick brown fox", 12),
            ("the quick…".into(), true)
        );
        // Multi-byte characters are counted, not bytes.
        assert_eq!(truncate("ééééé", 3), ("ééé…".into(), true));
    }
}
