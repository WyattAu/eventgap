//! PSC ownership graph (WORK-PROGRAM #81): companies + persons of
//! significant control as nodes; ownership as directed edges. Two
//! uses: shock propagation (who is downstream of an affected company,
//! N hops) and entity centrality weighting (WORK-PROGRAM #84).
//!
//! Records come from the CH PSC API (adapter lane, wave-D); this
//! module is pure graph logic — hermetically testable.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

/// One ownership edge: `owner` controls `owned` (companies are
/// company numbers; persons get `p:<hash>` synthetic ids).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnershipEdge {
    /// Controlling node id.
    pub owner: String,
    /// Owned node id.
    pub owned: String,
}

/// The ownership graph.
#[derive(Debug, Clone, Default)]
pub struct OwnershipGraph {
    /// owner → owned set.
    edges: BTreeMap<String, BTreeSet<String>>,
}

impl OwnershipGraph {
    /// Build from records.
    #[must_use]
    pub fn new(edges: Vec<OwnershipEdge>) -> Self {
        let mut graph = Self::default();
        for edge in edges {
            graph
                .edges
                .entry(edge.owner)
                .or_default()
                .insert(edge.owned);
        }
        graph
    }

    /// Direct+indirect downstream nodes within `hops` of `seed`
    /// (BFS, deterministic order at every step).
    #[must_use]
    pub fn downstream(&self, seed: &str, hops: usize) -> BTreeSet<String> {
        let mut visited = BTreeSet::new();
        let mut frontier = BTreeSet::new();
        frontier.insert(seed.to_owned());
        for _ in 0..hops {
            let mut next = BTreeSet::new();
            for node in &frontier {
                if let Some(owned) = self.edges.get(node) {
                    for target in owned {
                        if visited.insert(target.clone()) {
                            next.insert(target.clone());
                        }
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        visited.remove(seed);
        visited
    }

    /// Degree centrality for one node: owned + owning (symmetric
    /// importance proxy for weighting entity mentions).
    #[must_use]
    pub fn centrality(&self, node: &str) -> usize {
        let out = self.edges.get(node).map_or(0, BTreeSet::len);
        let input = self
            .edges
            .values()
            .filter(|targets| targets.contains(node))
            .count();
        out + input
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

    use super::{OwnershipEdge, OwnershipGraph};

    fn graph() -> OwnershipGraph {
        OwnershipGraph::new(vec![
            OwnershipEdge {
                owner: "holding".to_owned(),
                owned: "opco1".to_owned(),
            },
            OwnershipEdge {
                owner: "holding".to_owned(),
                owned: "opco2".to_owned(),
            },
            OwnershipEdge {
                owner: "opco1".to_owned(),
                owned: "subco".to_owned(),
            },
        ])
    }

    #[test]
    fn propagation_hops() {
        let g = graph();
        let one_hop = g.downstream("holding", 1);
        assert!(one_hop.contains("opco1") && one_hop.contains("opco2"));
        assert!(!one_hop.contains("subco"));
        let two_hops = g.downstream("holding", 2);
        assert!(two_hops.contains("subco"));
        assert!(two_hops.contains("opco1"));
        assert!(!two_hops.contains("holding"));
    }

    #[test]
    fn centrality_counts_both_directions() {
        let g = graph();
        assert_eq!(g.centrality("holding"), 2);
        assert_eq!(g.centrality("subco"), 1);
        assert_eq!(g.centrality("opco1"), 2); // owns subco, owned by holding
    }
}
