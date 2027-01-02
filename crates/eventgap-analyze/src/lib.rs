//! Analysis stage (REQ-EVG-003/004/007): cluster raw items into
//! events, propose inefficiency hypotheses (LLM seam, hermetic fake
//! for tests), cross-verify against Companies House and tenders, and
//! gate on ≥2 distinct evidence kinds.

pub mod checkpoint;
pub mod cluster;
pub mod controls;
pub mod gate;
pub mod graph;
pub mod hypothesize;
pub mod saturation;
pub mod seasonality;
pub mod simhash;
pub mod triads;
pub mod verify;

/// Crate error type.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// LLM seam failure (transport or fail-closed schema rejection).
    #[error("llm: {0}")]
    Llm(String),
    /// Local file/IO failure.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}
