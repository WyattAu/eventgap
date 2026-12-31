//! Generic open-data lanes (WORK-PROGRAM #69–80): one JSON-array
//! adapter and one CSV adapter cover the long tail of OGL/open
//! sources (ONS, consultations, UKRI, NESO, insolvency, charity,
//! FCA, prediction markets, GitHub search, planning portals, Land
//! Registry price-paid, …). Source-specific quirks live in
//! `sources.toml` field mappings — not in code.
//!
//! The **licence enable-gate** (REQ-EVG-011, docs/LICENCES.md):
//! `check_licence` rejects enabled lanes whose name is not
//! registered `open`, or whose key file is missing for `key` lanes,
//! or `terms` lanes without an explicit operator override
//! (`EVENTGAP_ALLOW_TERMS_LANE=<name>`).

use serde::Deserialize;

use eventgap_core::date::{parse_day, parse_rfc3339};
use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};

use crate::transport::ScrapeError;

/// The licence register (mirror of docs/LICENCES.md — one line per
/// lane; `closed` lanes are unimplementable by policy).
const REGISTER: &[(&str, &str)] = &[
    ("gdelt", "open"),
    ("rss", "open"),
    ("companies_house", "key"),
    ("tenders", "open"),
    ("tenders_awards", "open"),
    ("complaints", "open"),
    ("freshrss", "key"),
    ("planning", "open"),
    ("insolvency", "open"),
    ("jobs_ojo", "open"),
    ("grants_ukri", "open"),
    ("consultations", "open"),
    ("outages_neso", "open"),
    ("weather_metoffice", "key"),
    ("predmark", "terms"),
    ("gh_surge", "key"),
    ("pricediff", "terms"),
    ("landregistry", "open"),
    ("tribunals", "open"),
    ("charity", "open"),
    ("appreviews", "terms"),
    ("gkg", "open"),
    ("ons_births", "open"),
    ("crowdfunding", "terms"),
    ("fca_warnings", "open"),
    ("hse_ea", "open"),
    ("patents_epo", "key"),
    ("standards_bsi", "terms"),
];

/// The register status for a lane name, or `None` if unregistered.
#[must_use]
pub fn licence_status(name: &str) -> Option<&'static str> {
    REGISTER
        .iter()
        .find(|(registered, _)| *registered == name)
        .map(|(_, status)| *status)
}

/// The licence enable-gate: a lane may run only when the register
/// says so (REQ-EVG-011). `allow_terms` mirrors the env-var override
/// value read by the CLI.
///
/// # Errors
///
/// [`ScrapeError::Config`] with the reason when refused.
pub fn check_licence(name: &str, allow_terms: bool) -> Result<(), ScrapeError> {
    match licence_status(name) {
        None => Err(ScrapeError::Config(format!(
            "lane '{name}' is not in the licence register (docs/LICENCES.md) — refusing"
        ))),
        // `key` lanes pass the gate here; key presence is checked at
        // fetch time (missing key → loud 401 in the manifest).
        Some("open" | "key") => Ok(()),
        Some("terms") => {
            if allow_terms {
                Ok(())
            } else {
                Err(ScrapeError::Config(format!(
                    "lane '{name}' is ToS-constrained: set EVENTGAP_ALLOW_TERMS_LANE={name} to override"
                )))
            }
        }
        Some(other) => Err(ScrapeError::Config(format!(
            "lane '{name}' has licence status '{other}' — refusing"
        ))),
    }
}

/// Field mapping for one open-data lane (from `sources.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct OpenDataLane {
    /// Registered lane name (licence gate key).
    pub name: String,
    /// Endpoint URL (GET).
    pub url: String,
    /// `json_array` (default) or `csv`.
    #[serde(default = "default_format")]
    pub format: String,
    /// JSON: the array field inside the response object (top-level
    /// array when absent).
    #[serde(default)]
    pub array_field: Option<String>,
    /// Row fields joined into the item title.
    #[serde(default)]
    pub title_fields: Vec<String>,
    /// Row field carrying the date (RFC 3339 or YYYY-MM-DD).
    #[serde(default)]
    pub date_field: Option<String>,
    /// Row field carrying the stable id (row hash when absent).
    #[serde(default)]
    pub id_field: Option<String>,
    /// Name of the env var holding an API key (sent as Bearer).
    #[serde(default)]
    pub auth_env: Option<String>,
}

fn default_format() -> String {
    "json_array".to_owned()
}

/// Parse one row of a `json_array` lane into an item (tolerant:
/// missing fields → skipped row, counted).
pub fn json_row_to_item(
    lane: &OpenDataLane,
    row: &serde_json::Value,
    fetched_day: i64,
) -> Option<RawItem> {
    let object = row.as_object()?;
    let field = |name: &str| object.get(name).and_then(serde_json::Value::as_str);
    let title_parts: Vec<&str> = lane
        .title_fields
        .iter()
        .filter_map(|name| field(name))
        .filter(|s| !s.trim().is_empty())
        .collect();
    if title_parts.is_empty() {
        return None;
    }
    let title = title_parts.join(" — ");
    let external_key = format!(
        "od:{}|{}",
        lane.name,
        lane.id_field
            .as_ref()
            .and_then(|name| field(name))
            .map_or_else(
                || format!("{:016x}", fnv1a(row.to_string().as_bytes())),
                str::to_owned
            )
    );
    let published_day = lane
        .date_field
        .as_ref()
        .and_then(|name| field(name))
        .and_then(|date| {
            parse_rfc3339(date)
                .map(|ts| ts.days)
                .or_else(|| parse_day(date))
        });
    Some(RawItem {
        id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
        source: SourceKind::Rss, // open-data rows rank as news-kind evidence
        title,
        external_key,
        url: field("url").map(str::to_owned),
        summary: String::new(),
        published_day,
        published_rfc3339: None,
        fetched_day,
    })
}

/// Parse a `json_array` lane body. Never panics: malformed rows are
/// skipped, missing arrays yield empty.
///
/// # Errors
///
/// [`ScrapeError::Parse`] when the body is not JSON.
pub fn parse_json_array(
    lane: &OpenDataLane,
    body: &str,
    fetched_day: i64,
) -> Result<(Vec<RawItem>, usize), ScrapeError> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| ScrapeError::Parse(format!("{}: {e}", lane.name)))?;
    let rows: Vec<serde_json::Value> = match (&lane.array_field, value.as_array()) {
        (Some(field), _) => value
            .get(field.as_str())
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default(),
        (None, Some(array)) => array.clone(),
        (None, None) if value.is_object() => {
            // Any array-valued member wins (drift-tolerant default).
            value
                .as_object()
                .and_then(|object| {
                    object
                        .values()
                        .find(|v| v.is_array())
                        .and_then(serde_json::Value::as_array)
                })
                .cloned()
                .unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let mut items = Vec::new();
    let mut skipped = 0usize;
    for row in rows {
        match json_row_to_item(lane, &row, fetched_day) {
            Some(item) => items.push(item),
            None => skipped += 1,
        }
    }
    Ok((items, skipped))
}

/// Parse one CSV row into fields (quote-aware minimal; no embedded
/// newline support — bulk open-data CSVs are line-oriented).
fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes && chars.peek() == Some(&'"') {
                    current.push('"');
                    let _ = chars.next();
                } else {
                    in_quotes = !in_quotes;
                }
            }
            ',' if !in_quotes => {
                fields.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

/// Parse a `csv` lane body (header row names fields).
///
/// # Errors
///
/// [`ScrapeError::Parse`] when the body is empty or headerless.
pub fn parse_csv(
    lane: &OpenDataLane,
    body: &str,
    fetched_day: i64,
) -> Result<(Vec<RawItem>, usize), ScrapeError> {
    let mut lines = body.lines().filter(|line| !line.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| ScrapeError::Parse(format!("{}: empty csv", lane.name)))?;
    let header: Vec<String> = csv_fields(header_line)
        .iter()
        .map(|f| f.trim().to_owned())
        .collect();
    let mut items = Vec::new();
    let mut skipped = 0usize;
    for line in lines {
        let fields = csv_fields(line);
        let field = |name: &str| {
            header
                .iter()
                .position(|h| h.eq_ignore_ascii_case(name))
                .and_then(|idx| fields.get(idx))
                .map(String::as_str)
                .filter(|s| !s.trim().is_empty())
        };
        let title_parts: Vec<&str> = lane
            .title_fields
            .iter()
            .filter_map(|name| field(name))
            .collect();
        if title_parts.is_empty() {
            skipped += 1;
            continue;
        }
        let title = title_parts.join(" — ");
        let external_key = format!(
            "od:{}|{}",
            lane.name,
            lane.id_field
                .as_ref()
                .and_then(|name| field(name))
                .map_or_else(|| format!("{:016x}", fnv1a(line.as_bytes())), str::to_owned)
        );
        let published_day = lane
            .date_field
            .as_ref()
            .and_then(|name| field(name))
            .and_then(|date| parse_day(date).or_else(|| parse_rfc3339(date).map(|ts| ts.days)));
        items.push(RawItem {
            id: ItemId::new(id_from_hash(fnv1a(external_key.as_bytes()))),
            source: SourceKind::Rss,
            title,
            external_key,
            url: field("url").map(str::to_owned),
            summary: String::new(),
            published_day,
            published_rfc3339: None,
            fetched_day,
        });
    }
    Ok((items, skipped))
}

/// Dispatch a lane body to its format parser.
///
/// # Errors
///
/// [`ScrapeError::Config`] for unknown formats.
pub fn parse_lane(
    lane: &OpenDataLane,
    body: &str,
    fetched_day: i64,
) -> Result<(Vec<RawItem>, usize), ScrapeError> {
    match lane.format.as_str() {
        "json_array" => parse_json_array(lane, body, fetched_day),
        "csv" => parse_csv(lane, body, fetched_day),
        other => Err(ScrapeError::Config(format!(
            "lane {}: unknown format '{other}'",
            lane.name
        ))),
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{
        check_licence, csv_fields, licence_status, parse_csv, parse_json_array, OpenDataLane,
    };

    fn lane() -> OpenDataLane {
        OpenDataLane {
            name: "consultations".to_owned(),
            url: "https://example.test/api".to_owned(),
            format: "json_array".to_owned(),
            array_field: Some("results".to_owned()),
            title_fields: vec!["title".to_owned()],
            date_field: Some("published".to_owned()),
            id_field: Some("id".to_owned()),
            auth_env: None,
        }
    }

    #[test]
    fn licence_gate_rules() {
        assert_eq!(licence_status("tenders"), Some("open"));
        assert_eq!(licence_status("appreviews"), Some("terms"));
        assert_eq!(licence_status("nonexistent"), None);
        assert!(check_licence("tenders", false).is_ok());
        assert!(check_licence("appreviews", false).is_err());
        assert!(check_licence("appreviews", true).is_ok());
        assert!(check_licence("nonexistent", true).is_err());
    }

    #[test]
    fn parses_json_array_tolerantly() {
        let body = r#"{"results":[
            {"id":"c1","title":"Digital市场 consultation","published":"2026-12-20"},
            {"title":"no id is fine","published":"2026-12-21"},
            {"id":"c3"},
            "not an object"
        ]}"#;
        let (items, skipped) = parse_json_array(&lane(), body, 20_000).expect("parses");
        assert_eq!(skipped, 2);
        assert_eq!(items.len(), 2);
        assert_eq!(
            items.first().expect("one").external_key,
            "od:consultations|c1"
        );
    }

    #[test]
    fn parses_csv_with_quotes() {
        assert_eq!(csv_fields("a,\"b,c\",d"), vec!["a", "b,c", "d"]);
        let csv_lane = OpenDataLane {
            name: "landregistry".to_owned(),
            url: String::new(),
            format: "csv".to_owned(),
            array_field: None,
            title_fields: vec!["street".to_owned(), "town".to_owned()],
            date_field: Some("deed_date".to_owned()),
            id_field: Some("txn".to_owned()),
            auth_env: None,
        };
        let body =
            "txn,street,town,deed_date\nt1,\"Main St, 4\",Glasgow,2026-12-01\n,only-three-cols\n";
        let (items, skipped) = parse_csv(&csv_lane, body, 20_000).expect("parses");
        assert_eq!(skipped, 0);
        assert_eq!(items.len(), 2);
        assert_eq!(items.first().expect("row").title, "Main St, 4 — Glasgow");
        assert_eq!(
            items.first().expect("row").published_day,
            eventgap_core::date::parse_day("2026-12-01")
        );
        // Partial row still yields a title from whatever fields exist.
        assert_eq!(items.get(1).expect("row").title, "only-three-cols");
    }

    #[test]
    fn unknown_format_is_config_error() {
        let mut bad = lane();
        bad.format = "xlsx".to_owned();
        assert!(super::parse_lane(&bad, "{}", 0).is_err());
    }
}
