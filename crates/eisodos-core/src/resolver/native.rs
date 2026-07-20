use std::path::{Path, PathBuf};

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();
    let mut seen_paths: Vec<PathBuf> = Vec::new();

    let binaries = [
        ("dosbox-x", DosboxVariant::DosboxX),
        ("dosbox-staging", DosboxVariant::Staging),
        ("dosbox", DosboxVariant::Classic),
        ("86Box", DosboxVariant::EightySixBox),
        ("86box", DosboxVariant::EightySixBox),
    ];

    for (binary_name, variant) in binaries {
        let Some(path) = find_in_path(binary_name) else {
            tracing::debug!("Binary {} not found in PATH", binary_name);
            continue;
        };

        // On case-insensitive filesystems (Windows/macOS), "86Box" and "86box"
        // can resolve to the same binary — canonicalize and compare
        // case-insensitively to avoid a duplicate ResolvedDosbox entry.
        let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if seen_paths
            .iter()
            .any(|seen| paths_equal_case_insensitive(seen, &canonical))
        {
            tracing::debug!(
                "Skipping duplicate {} at {} (already discovered)",
                binary_name,
                path.display()
            );
            continue;
        }
        seen_paths.push(canonical);

        tracing::debug!("Found {} at {}", binary_name, path.display());
        results.push(ResolvedDosbox {
            path: path.clone(),
            variant,
            launch_cmd: vec![path.to_string_lossy().to_string()],
            source: DosboxSource::Native,
        });
    }

    results
}

fn paths_equal_case_insensitive(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn find_in_path(binary_name: &str) -> Option<PathBuf> {
    which::which(binary_name).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discover_returns_vec() {
        let results = discover();
        let _ = &results;
    }

    #[test]
    fn test_find_in_path_nonexistent() {
        let result = find_in_path("nonexistent-binary-12345");
        assert!(result.is_none());
    }

    #[test]
    fn test_paths_equal_case_insensitive() {
        assert!(paths_equal_case_insensitive(
            Path::new("/usr/bin/86Box"),
            Path::new("/usr/bin/86box")
        ));
        assert!(!paths_equal_case_insensitive(
            Path::new("/usr/bin/86Box"),
            Path::new("/usr/bin/dosbox")
        ));
    }
}
