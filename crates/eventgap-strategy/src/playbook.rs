//! Playbooks (WORK-PROGRAM #94): pre-written action plans attached at
//! verification. A verified opportunity routes itself — the operator
//! reads an action plan, not a bare hypothesis.
//!
//! Regulatory dependency (WORK-PROGRAM #96): playbooks declare the
//! rule the opportunity depends on; consultations joining that rule
//! flag the opportunity as rule-fragile.

use serde::{Deserialize, Serialize};

/// One playbook: how to act on an event class / geography match.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Playbook {
    /// Event class slug this playbook serves (e.g. `flood`).
    pub event_class: String,
    /// Optional geography filter (`uk:glasgow`); empty = all.
    #[serde(default)]
    pub geography: String,
    /// Ordered actions.
    pub actions: Vec<String>,
    /// The regulation the opportunity depends on, when any
    /// (WORK-PROGRAM #96).
    #[serde(default)]
    pub regulatory_dependency: Option<String>,
}

/// Attach the first matching playbook for an event class + geography.
#[must_use]
pub fn attach<'a>(
    playbooks: &'a [Playbook],
    event_class: &str,
    geography: &str,
) -> Option<&'a Playbook> {
    let matching: Vec<&Playbook> = playbooks
        .iter()
        .filter(|p| p.event_class == event_class)
        .collect();
    // Specific-geography playbooks outrank the generic one.
    matching
        .iter()
        .find(|p| !p.geography.is_empty() && p.geography == geography)
        .copied()
        .or_else(|| matching.iter().find(|p| p.geography.is_empty()).copied())
}

/// Parse a `playbooks.toml` document.
///
/// # Errors
///
/// [`crate::Error::Config`] on malformed TOML.
pub fn load(text: &str) -> Result<Vec<Playbook>, crate::Error> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        playbooks: Vec<Playbook>,
    }
    let file: File = toml::from_str(text)
        .map_err(|source| crate::Error::Config(format!("playbooks: {source}")))?;
    Ok(file.playbooks)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{attach, load};

    #[test]
    fn loads_and_matches_specific_first() {
        let text = r#"
[[playbooks]]
event_class = "flood"
actions = ["contact hire fleets", "monitor CH 77330"]

[[playbooks]]
event_class = "flood"
geography = "uk:glasgow"
actions = ["call Glasgow depots first"]
regulatory_dependency = "flood-defence-grant"
"#;
        let playbooks = load(text).expect("loads");
        assert_eq!(playbooks.len(), 2);
        let generic = attach(&playbooks, "flood", "uk:cardiff").expect("generic");
        assert!(generic.regulatory_dependency.is_none());
        let scoped = attach(&playbooks, "flood", "uk:glasgow").expect("scoped");
        assert_eq!(
            scoped.regulatory_dependency.as_deref(),
            Some("flood-defence-grant")
        );
        assert!(attach(&playbooks, "quake", "uk").is_none());
    }
}
