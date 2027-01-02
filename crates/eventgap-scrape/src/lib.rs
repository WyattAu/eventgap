//! Ingest adapters for eventgap (REQ-EVG-005 / ADR-0002).
//!
//! The transport is a seam (`Fetcher`): production wires the
//! dogfooded `fetch-kit` client (retries, breaker-capable); tests wire
//! [`transport::MockFetcher`] with fixture bodies. Every adapter is
//! parse-only — it turns a body into normalized [`RawItem`]s and never
//! learns about the store. Lanes:
//!
//! | lane | source | auth |
//! |---|---|---|
//! | `gdelt` | GDELT 2.0 doc API | keyless |
//! | `rss` | RSS 2.0 / Atom feeds | keyless |
//! | `companies_house` | CH advanced-search | basic auth (key file/env) |
//! | `tenders` | Contracts Finder notices search | keyless |
//! | `complaints` | problem-miner findings index | local file |
//!
//! Auth material never lives in config: headers are built by the
//! caller from env/key files and passed in (ADR-0015 pattern).

pub mod ch_diff;
pub mod complaints;
pub mod config;
pub mod gdelt;
pub mod lane_info;
pub mod lanes;
pub mod manifest;
pub mod rss;
pub mod run;
pub mod schedule;
pub mod tenders;
pub mod transport;
