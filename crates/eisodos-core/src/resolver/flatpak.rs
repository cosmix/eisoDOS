use std::path::PathBuf;
use std::process::Command;

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    if which::which("flatpak").is_err() {
        return Vec::new();
    }

    let mut results = Vec::new();

    let flatpaks = [
        ("com.dosbox_x.DOSBox-X", DosboxVariant::DosboxX),
        ("io.github.dosbox-staging", DosboxVariant::Staging),
        ("com.dosbox.DOSBox", DosboxVariant::Classic),
        ("net._86box._86Box", DosboxVariant::EightySixBox),
    ];

    for (app_id, variant) in flatpaks {
        if is_flatpak_installed(app_id) {
            tracing::debug!("Found Flatpak: {}", app_id);
            results.push(ResolvedDosbox {
                path: PathBuf::from(app_id),
                variant,
                launch_cmd: vec!["flatpak".to_string(), "run".to_string(), app_id.to_string()],
                source: DosboxSource::Flatpak,
            });
        } else {
            tracing::debug!("Flatpak {} not installed", app_id);
        }
    }

    results
}

fn is_flatpak_installed(app_id: &str) -> bool {
    Command::new("flatpak")
        .args(["info", app_id])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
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
    fn test_is_flatpak_installed_nonexistent() {
        let result = is_flatpak_installed("com.nonexistent.App12345");
        // Should return false for non-existent app
        assert!(!result);
    }
}
