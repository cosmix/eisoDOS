use std::path::PathBuf;

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();

    // Check for .app bundles in /Applications
    let app_bundles = [
        ("DOSBox-X.app", DosboxVariant::DosboxX),
        ("DOSBox Staging.app", DosboxVariant::Staging),
        ("DOSBox.app", DosboxVariant::Classic),
    ];

    for (app_name, variant) in app_bundles {
        let app_path = PathBuf::from("/Applications").join(app_name);
        if app_path.exists() {
            tracing::debug!("Found macOS app: {}", app_path.display());
            results.push(ResolvedDosbox {
                path: app_path.clone(),
                variant: variant.clone(),
                source: DosboxSource::AppBundle,
                launch_cmd: vec![
                    "open".to_string(),
                    "-a".to_string(),
                    app_name.to_string(),
                    "--args".to_string(),
                ],
            });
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
    ];

    for base_path in homebrew_paths {
        for (binary_name, variant) in binaries {
            let binary_path = PathBuf::from(base_path).join(binary_name);
            if binary_path.exists() {
                tracing::debug!("Found Homebrew binary: {}", binary_path.display());
                results.push(ResolvedDosbox {
                    path: binary_path.clone(),
                    variant: variant.clone(),
                    source: DosboxSource::Native,
                    launch_cmd: vec![binary_path.to_string_lossy().to_string()],
                });
            }
        }
    }

    results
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
}
