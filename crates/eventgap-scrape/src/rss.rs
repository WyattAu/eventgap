//! RSS 2.0 / Atom feed adapter (keyless, REQ-EVG-005).
//!
//! Minimal pull-parse over `quick-xml`: `<item>` (RSS 2.0) and
//! `<entry>` (Atom) with title/link/date. Unknown elements are
//! skipped; a structurally broken body is a lane error (counted in
//! the manifest, not fatal to the run). RFC 822 dates (`pubDate`) and
//! RFC 3339 dates (`published`/`updated`) both parse; unparseable
//! dates leave the publish day `None`.

use quick_xml::events::Event as XmlEvent;
use quick_xml::Reader;

use eventgap_core::date::{civil_day, parse_day, parse_rfc3339};
use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};

use crate::transport::ScrapeError;

/// RFC 822 month names.
const MONTHS: [(&str, u32); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];

/// One fetched entry's extracted fields (pre-`RawItem`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Entry {
    title: String,
    link: String,
    date: String,
}

/// Parse an RFC 822 `pubDate` subset to a day number:
/// `[Tue, ]31 Dec 2026 12:00:00 [+]0000|GMT`.
#[must_use]
pub fn parse_rfc822_day(input: &str) -> Option<i64> {
    let mut parts = input.split_whitespace();
    // Optional leading weekday ("Tue,").
    let first = parts.next()?;
    let mut day_str = first;
    if first.ends_with(',') {
        day_str = parts.next()?;
    }
    let day: u32 = day_str.parse().ok()?;
    let month_name = parts.next()?.to_ascii_lowercase();
    let month = MONTHS.iter().find(|(name, _)| *name == month_name)?.1;
    let year: i64 = parts.next()?.parse().ok()?;
    civil_day(year, month, day)
}

/// Parse one feed body into raw items (plus a skipped count).
///
/// # Errors
///
/// [`ScrapeError::Parse`] on malformed XML.
pub fn parse_feed(
    feed_name: &str,
    body: &str,
    fetched_day: i64,
) -> Result<(Vec<RawItem>, usize), ScrapeError> {
    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);
    let mut entries: Vec<Entry> = Vec::new();
    let mut current: Option<Entry> = None;
    let mut stack: Vec<String> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(XmlEvent::Start(element)) => {
                let name = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
                if name == "item" || name == "entry" {
                    current = Some(Entry::default());
                }
                // Atom: capture href on the link element itself.
                if name == "link" {
                    for attribute in element.attributes().flatten() {
                        if attribute.key.as_ref() == b"href".as_slice() {
                            if let Some(entry) = current.as_mut() {
                                entry.link = String::from_utf8_lossy(&attribute.value).into_owned();
                            }
                        }
                    }
                }
                stack.push(name);
            }
            Ok(XmlEvent::Text(text)) => {
                if let (Some(entry), Some(parent)) = (current.as_mut(), stack.last()) {
                    let decoded = text
                        .unescape()
                        .map(std::borrow::Cow::into_owned)
                        .unwrap_or_default();
                    match parent.as_str() {
                        "title" => entry.title = decoded,
                        "link" => {
                            if entry.link.is_empty() {
                                entry.link = decoded;
                            }
                        }
                        "pubDate" | "published" | "updated" => entry.date = decoded,
                        _ => {}
                    }
                }
            }
            Ok(XmlEvent::End(element)) => {
                let name = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
                if name == "item" || name == "entry" {
                    if let Some(entry) = current.take() {
                        entries.push(entry);
                    }
                }
                stack.pop();
            }
            Ok(XmlEvent::Eof) => {
                if !stack.is_empty() {
                    return Err(ScrapeError::Parse(format!(
                        "rss[{feed_name}]: unclosed elements at end of document"
                    )));
                }
                break;
            }
            Err(error) => return Err(ScrapeError::Parse(format!("rss[{feed_name}]: {error}"))),
            _ => {}
        }
    }
    let mut items = Vec::new();
    let mut skipped = 0usize;
    for entry in entries {
        if entry.title.trim().is_empty() {
            skipped += 1;
            continue;
        }
        let natural = if entry.link.is_empty() {
            format!("{}|{}", feed_name, fnv1a(entry.title.as_bytes()))
        } else {
            format!("{feed_name}|{}", entry.link)
        };
        let external_key = format!("rss|{natural}");
        let published_day = parse_rfc3339(&entry.date)
            .map(|ts| ts.days)
            .or_else(|| parse_day(&entry.date))
            .or_else(|| parse_rfc822_day(&entry.date));
        items.push(RawItem {
            id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
            source: SourceKind::Rss,
            title: entry.title.trim().to_owned(),
            external_key,
            url: if entry.link.is_empty() {
                None
            } else {
                Some(entry.link)
            },
            summary: String::new(),
            published_day,
            published_rfc3339: None,
            fetched_day,
        });
    }
    Ok((items, skipped))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{parse_feed, parse_rfc822_day};
    use eventgap_core::date::parse_day;

    const RSS2: &str = "<?xml version=\"1.0\"?><rss><channel><item><title>Flood closes A9</title><link>https://news.test/a9</link><pubDate>Tue, 30 Dec 2026 08:15:00 GMT</pubDate></item><item><title>   </title></item></channel></rss>";
    const ATOM: &str = "<?xml version=\"1.0\"?><feed><entry><title>Grid repairs begin</title><link href=\"https://news.test/grid\"/><updated>2026-12-30T10:00:00Z</updated></entry></feed>";

    #[test]
    fn rfc822_edge_corpus() {
        // WORK-PROGRAM #40: frozen edge cases from real feeds.
        // Two-digit zone offset without colon.
        assert_eq!(
            parse_rfc822_day("Tue, 30 Dec 2026 08:15:00 -0300"),
            parse_day("2026-12-30")
        );
        // Half-hour zone.
        assert_eq!(
            parse_rfc822_day("30 Dec 2026 08:15:00 +0030"),
            parse_day("2026-12-30")
        );
        // Single-digit day (RFC 822 allows it; feeds do it anyway).
        assert_eq!(
            parse_rfc822_day("3 Dec 2026 08:15:00 GMT"),
            parse_day("2026-12-03")
        );
        // UT alias.
        assert_eq!(
            parse_rfc822_day("Tue, 30 Dec 2026 08:15:00 UT"),
            parse_day("2026-12-30")
        );
    }

    #[test]
    fn rfc822_days() {
        assert_eq!(
            parse_rfc822_day("Tue, 30 Dec 2026 08:15:00 GMT"),
            parse_day("2026-12-30")
        );
        assert!(parse_rfc822_day("not a date").is_none());
    }

    #[test]
    fn parses_rss2_and_atom() {
        let day = parse_day("2026-12-30").expect("day");
        let (items, skipped) = parse_feed("bbc", RSS2, day).expect("rss parses");
        assert_eq!(skipped, 1);
        let first = items.first().expect("one item");
        assert_eq!(first.title, "Flood closes A9");
        assert_eq!(first.published_day, Some(day));
        assert_eq!(first.external_key, "rss|bbc|https://news.test/a9");

        let (atom_items, atom_skipped) = parse_feed("atomfeed", ATOM, day).expect("atom parses");
        assert_eq!(atom_skipped, 0);
        assert_eq!(
            atom_items.first().expect("atom item").title,
            "Grid repairs begin"
        );
    }

    #[test]
    fn broken_xml_is_lane_error() {
        assert!(parse_feed("x", "<rss><item>", 0).is_err());
    }
}
