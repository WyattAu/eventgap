//! The ingest runner: executes every enabled lane against one
//! fetcher, collects items plus a manifest (REQ-EVG-005).

use crate::ch_diff;
use crate::complaints;
use crate::config::IngestConfig;
use crate::gdelt;
use crate::manifest::{RunManifest, SourceRecord};
use crate::rss;
use crate::tenders;
use crate::transport::{Fetcher, Method};
use eventgap_core::model::RawItem;

/// Outcome of one ingest run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScrapeOutcome {
    /// All items from all lanes (may contain duplicates across
    /// queries; the store merge deduplicates by external key).
    pub items: Vec<RawItem>,
    /// The manifest for this run.
    pub manifest: RunManifest,
}

impl ScrapeOutcome {
    /// Fold one lane's items in and record its manifest row.
    fn absorb(
        &mut self,
        source_id: String,
        items: Vec<RawItem>,
        skipped: usize,
        error: Option<String>,
    ) {
        let count = if error.is_none() { items.len() } else { 0 };
        self.items.extend(items);
        self.manifest.total_items += count;
        self.manifest.total_new += count;
        self.manifest.sources.push(SourceRecord {
            source_id,
            items: count,
            skipped,
            error,
        });
    }
}

/// Run every enabled lane. `ch_auth` is the CH basic-auth header
/// value (empty when the lane is off or unauthenticated — an empty
/// auth with the lane on yields 401s recorded in the manifest).
/// Per-lane errors are captured in the manifest, never fatal.
pub async fn scrape_all(
    config: &IngestConfig,
    fetcher: &dyn Fetcher,
    today: i64,
    scraped_at: &str,
    ch_auth: &str,
) -> ScrapeOutcome {
    let mut outcome = ScrapeOutcome {
        manifest: RunManifest {
            scraped_at: scraped_at.to_owned(),
            sources: Vec::new(),
            total_new: 0,
            total_items: 0,
        },
        items: Vec::new(),
    };

    if config.gdelt.enabled {
        for query in &config.gdelt.queries {
            let url = gdelt::article_url(query, &config.gdelt.timespan, config.gdelt.maxrecords);
            let body = fetcher.fetch_text(Method::Get, &url, &[], None).await;
            let lane = format!("gdelt:{query}");
            match body.and_then(|text| gdelt::parse_articles(&text, today)) {
                Ok((items, skipped)) => outcome.absorb(lane, items, skipped, None),
                Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
            }
        }
    }

    for feed in &config.rss {
        let body = fetcher.fetch_text(Method::Get, &feed.url, &[], None).await;
        let lane = format!("rss:{}", feed.name);
        match body.and_then(|text| rss::parse_feed(&feed.name, &text, today)) {
            Ok((items, skipped)) => outcome.absorb(lane, items, skipped, None),
            Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
        }
    }

    if config.companies_house.enabled && !ch_auth.is_empty() {
        let from_day = today.saturating_sub(i64::from(config.companies_house.lookback_days));
        for sic in &config.companies_house.sic_codes {
            let lane = format!("ch:{sic}");
            let result = ch_diff::formations(fetcher, ch_auth, sic, from_day, today).await;
            match result {
                Ok(companies) => {
                    outcome.absorb(
                        lane,
                        ch_diff::companies_to_items(&companies, sic, today),
                        0,
                        None,
                    );
                }
                Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
            }
        }
    }

    if config.tenders.enabled {
        for keyword in &config.tenders.keywords {
            let lane = format!("tenders:{keyword}");
            match tenders::search(fetcher, keyword).await {
                Ok((notices, skipped)) => {
                    outcome.absorb(
                        lane,
                        tenders::notices_to_items(&notices, today),
                        skipped,
                        None,
                    );
                }
                Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
            }
        }
    }

    if config.complaints.enabled {
        let lane = "complaints".to_owned();
        let loaded = match config.complaints.path.as_deref() {
            Some(path) => complaints::load_findings(std::path::Path::new(path), today)
                .map(|items| (items, 0usize)),
            None => Ok((Vec::new(), 0usize)),
        };
        match loaded {
            Ok((items, skipped)) => outcome.absorb(lane, items, skipped, None),
            Err(error) => outcome.absorb(lane, Vec::new(), 0, Some(error.to_string())),
        }
    }

    outcome
}
