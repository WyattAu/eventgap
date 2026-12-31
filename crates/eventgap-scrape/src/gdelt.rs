//! GDELT 2.0 document API adapter (keyless, REQ-EVG-005).
//!
//! Doc API: `GET https://api.gdeltproject.org/api/v2/doc/doc?query=…`
//! with `mode=ArtList&format=json`. Bodies are JSON article lists;
//! `seendate` is `YYYYMMDDTHHMMSSZ`, reformatted to RFC 3339 and
//! parsed through the total core parser. Unparseable rows are
//! skipped (counted in the manifest), never fatal.

use std::fmt::Write as _;

use serde::Deserialize;

use eventgap_core::date::parse_rfc3339;
use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};

use crate::transport::ScrapeError;

/// The doc-API base URL.
pub const DOC_API: &str = "https://api.gdeltproject.org/api/v2/doc/doc";

/// One article row from the `ArtList` response (only the fields we
/// keep; serde defaults tolerate drift).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct GdeltArticle {
    /// Article URL (the natural key).
    #[serde(default)]
    pub url: String,
    /// Article title.
    #[serde(default)]
    pub title: String,
    /// Seen date, `YYYYMMDDTHHMMSSZ`.
    #[serde(default)]
    pub seendate: String,
    /// Publishing domain.
    #[serde(default)]
    pub domain: String,
}

/// Response envelope.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
struct ArtList {
    #[serde(default)]
    articles: Vec<GdeltArticle>,
}

/// Percent-encode a query for the doc API: keep RFC 3986 unreserved,
/// percent-encode everything else.
#[must_use]
pub fn encode_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    for &byte in query.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// Build the `ArtList` URL for one query.
#[must_use]
pub fn article_url(query: &str, timespan: &str, maxrecords: u32) -> String {
    format!(
        "{DOC_API}?query={}&mode=ArtList&maxrecords={maxrecords}&format=json&timespan={timespan}",
        encode_query(query)
    )
}

/// Reformat GDELT's `YYYYMMDDTHHMMSSZ` to RFC 3339.
#[must_use]
fn seendate_to_rfc3339(seen: &str) -> Option<String> {
    let bytes = seen.as_bytes();
    if bytes.len() != 16 {
        return None;
    }
    if bytes.get(8).copied() != Some(b'T') || bytes.get(15).copied() != Some(b'Z') {
        return None;
    }
    for idx in [0usize, 1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14] {
        if !bytes.get(idx).is_some_and(u8::is_ascii_digit) {
            return None;
        }
    }
    let part = |a: usize, b: usize| -> Option<&str> { seen.get(a..b) };
    Some(format!(
        "{}-{}-{}T{}:{}:{}Z",
        part(0, 4)?,
        part(4, 6)?,
        part(6, 8)?,
        part(9, 11)?,
        part(11, 13)?,
        part(13, 15)?
    ))
}

/// Parse one `ArtList` body into raw items. Skipped-row count is
/// returned alongside for the manifest.
///
/// # Errors
///
/// [`ScrapeError::Parse`] when the body is not the expected JSON
/// shape at the top level.
pub fn parse_articles(body: &str, fetched_day: i64) -> Result<(Vec<RawItem>, usize), ScrapeError> {
    let list: ArtList = serde_json::from_str(body)
        .map_err(|e| ScrapeError::Parse(format!("gdelt artlist: {e}")))?;
    let mut items = Vec::new();
    let mut skipped = 0usize;
    for article in list.articles {
        if article.url.is_empty() || article.title.trim().is_empty() {
            skipped += 1;
            continue;
        }
        let published = seendate_to_rfc3339(&article.seendate)
            .and_then(|rfc| parse_rfc3339(&rfc).map(|ts| (rfc, ts.days)));
        let Some((rfc3339, published_day)) = published else {
            skipped += 1;
            continue;
        };
        let external_key = format!("gdelt|{}", article.url);
        items.push(RawItem {
            id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
            source: SourceKind::Gdelt,
            title: article.title.trim().to_owned(),
            external_key,
            url: Some(article.url.clone()),
            summary: format!("domain: {}", article.domain),
            published_day: Some(published_day),
            published_rfc3339: Some(rfc3339),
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
    use super::{article_url, encode_query, parse_articles, seendate_to_rfc3339};
    use eventgap_core::date::to_rfc3339_utc;

    #[test]
    fn encodes_queries() {
        assert_eq!(encode_query("supply chain UK"), "supply+chain+UK");
        assert_eq!(encode_query("a&b"), "a%26b");
    }

    #[test]
    fn builds_artlist_url() {
        let url = article_url("flood wales", "24H", 75);
        assert!(url.starts_with("https://api.gdeltproject.org/api/v2/doc/doc?query=flood+wales"));
        assert!(url.contains("mode=ArtList"));
    }

    #[test]
    fn seendate_reformats_or_rejects() {
        assert_eq!(
            seendate_to_rfc3339("20261231T120000Z").as_deref(),
            Some("2026-12-31T12:00:00Z")
        );
        assert!(seendate_to_rfc3339("nope").is_none());
    }

    #[test]
    fn parses_fixture() {
        let body = r#"{"articles":[{"url":"https://e.test/1","title":"Flood hits grid","seendate":"20261230T090000Z","domain":"e.test"},{"url":"","title":"skip me"},{"title":"no url"}]}"#;
        let (items, skipped) = parse_articles(body, 20_000).expect("parses");
        assert_eq!(skipped, 2);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].published_rfc3339.as_deref(),
            Some("2026-12-30T09:00:00Z")
        );
        assert_eq!(
            to_rfc3339_utc(items[0].published_day.expect("day"), 0),
            "2026-12-30T00:00:00Z"
        );
    }
}
