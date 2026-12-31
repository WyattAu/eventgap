//! Cross-lane triads (WORK-PROGRAM #20): news + formation + complaint
//! co-occurring on the same normalized subject within a window is the
//! strongest pattern the pipeline can see — mine it explicitly.

use std::collections::BTreeSet;

use eventgap_core::model::{Event, EvidenceKind};

/// Maximum day distance between the three evidence kinds.
pub const TRIAD_WINDOW_DAYS: i64 = 14;

/// A detected triad (all three kinds near one subject).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriadHit {
    /// The event id the triad reinforces.
    pub subject: String,
    /// Days spanning earliest→latest evidence in the triad.
    pub span_days: i64,
}

/// Detect triads over events: an event's evidence kinds (already
/// lane-derived) must contain news AND formation AND complaint with a
/// span within [`TRIAD_WINDOW_DAYS`]. Returns hits for ranking boost.
#[must_use]
pub fn detect_triads(events: &[Event]) -> Vec<TriadHit> {
    let mut hits = Vec::new();
    for event in events {
        let mut kinds = BTreeSet::new();
        for source in &event.sources {
            kinds.insert(match source {
                eventgap_core::model::SourceKind::Gdelt | eventgap_core::model::SourceKind::Rss => {
                    EvidenceKind::News
                }
                eventgap_core::model::SourceKind::CompaniesHouse => EvidenceKind::Formation,
                eventgap_core::model::SourceKind::Tenders => EvidenceKind::Tender,
                eventgap_core::model::SourceKind::Complaints => EvidenceKind::Complaint,
            });
        }
        let has_all = [
            EvidenceKind::News,
            EvidenceKind::Formation,
            EvidenceKind::Complaint,
        ]
        .iter()
        .all(|kind| kinds.contains(kind));
        let span = event.last_day - event.first_day;
        if has_all && span <= TRIAD_WINDOW_DAYS {
            hits.push(TriadHit {
                subject: event.headline.clone(),
                span_days: span,
            });
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::detect_triads;
    use eventgap_core::model::{fnv1a, id_from_hash, Event, EventId, SourceKind};
    use std::collections::BTreeSet;

    fn event(sources: &[SourceKind], first: i64, last: i64) -> Event {
        Event {
            id: EventId::new(id_from_hash(fnv1a(b"t"))),
            headline: "generators".to_owned(),
            summary: String::new(),
            item_ids: Vec::new(),
            sources: sources.iter().copied().collect::<BTreeSet<_>>(),
            entities: BTreeSet::new(),
            first_day: first,
            last_day: last,
        }
    }

    #[test]
    fn full_triad_hits() {
        let hit = detect_triads(&[event(
            &[
                SourceKind::Gdelt,
                SourceKind::CompaniesHouse,
                SourceKind::Complaints,
            ],
            20_000,
            20_005,
        )]);
        assert_eq!(hit.len(), 1);
        assert_eq!(hit.first().expect("hit").span_days, 5);
    }

    #[test]
    fn partial_sets_do_not_hit() {
        let partial = detect_triads(&[event(
            &[SourceKind::Gdelt, SourceKind::CompaniesHouse],
            20_000,
            20_005,
        )]);
        assert!(partial.is_empty());
        // Span too long is also no triad.
        let wide = detect_triads(&[event(
            &[
                SourceKind::Gdelt,
                SourceKind::CompaniesHouse,
                SourceKind::Complaints,
            ],
            20_000,
            20_100,
        )]);
        assert!(wide.is_empty());
    }
}
