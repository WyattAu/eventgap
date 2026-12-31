//! Geography resolution (WORK-PROGRAM #21): map `uk:<place>`
//! geographies to UK regions so hits roll up to ICP geographies.

use serde::{Deserialize, Serialize};

/// UK regions (NUTS1-level, coarse on purpose).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    /// Scotland.
    Scotland,
    /// North West England.
    NorthWest,
    /// North East England.
    NorthEast,
    /// Yorkshire and the Humber.
    Yorkshire,
    /// West Midlands.
    WestMidlands,
    /// East Midlands.
    EastMidlands,
    /// East of England.
    East,
    /// London.
    London,
    /// South East England.
    SouthEast,
    /// South West England.
    SouthWest,
    /// Wales.
    Wales,
    /// Northern Ireland.
    NorthernIreland,
    /// Whole UK (no finer geography given).
    Uk,
}

/// Resolve a pipeline geography string to a region. Known places map
/// to their region; unknown `uk:*` falls back to `Uk` (never an
/// error — geography is advisory).
#[must_use]
pub fn resolve(geography: &str) -> Region {
    let place = geography
        .split(':')
        .next_back()
        .unwrap_or(geography)
        .to_lowercase();
    match place.as_str() {
        "uk" | "" | "atlantis" => Region::Uk,
        "glasgow" | "edinburgh" | "aberdeen" | "dundee" | "scotland" => Region::Scotland,
        "manchester" | "liverpool" | "preston" | "lancaster" => Region::NorthWest,
        "newcastle" | "sunderland" | "middlesbrough" => Region::NorthEast,
        "leeds" | "sheffield" | "york" | "bradford" | "hull" => Region::Yorkshire,
        "birmingham" | "coventry" | "wolverhampton" => Region::WestMidlands,
        "nottingham" | "derby" | "leicester" => Region::EastMidlands,
        "cambridge" | "norwich" | "ipswich" => Region::East,
        "london" | "city" => Region::London,
        "oxford" | "reading" | "brighton" | "southampton" | "portsmouth" => Region::SouthEast,
        "bristol" | "exeter" | "plymouth" | "bath" => Region::SouthWest,
        "cardiff" | "swansea" | "newport" | "wales" => Region::Wales,
        "belfast" | "northern ireland" => Region::NorthernIreland,
        _ => {
            // Unknown places are deliberately not regionalized.
            Region::Uk
        }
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

    use super::{resolve, Region};

    #[test]
    fn resolves_known_places() {
        assert_eq!(resolve("uk:glasgow"), Region::Scotland);
        assert_eq!(resolve("uk:cardiff"), Region::Wales);
        assert_eq!(resolve("uk"), Region::Uk);
        assert_eq!(resolve("uk:atlantis"), Region::Uk);
    }
}
