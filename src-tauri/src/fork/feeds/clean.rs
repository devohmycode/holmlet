//! Article HTML for the reader, and short plain text for the list.

use ammonia::{Builder, UrlRelative};
use quick_xml::{events::Event, Reader};

use super::{fetch, store};

pub fn clean(html: &str, base: &str) -> String {
    let relative = fetch::web_url(base).map(UrlRelative::RewriteWithBase).unwrap_or(UrlRelative::Deny);
    let safe = Builder::new()
        .add_clean_content_tags(&["form", "iframe", "frame", "object", "embed"])
        .url_schemes(["http", "https", "mailto"].into_iter().collect())
        .url_relative(relative)
        .link_rel(Some("noopener noreferrer"))
        .clean(html)
        .to_string();
    without_pixels(&safe)
}

/// Ammonia has already parsed the HTML and quoted the attributes. Drop whole image tags without rewriting the rest.
/// HTML void elements have no end tag, so the surrounding tags need not match an XML stack.
fn without_pixels(html: &str) -> String {
    let mut reader = Reader::from_str(html);
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_unmatched_ends = true;
    let mut out = String::with_capacity(html.len());
    let mut keep = 0;
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(tag)) if AsRef::<str>::as_ref(&tag.name()) == "img" => {
                let pixel = tag.attributes().flatten().any(|a| {
                    if !matches!(AsRef::<str>::as_ref(&a.key), "width" | "height") {
                        return false;
                    }
                    let value = &a.value;
                    let digits = value.trim_start().trim_start_matches('+').split(|c: char| !c.is_ascii_digit()).next().unwrap_or("");
                    matches!(digits.parse::<u32>(), Ok(0 | 1))
                });
                if pixel {
                    out.push_str(&html[keep..start]);
                    keep = reader.buffer_position() as usize;
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => return Builder::new().rm_tags(&["img"]).clean(html).to_string(),
            _ => {}
        }
    }
    out.push_str(&html[keep..]);
    out
}

pub fn preview(html: &str) -> String {
    let text = store::plain_text(html);
    let mut chars = text.char_indices();
    let Some((cut, next)) = chars.nth(199) else { return text };
    if chars.next().is_none() {
        return text;
    }
    let head = &text[..cut];
    let end = if next.is_whitespace() { cut } else { head.rfind(' ').unwrap_or(cut) };
    format!("{}…", head[..end].trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_article_content_survives() {
        let html = r#"<p onclick="bad()">Hello <a href="javascript:bad()">there</a></p>
            <script>bad()</script><style>bad</style><form><input name="bad"></form>
            <iframe src="bad"></iframe><object data="bad"></object><embed src="bad">
            <img src="photo.jpg" onerror="bad()">"#;
        let result = clean(html, "https://example.org/post");
        assert!(result.contains("Hello"), "{result}");
        for forbidden in ["bad", "script", "style", "form", "iframe", "object", "embed", "onclick", "onerror"] {
            assert!(!result.contains(forbidden), "{result}");
        }
    }

    #[test]
    fn resolves_links_and_drops_tiny_images_only() {
        let html = r#"<p><a href="../article">Read</a><br><img src="photo.png" width=100></p>
            <img src="track1" width=1 height=1><img src="track2" height="0"><img width="01px" src="track3">"#;
        let result = clean(html, "https://example.org/news/today");
        assert!(result.contains(r#"href="https://example.org/article""#), "{result}");
        assert!(result.contains(r#"rel="noopener noreferrer""#), "{result}");
        assert!(result.contains(r#"src="https://example.org/news/photo.png""#), "{result}");
        assert!(!result.contains("track"), "{result}");
    }

    #[test]
    fn the_ellipsis_fits_within_two_hundred_characters() {
        assert_eq!(preview("<b>Tea</b> &amp; coffee<script>bad()</script>"), "Tea & coffee");
        let word = "é".repeat(195);
        assert_eq!(preview(&format!("{word} longer")), format!("{word}…"));
        assert_eq!(preview(&"é".repeat(200)), "é".repeat(200));
        assert_eq!(preview(&"é".repeat(201)), format!("{}…", "é".repeat(199)));
    }
}
