//! `LaneInfo` registry (WORK-PROGRAM #118): static metadata for every
//! ingest lane family — source kind, evidence kind, licence register
//! name, and scheduler. The `exec-core` Driver is intentionally not
//! adopted: eventgap has no in-process scheduler (one tokio task per
//! lane per scrape; cadence is owned by the systemd timer plus the
//! half-life scheduler in [`crate::schedule`]).

use eventgap_core::model::{EvidenceKind, SourceKind};

/// Static metadata for one lane family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneInfo {
    /// Lane-id prefix (`gdelt:<query>`, `rss:<name>`, `od:<name>`, …).
    pub family: &'static str,
    /// Normalized item source kind.
    pub source: SourceKind,
    /// Evidence kind the lane contributes to the gate.
    pub evidence: EvidenceKind,
    /// Licence register status (`open`/`key`/`terms`, or `register`
    /// when checked per lane name against the open-data register).
    pub licence: &'static str,
    /// Scheduling policy.
    pub scheduler: &'static str,
}

/// The lane-family registry (one row per implemented adapter family).
pub const REGISTRY: &[LaneInfo] = &[
    LaneInfo {
        family: "gdelt",
        source: SourceKind::Gdelt,
        evidence: EvidenceKind::News,
        licence: "open",
        scheduler: "half-life",
    },
    LaneInfo {
        family: "rss",
        source: SourceKind::Rss,
        evidence: EvidenceKind::News,
        licence: "open",
        scheduler: "half-life",
    },
    LaneInfo {
        family: "ch",
        source: SourceKind::CompaniesHouse,
        evidence: EvidenceKind::Formation,
        licence: "key",
        scheduler: "half-life",
    },
    LaneInfo {
        family: "tenders",
        source: SourceKind::Tenders,
        evidence: EvidenceKind::Tender,
        licence: "open",
        scheduler: "half-life",
    },
    LaneInfo {
        family: "complaints",
        source: SourceKind::Complaints,
        evidence: EvidenceKind::Complaint,
        licence: "open",
        scheduler: "half-life",
    },
    LaneInfo {
        family: "od",
        source: SourceKind::Rss,
        evidence: EvidenceKind::News,
        licence: "register",
        scheduler: "half-life",
    },
];

/// Look up the family metadata for a manifest lane id (`<family>` or
/// `<family>:<qualifier>`).
#[must_use]
pub fn info_for(source_id: &str) -> Option<&'static LaneInfo> {
    let family = source_id.split(':').next().unwrap_or(source_id);
    REGISTRY.iter().find(|info| info.family == family)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]
    use super::{info_for, REGISTRY};
    use eventgap_core::model::{EvidenceKind, SourceKind};

    #[test]
    fn resolves_prefixed_lane_ids() {
        let gdelt = info_for("gdelt:flood UK").expect("gdelt info");
        assert_eq!(gdelt.source, SourceKind::Gdelt);
        assert_eq!(gdelt.evidence, EvidenceKind::News);
        let ch = info_for("ch:62012").expect("ch info");
        assert_eq!(ch.evidence, EvidenceKind::Formation);
        let od = info_for("od:consultations").expect("od info");
        assert_eq!(od.licence, "register");
        assert!(info_for("nope").is_none());
    }

    #[test]
    fn registry_covers_every_adapter_family() {
        let families: Vec<&str> = REGISTRY.iter().map(|info| info.family).collect();
        for expected in ["gdelt", "rss", "ch", "tenders", "complaints", "od"] {
            assert!(families.contains(&expected), "missing family {expected}");
        }
    }
}
