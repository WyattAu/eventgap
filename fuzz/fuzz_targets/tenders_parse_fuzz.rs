//! Tender-body fuzzing (WORK-PROGRAM #41): the notices parser never
//! panics on arbitrary input.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = eventgap_scrape::tenders::parse_notices(text);
    }
});
