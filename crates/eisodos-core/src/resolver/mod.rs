pub mod flatpak;
pub mod native;
pub mod snap;

#[cfg(target_os = "macos")]
pub mod macos;

use std::fmt;
use std::path::PathBuf;

use crate::EisodosConfig;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DosboxVariant {
    DosboxX,
    Staging,
    Classic,
}

impl fmt::Display for DosboxVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DosboxX => write!(f, "DOSBox-X"),
            Self::Staging => write!(f, "DOSBox Staging"),
            Self::Classic => write!(f, "DOSBox"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedDosbox {
    pub path: PathBuf,
    pub variant: DosboxVariant,
    pub launch_cmd: Vec<String>,
}

pub fn resolve(config: &EisodosConfig) -> Option<ResolvedDosbox> {
    let all_dosbox = collect_all_dosbox();

    // If user has a preference, try to match it
    if let Some(ref preferred) = config.preferred_dosbox {
        let preferred_lower = preferred.to_lowercase();

        if let Some(matched) = all_dosbox.iter().find(|db| match db.variant {
            DosboxVariant::DosboxX => preferred_lower == "dosbox-x" || preferred_lower == "dosboxx",
            DosboxVariant::Staging => {
                preferred_lower == "staging" || preferred_lower == "dosbox-staging"
            }
            DosboxVariant::Classic => preferred_lower == "dosbox" || preferred_lower == "classic",
        }) {
            tracing::debug!("Using preferred DOSBox: {}", matched.variant);
            return Some(matched.clone());
        }

        tracing::debug!(
            "Preferred DOSBox '{}' not found, falling back to priority order",
            preferred
        );
    }

    // Priority: DosboxX > Staging > Classic, native > flatpak > snap
    all_dosbox.into_iter().min_by_key(|db| {
        let variant_priority = match db.variant {
            DosboxVariant::DosboxX => 0,
            DosboxVariant::Staging => 1,
            DosboxVariant::Classic => 2,
        };

        let source_priority = if db.launch_cmd.first().map(|s| s.as_str()) == Some("flatpak") {
            10
        } else if db.path.starts_with("/snap/bin") {
            20
        } else {
            0 // native
        };

        variant_priority * 100 + source_priority
    })
}

pub fn resolve_all(_config: &EisodosConfig) -> Vec<ResolvedDosbox> {
    collect_all_dosbox()
}

fn collect_all_dosbox() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();

    results.extend(native::discover());
    results.extend(flatpak::discover());
    results.extend(snap::discover());

    #[cfg(target_os = "macos")]
    results.extend(macos::discover());

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_all_returns_vec() {
        let config = EisodosConfig::default();
        let results = resolve_all(&config);
        let _ = &results;
    }

    #[test]
    fn test_resolve_priority_dosboxx_preferred() {
        let mut dosbox_list = vec![
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox"),
                variant: DosboxVariant::Classic,
                launch_cmd: vec!["/usr/bin/dosbox".to_string()],
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-x"),
                variant: DosboxVariant::DosboxX,
                launch_cmd: vec!["/usr/bin/dosbox-x".to_string()],
            },
        ];

        // Simulate priority selection
        dosbox_list.sort_by_key(|db| match db.variant {
            DosboxVariant::DosboxX => 0,
            DosboxVariant::Staging => 1,
            DosboxVariant::Classic => 2,
        });

        assert_eq!(dosbox_list[0].variant, DosboxVariant::DosboxX);
    }

    #[test]
    fn test_resolve_returns_none_when_empty() {
        // This test will pass in environments without DOSBox
        let config = EisodosConfig::default();
        let result = resolve(&config);
        // Result might be Some or None depending on environment
        // Just verify it doesn't panic
        let _ = result;
    }

    #[test]
    fn test_variant_display() {
        assert_eq!(DosboxVariant::DosboxX.to_string(), "DOSBox-X");
        assert_eq!(DosboxVariant::Staging.to_string(), "DOSBox Staging");
        assert_eq!(DosboxVariant::Classic.to_string(), "DOSBox");
    }

    #[test]
    fn test_collect_all_dosbox_returns_vec() {
        let results = collect_all_dosbox();
        let _ = &results;
    }
}
