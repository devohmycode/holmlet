//! Reading one article in the notch. The list never has to carry the HTML or the attachments.

use base64::{engine::general_purpose::STANDARD, Engine};
use tauri::AppHandle;

use super::{clean, commands, fetch};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Article {
    pub id: i64,
    pub feed: i64,
    pub title: Option<String>,
    pub author: Option<String>,
    pub at: i64,
    pub link: Option<String>,
    pub site: Option<String>,
    pub feed_title: Option<String>,
    pub content: String,
    pub attachments: Vec<fetch::Attachment>,
    pub starred: bool,
    pub images: bool,
}

impl Article {
    fn cleaned(mut self) -> Self {
        let base = self.link.as_deref().and_then(fetch::web_url).or_else(|| self.site.as_deref().and_then(fetch::web_url));
        self.content = clean::clean(&self.content, base.as_ref().map_or("", |u| u.as_str()));
        self
    }
}

#[tauri::command]
pub async fn holmlet_feeds_article(app: AppHandle, article: i64) -> Result<Article, String> {
    let item = commands::with(&app, |s| s.read_article(article, true))?.ok_or("not-found")?;
    // Release the page's connection before parsing the article.
    Ok(item.cleaned())
}

#[tauri::command]
pub fn holmlet_feeds_link(url: String) -> Result<(), String> {
    let url = fetch::web_url(&url).ok_or("bad-address")?;
    crate::open_url(url.as_str())
}

// A srcdoc frame inherits the app's image restrictions. Return raster data for an image in this article only,
// without widening the app's policy or sending cookies or a referrer to the publisher.
fn contains_image(html: &str, url: &str) -> bool {
    use quick_xml::{events::Event, Reader, XmlVersion};

    let mut reader = Reader::from_str(html);
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_unmatched_ends = true;
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) if AsRef::<str>::as_ref(&tag.name()) == "img" => {
                if tag.attributes().flatten().any(|a| AsRef::<str>::as_ref(&a.key) == "src"
                    && a.normalized_value(XmlVersion::Implicit1_0).is_ok_and(|src| src == url)) {
                    return true;
                }
            }
            Ok(Event::Eof) | Err(_) => return false,
            _ => {}
        }
    }
}

#[tauri::command]
pub async fn holmlet_feeds_image(app: AppHandle, article: i64, url: String) -> Result<String, String> {
    let source = fetch::web_url(&url).filter(|u| u.scheme() == "https").ok_or("bad-address")?;
    let item = commands::with(&app, |s| s.read_article(article, false))?.ok_or("not-found")?;
    if !contains_image(&item.cleaned().content, &url) {
        return Err("not-found".into());
    }
    let reply = fetch::client()?.get(source).send().await.map_err(crate::net_error)?;
    let mime = reply.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next()).unwrap_or_default().trim().to_ascii_lowercase();
    if !reply.status().is_success() || !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif") {
        return Err("failed".into());
    }
    let bytes = fetch::read_capped(reply, fetch::MAX_BYTES).await?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::store::Store;

    #[test]
    fn reading_cleans_content_and_marks_only_the_requested_article() {
        let mut db = Store::memory().unwrap();
        let id = db.add_feed("https://example.org/rss", 10).unwrap();
        let xml = r#"<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/"><channel>
          <title>News</title><link>https://example.org/</link>
          <item><guid>a</guid><title>First</title><link>https://example.org/posts/a</link>
          <description>Short</description><content:encoded><![CDATA[<script>bad()</script><p>Long</p>
          <img src="photo.png" onerror="bad()">]]></content:encoded>
          <enclosure url="https://example.org/a.mp3" type="audio/mpeg" length="123"/></item>
          <item><guid>b</guid><title>Second</title><description><![CDATA[<a href="other">More</a>]]></description></item>
          </channel></rss>"#;
        db.save(id, &fetch::parse(xml.as_bytes(), "https://example.org/rss").unwrap(), 11).unwrap();
        let first = db.article(id, "a").unwrap().unwrap();
        let second = db.article(id, "b").unwrap().unwrap();
        db.set_starred(first, true).unwrap();
        let item = db.read_article(first, true).unwrap().cleaned();
        assert_eq!(item.feed_title.as_deref(), Some("News"));
        assert_eq!(item.at, 11);
        assert!(item.starred && !item.images);
        assert_eq!(item.attachments[0].length, Some(123));
        assert!(item.content.contains("Long") && !item.content.contains("bad"));
        assert!(contains_image(&item.content, "https://example.org/posts/photo.png"));
        assert!(!contains_image(&item.content, "https://example.org/other"));
        let summary = db.read_article(second, false).unwrap().cleaned();
        assert!(summary.content.contains("https://example.org/other"), "{}", summary.content);
        assert_eq!(db.feeds().unwrap()[0].unread, 1);
        assert!(db.read_article(-1, true).is_err());
    }
}
