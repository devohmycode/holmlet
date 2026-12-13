//! Find feeds advertised by a site, falling back to common paths only when it has no alternate links.

use std::collections::HashSet;

use feed_rs::model::FeedType;
use quick_xml::{events::Event, Reader, XmlVersion};
use reqwest::{header, Client, Url};
use serde::Serialize;

use super::fetch;

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub url: String,
    pub title: Option<String>,
    pub format: &'static str,
}

const PATHS: [&str; 6] = ["/feed", "/rss", "/rss.xml", "/atom.xml", "/index.xml", "/feed.json"];

pub async fn discover(address: &str) -> Result<Vec<Candidate>, String> {
    let client = fetch::client()?;
    let address = fetch::web_url(address).ok_or("bad-address")?;
    let (url, body) = match download(&client, &address).await {
        Ok(page) => page,
        Err(e) if e == "not-found" => (address.clone(), Vec::new()),
        Err(e) => return Err(e),
    };
    if let Some(feed) = candidate(&address, &body) {
        return Ok(vec![feed]);
    }
    let links = alternates(&url, &String::from_utf8_lossy(&body));
    if !links.is_empty() {
        return Ok(links);
    }

    let mut found = Vec::new();
    for path in PATHS {
        let probe = url.join(path).map_err(|_| "bad-address")?;
        if probe == url {
            continue;
        }
        if let Ok((target, bytes)) = download(&client, &probe).await {
            if let Some(feed) = candidate(&target, &bytes) {
                if !found.iter().any(|f: &Candidate| f.url == feed.url) {
                    found.push(feed);
                }
            }
        }
    }
    Ok(found)
}

async fn download(client: &Client, url: &Url) -> Result<(Url, Vec<u8>), String> {
    let accept = format!("{}, text/html", fetch::ACCEPT);
    let (reply, target, _) = fetch::request(client, url.as_str(), &Default::default(), &accept).await?;
    if !reply.status().is_success() {
        return Err(match reply.status().as_u16() {
            404 => "not-found",
            401 | 403 => "denied",
            429 | 503 => "busy",
            _ => "failed",
        }.into());
    }
    let content_type = reply.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let bytes = fetch::read_capped(reply, fetch::MAX_BYTES).await?;
    Ok((target, fetch::to_utf8(bytes, content_type.as_deref())))
}

fn candidate(url: &Url, bytes: &[u8]) -> Option<Candidate> {
    let feed = fetch::parse_source(bytes, url.as_str()).ok()?;
    let format = match feed.feed_type {
        FeedType::Atom => "atom",
        FeedType::JSON => "json",
        _ => "rss",
    };
    Some(Candidate { url: url.to_string(), title: feed.title.map(|t| t.content.trim().to_owned()), format })
}

fn alternates(page: &Url, html: &str) -> Vec<Candidate> {
    // Let the HTML parser handle unquoted attributes, comments and scripts. Only link and base tags survive.
    let fragment = ammonia::Builder::new()
        .tags(HashSet::from(["link", "base"]))
        .add_tag_attributes("link", &["rel", "href", "type", "title"])
        .add_tag_attributes("base", &["href"])
        .link_rel(None)
        .clean(html)
        .to_string();
    let mut reader = Reader::from_str(&fragment);
    let mut base = None;
    let mut links = Vec::new();
    loop {
        let tag = match reader.read_event() {
            Ok(Event::Start(t)) => t,
            Ok(Event::Eof) | Err(_) => break,
            _ => continue,
        };
        let attr = |key: &str| {
            let a = tag.attributes().flatten().find(|a| AsRef::<str>::as_ref(&a.key) == key)?;
            Some(a.normalized_value(XmlVersion::Implicit1_0).ok()?.trim().to_owned())
        };
        let Some(href) = attr("href").filter(|h| !h.is_empty()) else { continue };
        if AsRef::<str>::as_ref(&tag.name()) == "base" {
            if base.is_none() {
                base = page.join(&href).ok();
            }
            continue;
        }
        if !attr("rel").is_some_and(|s| s.split_ascii_whitespace().any(|r| r.eq_ignore_ascii_case("alternate"))) {
            continue;
        }
        let mime = attr("type").unwrap_or_default().to_ascii_lowercase();
        let format = match mime.split(';').next().unwrap_or_default().trim() {
            "application/rss+xml" => "rss",
            "application/atom+xml" => "atom",
            "application/feed+json" | "application/json" => "json",
            _ => continue,
        };
        links.push((href, attr("title"), format));
    }
    let mut seen = HashSet::new();
    links.into_iter().filter_map(|(href, title, format)| {
        let url = base.as_ref().unwrap_or(page).join(&href).ok()?;
        (matches!(url.scheme(), "http" | "https") && seen.insert(url.clone())).then(|| Candidate { url: url.into(), title, format })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::test_server::{reply_with, serve};

    const RSS: &[u8] = br#"<rss version="2.0"><channel><title>News</title><link>https://example.org/</link></channel></rss>"#;

    #[test]
    fn advertised_links_are_absolute_and_do_not_need_probes() {
        let page = br#"<html><head><base href="/blog/"><link rel="alternate" type="application/rss+xml" href="news?a=1&amp;b=2" title="A &amp; B">
            <LINK REL=Alternate TYPE="application/atom+xml; charset=utf-8" href="/atom">
            <link rel=alternate type="application/json" href="/json"><link rel=alternate type="application/feed+json" href="/json">
            <link rel=stylesheet type="application/json" href="/ignore"></head></html>"#;
        let server = serve(vec![("/", reply_with("200 OK", "", page))]);
        let feeds = tauri::async_runtime::block_on(discover(&server.base)).unwrap();
        assert_eq!(feeds.iter().map(|f| f.format).collect::<Vec<_>>(), ["rss", "atom", "json"]);
        assert_eq!(feeds[0].url, format!("{}/blog/news?a=1&b=2", server.base));
        assert_eq!(feeds[0].title.as_deref(), Some("A & B"));
        assert_eq!(server.requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn only_readable_feeds_at_the_site_root() {
        let server = serve(vec![
            ("/posts/today", reply_with("200 OK", "", b"<html>No links</html>")),
            ("/rss", reply_with("200 OK", "", b"not a feed")),
            ("/index.xml", reply_with("200 OK", "", RSS)),
        ]);
        let feeds = tauri::async_runtime::block_on(discover(&format!("{}/posts/today", server.base))).unwrap();
        assert_eq!(feeds.len(), 1);
        assert_eq!(feeds[0].url, format!("{}/index.xml", server.base));
        assert_eq!(feeds[0].title.as_deref(), Some("News"));
    }

    #[test]
    fn a_feed_itself_needs_one_request() {
        let server = serve(vec![("/news", reply_with("200 OK", "", RSS))]);
        let url = format!("{}/news", server.base);
        let feeds = tauri::async_runtime::block_on(discover(&url)).unwrap();
        assert_eq!(feeds.len(), 1);
        assert_eq!(feeds[0].url, url);
        assert_eq!(feeds[0].format, "rss");
        assert_eq!(server.requests.lock().unwrap().len(), 1);
    }
}
