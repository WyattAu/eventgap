//! Total date and timestamp primitives (REQ-EVG-002).
//!
//! Wall-clock-free: everything parses from strings or carries explicit
//! day numbers (days since 1970-01-01, via the dogfooded `civil-date`
//! kit). Parsing rejects invalid input with `None`, never panics, and
//! bounds memory with a hard length cap (REQ-101 spirit). All byte
//! access is checked (`get`) — the workspace denies slicing.

use civil_date::CivilDate;

/// Hard upper bound on any timestamp string we will parse (REQ-101).
pub const MAX_TS_LEN: usize = 40;

/// One parsed instant, reduced to the granularity the pipeline uses:
/// a day number (days since epoch) plus the seconds into that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    /// Days since 1970-01-01, UTC after applying the parsed offset.
    pub days: i64,
    /// Seconds into the day, `0..=86_399`.
    pub secs: u32,
}

/// Checked byte accessor — the workspace denies direct indexing.
fn byte_at(bytes: &[u8], pos: usize) -> Option<u8> {
    bytes.get(pos).copied()
}

/// Parse digits `bytes[start..start+width]` or `None`.
fn parse_num(bytes: &[u8], start: usize, width: usize) -> Option<i64> {
    let mut value: i64 = 0;
    for offset in 0..width {
        let b = byte_at(bytes, start + offset)?;
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(i64::from(b - b'0'))?;
    }
    Some(value)
}

/// Parse a strict RFC 3339 subset:
/// `YYYY-MM-DD[T ]HH:MM[:SS[.frac]]` followed by `Z`, `z`, or
/// `±HH[:MM|MM]`. Anything outside the subset is `None` (callers treat
/// unknown formats as "no usable publish time" rather than failing the
/// run).
#[must_use]
pub fn parse_rfc3339(input: &str) -> Option<Timestamp> {
    if input.len() > MAX_TS_LEN {
        return None;
    }
    let bytes = input.as_bytes();
    if bytes.len() < 16 {
        return None;
    }
    // Date part: YYYY-MM-DD
    let year = parse_num(bytes, 0, 4)?;
    if byte_at(bytes, 4)? != b'-' {
        return None;
    }
    let month = u32::try_from(parse_num(bytes, 5, 2)?).ok()?;
    if byte_at(bytes, 7)? != b'-' {
        return None;
    }
    let day = u32::try_from(parse_num(bytes, 8, 2)?).ok()?;
    let date = CivilDate::new(year, month, day)?;
    // Separator
    match byte_at(bytes, 10)? {
        b'T' | b't' | b' ' => {}
        _ => return None,
    }
    let hour = parse_num(bytes, 11, 2)?;
    if byte_at(bytes, 13)? != b':' {
        return None;
    }
    let minute = parse_num(bytes, 14, 2)?;
    if hour > 23 || minute > 59 {
        return None;
    }
    let mut pos = 16usize;
    let mut secs = 0u32;
    if byte_at(bytes, pos) == Some(b':') {
        secs = u32::try_from(parse_num(bytes, pos + 1, 2)?).ok()?;
        if secs > 59 {
            return None;
        }
        pos += 3;
    }
    // Optional fractional seconds — parsed and discarded (day precision).
    if byte_at(bytes, pos) == Some(b'.') {
        pos += 1;
        let mut digits = 0usize;
        while byte_at(bytes, pos).is_some_and(|b| b.is_ascii_digit()) {
            pos += 1;
            digits += 1;
        }
        if digits == 0 {
            return None;
        }
    }
    // Zone
    let zone_shift_min = match byte_at(bytes, pos)? {
        b'Z' | b'z' => {
            if bytes.len() != pos + 1 {
                return None;
            }
            0i64
        }
        sign @ (b'+' | b'-') => {
            let rest = bytes.len().checked_sub(pos + 1)?;
            let (zh, zm) = match rest {
                2 => (parse_num(bytes, pos + 1, 2)?, 0),
                4 => (parse_num(bytes, pos + 1, 2)?, parse_num(bytes, pos + 3, 2)?),
                5 if byte_at(bytes, pos + 3) == Some(b':') => {
                    (parse_num(bytes, pos + 1, 2)?, parse_num(bytes, pos + 4, 2)?)
                }
                _ => return None,
            };
            if zh > 23 || zm > 59 {
                return None;
            }
            let magnitude = zh * 60 + zm;
            if sign == b'+' {
                magnitude
            } else {
                -magnitude
            }
        }
        _ => return None,
    };
    // UTC = local − offset ("+02:00" means local is 2h ahead of UTC).
    let local_minutes = hour * 60 + minute - zone_shift_min;
    let mut days = date.to_days();
    if local_minutes < 0 {
        days -= 1;
    }
    if local_minutes >= 1_440 {
        days += 1;
    }
    let norm_minutes = local_minutes.rem_euclid(1_440);
    let norm_secs = norm_minutes
        .checked_mul(60)
        .and_then(|m| m.checked_add(i64::from(secs)))?;
    Some(Timestamp {
        days,
        secs: u32::try_from(norm_secs).ok()?,
    })
}

/// Day number for a validated `YYYY-MM-DD` civil triple (the one
/// place all adapters convert Y/M/D → day; single implementation).
#[must_use]
pub fn civil_day(year: i64, month: u32, day: u32) -> Option<i64> {
    CivilDate::new(year, month, day).map(CivilDate::to_days)
}

/// Day number for `YYYY-MM-DD` (no time part). `None` on any invalid
/// or out-of-cap input.
#[must_use]
pub fn parse_day(input: &str) -> Option<i64> {
    if input.len() != 10 || input.len() > MAX_TS_LEN {
        return None;
    }
    let bytes = input.as_bytes();
    if byte_at(bytes, 4) != Some(b'-') || byte_at(bytes, 7) != Some(b'-') {
        return None;
    }
    let year = parse_num(bytes, 0, 4)?;
    let month = u32::try_from(parse_num(bytes, 5, 2)?).ok()?;
    let day = u32::try_from(parse_num(bytes, 8, 2)?).ok()?;
    CivilDate::new(year, month, day).map(CivilDate::to_days)
}

/// Render a day number back to `YYYY-MM-DD`.
#[must_use]
pub fn day_to_ymd(days: i64) -> String {
    let date = CivilDate::from_days(days);
    format!("{:04}-{:02}-{:02}", date.year(), date.month(), date.day())
}

/// Render `days` + seconds as `YYYY-MM-DDTHH:MM:SSZ` (UTC).
#[must_use]
pub fn to_rfc3339_utc(days: i64, secs: u32) -> String {
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        day_to_ymd(days),
        secs / 3_600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Current wall clock as `(days, secs)`.
#[must_use]
pub fn now_parts() -> (i64, u32) {
    use std::time::{SystemTime, UNIX_EPOCH};
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => {
            let days = i64::try_from(d.as_secs() / 86_400).unwrap_or(i64::MAX);
            let secs = u32::try_from(d.as_secs() % 86_400).unwrap_or(0);
            (days, secs)
        }
        Err(_) => (0, 0),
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
    use super::{day_to_ymd, parse_day, parse_rfc3339, to_rfc3339_utc};

    #[test]
    fn parses_zulu() {
        let ts = parse_rfc3339("2026-12-31T12:34:56Z");
        assert_eq!(ts.expect("zulu parses").secs, 12 * 3_600 + 34 * 60 + 56);
    }

    #[test]
    fn parses_offset_shifting_day() {
        // 2027-01-01T00:30+02:00 is 2026-12-31T22:30Z.
        let ts = parse_rfc3339("2027-01-01T00:30+02:00").expect("offset parses");
        assert_eq!(ts.days, parse_day("2026-12-31").expect("day"));
        assert_eq!(ts.secs, 22 * 3_600 + 30 * 60);
    }

    #[test]
    fn rejects_garbage() {
        for bad in [
            "",
            "not-a-timestamp",
            "2026-13-40T00:00Z",
            "2026-12-31",
            "2026-12-31T99:00Z",
        ] {
            assert!(parse_rfc3339(bad).is_none(), "rejects {bad}");
        }
    }

    #[test]
    fn day_round_trips() {
        let day = parse_day("1970-01-02").expect("epoch+1");
        assert_eq!(day, 1);
        assert_eq!(day_to_ymd(day), "1970-01-02");
        assert_eq!(to_rfc3339_utc(day, 3_723), "1970-01-02T01:02:03Z");
    }
}
