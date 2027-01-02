//! Durable state as estate.data v1 envelopes (REQ-EVG-005), persisted
//! through the dogfooded `estate-data-kit` crate — never a hand-rolled
//! envelope. Payload maps are `BTreeMap<String, T>` (deterministic
//! bytes); writes are atomic inside the kit; wrong `fmt`/`kind` is a
//! hard error, missing file is a fresh start, newer `ver` and corrupt
//! files start empty but loudly (the kit logs; callers log totals).
//!
//! One file per kind: `<state-dir>/<kind>.json`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::model::{Event, Hypothesis, Outcome, RawItem, Scored};

/// Envelope kind: ingested raw items.
pub const ITEMS_KIND: &str = "eventgap.items.v1";
/// Envelope kind: clustered events.
pub const EVENTS_KIND: &str = "eventgap.events.v1";
/// Envelope kind: hypotheses (all statuses).
pub const HYPOTHESES_KIND: &str = "eventgap.hypotheses.v1";
/// Envelope kind: latest ranking output.
pub const SCORED_KIND: &str = "eventgap.scored.v1";
/// Envelope kind: recorded outcomes (the eval corpus).
pub const OUTCOMES_KIND: &str = "eventgap.outcomes.v1";
/// Envelope kind: per-run scrape manifests (artifacts, not state).
pub const MANIFEST_KIND: &str = "eventgap.run-manifest.v1";
/// Envelope kind: digest send ledger (idempotency, WORK-PROGRAM #97).
pub const SENDS_KIND: &str = "eventgap.sends.v1";
/// Envelope kind: clock-guard ledger (WORK-PROGRAM #100).
pub const CLOCK_KIND: &str = "eventgap.clock.v1";
/// Envelope kind: archived (terminal-state) hypotheses (#36).
pub const ARCHIVE_KIND: &str = "eventgap.archive.v1";
/// Envelope kind: per-lane run history (#25/#101).
pub const LANE_RUNS_KIND: &str = "eventgap.lane-runs.v1";
/// Envelope kind: LLM token usage per day (#37).
pub const LLM_USAGE_KIND: &str = "eventgap.llm-usage.v1";
/// Envelope kind: analyze checkpoints per event hash (#99).
pub const ANALYZE_PROGRESS_KIND: &str = "eventgap.analyze-progress.v1";

/// Errors from store operations.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Filesystem directory creation failed.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    /// The envelope read/write failed in a way the kit reports.
    #[error("estate-data kit: {0}")]
    Kit(#[from] estate_data_kit::DataFmtError),
    /// An id string could not be parsed back into a typed id.
    #[error("stored key is not a valid typed id: {0}")]
    BadKey(String),
}

/// One typed view over the state directory.
#[derive(Debug, Clone)]
pub struct Store {
    /// Root directory (`~/.local/share/eventgap` in production).
    pub dir: PathBuf,
}

impl Store {
    /// Store rooted at `dir` (created lazily on first save).
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn path(&self, kind: &str) -> PathBuf {
        self.dir.join(format!("{kind}.json"))
    }

    /// Save a payload map under `kind` with a caller-supplied stamp
    /// (deterministic bytes in tests).
    ///
    /// # Errors
    ///
    /// [`StoreError::Kit`] on serialization or atomic-write failure.
    pub fn save<T: Serialize>(
        &self,
        kind: &str,
        payload: &BTreeMap<String, T>,
        updated_at: &str,
    ) -> Result<(), StoreError> {
        std::fs::create_dir_all(&self.dir)?;
        estate_data_kit::save_with_stamp(&self.path(kind), kind, payload, updated_at)?;
        Ok(())
    }

    /// Load a payload map under `kind`. Missing file → fresh empty
    /// map; wrong kind/fmt → hard error; the kit logs corruption and
    /// version drift loudly.
    ///
    /// # Errors
    ///
    /// [`StoreError::Kit`] on envelope violations; [`StoreError::BadKey`]
    /// when a stored key is malformed.
    pub fn load<T: DeserializeOwned>(&self, kind: &str) -> Result<BTreeMap<String, T>, StoreError> {
        match estate_data_kit::load::<BTreeMap<String, T>>(&self.path(kind), kind)? {
            Some(map) => Ok(map),
            None => Ok(BTreeMap::new()),
        }
    }

    /// Load all raw items.
    ///
    /// # Errors
    ///
    /// See [`Store::load`].
    pub fn load_items(&self) -> Result<BTreeMap<String, RawItem>, StoreError> {
        self.load(ITEMS_KIND)
    }

    /// Load all events.
    ///
    /// # Errors
    ///
    /// See [`Store::load`].
    pub fn load_events(&self) -> Result<BTreeMap<String, Event>, StoreError> {
        self.load(EVENTS_KIND)
    }

    /// Load all hypotheses.
    ///
    /// # Errors
    ///
    /// See [`Store::load`].
    pub fn load_hypotheses(&self) -> Result<BTreeMap<String, Hypothesis>, StoreError> {
        self.load(HYPOTHESES_KIND)
    }

    /// Load the latest ranking.
    ///
    /// # Errors
    ///
    /// See [`Store::load`].
    pub fn load_scored(&self) -> Result<BTreeMap<String, Scored>, StoreError> {
        self.load(SCORED_KIND)
    }

    /// Load recorded outcomes.
    ///
    /// # Errors
    ///
    /// See [`Store::load`].
    pub fn load_outcomes(&self) -> Result<BTreeMap<String, Outcome>, StoreError> {
        self.load(OUTCOMES_KIND)
    }
}

/// Merge `incoming` items into `existing` keyed by their hash-derived
/// id key, keeping the earlier `fetched_day` on collision (idempotent
/// re-runs, REQ-EVG-005). Returns (merged map, new count).
#[must_use]
pub fn merge_items(
    existing: BTreeMap<String, RawItem>,
    incoming: Vec<RawItem>,
) -> (BTreeMap<String, RawItem>, usize) {
    let mut merged = existing;
    let mut fresh = 0usize;
    for item in incoming {
        let key = crate::model::key_for(crate::model::fnv1a(item.external_key.as_bytes()));
        if merged.contains_key(&key) {
            continue;
        }
        merged.insert(key, item);
        fresh += 1;
    }
    (merged, fresh)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{Store, ITEMS_KIND};
    use crate::model::{fnv1a, id_from_hash, key_for, ItemId, Map, RawItem, SourceKind};

    fn sample(key: &str) -> RawItem {
        RawItem {
            id: ItemId::new(id_from_hash(fnv1a(key.as_bytes()))),
            source: SourceKind::Gdelt,
            title: "Flood disrupts power grid".to_owned(),
            external_key: key.to_owned(),
            url: None,
            summary: "substation underwater".to_owned(),
            published_day: Some(20_000),
            published_rfc3339: None,
            fetched_day: 20_001,
        }
    }

    #[test]
    fn round_trip_deterministic() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::new(dir.path());
        let mut map: Map<RawItem> = Map::new();
        let item = sample("gdelt|https://example.test/1");
        map.insert(key_for(fnv1a(item.external_key.as_bytes())), item.clone());
        store
            .save(ITEMS_KIND, &map, "2026-12-31T00:00:00Z")
            .expect("save");
        let again = store.load_items().expect("load");
        assert_eq!(again.len(), 1);
        assert_eq!(again.values().next().expect("one item"), &item);
    }

    #[test]
    fn missing_file_is_fresh_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::new(dir.path());
        assert!(store.load_items().expect("empty").is_empty());
    }

    #[test]
    fn wrong_kind_is_hard_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Store::new(dir.path());
        let mut map: Map<RawItem> = Map::new();
        let item = sample("gdelt|x");
        map.insert(key_for(fnv1a(item.external_key.as_bytes())), item);
        store
            .save(ITEMS_KIND, &map, "2026-12-31T00:00:00Z")
            .expect("save");
        // The loader-policy oracle: pointing the *events* kind at the
        // *items* file must be a loud rejection (REQ-EVG-005). The
        // Store API cannot do that by construction (kind-named files)
        // — the kit is what enforces it.
        let items_path = dir.path().join(format!("{ITEMS_KIND}.json"));
        assert!(Store::new(dir.path()).load_events().is_ok()); // absent path → fresh start, by policy
        assert!(estate_data_kit::load::<Map<crate::model::Event>>(
            &items_path,
            crate::store::EVENTS_KIND
        )
        .is_err());
    }

    #[test]
    fn merge_is_idempotent() {
        let a = sample("gdelt|https://example.test/1");
        let (m1, n1) = super::merge_items(Map::new(), vec![a.clone()]);
        assert_eq!(n1, 1);
        let (m2, n2) = super::merge_items(m1, vec![a]);
        assert_eq!(n2, 0);
        assert_eq!(m2.len(), 1);
    }
}
