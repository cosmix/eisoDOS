use std::path::PathBuf;

use super::{DosboxSource, DosboxVariant, ResolvedDosbox};

pub fn discover() -> Vec<ResolvedDosbox> {
    let mut results = Vec::new();

    // Define all possible installation paths
    let search_paths = [
        // DOSBox-X
        (
            "ProgramFiles",
            "DOSBox-X",
            "dosbox-x.exe",
            DosboxVariant::DosboxX,
        ),
        (
            "ProgramFiles(x86)",
            "DOSBox-X",
            "dosbox-x.exe",
            DosboxVariant::DosboxX,
        ),
        (
            "LOCALAPPDATA",
            "DOSBox-X",
            "dosbox-x.exe",
            DosboxVariant::DosboxX,
        ),
        // DOSBox Staging
        (
            "ProgramFiles",
            "DOSBox Staging",
            "dosbox.exe",
            DosboxVariant::Staging,
        ),
        (
            "ProgramFiles(x86)",
            "DOSBox Staging",
            "dosbox.exe",
            DosboxVariant::Staging,
        ),
        // DOSBox Classic
        (
            "ProgramFiles",
            "DOSBox",
            "DOSBox.exe",
            DosboxVariant::Classic,
        ),
        (
            "ProgramFiles(x86)",
            "DOSBox",
            "DOSBox.exe",
            DosboxVariant::Classic,
        ),
    ];

    for (env_var, dir_name, exe_name, variant) in search_paths {
        if let Ok(base_dir) = std::env::var(env_var) {
            let exe_path = PathBuf::from(&base_dir).join(dir_name).join(exe_name);

            if exe_path.exists() {
                tracing::debug!(
                    "Found {} at {} (via %{}%)",
                    variant,
                    exe_path.display(),
                    env_var
                );
                results.push(ResolvedDosbox {
                    path: exe_path.clone(),
                    variant,
                    launch_cmd: vec![exe_path.to_string_lossy().to_string()],
                    source: DosboxSource::Native,
                });
            } else {
                tracing::debug!(
                    "No {} found at {} (checked via %{}%)",
                    variant,
                    exe_path.display(),
                    env_var
                );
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
        // Just verify it returns a Vec without panicking
        let _ = &results;
    }
}
