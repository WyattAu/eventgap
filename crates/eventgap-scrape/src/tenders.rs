//! Contracts Finder notices-search adapter (keyless, REQ-EVG-005).
//!
//! `POST https://www.contractsfinder.service.gov.uk/api/rest/2/notices/
//! search` with `{"keyword": …, "page": 1}`. Responses are parsed
//! tolerantly (serde defaults, items missing id/title are skipped) —
//! the API is a live service and the manifest records drift rather
//! than failing the run.

use serde::Deserialize;

use eventgap_core::date::{civil_day, parse_rfc3339};
use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};

use crate::transport::{Fetcher, Method, ScrapeError};

/// Search API URL.
pub const SEARCH_URL: &str = "https://www.contractsfinder.service.gov.uk/api/rest/2/notices/search";

/// One procurement notice (fields we keep).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct TenderNotice {
    /// Notice id (natural key).
    #[serde(default)]
    pub id: String,
    /// Notice title.
    #[serde(default)]
    pub title: String,
    /// Buying organisation.
    #[serde(default)]
    pub buyer_name: String,
    /// Submission deadline, RFC 3339 or `DD/MM/YYYY`.
    #[serde(default)]
    pub deadline_date: String,
    /// Publication date, RFC 3339 or `DD/MM/YYYY`.
    #[serde(default)]
    pub published_date: String,
}

/// Response envelope.
#[derive(Debug, Clone, PartialEq, Deserialize, Default)]
struct NoticeSearchResponse {
    #[serde(default)]
    results: Vec<TenderNotice>,
}

/// Parse a day from `DD/MM/YYYY` (Contracts Finder's format).
#[must_use]
pub fn parse_slash_day(input: &str) -> Option<i64> {
    let mut parts = input.split('/');
    let day: u32 = parts.next()?.trim().parse().ok()?;
    let month: u32 = parts.next()?.trim().parse().ok()?;
    let year: i64 = parts.next()?.trim().parse().ok()?;
    civil_day(year, month, day)
}

/// Parse a date in either supported format to `days`.
#[must_use]
fn parse_any_day(input: &str) -> Option<i64> {
    parse_rfc3339(input)
        .map(|ts| ts.days)
        .or_else(|| parse_slash_day(input))
}

/// Parse one notices-search body (tolerantly).
///
/// # Errors
///
/// [`ScrapeError::Parse`] when the body is not JSON.
pub fn parse_notices(body: &str) -> Result<(Vec<TenderNotice>, usize), ScrapeError> {
    let response: NoticeSearchResponse = serde_json::from_str(body)
        .map_err(|e| ScrapeError::Parse(format!("tenders search: {e}")))?;
    let mut kept = Vec::new();
    let mut skipped = 0usize;
    for notice in response.results {
        if notice.id.is_empty() || notice.title.trim().is_empty() {
            skipped += 1;
            continue;
        }
        kept.push(notice);
    }
    Ok((kept, skipped))
}

/// Convert notices to raw items (external key `tender|<id>`).
#[must_use]
pub fn notices_to_items(notices: &[TenderNotice], fetched_day: i64) -> Vec<RawItem> {
    notices
        .iter()
        .map(|notice| {
            let external_key = format!("tender|{}", notice.id);
            let published_day = parse_any_day(&notice.published_date);
            RawItem {
                id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
                source: SourceKind::Tenders,
                title: notice.title.trim().to_owned(),
                external_key,
                url: None,
                summary: format!("buyer: {}", notice.buyer_name),
                published_day,
                published_rfc3339: None,
                fetched_day,
            }
        })
        .collect()
}

/// Search notices for one keyword (first page).
///
/// # Errors
///
/// Transport failures, non-success statuses, malformed JSON.
pub async fn search(
    fetcher: &dyn Fetcher,
    keyword: &str,
) -> Result<(Vec<TenderNotice>, usize), ScrapeError> {
    let payload = serde_json::json!({ "keyword": keyword, "page": 1 }).to_string();
    let body = fetcher
        .fetch_text(Method::Post, SEARCH_URL, &[], Some(&payload))
        .await?;
    parse_notices(&body)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{notices_to_items, parse_notices, parse_slash_day};

    #[test]
    fn slash_days() {
        assert_eq!(
            parse_slash_day("31/12/2026"),
            eventgap_core::date::parse_day("2026-12-31")
        );
        assert!(parse_slash_day("nope").is_none());
    }

    #[test]
    fn parses_tolerantly() {
        let body = r#"{"results":[
            {"id":"42","title":"Generator hire","buyerName":"Council A","deadlineDate":"15/01/2027"},
            {"title":"no id"},
            {"id":"","title":"empty id"}
        ]}"#;
        let (notices, skipped) = parse_notices(body).expect("parses");
        assert_eq!(skipped, 2);
        let items = notices_to_items(&notices, 20_000);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].external_key, "tender|42");
        assert_eq!(items[0].source, eventgap_core::model::SourceKind::Tenders);
    }
}
