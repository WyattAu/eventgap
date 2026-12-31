//! `normalize_title` never panics on arbitrary input and holds the
//! length cap (REQ-101, REQ-EVG-003).

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let normalized = eventgap_core::normalize::normalize_title(text);
        assert!(normalized.len() <= eventgap_core::normalize::MAX_NORMALIZED_LEN);
    }
});
