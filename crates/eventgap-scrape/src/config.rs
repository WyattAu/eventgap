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

/// Per-run budget caps (WORK-PROGRAM #26/#111). Every cap defaults
/// to `0` = unlimited; caps are enforced at lane launch (lanes) and
/// absorb (items).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct BudgetConfig {
    /// Maximum lane tasks launched per scrape (0 = unlimited).
    #[serde(default)]
    pub max_lanes: usize,
    /// Maximum items absorbed per lane (0 = unlimited).
    #[serde(default)]
    pub max_items_per_lane: usize,
    /// Maximum items absorbed across all lanes in one scrape
    /// (0 = unlimited).
    #[serde(default)]
    pub max_items_total: usize,
    /// Maximum LLM calls per analyze day (0 = unlimited).
    #[serde(default)]
    pub max_llm_calls: u64,
    /// Maximum LLM tokens per analyze day (0 = unlimited).
    #[serde(default)]
    pub max_llm_tokens: u64,
}

/// Lane scheduling + data-quality auto-pause (WORK-PROGRAM #25/#101).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ScheduleConfig {
    /// Half-life in days for decayed lane yield.
    #[serde(default = "default_half_life")]
    pub half_life_days: i64,
    /// Maximum backoff gap (days) for a silent lane.
    #[serde(default = "default_max_gap")]
    pub max_gap_days: i64,
    /// Auto-pause threshold for the windowed skip ratio, in basis
    /// points (3000 = 30%). Lanes above it are paused.
    #[serde(default = "default_skip_pause_bps")]
    pub skip_ratio_pause_bps: u32,
    /// Apply scheduling/auto-pause during scrape (default on).
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            half_life_days: default_half_life(),
            max_gap_days: default_max_gap(),
            skip_ratio_pause_bps: default_skip_pause_bps(),
            enabled: true,
        }
    }
}

impl ScheduleConfig {
    /// The skip-ratio pause threshold as a ratio in `0.0..=1.0`.
    #[must_use]
    pub fn skip_ratio_pause(&self) -> f64 {
        f64::from(self.skip_ratio_pause_bps.min(10_000)) / 10_000.0
    }
}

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
    /// Per-run budget caps (#26/#111).
    #[serde(default)]
    pub budget: BudgetConfig,
    /// Half-life scheduling + data-quality auto-pause (#25/#101).
    #[serde(default)]
    pub schedule: ScheduleConfig,
}

fn default_half_life() -> i64 {
    14
}

fn default_max_gap() -> i64 {
    14
}

fn default_skip_pause_bps() -> u32 {
    3_000
}

fn default_true() -> bool {
    true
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

    #[test]
    fn budget_and_schedule_defaults() {
        let cfg = IngestConfig::parse("").expect("empty config");
        assert_eq!(cfg.budget, super::BudgetConfig::default());
        assert!(cfg.schedule.enabled);
        assert_eq!(cfg.schedule.half_life_days, 14);
        assert_eq!(cfg.schedule.max_gap_days, 14);
        assert!((cfg.schedule.skip_ratio_pause() - 0.30).abs() < 1e-12);
        let tuned = IngestConfig::parse(
            "[budget]\nmax_lanes = 3\nmax_llm_calls = 10\nmax_llm_tokens = 50000\n\n[schedule]\nhalf_life_days = 7\nskip_ratio_pause_bps = 2500\nenabled = false\n",
        )
        .expect("tuned config");
        assert_eq!(tuned.budget.max_lanes, 3);
        assert_eq!(tuned.budget.max_llm_calls, 10);
        assert_eq!(tuned.budget.max_llm_tokens, 50_000);
        assert_eq!(tuned.schedule.half_life_days, 7);
        assert!((tuned.schedule.skip_ratio_pause() - 0.25).abs() < 1e-12);
        assert!(!tuned.schedule.enabled);
    }
}
