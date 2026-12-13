use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use super::*;

const RSS2: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel><title> Blog </title><link>https://example.com/</link><ttl>60</ttl>
<image><url>https://example.com/logo.png</url><title>Blog</title><link>https://example.com/</link></image>
<item><title>With a guid</title><link>https://example.com/1</link><guid isPermaLink="false">post-1</guid>
<pubDate>Sat, 12 Dec 2026 09:00:00 GMT</pubDate><dc:creator>Ada</dc:creator><description>Short</description>
<content:encoded><![CDATA[<p>Long <b>text</b></p>]]></content:encoded>
<enclosure url="https://example.com/1.mp3" type="audio/mpeg" length="1234"/></item>
<item><title>Without a guid</title><link>https://example.com/2</link><pubDate>not a date</pubDate></item>
<item><description>Neither guid nor link</description></item>
</channel></rss>"#;

const RSS1: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/">
<channel rdf:about="https://example.org/"><title>RDF site</title><link>https://example.org/</link><description>d</description></channel>
<item rdf:about="https://example.org/a"><title>First</title><link>https://example.org/a</link></item>
</rdf:RDF>"#;

const RSS091: &str = r#"<?xml version="1.0"?><rss version="0.91"><channel><title>Old</title><link>https://old.example/</link>
<description>d</description><language>en</language><item><title>Old post</title><link>https://old.example/p</link></item></channel></rss>"#;

const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom"><title>Atom site</title><id>urn:site</id><updated>2026-12-13T09:00:00Z</updated>
<link href="https://atom.example/" rel="alternate"/><link href="https://atom.example/feed" rel="self"/>
<entry><title>Entry</title><id>urn:entry:1</id><updated>2026-12-13T09:00:00Z</updated><published>2026-12-12T08:00:00Z</published>
<author><name>Bea</name></author><link href="/posts/1" rel="alternate"/><link href="/files/1.ogg" rel="enclosure" type="audio/ogg" length="99"/>
<content type="html">&lt;p&gt;Hi&lt;/p&gt;</content></entry></feed>"#;

const JSON: &str = r#"{"version":"https://jsonfeed.org/version/1.1","title":"Notes","home_page_url":"https://notes.example/",
"items":[{"id":"n1","title":"Note","url":"https://notes.example/n1","content_html":"<p>Body</p>","summary":"Sum",
"date_published":"2026-12-13T10:00:00+01:00","authors":[{"name":"Cy"}],
"attachments":[{"url":"https://notes.example/n1.mp3","mime_type":"audio/mpeg","size_in_bytes":5}]}]}"#;

#[test]
fn every_format_reads() {
    let rss = parse(RSS2.as_bytes(), "https://example.com/feed").unwrap();
    assert_eq!(rss.title.as_deref(), Some("Blog"));
    assert_eq!(rss.site.as_deref(), Some("https://example.com/"));
    assert_eq!(rss.icon.as_deref(), Some("https://example.com/logo.png"));
    assert_eq!(rss.ttl, Some(60));
    let first = &rss.entries[0];
    assert_eq!(first.id, "post-1");
    assert_eq!(first.author.as_deref(), Some("Ada"));
    assert_eq!(first.published, Some(1_797_066_000));
    assert_eq!(first.summary.as_deref(), Some("Short"));
    assert_eq!(first.content.as_deref(), Some("<p>Long <b>text</b></p>"));
    assert_eq!(first.attachments, vec![Attachment { url: "https://example.com/1.mp3".into(), mime: Some("audio/mpeg".into()), length: Some(1234) }]);

    let rdf = parse(RSS1.as_bytes(), "https://example.org/rss").unwrap();
    assert_eq!(rdf.entries[0].title.as_deref(), Some("First"));
    assert_eq!(rdf.entries[0].link.as_deref(), Some("https://example.org/a"));
    assert!(!rdf.entries[0].id.is_empty());

    let old = parse(RSS091.as_bytes(), "https://old.example/rss").unwrap();
    assert_eq!(old.entries[0].id, "https://old.example/p");

    let atom = parse(ATOM.as_bytes(), "https://atom.example/feed").unwrap();
    assert_eq!(atom.site.as_deref(), Some("https://atom.example/"));
    let entry = &atom.entries[0];
    assert_eq!(entry.id, "urn:entry:1");
    assert_eq!(entry.link.as_deref(), Some("https://atom.example/posts/1"));
    assert_eq!(entry.author.as_deref(), Some("Bea"));
    assert_eq!(entry.published, Some(1_797_062_400));
    assert_eq!(entry.attachments[0].url, "https://atom.example/files/1.ogg");

    let json = parse(JSON.as_bytes(), "https://notes.example/feed.json").unwrap();
    assert_eq!(json.site.as_deref(), Some("https://notes.example/"));
    let note = &json.entries[0];
    assert_eq!((note.id.as_str(), note.content.as_deref(), note.summary.as_deref()), ("n1", Some("<p>Body</p>"), Some("Sum")));
    assert_eq!(note.published, Some(1_797_152_400));
    assert_eq!(note.attachments[0].mime.as_deref(), Some("audio/mpeg"));
}

#[test]
fn an_article_without_an_identifier_gets_one_that_stays() {
    let feed = parse(RSS2.as_bytes(), "https://example.com/feed").unwrap();
    assert_eq!(feed.entries[1].id, "https://example.com/2");
    let hashed = &feed.entries[2].id;
    assert!(hashed.starts_with("sha256:") && hashed.len() == 7 + 32, "{hashed}");
    assert_eq!(&parse(RSS2.as_bytes(), "https://example.com/feed").unwrap().entries[2].id, hashed);
}

#[test]
fn a_date_that_does_not_read_is_left_out() {
    let feed = parse(RSS2.as_bytes(), "https://example.com/feed").unwrap();
    assert_eq!(feed.entries[1].published, None);
    assert_eq!(feed.entries[1].title.as_deref(), Some("Without a guid"));
}

#[test]
fn a_cut_feed_is_not_a_feed() {
    let cut = &RSS2[..RSS2.len() / 2];
    assert_eq!(parse(cut.as_bytes(), "https://example.com/feed").unwrap_err(), "not-a-feed");
    assert_eq!(parse(b"<html><body>Hello</body></html>", "https://example.com/").unwrap_err(), "not-a-feed");
}

#[test]
fn latin1_reads_from_its_declaration_or_its_content_type() {
    let declared = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss version=\"2.0\"><channel><title>Caf\xe9</title>\
        <item><title>No\xebl</title><guid>1</guid></item></channel></rss>";
    let feed = parse(&to_utf8(declared.to_vec(), Some("text/xml; charset=ISO-8859-1")), "https://x.example/").unwrap();
    assert_eq!(feed.title.as_deref(), Some("Caf\u{e9}"));
    assert_eq!(feed.entries[0].title.as_deref(), Some("No\u{eb}l"));

    let undeclared = b"<rss version=\"2.0\"><channel><title>Caf\xe9</title></channel></rss>";
    let feed = parse(&to_utf8(undeclared.to_vec(), Some("application/rss+xml; charset=\"iso-8859-1\"")), "https://x.example/").unwrap();
    assert_eq!(feed.title.as_deref(), Some("Caf\u{e9}"));
}

#[test]
fn max_age_reads_from_cache_control() {
    assert_eq!(max_age("public, max-age=1800"), Some(1800));
    assert_eq!(max_age("no-cache"), None);
}

/// A server on this PC that answers each path with its canned reply, and keeps the requests it got.
struct Server {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn serve(routes: Vec<(&'static str, Vec<u8>)>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut buf = [0; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            let request = String::from_utf8_lossy(&request).into_owned();
            let path = request.split_whitespace().nth(1).unwrap_or("").to_string();
            seen.lock().unwrap().push(request);
            let reply = routes.iter().find(|(p, _)| *p == path).map(|(_, r)| r.clone());
            let _ = stream.write_all(&reply.unwrap_or_else(|| reply_with("404 Not Found", "", b"")));
        }
    });
    Server { base, requests }
}

fn reply_with(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut reply = format!("HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).into_bytes();
    reply.extend_from_slice(body);
    reply
}

fn run(server: &Server, path: &str, known: &Validators) -> Result<Fetch, String> {
    let client = builder().no_proxy().build().unwrap();
    tauri::async_runtime::block_on(fetch(&client, &format!("{}{path}", server.base), known))
}

#[test]
fn a_fetch_sends_what_it_knows_and_keeps_what_it_gets() {
    let server = serve(vec![
        ("/feed", reply_with("200 OK", "ETag: \"v2\"\r\nLast-Modified: Sun, 13 Dec 2026 09:00:00 GMT\r\nCache-Control: max-age=900\r\n", RSS2.as_bytes())),
        ("/same", reply_with("304 Not Modified", "", b"")),
    ]);
    let got = run(&server, "/feed", &Validators::default()).unwrap();
    assert!(matches!(&got.outcome, Outcome::Fetched(f) if f.entries.len() == 3));
    assert_eq!(got.validators, Validators { etag: Some("\"v2\"".into()), modified: Some("Sun, 13 Dec 2026 09:00:00 GMT".into()) });
    assert_eq!(got.max_age, Some(900));
    assert_eq!(got.moved_to, None);

    let same = run(&server, "/same", &got.validators).unwrap();
    assert!(matches!(same.outcome, Outcome::NotModified));
    assert_eq!(same.validators, got.validators);
    let request = server.requests.lock().unwrap().last().unwrap().to_ascii_lowercase();
    assert!(request.contains("if-none-match: \"v2\""), "{request}");
    assert!(request.contains("if-modified-since: sun, 13 dec 2026 09:00:00 gmt"), "{request}");
    assert!(request.contains("user-agent: holmlet/"), "{request}");
}

#[test]
fn a_feed_moved_for_good_gives_its_new_address() {
    let server = serve(vec![
        ("/old", reply_with("301 Moved Permanently", "Location: /new\r\n", b"")),
        ("/new", reply_with("200 OK", "", ATOM.as_bytes())),
        ("/for-now", reply_with("302 Found", "Location: /new\r\n", b"")),
        ("/loop", reply_with("308 Permanent Redirect", "Location: /loop\r\n", b"")),
    ]);
    let moved = run(&server, "/old", &Validators::default()).unwrap();
    assert_eq!(moved.moved_to, Some(format!("{}/new", server.base)));
    assert!(matches!(moved.outcome, Outcome::Fetched(_)));
    assert_eq!(run(&server, "/for-now", &Validators::default()).unwrap().moved_to, None);
    assert_eq!(run(&server, "/loop", &Validators::default()).unwrap_err(), "redirects");
}

#[test]
fn a_gone_feed_and_errors_are_told_apart() {
    let server = serve(vec![
        ("/gone", reply_with("410 Gone", "", b"")),
        ("/busy", reply_with("429 Too Many Requests", "", b"")),
        ("/page", reply_with("200 OK", "Content-Type: text/html\r\n", b"<html><body>Not a feed</body></html>")),
    ]);
    assert!(matches!(run(&server, "/gone", &Validators::default()).unwrap().outcome, Outcome::Gone));
    assert_eq!(run(&server, "/missing", &Validators::default()).unwrap_err(), "not-found");
    assert_eq!(run(&server, "/busy", &Validators::default()).unwrap_err(), "busy");
    assert_eq!(run(&server, "/page", &Validators::default()).unwrap_err(), "not-a-feed");
    assert_eq!(run(&server, "ftp://x", &Validators::default()).unwrap_err(), "bad-address");
}

#[test]
fn a_compressed_feed_reads_and_a_huge_one_is_refused() {
    use flate2::{write::GzEncoder, Compression};
    let gzip = |body: &[u8]| {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(body).unwrap();
        encoder.finish().unwrap()
    };
    let server = serve(vec![
        ("/gzip", reply_with("200 OK", "Content-Encoding: gzip\r\n", &gzip(RSS2.as_bytes()))),
        ("/bomb", reply_with("200 OK", "Content-Encoding: gzip\r\n", &gzip(&vec![b' '; MAX_BYTES + 1]))),
    ]);
    assert!(matches!(run(&server, "/gzip", &Validators::default()).unwrap().outcome, Outcome::Fetched(_)));
    assert_eq!(run(&server, "/bomb", &Validators::default()).unwrap_err(), "too-large");
}
