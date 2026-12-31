//! `sources.toml` — the ingest configuration (REQ-EVG-005). Every
//! lane defaults to off; an empty config is valid and ingests nothing.

use serde::Deserialize;

use crate::transport::ScrapeError;

/// GDELT lane configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct GdeltConfig {
    /// Lane enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Queries (GDELT full-text query syntax), one URL each.
    #[serde(default)]
    pub queries: Vec<String>,
    /// Lookback window (`24H`, `7d`, …), passed through.
    #[serde(default = "default_timespan")]
    pub timespan: String,
    /// Records per query (GDELT caps at 250).
    #[serde(default = "default_maxrecords")]
    pub maxrecords: u32,
}

/// One RSS/Atom feed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RssFeed {
    /// Stable feed name (part of the item identity).
    pub name: String,
    /// Feed URL.
    pub url: String,
}

/// Companies House lane: formations by SIC code over a lookback.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ChConfig {
    /// Lane enabled.
    #[serde(default)]
    pub enabled: bool,
    /// SIC codes to watch (e.g. `"62012"`).
    #[serde(default)]
    pub sic_codes: Vec<String>,
    /// Lookback window for incorporation dates, days.
    #[serde(default = "default_lookback")]
    pub lookback_days: u32,
}

/// Tenders lane: Contracts Finder keyword search.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct TendersConfig {
    /// Lane enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Keywords to search.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Keep notices with deadlines within this many days.
    #[serde(default = "default_days_ahead")]
    pub days_ahead: u32,
}

/// Complaints lane: read the problem-miner findings index.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct ComplaintsConfig {
    /// Lane enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Path to `problemminer.findings-index.v1` envelope.
    #[serde(default)]
    pub path: Option<String>,
}

/// Generic open-data lane (WORK-PROGRAM #69–80): see
/// [`crate::lanes::OpenDataLane`]. The lane `name` must be
/// registered in the licence register (REQ-EVG-011).
pub type OpenDataLane = crate::lanes::OpenDataLane;

/// Full ingest configuration (one `sources.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct IngestConfig {
    /// GDELT lane.
    #[serde(default)]
    pub gdelt: GdeltConfig,
    /// RSS/Atom feeds.
    #[serde(default)]
    pub rss: Vec<RssFeed>,
    /// Companies House lane.
    #[serde(default)]
    pub companies_house: ChConfig,
    /// Tenders lane.
    #[serde(default)]
    pub tenders: TendersConfig,
    /// Complaints lane.
    #[serde(default)]
    pub complaints: ComplaintsConfig,
    /// Generic open-data lanes (licence-gated, REQ-EVG-011).
    #[serde(default)]
    pub open_data: Vec<OpenDataLane>,
    /// Operator override for ToS-constrained lanes (set from
    /// `EVENTGAP_ALLOW_TERMS_LANE` at parse time by the CLI; the
    /// config file alone can never enable them).
    #[serde(default)]
    pub allow_terms: bool,
}

fn default_timespan() -> String {
    "24H".to_owned()
}

fn default_maxrecords() -> u32 {
    75
}

fn default_lookback() -> u32 {
    7
}

fn default_days_ahead() -> u32 {
    14
}

impl IngestConfig {
    /// Parse `sources.toml` content.
    ///
    /// # Errors
    ///
    /// [`ScrapeError::Config`] on malformed TOML.
    pub fn parse(text: &str) -> Result<Self, ScrapeError> {
        toml::from_str(text).map_err(|e| ScrapeError::Config(format!("sources.toml: {e}")))
    }

    /// True when at least one lane is enabled.
    #[must_use]
    pub fn any_lane_enabled(&self) -> bool {
        self.gdelt.enabled
            || !self.rss.is_empty()
            || self.companies_house.enabled
            || self.tenders.enabled
            || self.complaints.enabled
            || !self.open_data.is_empty()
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
    use super::IngestConfig;

    #[test]
    fn parses_and_defaults_off() {
        let empty = IngestConfig::parse("").expect("empty config");
        assert!(!empty.any_lane_enabled());
        let cfg = IngestConfig::parse(
            "[gdelt]\nenabled = true\nqueries = [\"supply chain UK\"]\n\n[[rss]]\nname = \"bbc\"\nurl = \"https://example.test/rss\"\n",
        )
        .expect("config");
        assert!(cfg.any_lane_enabled());
        assert_eq!(cfg.gdelt.queries.len(), 1);
        assert_eq!(cfg.rss.first().expect("feed").name, "bbc");
        assert_eq!(cfg.gdelt.maxrecords, 75);
    }
}
