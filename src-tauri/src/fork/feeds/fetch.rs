//! Fetching one feed. The request is conditional, so a feed that has not changed costs the site one short "not modified" reply; the
//! reply is capped in size (counted after decompression) and in time; redirects are followed by hand, so a feed moved for good
//! (301 or 308 at every hop) gives its new address to keep; a feed the site says is gone (410) is reported as such, to be suspended.
//! The text's charset comes from the XML declaration (read by the parser) or, without one, from the reply's Content-Type.
//!
//! Every article gets an identifier that stays the same from one fetch to the next: its own (`guid` in RSS, `id` in Atom and JSON
//! Feed), or else its link, or else a hash of its title, date and summary.

use std::time::Duration;

use reqwest::header::{self, HeaderMap};
use reqwest::{StatusCode, Url};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The largest reply read, once decompressed.
pub const MAX_BYTES: usize = 5 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_HOPS: usize = 5;
const AGENT: &str = concat!("Holmlet/", env!("CARGO_PKG_VERSION"));
pub(super) const ACCEPT: &str = "application/rss+xml, application/atom+xml, application/feed+json, application/json;q=0.9, \
                      application/xml;q=0.9, text/xml;q=0.9, */*;q=0.5";

/// The client feeds are fetched with: redirects are followed by `fetch` itself.
pub fn client() -> Result<reqwest::Client, String> {
    builder().build().map_err(|_| "failed".to_string())
}

pub(crate) fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().timeout(TIMEOUT).user_agent(AGENT).redirect(reqwest::redirect::Policy::none())
}

/// What the site sent with the last copy of a feed, sent back so it can answer "not modified".
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validators {
    pub etag: Option<String>,
    pub modified: Option<String>,
}

#[derive(Debug)]
pub enum Outcome {
    /// Nothing changed since the copy the validators describe.
    NotModified,
    Fetched(Feed),
    /// The site says the feed is gone for good (410).
    Gone,
}

#[derive(Debug)]
pub struct Fetch {
    pub outcome: Outcome,
    /// The feed's new address, when every redirect on the way was permanent.
    pub moved_to: Option<String>,
    /// To send with the next fetch: the reply's, or the ones given when it sent none.
    pub validators: Validators,
    /// How long the site asks to wait before the next fetch (Cache-Control's max-age), in seconds.
    pub max_age: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    pub title: Option<String>,
    /// The site the feed belongs to.
    pub site: Option<String>,
    pub icon: Option<String>,
    /// How long the feed asks to wait between fetches (RSS `ttl`), in minutes.
    pub ttl: Option<u32>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub title: Option<String>,
    pub author: Option<String>,
    /// Seconds since 1970, UTC.
    pub published: Option<i64>,
    pub updated: Option<i64>,
    pub link: Option<String>,
    pub summary: Option<String>,
    /// The article's HTML as the feed gives it, cleaned before it is shown.
    pub content: Option<String>,
    pub attachments: Vec<Attachment>,
}

/// A file that comes with an article: a podcast's episode, an image.
#[derive(Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub url: String,
    pub mime: Option<String>,
    pub length: Option<u64>,
}

/// The same redirect rules for a site and its feeds.
pub(super) async fn request(client: &reqwest::Client, address: &str, known: &Validators, accept: &str) -> Result<(reqwest::Response, Url, Option<String>), String> {
    let mut url = web_url(address).ok_or("bad-address")?;
    let mut permanent = true;
    let mut hops = 0;
    let reply = loop {
        let mut request = client.get(url.clone()).header(header::ACCEPT, accept);
        if let Some(etag) = &known.etag {
            request = request.header(header::IF_NONE_MATCH, etag);
        }
        if let Some(modified) = &known.modified {
            request = request.header(header::IF_MODIFIED_SINCE, modified);
        }
        let reply = request.send().await.map_err(crate::net_error)?;
        let status = reply.status();
        if !status.is_redirection() || status == StatusCode::NOT_MODIFIED {
            break reply;
        }
        hops += 1;
        if hops > MAX_HOPS {
            return Err("redirects".into());
        }
        let location = reply.headers().get(header::LOCATION).and_then(|l| l.to_str().ok());
        url = location.and_then(|l| url.join(l).ok()).filter(|u| matches!(u.scheme(), "http" | "https")).ok_or("failed")?;
        permanent &= matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::PERMANENT_REDIRECT);
    };
    let moved_to = (hops > 0 && permanent).then(|| url.to_string());
    Ok((reply, url, moved_to))
}

/// Fetches the feed at `address`, sending `known` so an unchanged feed is not sent again. Errors: `bad-address`, `redirects` (more than
/// five), `not-found`, `denied`, `busy` (429 or 503), `too-large`, `not-a-feed`, `offline`, `failed`.
pub async fn fetch(client: &reqwest::Client, address: &str, known: &Validators) -> Result<Fetch, String> {
    let (reply, url, moved_to) = request(client, address, known, ACCEPT).await?;
    let headers = reply.headers().clone();
    let validators = Validators {
        etag: text(&headers, header::ETAG).or_else(|| known.etag.clone()),
        modified: text(&headers, header::LAST_MODIFIED).or_else(|| known.modified.clone()),
    };
    let max_age = text(&headers, header::CACHE_CONTROL).and_then(|c| max_age(&c));
    let outcome = match reply.status() {
        StatusCode::NOT_MODIFIED => Outcome::NotModified,
        StatusCode::GONE => Outcome::Gone,
        s if s.is_success() => {
            let body = read_capped(reply, MAX_BYTES).await?;
            let body = to_utf8(body, text(&headers, header::CONTENT_TYPE).as_deref());
            Outcome::Fetched(parse(&body, url.as_str())?)
        }
        StatusCode::NOT_FOUND => return Err("not-found".into()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err("denied".into()),
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => return Err("busy".into()),
        _ => return Err("failed".into()),
    };
    Ok(Fetch { outcome, moved_to, validators, max_age })
}

/// Reads a feed's text, with `base` the address it came from (relative links are made absolute against it).
pub fn parse(body: &[u8], base: &str) -> Result<Feed, String> {
    let feed = parse_source(body, base)?;
    let site = page_link(&feed.links);
    let icon = feed.icon.as_ref().or(feed.logo.as_ref()).map(|i| i.uri.clone());
    let entries = feed.entries.into_iter().map(entry).collect();
    Ok(Feed { title: feed.title.map(|t| t.content.trim().to_string()), site, icon, ttl: feed.ttl, entries })
}

pub(super) fn parse_source(body: &[u8], base: &str) -> Result<feed_rs::model::Feed, String> {
    let parser = feed_rs::parser::Builder::new()
        .base_uri(Some(base))
        // Called only for an article without an identifier of its own: left empty here, given one below.
        .id_generator(|_, _, _| String::new())
        .build();
    parser.parse(body).map_err(|_| "not-a-feed".to_string())
}

fn entry(e: feed_rs::model::Entry) -> Entry {
    let title = e.title.map(|t| t.content.trim().to_string()).filter(|t| !t.is_empty());
    let link = page_link(&e.links);
    let summary = e.summary.map(|s| s.content).filter(|s| !s.trim().is_empty());
    let published = e.published.map(|d| d.timestamp());
    let mut attachments: Vec<Attachment> = Vec::new();
    for l in e.links.iter().filter(|l| is_attachment(l)) {
        attachments.push(Attachment { url: l.href.clone(), mime: l.media_type.clone(), length: l.length });
    }
    for c in e.media.iter().flat_map(|m| &m.content) {
        if let Some(url) = &c.url {
            let url = url.to_string();
            if !attachments.iter().any(|a| a.url == url) {
                attachments.push(Attachment { url, mime: c.content_type.as_ref().map(|t| t.to_string()), length: c.size });
            }
        }
    }
    let id = if !e.id.trim().is_empty() {
        e.id.trim().to_string()
    } else if let Some(link) = &link {
        link.clone()
    } else {
        let seed = format!("{}\n{}\n{}", title.as_deref().unwrap_or(""), published.unwrap_or(0), summary.as_deref().unwrap_or(""));
        let hash = Sha256::digest(seed.as_bytes());
        format!("sha256:{}", hash[..16].iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    Entry {
        id,
        title,
        author: e.authors.first().map(|a| a.name.trim().to_string()).filter(|a| !a.is_empty()),
        published,
        updated: e.updated.map(|d| d.timestamp()),
        link,
        summary,
        content: e.content.and_then(|c| c.body).filter(|c| !c.trim().is_empty()),
        attachments,
    }
}

/// The page a feed or an article points to: its link without a `rel`, or with `rel="alternate"`, that is not a file.
fn page_link(links: &[feed_rs::model::Link]) -> Option<String> {
    links.iter().find(|l| matches!(l.rel.as_deref(), None | Some("alternate")) && !is_attachment(l)).map(|l| l.href.clone())
}

/// A file that comes with an article: Atom's `rel="enclosure"`, or a JSON Feed attachment (a link with a type and no `rel`).
fn is_attachment(link: &feed_rs::model::Link) -> bool {
    match link.rel.as_deref() {
        Some(rel) => rel == "enclosure",
        None => link.media_type.as_deref().is_some_and(|t| !t.contains("html")),
    }
}

pub(super) fn web_url(address: &str) -> Option<Url> {
    Url::parse(address.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https"))
}

fn text(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn max_age(cache_control: &str) -> Option<u64> {
    cache_control.split(',').find_map(|d| d.trim().strip_prefix("max-age=")).and_then(|s| s.trim_matches('"').parse().ok())
}

/// The body, at most `max` bytes. Content-Length is missing on chunked replies, so the bytes are counted as they arrive.
pub(super) async fn read_capped(mut reply: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    if reply.content_length().is_some_and(|n| n as usize > max) {
        return Err("too-large".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(crate::net_error)? {
        if body.len() + chunk.len() > max {
            return Err("too-large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The body in UTF-8 when only the Content-Type names its charset. An XML declaration that names one, and a byte order mark, are
/// left to the parser, which reads them.
pub(super) fn to_utf8(body: Vec<u8>, content_type: Option<&str>) -> Vec<u8> {
    let Some(label) = content_type.and_then(charset) else { return body };
    let Some(encoding) = encoding_rs::Encoding::for_label(label.as_bytes()) else { return body };
    if encoding == encoding_rs::UTF_8 || declares_encoding(&body) || encoding_rs::Encoding::for_bom(&body).is_some() {
        return body;
    }
    let (text, _) = encoding.decode_without_bom_handling(&body);
    text.into_owned().into_bytes()
}

fn charset(content_type: &str) -> Option<String> {
    content_type.split(';').skip(1).find_map(|p| {
        let (key, value) = p.split_once('=')?;
        key.trim().eq_ignore_ascii_case("charset").then(|| value.trim().trim_matches('"').to_string())
    })
}

/// Whether the text opens with an XML declaration that names its encoding.
fn declares_encoding(body: &[u8]) -> bool {
    let head = &body[..body.len().min(256)];
    let head = String::from_utf8_lossy(head);
    let head = head.trim_start();
    head.starts_with("<?xml") && head.split("?>").next().is_some_and(|d| d.contains("encoding"))
}

#[cfg(test)]
mod tests;
