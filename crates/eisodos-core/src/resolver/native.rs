use std::path::PathBuf;
use std::process::Command;

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();

    let binaries = [
        ("dosbox-x", DosboxVariant::DosboxX),
        ("dosbox-staging", DosboxVariant::Staging),
        ("dosbox", DosboxVariant::Classic),
    ];

    for (binary_name, variant) in binaries {
        if let Some(path) = find_in_path(binary_name) {
            tracing::debug!("Found {} at {}", binary_name, path.display());
            results.push(ResolvedDosbox {
                path: path.clone(),
                variant,
                launch_cmd: vec![path.to_string_lossy().to_string()],
                source: DosboxSource::Native,
            });
        } else {
            tracing::debug!("Binary {} not found in PATH", binary_name);
        }
    }

    results
}

fn find_in_path(binary_name: &str) -> Option<PathBuf> {
    let output = Command::new("which").arg(binary_name).output().ok()?;

    if output.status.success() {
        let path_str = String::from_utf8(output.stdout).ok()?;
        let path_str = path_str.trim();
        if !path_str.is_empty() {
            return Some(PathBuf::from(path_str));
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
        let _ = &results;
    }

    #[test]
    fn test_find_in_path_nonexistent() {
        let result = find_in_path("nonexistent-binary-12345");
        assert!(result.is_none());
    }
}
