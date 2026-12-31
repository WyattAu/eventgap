//! Simhash near-duplicate detection against the full item archive
//! (WORK-PROGRAM #85): repeat events are discounted against *all*
//! history, not just the current window.

use std::collections::BTreeMap;

use eventgap_core::normalize::tokens;

/// FNV-1a feature hash for one token.
fn feature(token: &str) -> u64 {
    eventgap_core::model::fnv1a(token.as_bytes())
}

/// 64-bit simhash over the token multiset of a normalized title
/// (tokens containing the `_` placeholder are dropped — punctuation
/// fragments shouldn't vote).
#[must_use]
pub fn simhash(text: &str) -> u64 {
    let mut bits = [0i32; 64];
    for token in tokens(&eventgap_core::normalize::normalize_title(text)) {
        if token.contains('_') {
            continue;
        }
        let f = feature(token);
        for (idx, slot) in bits.iter_mut().enumerate() {
            if (f >> idx) & 1 == 1 {
                *slot += 1;
            } else {
                *slot -= 1;
            }
        }
    }
    let mut hash = 0u64;
    for (idx, slot) in bits.iter().enumerate() {
        if *slot > 0 {
            hash |= 1 << idx;
        }
    }
    hash
}

/// Hamming distance between two 64-bit fingerprints.
#[must_use]
pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Near-duplicate threshold (64-bit simhash: ≤6 bits ≈ same story).
pub const NEAR_DUPLICATE_BITS: u32 = 6;

/// The archive: insert-once index of fingerprints → store keys.
/// Scanning is linear (fine to ~100k items; shard first if larger —
/// the estate measure-first rule).
#[derive(Debug, Clone, Default)]
pub struct ArchiveIndex {
    entries: BTreeMap<u64, String>,
}

impl ArchiveIndex {
    /// Insert a fingerprint for `key`; returns true when inserted.
    /// First writer wins: the same story arriving from another source
    /// must not steal the archive slot (WORK-PROGRAM #85).
    pub fn insert(&mut self, fingerprint: u64, key: String) -> bool {
        use std::collections::btree_map::Entry;
        match self.entries.entry(fingerprint) {
            Entry::Vacant(slot) => {
                slot.insert(key);
                true
            }
            Entry::Occupied(_) => false,
        }
    }

    /// Nearest stored fingerprint within [`NEAR_DUPLICATE_BITS`].
    #[must_use]
    pub fn near_duplicate(&self, fingerprint: u64) -> Option<(u32, String)> {
        self.entries
            .iter()
            .map(|(stored, key)| (hamming(fingerprint, *stored), key.clone()))
            .min_by_key(|(distance, _)| *distance)
            .filter(|(distance, _)| *distance <= NEAR_DUPLICATE_BITS)
    }

    /// Entry count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Empty check.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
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

    use super::{hamming, simhash, ArchiveIndex};

    #[test]
    fn same_story_hashes_close() {
        let a = simhash(
            "Flooding disrupts power grid across south Wales as substation fails overnight",
        );
        let b = simhash(
            "flooding disrupts power grid across south wales as substation fails overnight",
        );
        let distance = hamming(a, b);
        assert!(distance <= 2, "identical text differs: {distance} bits");
    }

    #[test]
    fn different_stories_hash_far() {
        let a = simhash("Flooding disrupts power grid across south Wales");
        let b = simhash("Strike closes ferry port in Dover");
        assert!(hamming(a, b) > 12);
    }

    #[test]
    fn archive_finds_near_duplicates() {
        let mut archive = ArchiveIndex::default();
        assert!(archive.insert(simhash("Flood hits Wales substation"), "k1".to_owned()));
        assert!(!archive.insert(simhash("Flood hits Wales substation"), "k2".to_owned()));
        let near = archive.near_duplicate(simhash("Flood hits Wales substation"));
        assert_eq!(near.expect("near").1, "k1");
        assert!(archive
            .near_duplicate(simhash("Dover port strike"))
            .is_none());
    }
}
