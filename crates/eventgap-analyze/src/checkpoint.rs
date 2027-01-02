//! Analyze checkpoints (WORK-PROGRAM #99): the CLI persists one
//! [`eventgap_core::ops::AnalyzeCheckpoint`] per event hash and reuses
//! it when the event's provenance fingerprint still matches. These
//! helpers keep the fingerprint/freshness rules pure and testable.

use eventgap_core::model::{Event, RawItem};
use eventgap_core::ops::AnalyzeCheckpoint;

use crate::hypothesize::provenance_fingerprint;

/// Fingerprint of an event snapshot for checkpoint reuse — the same
/// provenance hash stored on hypotheses (#106).
#[must_use]
pub fn event_fingerprint(event: &Event, items: &[RawItem]) -> u64 {
    provenance_fingerprint(event, items)
}

/// A checkpoint is fresh when it exists and its fingerprint matches
/// the event's current snapshot.
#[must_use]
pub fn is_fresh(checkpoint: Option<&AnalyzeCheckpoint>, fingerprint: u64) -> bool {
    checkpoint.is_some_and(|entry| entry.fingerprint == fingerprint)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{event_fingerprint, is_fresh};
    use eventgap_core::model::{fnv1a, id_from_hash, Event, EventId, ItemId, RawItem, SourceKind};
    use eventgap_core::ops::AnalyzeCheckpoint;
    use std::collections::BTreeSet;

    fn event() -> Event {
        Event {
            id: EventId::new(id_from_hash(fnv1a(b"e"))),
            headline: "flood hits grid".to_owned(),
            summary: String::new(),
            item_ids: Vec::new(),
            sources: BTreeSet::new(),
            entities: BTreeSet::new(),
            first_day: 20_000,
            last_day: 20_000,
        }
    }

    fn item(key: &str) -> RawItem {
        RawItem {
            id: ItemId::new(id_from_hash(fnv1a(key.as_bytes()))),
            source: SourceKind::Gdelt,
            title: "Flood hits grid".to_owned(),
            external_key: key.to_owned(),
            url: None,
            summary: String::new(),
            published_day: Some(20_000),
            published_rfc3339: None,
            fetched_day: 20_000,
        }
    }

    #[test]
    fn fingerprint_tracks_member_items() {
        let e = event();
        let a = event_fingerprint(&e, &[item("k1")]);
        let b = event_fingerprint(&e, &[item("k1")]);
        let c = event_fingerprint(&e, &[item("k2")]);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn freshness_requires_matching_fingerprint() {
        let checkpoint = AnalyzeCheckpoint {
            fingerprint: 42,
            hypotheses: Vec::new(),
        };
        assert!(is_fresh(Some(&checkpoint), 42));
        assert!(!is_fresh(Some(&checkpoint), 43));
        assert!(!is_fresh(None, 42));
    }
}
