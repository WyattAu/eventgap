//! Run manifests (opphub pattern): every scrape writes an
//! envelope-wrapped manifest recording what ran and what happened.
//! Artifacts for humans and diffs — nothing reads them back in the
//! hot path.

use serde::{Deserialize, Serialize};

/// The per-scrape manifest (estate.data envelope payload, kind
/// `eventgap.run-manifest.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunManifest {
    /// RFC3339 stamp of the scrape (caller-supplied; deterministic in
    /// tests).
    pub scraped_at: String,
    /// One record per lane that ran, in run order.
    pub sources: Vec<SourceRecord>,
    /// Items merged into the store after this run.
    pub total_new: usize,
    /// Total items in the store after this run.
    pub total_items: usize,
    /// Lanes deferred by scheduling or budget caps (#25/#26/#101).
    #[serde(default)]
    pub deferred: Vec<String>,
    /// Transport circuit-breaker state after the run (#35), when the
    /// fetcher surfaces one.
    #[serde(default)]
    pub breaker: Option<String>,
}

/// Per-lane outcome record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRecord {
    /// Lane id (`gdelt`, `rss:<name>`, `ch:<sic>`, `tenders:<kw>`,
    /// `complaints`).
    pub source_id: String,
    /// Parsed records.
    pub items: usize,
    /// Skipped (missing title/url, unparseable dates, capped surplus).
    pub skipped: usize,
    /// Transport/parse failure, if any.
    pub error: Option<String>,
    /// Items dropped by a per-lane or total item cap (#111).
    #[serde(default)]
    pub capped: usize,
}
