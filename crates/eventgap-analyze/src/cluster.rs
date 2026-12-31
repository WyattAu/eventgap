//! Deterministic clustering of raw items into events (REQ-EVG-003).
//!
//! Greedy single-pass: items are ordered by (publish day, external
//! key) — a stable, source-independent order — and merged into the
//! first event whose seed title is similar enough within the day
//! window. Determinism matters more than recall here: the same inputs
//! must always produce the same events (ids are hashes of the seed).

use std::collections::BTreeSet;

use eventgap_core::model::{fnv1a, id_from_hash, key_for, Event, EventId, ItemId, RawItem};
use eventgap_core::normalize::{jaccard_sets, normalize_title, token_set};

/// Tunables. Defaults: merge at Jaccard ≥ 0.34 within ±1 day.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterConfig {
    /// Token-Jaccard threshold for merging into an event seed.
    pub similarity_threshold: f64,
    /// Maximum day distance between member publish days.
    pub day_window: i64,
}

impl Default for ClusterConfig {
    fn default() -> Self {
        Self {
            similarity_threshold: 0.34,
            day_window: 1,
        }
    }
}

/// Words that never count as entities (lowercase).
const ENTITY_STOPWORDS: [&str; 12] = [
    "the", "and", "for", "with", "after", "over", "from", "into", "amid", "new", "says", "amidst",
];

/// Extract candidate entities from an original title: words that
/// start uppercase (not sentence-initial) and are not stopwords.
#[must_use]
pub fn extract_entities(title: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (idx, word) in title.split_whitespace().enumerate() {
        let trimmed = word.trim_matches(|c: char| !c.is_alphanumeric());
        if trimmed.len() < 3 {
            continue;
        }
        let first = trimmed.chars().next().unwrap_or('_');
        let starts_upper = first.is_uppercase();
        let sentence_start = idx == 0;
        let lower = trimmed.to_lowercase();
        if starts_upper && !sentence_start && !ENTITY_STOPWORDS.contains(&lower.as_str()) {
            out.insert(lower);
        }
    }
    out
}

/// Cluster `items` into events. Members keep store-level identity;
/// the event id is the hash of (normalized seed title, first day).
/// Token sets are computed once per item/event (WORK-PROGRAM #48).
#[must_use]
pub fn cluster(items: &[RawItem], config: &ClusterConfig) -> Vec<Event> {
    let mut ordered: Vec<&RawItem> = items.iter().collect();
    ordered.sort_by(|a, b| {
        let day_a = a.published_day.unwrap_or(a.fetched_day);
        let day_b = b.published_day.unwrap_or(b.fetched_day);
        (day_a, a.external_key.as_str()).cmp(&(day_b, b.external_key.as_str()))
    });

    // Cache: token set per event seed (parallel to `events`).
    let mut events: Vec<Event> = Vec::new();
    let mut seed_sets: Vec<BTreeSet<String>> = Vec::new();
    for item in ordered {
        let normalized = normalize_title(&item.title);
        let tokens = token_set(&normalized);
        let day = item.published_day.unwrap_or(item.fetched_day);
        let target = events
            .iter_mut()
            .zip(seed_sets.iter_mut())
            .find(|(event, seeds)| {
                let similar = jaccard_sets(&tokens, seeds) >= config.similarity_threshold;
                let near = (day - event.last_day).abs() <= config.day_window;
                similar && near
            });
        if let Some((event, seeds)) = target {
            if !event.item_ids.contains(&item.id) {
                event.item_ids.push(item.id);
            }
            event.sources.insert(item.source);
            event.entities.extend(extract_entities(&item.title));
            event.last_day = event.last_day.max(day);
            seeds.extend(tokens);
        } else {
            let headline = normalized.clone();
            let id: EventId =
                EventId::new(id_from_hash(fnv1a(format!("{headline}|{day}").as_bytes())));
            let mut sources = BTreeSet::new();
            sources.insert(item.source);
            events.push(Event {
                id,
                headline,
                summary: item.title.clone(),
                item_ids: vec![item.id],
                sources,
                entities: extract_entities(&item.title),
                first_day: day,
                last_day: day,
            });
            seed_sets.push(tokens);
        }
    }
    events
}

/// Clustered-event canonical hash: `fnv1a(normalized headline | first day)` —
/// the same derivation that builds the id, exposed for downstream
/// ids (hypotheses) to reuse.
#[must_use]
pub fn event_hash(event: &Event) -> u64 {
    fnv1a(format!("{}|{}", event.headline, event.first_day).as_bytes())
}

/// Events keyed for the store (`BTreeMap<String, Event>`).
#[must_use]
pub fn events_to_map(events: Vec<Event>) -> std::collections::BTreeMap<String, Event> {
    events
        .into_iter()
        .map(|event| (key_for(event_hash(&event)), event))
        .collect()
}

/// Member items of one event (O(1) per id — WORK-PROGRAM #47: the
/// caller builds the id-keyed map once, not a linear scan per id).
#[must_use]
pub fn members_of(
    event: &Event,
    items: &std::collections::BTreeMap<ItemId, RawItem>,
) -> Vec<RawItem> {
    event
        .item_ids
        .iter()
        .filter_map(|id| items.get(id))
        .cloned()
        .collect()
}

/// Item ids this clusterer knows how to place — exposed for tests.
#[must_use]
pub fn ids_of(items: &[RawItem]) -> Vec<ItemId> {
    items.iter().map(|item| item.id).collect()
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{cluster, extract_entities, members_of, ClusterConfig};
    use eventgap_core::model::{fnv1a, id_from_hash, ItemId, RawItem, SourceKind};
    use std::collections::BTreeMap;

    fn item(key: &str, title: &str, day: i64) -> RawItem {
        RawItem {
            id: ItemId::new(id_from_hash(fnv1a(key.as_bytes()))),
            source: SourceKind::Gdelt,
            title: title.to_owned(),
            external_key: key.to_owned(),
            url: None,
            summary: String::new(),
            published_day: Some(day),
            published_rfc3339: None,
            fetched_day: day + 1,
        }
    }

    #[test]
    fn merges_similar_within_window() {
        let items = vec![
            item("a", "Flooding disrupts power grid in Wales", 20_000),
            item("b", "Flooding disrupts power grid across Wales", 20_000),
            item("c", "Strike closes ferry port", 20_001),
        ];
        let events = cluster(&items, &ClusterConfig::default());
        assert_eq!(events.len(), 2);
        assert_eq!(events.first().expect("event").item_ids.len(), 2);
    }

    #[test]
    fn clustering_is_deterministic() {
        let items = vec![
            item("a", "Flooding disrupts power grid in Wales", 20_000),
            item("b", "Flooding disrupts power grid across Wales", 20_000),
        ];
        let one = cluster(&items, &ClusterConfig::default());
        let mut shuffled = items.clone();
        shuffled.reverse();
        let two = cluster(&shuffled, &ClusterConfig::default());
        let seed_one = one.first().expect("event");
        let seed_two = two.first().expect("event");
        assert_eq!(seed_one.id, seed_two.id);
        assert_eq!(seed_one.headline, seed_two.headline);
    }

    #[test]
    fn extracts_entities() {
        let entities = extract_entities("Flood damage hits Wales and the Severn Bridge");
        assert!(entities.contains("wales"));
        assert!(entities.contains("severn"));
        assert!(!entities.contains("flood")); // sentence-initial
    }

    #[test]
    fn members_lookup() {
        let items = vec![item("a", "Event one title", 20_000)];
        let events = cluster(&items, &ClusterConfig::default());
        let mut map: BTreeMap<ItemId, RawItem> = BTreeMap::new();
        for entry in &items {
            map.insert(entry.id, entry.clone());
        }
        assert_eq!(members_of(events.first().expect("event"), &map).len(), 1);
    }
}
