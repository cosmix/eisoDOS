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
        // 86Box
        (
            "ProgramFiles",
            "86Box",
            "86Box.exe",
            DosboxVariant::EightySixBox,
        ),
        (
            "ProgramFiles(x86)",
            "86Box",
            "86Box.exe",
            DosboxVariant::EightySixBox,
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

    // Check common drive-root installation paths (e.g. C:\DOSBox-X).
    // %SystemDrive% returns "C:" (no trailing slash) — on Windows that means
    // "current directory on drive C", NOT the drive root.  Append "\" to get
    // an absolute path.
    let system_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    let drive_root = PathBuf::from(format!("{}\\", system_drive));

    let drive_root_paths = [
        ("DOSBox-X", "dosbox-x.exe", DosboxVariant::DosboxX),
        ("DOSBox Staging", "dosbox.exe", DosboxVariant::Staging),
        ("DOSBox", "DOSBox.exe", DosboxVariant::Classic),
        ("86Box", "86Box.exe", DosboxVariant::EightySixBox),
    ];

    for (dir_name, exe_name, variant) in drive_root_paths {
        let exe_path = drive_root.join(dir_name).join(exe_name);

        // Skip if we already found this exact path via the env-var search
        if results.iter().any(|r| r.path == exe_path) {
            continue;
        }

        if exe_path.exists() {
            tracing::debug!("Found {} at {} (drive root)", variant, exe_path.display());
            results.push(ResolvedDosbox {
                path: exe_path.clone(),
                variant,
                launch_cmd: vec![exe_path.to_string_lossy().to_string()],
                source: DosboxSource::Native,
            });
        } else {
            tracing::debug!(
                "No {} found at {} (checked drive root)",
                variant,
                exe_path.display()
            );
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
