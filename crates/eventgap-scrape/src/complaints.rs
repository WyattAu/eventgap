//! Complaints lane: read the problem-miner findings index
//! (REQ-EVG-005). Dogfood, do not re-scrape: `problem-miner` already
//! crawls HN/Reddit pain signals and persists
//! `problemminer.findings-index.v1` envelopes; this adapter reads one
//! and maps findings to raw items. Missing file → empty lane; wrong
//! kind → hard error (estate.data loader policy).

use serde_json::Value;

use eventgap_core::date::parse_day;
use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};

use crate::transport::ScrapeError;

/// The findings-index envelope kind (problem-miner's contract).
pub const FINDINGS_KIND: &str = "problemminer.findings-index.v1";

/// Findings-map key prefix used by problem-miner payloads.
const FINDINGS_FIELD: &str = "findings";

/// Load a findings index and map it to raw items. Returns an empty
/// vec when the file does not exist (lane off in practice).
///
/// # Errors
///
/// [`ScrapeError::Io`] on read failures of an existing file;
/// [`ScrapeError::Parse`] when the file exists but is not the
/// expected envelope kind (loud rejection).
pub fn load_findings(
    path: &std::path::Path,
    fetched_day: i64,
) -> Result<Vec<RawItem>, ScrapeError> {
    if !path.exists() {
        tracing::warn!(path = %path.display(), "complaints: findings index missing; lane is empty");
        return Ok(Vec::new());
    }
    let Some(payload) = estate_data_kit::load::<Value>(path, FINDINGS_KIND)? else {
        tracing::warn!(path = %path.display(), "complaints: findings index empty");
        return Ok(Vec::new());
    };
    let Some(findings) = payload.get(FINDINGS_FIELD).and_then(Value::as_object) else {
        return Err(ScrapeError::Parse(format!(
            "complaints: {} has no '{FINDINGS_FIELD}' object",
            path.display()
        )));
    };
    let mut items = Vec::new();
    for (key, value) in findings {
        let Some(object) = value.as_object() else {
            continue;
        };
        let label = string_field(object, "problem_label")
            .or_else(|| string_field(object, "anchor"))
            .unwrap_or_default();
        if label.trim().is_empty() {
            continue;
        }
        let quote = string_field(object, "quote").unwrap_or_default();
        let external_key = format!(
            "pm|{}",
            string_field(object, "id").unwrap_or_else(|| key.clone())
        );
        let published_day = string_field(object, "fetched_on").and_then(|d| parse_day(&d));
        items.push(RawItem {
            id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
            source: SourceKind::Complaints,
            title: label.trim().to_owned(),
            external_key,
            url: string_field(object, "url"),
            summary: quote.chars().take(400).collect(),
            published_day,
            published_rfc3339: None,
            fetched_day,
        });
    }
    Ok(items)
}

/// Read one string field from a JSON object.
fn string_field(object: &serde_json::Map<String, Value>, name: &str) -> Option<String> {
    object.get(name).and_then(Value::as_str).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use std::path::Path;

    use super::load_findings;
    use eventgap_core::model::SourceKind;

    #[test]
    fn missing_file_is_empty_lane() {
        let dir = tempfile::tempdir().expect("tempdir");
        let items = load_findings(&dir.path().join("absent.json"), 20_000).expect("empty");
        assert!(items.is_empty());
    }

    #[test]
    fn maps_findings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("findings-index.json");
        let payload = serde_json::json!({
            "findings": {
                "k1": {
                    "id": "f1",
                    "company": "Acme",
                    "problem_label": "onboarding takes weeks",
                    "quote": "we still onboard suppliers by fax",
                    "url": "https://news.ycombinator.test/item?id=1",
                    "fetched_on": "2026-12-30"
                }
            }
        });
        estate_data_kit::save_with_stamp(
            &path,
            super::FINDINGS_KIND,
            &payload,
            "2026-12-31T00:00:00Z",
        )
        .expect("save fixture");
        let items = load_findings(&path, 20_001).expect("loads");
        assert_eq!(items.len(), 1);
        let item = items.first().expect("one");
        assert_eq!(item.source, SourceKind::Complaints);
        assert_eq!(item.external_key, "pm|f1");
        assert_eq!(item.title, "onboarding takes weeks");
        assert!(Path::new(&path).exists());
    }

    #[test]
    fn wrong_kind_is_loud() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("wrong.json");
        estate_data_kit::save_with_stamp(
            &path,
            "some.other.kind",
            &serde_json::json!({}),
            "2026-12-31T00:00:00Z",
        )
        .expect("save");
        assert!(load_findings(&path, 20_001).is_err());
    }
}
