//! OPML subscriptions. A nested category belongs to its outermost folder.

use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer, XmlVersion};

use super::fetch;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub address: String,
    pub title: Option<String>,
    pub folder: Option<String>,
}

/// Ignore non-feed outlines and reject a broken document rather than importing a partial list.
pub fn read(xml: &str) -> Vec<Outline> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut feeds = Vec::new();
    let mut folder = None;
    let mut depth = 0usize;
    let mut body = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => match AsRef::<str>::as_ref(&tag.name()) {
                "body" => body = true,
                "outline" if body => {
                    let attr = |name: &str| {
                        let a = tag.attributes().flatten().find(|a| AsRef::<str>::as_ref(&a.key).eq_ignore_ascii_case(name))?;
                        let value = a.normalized_value(XmlVersion::Implicit1_0).ok()?.trim().to_owned();
                        (!value.is_empty()).then_some(value)
                    };
                    let title = attr("title").or_else(|| attr("text"));
                    if let Some(address) = attr("xmlUrl") {
                        if fetch::web_url(&address).is_some() {
                            feeds.push(Outline { title: title.filter(|t| t != &address), address, folder: folder.clone() });
                        }
                    } else if depth == 0 {
                        folder = title;
                    }
                    depth += 1;
                }
                _ => {}
            },
            Ok(Event::End(tag)) => match AsRef::<str>::as_ref(&tag.name()) {
                "body" => body = false,
                "outline" if body => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        folder = None;
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) if !body && depth == 0 => return feeds,
            Ok(Event::Eof) | Err(_) => return Vec::new(),
            _ => {}
        }
    }
}

pub fn write(feeds: &[Outline]) -> String {
    let mut writer = Writer::new_with_indent(Vec::new(), b' ', 2);
    // Writing to a Vec is infallible. Attribute values are escaped by quick-xml.
    writer.write_event(Event::Start(BytesStart::new("opml").with_attributes([("version", "2.0")]))).unwrap();
    writer.write_event(Event::Start(BytesStart::new("head"))).unwrap();
    writer.create_element("title").write_text_content(quick_xml::events::BytesText::new("Subscriptions")).unwrap();
    writer.write_event(Event::End(BytesEnd::new("head"))).unwrap();
    writer.write_event(Event::Start(BytesStart::new("body"))).unwrap();
    let mut folder = None;
    for feed in feeds {
        if folder != feed.folder.as_deref() {
            if folder.is_some() {
                writer.write_event(Event::End(BytesEnd::new("outline"))).unwrap();
            }
            folder = feed.folder.as_deref();
            if let Some(name) = folder {
                writer.write_event(Event::Start(BytesStart::new("outline").with_attributes([("text", name)]))).unwrap();
            }
        }
        let title = feed.title.as_deref().unwrap_or(&feed.address);
        let mut item = BytesStart::new("outline").with_attributes([("type", "rss"), ("text", title), ("xmlUrl", &feed.address)]);
        if feed.title.is_some() {
            item.push_attribute(("title", title));
        }
        writer.write_event(Event::Empty(item)).unwrap();
    }
    if folder.is_some() {
        writer.write_event(Event::End(BytesEnd::new("outline"))).unwrap();
    }
    writer.write_event(Event::End(BytesEnd::new("body"))).unwrap();
    writer.write_event(Event::End(BytesEnd::new("opml"))).unwrap();
    String::from_utf8(writer.into_inner()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::store::Store;

    #[test]
    fn feedly_categories_and_inoreader_subfolders() {
        let feedly = r#"<?xml version="1.0" encoding="UTF-8"?>
            <opml version="1.0"><head><title>Feedly subscriptions</title></head><body>
            <outline text="Tech &amp; Science" title="Tech &amp; Science">
            <outline type="rss" text="Lab" title="Lab" xmlUrl="https://lab.example/rss" htmlUrl="https://lab.example/"/>
            </outline></body></opml>"#;
        let inoreader = r#"<opml version="2.0"><head><title>Inoreader Subscriptions</title></head><body>
            <outline text="Tech &amp; Science"><outline text="Research">
            <outline type="rss" text="Lab" xmlUrl="https://lab.example/rss" htmlUrl="https://lab.example/" />
            </outline></outline></body></opml>"#;
        let expected = Outline { address: "https://lab.example/rss".into(), title: Some("Lab".into()), folder: Some("Tech & Science".into()) };
        for xml in [feedly, inoreader] {
            assert_eq!(read(xml), [expected.clone()]);
        }
    }

    #[test]
    fn netnewswire_export_and_round_trip() {
        let xml = r#"<opml version="2.0"><head><title>NetNewsWire</title></head><body>
            <outline text="Culture"><outline text="Books &amp; Arts" type="rss" xmlUrl="https://books.example/rss?a=1&amp;b=2"/></outline>
            <outline text="News" type="rss" xmlUrl="https://news.example/atom"/>
            <outline type="rss" xmlUrl="file:///ignored"/>
            </body></opml>"#;
        let mut feeds = read(xml);
        assert_eq!(feeds.len(), 2);
        assert_eq!(feeds[0].address, "https://books.example/rss?a=1&b=2");
        assert_eq!(feeds[0].title.as_deref(), Some("Books & Arts"));
        assert!(feeds[1].folder.is_none());
        feeds.push(Outline { address: "https://example.org/rss".into(), title: None, folder: Some("A \"quote\"".into()) });
        assert_eq!(read(&write(&feeds)), feeds);
        assert!(read("<opml><body><outline xmlUrl='https://x.example/'/>").is_empty());
    }

    #[test]
    fn importing_twice_keeps_the_first_folder_and_title() {
        let mut db = Store::memory().unwrap();
        let xml = r#"<opml version="2.0"><body>
            <outline text="Arts"><outline text="Books" xmlUrl="https://books.example/rss"/>
            <outline text="Films" xmlUrl="https://films.example/rss"/></outline>
            <outline text="Duplicate" xmlUrl="https://books.example/rss"/>
            </body></opml>"#;
        let feeds = read(xml);
        assert_eq!(db.import_opml(&feeds, 42).unwrap(), 2);
        assert_eq!(db.import_opml(&feeds, 43).unwrap(), 0);
        assert_eq!(db.export_opml().unwrap(), &feeds[..2]);
    }
}
