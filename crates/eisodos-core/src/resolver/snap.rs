use std::path::PathBuf;
use std::process::Command;

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    if which::which("snap").is_err() {
        return Vec::new();
    }

    let mut results = Vec::new();

    let snaps = [
        ("dosbox-x", DosboxVariant::DosboxX),
        ("dosbox-staging", DosboxVariant::Staging),
        ("dosbox", DosboxVariant::Classic),
        ("86box", DosboxVariant::EightySixBox),
    ];

    let installed_snaps = get_installed_snaps();

    for (snap_name, variant) in snaps {
        if installed_snaps.contains(&snap_name.to_string()) {
            tracing::debug!("Found Snap: {}", snap_name);
            let path = PathBuf::from(format!("/snap/bin/{}", snap_name));
            results.push(ResolvedDosbox {
                path: path.clone(),
                variant,
                launch_cmd: vec![path.to_string_lossy().to_string()],
                source: DosboxSource::Snap,
            });
        } else {
            tracing::debug!("Snap {} not installed", snap_name);
        }
    }

    results
}

fn get_installed_snaps() -> Vec<String> {
    let output = match Command::new("snap").arg("list").output() {
        Ok(output) if output.status.success() => output,
        _ => {
            tracing::debug!("Failed to run 'snap list'");
            return Vec::new();
        }
    };

    let output_str = match String::from_utf8(output.stdout) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    output_str
        .lines()
        .skip(1) // Skip header line
        .filter_map(|line| {
            let parts: Vec<&str> = line.split_whitespace().collect();
            parts.first().map(|s| s.to_string())
        })
        .collect()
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
    fn test_get_installed_snaps_returns_vec() {
        let snaps = get_installed_snaps();
        let _ = &snaps;
    }
}
