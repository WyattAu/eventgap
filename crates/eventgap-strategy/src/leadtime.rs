//! Lead-time models (WORK-PROGRAM #90): per event class, the
//! distribution of event→formation-peak offsets. The digest schedules
//! follow-ups at the predicted peak instead of a flat reminder.

use serde::{Deserialize, Serialize};

/// One observation: event class, event day, the day formations
/// One observation: event class, event day, the day formations
/// peaked afterward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadTimeObservation {
    /// Event class slug (e.g. `flood`, `outage`, `regulatory`).
    pub class: String,
    /// Event day.
    pub event_day: i64,
    /// Observed peak-formation day.
    pub peak_day: i64,
}

/// Predicted peak offset (mean) for a class; `None` without
/// observations.
#[must_use]
pub fn predict_peak(class: &str, observations: &[LeadTimeObservation]) -> Option<i64> {
    let offsets: Vec<i64> = observations
        .iter()
        .filter(|o| o.class == class)
        .map(|o| o.peak_day - o.event_day)
        .collect();
    if offsets.is_empty() {
        return None;
    }
    let sum: i64 = offsets.iter().sum();
    Some(sum / i64::try_from(offsets.len()).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{predict_peak, LeadTimeObservation};

    #[test]
    fn predicts_mean_offset() {
        let observations = vec![
            LeadTimeObservation {
                class: "flood".to_owned(),
                event_day: 0,
                peak_day: 7,
            },
            LeadTimeObservation {
                class: "flood".to_owned(),
                event_day: 10,
                peak_day: 19,
            },
            LeadTimeObservation {
                class: "outage".to_owned(),
                event_day: 0,
                peak_day: 2,
            },
        ];
        assert_eq!(predict_peak("flood", &observations), Some(8));
        assert_eq!(predict_peak("outage", &observations), Some(2));
        assert_eq!(predict_peak("quake", &observations), None);
    }
}
