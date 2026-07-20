use std::path::PathBuf;

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();

    // Check for .app bundles in /Applications.
    // We resolve the actual binary inside Contents/MacOS/ rather than using
    // `open -a`, because `open` returns immediately (before DOSBox exits)
    // and does not propagate the working directory to the spawned process.
    let app_bundles = [
        ("DOSBox-X.app", DosboxVariant::DosboxX),
        ("DOSBox Staging.app", DosboxVariant::Staging),
        ("DOSBox.app", DosboxVariant::Classic),
        ("86Box.app", DosboxVariant::EightySixBox),
    ];

    for (app_name, variant) in app_bundles {
        let app_path = PathBuf::from("/Applications").join(app_name);
        if app_path.exists() {
            if let Some(binary_path) = find_app_binary(&app_path) {
                tracing::debug!(
                    "Found macOS app bundle: {} -> binary: {}",
                    app_path.display(),
                    binary_path.display()
                );
                results.push(ResolvedDosbox {
                    path: binary_path.clone(),
                    variant,
                    source: DosboxSource::AppBundle,
                    launch_cmd: vec![binary_path.to_string_lossy().to_string()],
                });
            } else {
                tracing::warn!(
                    "Found macOS app bundle {} but could not locate binary inside it",
                    app_path.display()
                );
            }
        } else {
            tracing::debug!("macOS app not found: {}", app_path.display());
        }
    }

    // Check Homebrew locations
    let homebrew_paths = ["/opt/homebrew/bin", "/usr/local/bin"];

    let binaries = [
        ("dosbox-x", DosboxVariant::DosboxX),
        ("dosbox-staging", DosboxVariant::Staging),
        ("dosbox", DosboxVariant::Classic),
        ("86box", DosboxVariant::EightySixBox),
    ];

    for base_path in homebrew_paths {
        for (binary_name, variant) in binaries {
            let binary_path = PathBuf::from(base_path).join(binary_name);
            if binary_path.exists() {
                tracing::debug!("Found Homebrew binary: {}", binary_path.display());
                results.push(ResolvedDosbox {
                    path: binary_path.clone(),
                    variant,
                    source: DosboxSource::Native,
                    launch_cmd: vec![binary_path.to_string_lossy().to_string()],
                });
            }
        }
    }

    results
}

/// Find the executable binary inside a macOS .app bundle.
///
/// Looks in `AppName.app/Contents/MacOS/` for an executable file.
/// DOSBox bundles have exactly one main binary there.
fn find_app_binary(app_path: &std::path::Path) -> Option<PathBuf> {
    let macos_dir = app_path.join("Contents/MacOS");
    if !macos_dir.is_dir() {
        return None;
    }

    let entries = std::fs::read_dir(&macos_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(metadata) = path.metadata() {
                if metadata.permissions().mode() & 0o111 != 0 {
                    return Some(path);
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discover_returns_vec() {
        let results = discover();
        // Verify it returns without panicking
        let _ = &results;
    }

    #[test]
    fn test_find_app_binary_nonexistent() {
        let result = find_app_binary(std::path::Path::new("/nonexistent/App.app"));
        assert!(result.is_none());
    }

    #[test]
    fn test_find_app_binary_in_temp_bundle() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = tempfile::TempDir::new().unwrap();
        let macos_dir = temp_dir.path().join("Contents/MacOS");
        std::fs::create_dir_all(&macos_dir).unwrap();

        let binary = macos_dir.join("dosbox-x");
        std::fs::write(&binary, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();

        let result = find_app_binary(temp_dir.path());
        assert_eq!(result, Some(binary));
    }

    #[test]
    fn test_find_app_binary_skips_non_executable() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = tempfile::TempDir::new().unwrap();
        let macos_dir = temp_dir.path().join("Contents/MacOS");
        std::fs::create_dir_all(&macos_dir).unwrap();

        let non_exec = macos_dir.join("readme.txt");
        std::fs::write(&non_exec, b"not executable").unwrap();
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644)).unwrap();

        let result = find_app_binary(temp_dir.path());
        assert!(result.is_none());
    }
}
