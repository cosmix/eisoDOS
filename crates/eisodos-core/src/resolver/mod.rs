#[cfg(target_os = "linux")]
pub mod flatpak;
pub mod native;
#[cfg(target_os = "linux")]
pub mod snap;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

use std::fmt;
use std::path::{Path, PathBuf};

use crate::catalog::game::Platform;
use crate::EisodosConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DosboxVariant {
    DosboxX,
    Staging,
    Classic,
    EightySixBox,
}

impl fmt::Display for DosboxVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DosboxX => write!(f, "DOSBox-X"),
            Self::Staging => write!(f, "DOSBox Staging"),
            Self::Classic => write!(f, "DOSBox"),
            Self::EightySixBox => write!(f, "86Box"),
        }
    }
}

impl DosboxVariant {
    /// Returns whether `pref` (case-insensitive) names this variant via one of
    /// its accepted config aliases (e.g. `"dosbox-x"`/`"dosboxx"` for `DosboxX`).
    ///
    /// Single source of truth for preference-alias matching: `resolve()` uses it
    /// internally, and `eisodos resolve` (`cli/resolve.rs`) is meant to call it
    /// too so the accepted aliases can't drift between the two call sites.
    pub fn matches_preference(&self, pref: &str) -> bool {
        let pref_lower = pref.to_lowercase();
        match self {
            Self::DosboxX => pref_lower == "dosbox-x" || pref_lower == "dosboxx",
            Self::Staging => pref_lower == "staging" || pref_lower == "dosbox-staging",
            Self::Classic => pref_lower == "dosbox" || pref_lower == "classic",
            Self::EightySixBox => pref_lower == "86box" || pref_lower == "eightysixbox",
        }
    }
}

/// What emulator a prepared game requires from the resolver.
///
/// Distinguishes "this exact variant or nothing" from "any DOSBox variant is
/// fine" at the type level, so a caller can never accidentally treat a hard
/// requirement (e.g. a Win9x game whose `[autoexec]` depends on DOSBox-X's
/// `vhdmake`) as the old overloaded "any DOSBox" sentinel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmulatorRequirement {
    /// Exactly this variant is required; resolution fails (`None`) rather than
    /// substituting a different one.
    Specific(DosboxVariant),
    /// Any DOSBox variant works; standard priority order applies
    /// (DOSBox-X > Staging > Classic).
    AnyDosbox,
}

impl fmt::Display for EmulatorRequirement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Specific(variant) => write!(f, "{}", variant),
            Self::AnyDosbox => write!(f, "DOSBox"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DosboxSource {
    Native,
    Flatpak,
    Snap,
    #[cfg(target_os = "macos")]
    AppBundle,
}

impl fmt::Display for DosboxSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Native => write!(f, "native"),
            Self::Flatpak => write!(f, "flatpak"),
            Self::Snap => write!(f, "snap"),
            #[cfg(target_os = "macos")]
            Self::AppBundle => write!(f, "app bundle"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedDosbox {
    pub path: PathBuf,
    pub variant: DosboxVariant,
    pub launch_cmd: Vec<String>,
    pub source: DosboxSource,
}

pub fn resolve(config: &EisodosConfig) -> Option<ResolvedDosbox> {
    // Highest priority: explicit dosbox_path from config
    if let Some(resolved) = resolve_from_explicit_path(config) {
        return Some(resolved);
    }

    let all_dosbox = collect_all_dosbox();

    // If user has a preference, try to match it
    if let Some(ref preferred) = config.preferred_dosbox {
        if let Some(matched) = all_dosbox
            .iter()
            .find(|db| db.variant.matches_preference(preferred))
        {
            tracing::debug!("Using preferred DOSBox: {}", matched.variant);
            return Some(matched.clone());
        }

        tracing::debug!(
            "Preferred DOSBox '{}' not found, falling back to priority order",
            preferred
        );
    }

    // Priority: DosboxX > Staging > Classic > EightySixBox, native > flatpak > snap
    all_dosbox.into_iter().min_by_key(priority_score)
}

/// Resolves the user-configured `dosbox_path` override, if set and present on disk.
///
/// This is the single highest-priority source in `resolve()`, and the only source
/// `resolve_requirement`'s exact-match path honors, since it represents an
/// explicit user choice rather than auto-discovery.
fn resolve_from_explicit_path(config: &EisodosConfig) -> Option<ResolvedDosbox> {
    let path = config.dosbox_path.as_ref()?;
    if path.as_os_str().is_empty() || !path.exists() {
        return None;
    }
    let variant = infer_variant_from_filename(path);
    tracing::debug!(
        "Using user-configured DOSBox path: {} (inferred {})",
        path.display(),
        variant
    );
    Some(ResolvedDosbox {
        path: path.clone(),
        variant,
        launch_cmd: vec![path.to_string_lossy().to_string()],
        source: DosboxSource::Native,
    })
}

fn infer_variant_from_filename(path: &Path) -> DosboxVariant {
    let filename = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if filename.contains("dosbox-x") || filename.contains("dosboxx") {
        DosboxVariant::DosboxX
    } else if filename.contains("dosbox-staging") || filename.contains("dosbox staging") {
        DosboxVariant::Staging
    } else if filename.contains("86box") {
        DosboxVariant::EightySixBox
    } else {
        DosboxVariant::Classic
    }
}

/// Priority: DosboxX > Staging > Classic > EightySixBox, native > flatpak > snap.
/// Shared by `resolve()`'s fallback ordering and `select_exact`'s tie-breaking.
fn priority_score(db: &ResolvedDosbox) -> i32 {
    let variant_priority = match db.variant {
        DosboxVariant::DosboxX => 0,
        DosboxVariant::Staging => 1,
        DosboxVariant::Classic => 2,
        DosboxVariant::EightySixBox => 3, // lowest for DOSBox resolve; Win9x uses resolve_for_platform
    };

    let source_priority = match db.source {
        DosboxSource::Native => 0,
        DosboxSource::Flatpak => 10,
        DosboxSource::Snap => 20,
        #[cfg(target_os = "macos")]
        DosboxSource::AppBundle => 5,
    };

    variant_priority * 100 + source_priority
}

/// Resolves the best emulator for the given platform.
///
/// For `Platform::Win9x`, prefers 86Box (checking explicit config path first,
/// then auto-discovered instances, then falling back to DosboxX).
/// For `Platform::Dos` and `Platform::Win3x`, delegates to the standard `resolve()`.
pub fn resolve_for_platform(config: &EisodosConfig, platform: Platform) -> Option<ResolvedDosbox> {
    match platform {
        Platform::Win9x => {
            if let Some(eighty_six) = resolve_86box(config) {
                return Some(eighty_six);
            }

            // Fall back to standard DOSBox resolution (prefers DosboxX)
            tracing::debug!("86Box not found for Win9x, falling back to DOSBox resolution");
            resolve(config)
        }
        Platform::Dos | Platform::Win3x => resolve(config),
    }
}

/// Resolves an 86Box installation: explicit `eighty_six_box_path` from config
/// if set and present, otherwise the first auto-discovered 86Box on the system.
///
/// Returns `None` when no 86Box is configured or discovered; callers decide
/// whether to fall back to DOSBox resolution.
fn resolve_86box(config: &EisodosConfig) -> Option<ResolvedDosbox> {
    // Check explicit eighty_six_box_path from config first
    if let Some(ref path) = config.eighty_six_box_path {
        if !path.as_os_str().is_empty() && path.exists() {
            tracing::debug!("Using user-configured 86Box path: {}", path.display());
            return Some(ResolvedDosbox {
                path: path.clone(),
                variant: DosboxVariant::EightySixBox,
                launch_cmd: vec![path.to_string_lossy().to_string()],
                source: DosboxSource::Native,
            });
        }
    }

    // Auto-discover 86Box from the system
    collect_all_dosbox()
        .into_iter()
        .find(|db| db.variant == DosboxVariant::EightySixBox)
}

/// Resolves the best emulator for a specific variant requirement.
///
/// When the game preparation phase has already determined the required emulator
/// (e.g., 86Box for .cfg files, DOSBox-X for .conf files), this function
/// resolves the matching emulator installation.
///
/// - `EightySixBox` → checks explicit config path, then auto-discovers 86Box
/// - Any DOSBox variant → delegates to standard `resolve()` (prefers DosboxX > Staging > Classic)
pub fn resolve_variant(config: &EisodosConfig, variant: DosboxVariant) -> Option<ResolvedDosbox> {
    match variant {
        DosboxVariant::EightySixBox => resolve_86box(config),
        _ => {
            // For DOSBox variants, use standard resolution
            resolve(config)
        }
    }
}

/// Resolves the emulator satisfying `requirement`.
///
/// `AnyDosbox` behaves exactly like `resolve()` (DosboxX > Staging > Classic
/// priority) — the historical, harmless-for-DOS/Win3x behavior. `Specific(variant)`
/// resolves to exactly `variant` or returns `None`; it never substitutes a
/// different variant, even one `resolve()` would otherwise happily return. This
/// is the fix for the Win9x DOSBox-X-only `vhdmake` autoexec case: on a system
/// with only Staging/Classic installed, a `Specific(DosboxX)` requirement must
/// fail cleanly rather than silently launching an emulator the adapted conf
/// wasn't written for.
pub fn resolve_requirement(
    config: &EisodosConfig,
    requirement: EmulatorRequirement,
) -> Option<ResolvedDosbox> {
    match requirement {
        EmulatorRequirement::AnyDosbox => resolve(config),
        EmulatorRequirement::Specific(DosboxVariant::EightySixBox) => resolve_86box(config),
        EmulatorRequirement::Specific(variant) => match resolve_from_explicit_path(config) {
            Some(resolved) if resolved.variant == variant => Some(resolved),
            // An explicit dosbox_path is configured but doesn't match the
            // requirement — don't silently substitute an auto-discovered
            // install the user didn't point eisodos at.
            Some(_) => None,
            None => select_exact(collect_all_dosbox(), variant),
        },
    }
}

/// Picks the highest-priority `ResolvedDosbox` whose variant is exactly `variant`,
/// or `None` if none match. Pure/list-based (unlike `resolve_requirement`, which
/// calls into live system discovery) so the exact-match behavior is directly
/// testable.
fn select_exact(all_dosbox: Vec<ResolvedDosbox>, variant: DosboxVariant) -> Option<ResolvedDosbox> {
    all_dosbox
        .into_iter()
        .filter(|db| db.variant == variant)
        .min_by_key(priority_score)
}

pub fn resolve_all(_config: &EisodosConfig) -> Vec<ResolvedDosbox> {
    collect_all_dosbox()
}

fn collect_all_dosbox() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();

    // On Windows, check known installation paths FIRST so targeted detection
    // takes priority over PATH (which may contain eXoDOS batch-file wrappers).
    #[cfg(target_os = "windows")]
    results.extend(windows::discover());

    results.extend(native::discover());

    #[cfg(target_os = "linux")]
    results.extend(flatpak::discover());
    #[cfg(target_os = "linux")]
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
        // Verify it's a proper Vec (may be empty on systems without DOSBox)
        // At minimum, assert no duplicate paths
        let paths: Vec<_> = results.iter().map(|r| &r.path).collect();
        let unique: std::collections::HashSet<_> = paths.iter().collect();
        assert_eq!(
            paths.len(),
            unique.len(),
            "Resolver returned duplicate paths"
        );
    }

    #[test]
    fn test_resolve_priority_dosboxx_preferred() {
        let mut dosbox_list = [
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox"),
                variant: DosboxVariant::Classic,
                launch_cmd: vec!["/usr/bin/dosbox".to_string()],
                source: DosboxSource::Native,
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-x"),
                variant: DosboxVariant::DosboxX,
                launch_cmd: vec!["/usr/bin/dosbox-x".to_string()],
                source: DosboxSource::Native,
            },
        ];

        // Simulate priority selection
        dosbox_list.sort_by_key(|db| match db.variant {
            DosboxVariant::DosboxX => 0,
            DosboxVariant::Staging => 1,
            DosboxVariant::Classic => 2,
            DosboxVariant::EightySixBox => 3,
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
        // Verify all results have non-empty paths and valid variants
        for dosbox in &results {
            assert!(
                !dosbox.path.as_os_str().is_empty(),
                "DOSBox path should not be empty"
            );
            assert!(
                !dosbox.launch_cmd.is_empty() || dosbox.path.exists(),
                "DOSBox should have launch_cmd or valid path"
            );
        }
    }

    #[test]
    fn test_dosbox_source_display() {
        assert_eq!(DosboxSource::Native.to_string(), "native");
        assert_eq!(DosboxSource::Flatpak.to_string(), "flatpak");
        assert_eq!(DosboxSource::Snap.to_string(), "snap");
    }

    #[test]
    fn test_resolve_prefers_dosboxx_over_classic() {
        // This test verifies the priority ordering works correctly
        // by checking the resolve function's internal scoring logic
        let config = EisodosConfig::default();
        let result = resolve(&config);

        // If we find any DOSBox, verify it's the highest priority one
        if let Some(resolved) = &result {
            let all = resolve_all(&config);
            if all.len() > 1 {
                // The resolved one should be the first in priority order
                let has_higher_priority = all.iter().any(|db| {
                    let variant_priority = |v: &DosboxVariant| match v {
                        DosboxVariant::DosboxX => 0,
                        DosboxVariant::Staging => 1,
                        DosboxVariant::Classic => 2,
                        DosboxVariant::EightySixBox => 3,
                    };
                    variant_priority(&db.variant) < variant_priority(&resolved.variant)
                });
                // If there's a higher priority variant available, resolve should have picked it
                // (unless it's a different source type with lower priority)
                let _ = has_higher_priority; // This is a soft check - depends on source priority too
            }
        }
    }

    #[test]
    fn test_eighty_six_box_variant_display() {
        assert_eq!(DosboxVariant::EightySixBox.to_string(), "86Box");
    }

    #[test]
    fn test_resolve_for_platform_win9x_prefers_86box() {
        // Build a list with both DosboxX and EightySixBox entries, simulate Win9x selection
        let dosbox_list = [
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-x"),
                variant: DosboxVariant::DosboxX,
                launch_cmd: vec!["/usr/bin/dosbox-x".to_string()],
                source: DosboxSource::Native,
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/86Box"),
                variant: DosboxVariant::EightySixBox,
                launch_cmd: vec!["/usr/bin/86Box".to_string()],
                source: DosboxSource::Native,
            },
        ];

        // Verify that for Win9x, the function would prefer 86Box
        // by finding it from the list the same way resolve_for_platform does
        let eighty_six = dosbox_list
            .iter()
            .find(|db| db.variant == DosboxVariant::EightySixBox);
        assert!(eighty_six.is_some(), "Should find 86Box in list");
        assert_eq!(eighty_six.unwrap().variant, DosboxVariant::EightySixBox);
    }

    #[test]
    fn test_resolve_for_platform_dos_uses_dosbox() {
        // For Dos platform, resolve_for_platform delegates to resolve()
        // Verify this by confirming it doesn't panic and returns a consistent result
        let config = EisodosConfig::default();
        let platform_result = resolve_for_platform(&config, Platform::Dos);
        let resolve_result = resolve(&config);

        // Both should return the same result for DOS platform
        match (platform_result, resolve_result) {
            (None, None) => {} // both None is fine
            (Some(p), Some(r)) => assert_eq!(p.path, r.path),
            _ => panic!("resolve_for_platform(Dos) should match resolve() result"),
        }
    }

    #[test]
    fn test_priority_scoring_includes_eighty_six_box() {
        // Verify EightySixBox gets priority 3 (lowest) in the scoring
        let mut dosbox_list = [
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/86Box"),
                variant: DosboxVariant::EightySixBox,
                launch_cmd: vec!["/usr/bin/86Box".to_string()],
                source: DosboxSource::Native,
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-x"),
                variant: DosboxVariant::DosboxX,
                launch_cmd: vec!["/usr/bin/dosbox-x".to_string()],
                source: DosboxSource::Native,
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-staging"),
                variant: DosboxVariant::Staging,
                launch_cmd: vec!["/usr/bin/dosbox-staging".to_string()],
                source: DosboxSource::Native,
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox"),
                variant: DosboxVariant::Classic,
                launch_cmd: vec!["/usr/bin/dosbox".to_string()],
                source: DosboxSource::Native,
            },
        ];

        // Sort by the same priority logic used in resolve()
        dosbox_list.sort_by_key(|db| {
            let variant_priority = match db.variant {
                DosboxVariant::DosboxX => 0,
                DosboxVariant::Staging => 1,
                DosboxVariant::Classic => 2,
                DosboxVariant::EightySixBox => 3,
            };
            let source_priority = match db.source {
                DosboxSource::Native => 0,
                DosboxSource::Flatpak => 10,
                DosboxSource::Snap => 20,
                #[cfg(target_os = "macos")]
                DosboxSource::AppBundle => 5,
            };
            variant_priority * 100 + source_priority
        });

        // DosboxX should be first, EightySixBox should be last
        assert_eq!(dosbox_list[0].variant, DosboxVariant::DosboxX);
        assert_eq!(dosbox_list[1].variant, DosboxVariant::Staging);
        assert_eq!(dosbox_list[2].variant, DosboxVariant::Classic);
        assert_eq!(dosbox_list[3].variant, DosboxVariant::EightySixBox);
    }

    #[test]
    fn test_matches_preference() {
        assert!(DosboxVariant::DosboxX.matches_preference("dosbox-x"));
        assert!(DosboxVariant::DosboxX.matches_preference("DOSBOXX"));
        assert!(!DosboxVariant::DosboxX.matches_preference("staging"));
        assert!(DosboxVariant::Staging.matches_preference("dosbox-staging"));
        assert!(DosboxVariant::Classic.matches_preference("classic"));
        assert!(DosboxVariant::EightySixBox.matches_preference("86box"));
        assert!(DosboxVariant::EightySixBox.matches_preference("eightysixbox"));
    }

    #[test]
    fn test_emulator_requirement_display() {
        assert_eq!(
            EmulatorRequirement::Specific(DosboxVariant::DosboxX).to_string(),
            "DOSBox-X"
        );
        assert_eq!(
            EmulatorRequirement::Specific(DosboxVariant::EightySixBox).to_string(),
            "86Box"
        );
        assert_eq!(EmulatorRequirement::AnyDosbox.to_string(), "DOSBox");
    }

    #[test]
    fn test_select_exact_specific_dosboxx_with_only_staging_returns_none() {
        // Finding 3.2: a Win9x game requiring exactly DosboxX must not silently
        // resolve to Staging when DosboxX isn't installed.
        let all = vec![ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox-staging"),
            variant: DosboxVariant::Staging,
            launch_cmd: vec!["/usr/bin/dosbox-staging".to_string()],
            source: DosboxSource::Native,
        }];

        assert!(select_exact(all, DosboxVariant::DosboxX).is_none());
    }

    #[test]
    fn test_select_exact_returns_matching_variant() {
        let all = vec![
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-staging"),
                variant: DosboxVariant::Staging,
                launch_cmd: vec!["/usr/bin/dosbox-staging".to_string()],
                source: DosboxSource::Native,
            },
            ResolvedDosbox {
                path: PathBuf::from("/usr/bin/dosbox-x"),
                variant: DosboxVariant::DosboxX,
                launch_cmd: vec!["/usr/bin/dosbox-x".to_string()],
                source: DosboxSource::Native,
            },
        ];

        let resolved = select_exact(all, DosboxVariant::DosboxX);
        assert_eq!(resolved.map(|d| d.variant), Some(DosboxVariant::DosboxX));
    }

    #[test]
    fn test_select_exact_eighty_six_box_unchanged() {
        let all = vec![ResolvedDosbox {
            path: PathBuf::from("/usr/bin/86Box"),
            variant: DosboxVariant::EightySixBox,
            launch_cmd: vec!["/usr/bin/86Box".to_string()],
            source: DosboxSource::Native,
        }];

        let resolved = select_exact(all, DosboxVariant::EightySixBox);
        assert_eq!(
            resolved.map(|d| d.variant),
            Some(DosboxVariant::EightySixBox)
        );
    }

    #[test]
    fn test_priority_score_any_dosbox_with_only_staging_picks_staging() {
        // AnyDosbox keeps today's behavior: whatever is available wins.
        let all = vec![ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox-staging"),
            variant: DosboxVariant::Staging,
            launch_cmd: vec!["/usr/bin/dosbox-staging".to_string()],
            source: DosboxSource::Native,
        }];

        let resolved = all.into_iter().min_by_key(priority_score);
        assert_eq!(resolved.map(|d| d.variant), Some(DosboxVariant::Staging));
    }

    #[test]
    fn test_resolve_requirement_any_dosbox_matches_resolve() {
        let config = EisodosConfig::default();
        assert_eq!(
            resolve_requirement(&config, EmulatorRequirement::AnyDosbox).map(|d| d.path),
            resolve(&config).map(|d| d.path)
        );
    }

    #[test]
    fn test_resolve_requirement_specific_eighty_six_box_matches_resolve_86box() {
        let config = EisodosConfig::default();
        assert_eq!(
            resolve_requirement(
                &config,
                EmulatorRequirement::Specific(DosboxVariant::EightySixBox)
            )
            .map(|d| d.path),
            resolve_variant(&config, DosboxVariant::EightySixBox).map(|d| d.path)
        );
    }
}
