//! Domain core for the `eventgap` pipeline.
//!
//! eventgap detects real-world events (news, OSINT, filings, tenders,
//! complaints), clusters them, proposes inefficiency hypotheses, gates
//! them on independent evidence, ranks them, and tracks outcomes.
//!
//! This crate is the L0 pattern made concrete: zero *workspace*
//! dependencies. It is a std crate (ADR-0003 documents why the
//! template's `no_std` policy is not adopted here: serde/uuid/typedids
//! state payloads are the crate's purpose). Requirement tags refer to
//! REQUIREMENTS.md at the repo root.

#![forbid(unsafe_code)]

pub mod date;
pub mod model;
pub mod normalize;
pub mod ops;
pub mod store;
