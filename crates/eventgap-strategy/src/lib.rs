//! Strategy layer (WORK-PROGRAM wave E): what to *do* with scored
//! opportunities — portfolio theses, staged capital exposure, lane
//! budget allocation, calibration accounting, pre-written playbooks,
//! market sizing, timing, and pre-gate filtering.
//!
//! Money is carried as Decimal strings (estate convention; floats
//! refuse money). Nothing here places real bets: deployment is
//! gated on measured hit-rates (WORK-PROGRAM #93).

pub mod backtest;
pub mod bandit;
pub mod calibration;
pub mod classify;
pub mod ensemble;
pub mod geo;
pub mod leadtime;
pub mod paper;
pub mod playbook;
pub mod sizing;

/// Crate error type.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A config file is malformed or violates policy.
    #[error("strategy config: {0}")]
    Config(String),
    /// The LLM seam failed.
    #[error("llm: {0}")]
    Llm(String),
    /// Local I/O failure.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}
