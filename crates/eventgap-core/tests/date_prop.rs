#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! Property tests (proptest — estate parity with the Rust kits'
//! property class): date parsing and normalization never panic on
//! arbitrary input, and valid dates round-trip (REQ-EVG-002).

use eventgap_core::date::{day_to_ymd, parse_day, parse_rfc3339};
use eventgap_core::normalize::{jaccard, normalize_title};
use proptest::prelude::*;

proptest! {
    #[test]
    fn ts_parse_never_panics(input in ".{0,80}") {
        let _ = parse_rfc3339(&input);
        let _ = parse_day(&input);
    }

    #[test]
    fn valid_timestamps_parse(stamp in "[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9])T(0[0-9]|1[0-9]|2[0-3]):[0-5][0-9](:[0-5][0-9])?(Z|\\+0[0-9]:?[0-5][0-9])") {
        prop_assert!(parse_rfc3339(&stamp).is_some(), "should parse: {stamp}");
    }

    #[test]
    fn days_round_trip(days in -20_000i64..=40_000i64) {
        let ymd = day_to_ymd(days);
        prop_assert_eq!(parse_day(&ymd), Some(days));
    }

    #[test]
    fn normalize_never_panics(input in ".{0,2000}") {
        let normalized = normalize_title(&input);
        prop_assert!(normalized.len() <= eventgap_core::normalize::MAX_NORMALIZED_LEN);
        let _ = jaccard(&normalized, &normalized);
    }
}
