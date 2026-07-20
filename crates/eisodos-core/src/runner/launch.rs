use std::path::Path;
use std::process::{Command, ExitStatus};

use crate::resolver::{DosboxSource, DosboxVariant, ResolvedDosbox};
use crate::EisodosError;

pub fn launch(
    dosbox: &ResolvedDosbox,
    conf_path: &Path,
    game_dir: &Path,
    mt32_rom_dir: Option<&Path>,
) -> Result<ExitStatus, EisodosError> {
    let mut cmd = build_command(dosbox, conf_path, game_dir, mt32_rom_dir);

    tracing::debug!("Launching: {:?}", cmd);

    let mut child = cmd.spawn().map_err(|e| {
        EisodosError::Runner(format!("Failed to spawn {} process: {}", dosbox.variant, e))
    })?;

    let status = child.wait().map_err(|e| {
        EisodosError::Runner(format!(
            "Failed to wait for {} process: {}",
            dosbox.variant, e
        ))
    })?;

    if !status.success() {
        tracing::warn!(
            "{} exited abnormally: {}",
            dosbox.variant,
            describe_exit_status(&status)
        );
    }

    Ok(status)
}

/// Describes a non-success `ExitStatus` for logging.
///
/// `ExitStatus::code()` returns `None` when the process was killed by a signal
/// rather than exiting normally, which previously logged as the unhelpful
/// "exited with status: None". On Unix, fall back to `ExitStatusExt::signal()`
/// to name the signal instead.
pub fn describe_exit_status(status: &ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("status {}", code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return format!("terminated by signal {}", signal);
        }
    }
    "unknown exit status".to_string()
}

fn build_command(
    dosbox: &ResolvedDosbox,
    conf_path: &Path,
    game_dir: &Path,
    mt32_rom_dir: Option<&Path>,
) -> Command {
    let mut cmd = if dosbox.launch_cmd.is_empty() {
        Command::new(&dosbox.path)
    } else {
        let mut command = Command::new(&dosbox.launch_cmd[0]);
        if dosbox.source == DosboxSource::Flatpak {
            // Flatpak run form is ["flatpak", "run", ...flags, app_id]; filesystem
            // grants must be inserted before the trailing app ID. If a future
            // flatpak.rs change ever produces fewer than 3 elements, the branch
            // below would silently fall through to the no-grant path and launch
            // sandboxed with no game-directory access — assert instead of
            // failing open on a missing sandbox permission.
            debug_assert!(
                dosbox.launch_cmd.len() >= 3,
                "Flatpak launch_cmd must be [\"flatpak\", \"run\", ..., app_id] so \
                 --filesystem= grants can be inserted before the app ID; got {:?}",
                dosbox.launch_cmd
            );
        }
        if dosbox.source == DosboxSource::Flatpak && dosbox.launch_cmd.len() >= 3 {
            // Inserted before the app ID: flatpak run --filesystem=<dir> <app_id>
            for arg in &dosbox.launch_cmd[1..dosbox.launch_cmd.len() - 1] {
                command.arg(arg);
            }
            command.arg(format!("--filesystem={}", game_dir.display()));
            if let Some(rom_dir) = mt32_rom_dir {
                // Read-only: eisodos never writes into the configured ROM dir.
                command.arg(format!("--filesystem={}:ro", rom_dir.display()));
            }
            command.arg(&dosbox.launch_cmd[dosbox.launch_cmd.len() - 1]);
        } else {
            for arg in &dosbox.launch_cmd[1..] {
                command.arg(arg);
            }
        }
        command
    };

    match dosbox.variant {
        DosboxVariant::EightySixBox => {
            cmd.arg("--vmpath");
            cmd.arg(game_dir);
            cmd.arg("--config");
            // 86Box resolves --config relative to --vmpath, so pass just the filename
            cmd.arg(conf_path.file_name().unwrap_or(conf_path.as_os_str()));
            cmd.arg("--noconfirm");
        }
        _ => {
            cmd.arg("-conf");
            cmd.arg(conf_path);
        }
    }
    cmd.current_dir(game_dir);

    // On Windows, spawn DOSBox in a new process group to isolate it from the
    // launcher's console.  This prevents DOSBox from corrupting the console
    // mode when force-killed via Task Manager.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }

    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolver::{DosboxSource, DosboxVariant};
    use std::path::PathBuf;

    #[test]
    fn test_build_command_with_empty_launch_cmd() {
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox"),
            variant: DosboxVariant::Classic,
            launch_cmd: vec![],
            source: DosboxSource::Native,
        };

        let conf_path = Path::new("/path/to/dosbox.conf");
        let game_dir = Path::new("/path/to/game");

        let cmd = build_command(&dosbox, conf_path, game_dir, None);

        let program = cmd.get_program();
        assert_eq!(program, "/usr/bin/dosbox");

        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args.len(), 2);
        assert_eq!(args[0], "-conf");
        assert_eq!(args[1], "/path/to/dosbox.conf");
    }

    #[test]
    fn test_build_command_with_launch_cmd() {
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox-x"),
            variant: DosboxVariant::DosboxX,
            launch_cmd: vec![
                "flatpak".to_string(),
                "run".to_string(),
                "com.dosbox_x.DOSBox-X".to_string(),
            ],
            source: DosboxSource::Flatpak,
        };

        let conf_path = Path::new("/path/to/dosbox.conf");
        let game_dir = Path::new("/path/to/game");

        let cmd = build_command(&dosbox, conf_path, game_dir, None);

        let program = cmd.get_program();
        assert_eq!(program, "flatpak");

        let args: Vec<_> = cmd.get_args().collect();
        assert!(args.len() >= 5);
        assert_eq!(args[0], "run");
        assert_eq!(args[1], "--filesystem=/path/to/game");
        assert_eq!(args[2], "com.dosbox_x.DOSBox-X");
        assert_eq!(args[3], "-conf");
        assert_eq!(args[4], "/path/to/dosbox.conf");
    }

    #[test]
    fn test_build_command_flatpak_grants_mt32_rom_dir() {
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox-x"),
            variant: DosboxVariant::DosboxX,
            launch_cmd: vec![
                "flatpak".to_string(),
                "run".to_string(),
                "com.dosbox_x.DOSBox-X".to_string(),
            ],
            source: DosboxSource::Flatpak,
        };

        let conf_path = Path::new("/path/to/dosbox.conf");
        let game_dir = Path::new("/path/to/game");
        let mt32_rom_dir = Path::new("/path/to/mt32-roms");

        let cmd = build_command(&dosbox, conf_path, game_dir, Some(mt32_rom_dir));

        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args[0], "run");
        assert_eq!(args[1], "--filesystem=/path/to/game");
        assert_eq!(args[2], "--filesystem=/path/to/mt32-roms:ro");
        assert_eq!(args[3], "com.dosbox_x.DOSBox-X");
        assert_eq!(args[4], "-conf");
        assert_eq!(args[5], "/path/to/dosbox.conf");
    }

    #[test]
    fn test_build_command_native_ignores_mt32_rom_dir() {
        // Native (non-Flatpak) launches don't need a sandbox grant at all.
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox-x"),
            variant: DosboxVariant::DosboxX,
            launch_cmd: vec!["/usr/bin/dosbox-x".to_string()],
            source: DosboxSource::Native,
        };

        let conf_path = Path::new("/path/to/dosbox.conf");
        let game_dir = Path::new("/path/to/game");
        let mt32_rom_dir = Path::new("/path/to/mt32-roms");

        let cmd = build_command(&dosbox, conf_path, game_dir, Some(mt32_rom_dir));

        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec!["-conf", "/path/to/dosbox.conf"]);
    }

    #[test]
    fn test_build_command_sets_current_dir() {
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("/usr/bin/dosbox"),
            variant: DosboxVariant::Classic,
            launch_cmd: vec![],
            source: DosboxSource::Native,
        };

        let conf_path = Path::new("/path/to/dosbox.conf");
        let game_dir = Path::new("/path/to/game");

        let cmd = build_command(&dosbox, conf_path, game_dir, None);

        assert_eq!(cmd.get_current_dir(), Some(game_dir));
    }

    #[test]
    fn test_build_command_eighty_six_box() {
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("/usr/bin/86Box"),
            variant: DosboxVariant::EightySixBox,
            launch_cmd: vec![],
            source: DosboxSource::Native,
        };
        let conf_path = Path::new("/path/to/86box_adapted.cfg");
        let game_dir = Path::new("/path/to/game");
        let cmd = build_command(&dosbox, conf_path, game_dir, None);
        let program = cmd.get_program();
        assert_eq!(program, "/usr/bin/86Box");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args[0], "--vmpath");
        assert_eq!(args[1], "/path/to/game");
        assert_eq!(args[2], "--config");
        // 86Box resolves --config relative to --vmpath, so only the filename is passed
        assert_eq!(args[3], "86box_adapted.cfg");
        assert_eq!(args[4], "--noconfirm");
    }

    #[test]
    fn test_build_command_eighty_six_box_flatpak() {
        let dosbox = ResolvedDosbox {
            path: PathBuf::from("net._86box._86Box"),
            variant: DosboxVariant::EightySixBox,
            launch_cmd: vec![
                "flatpak".to_string(),
                "run".to_string(),
                "net._86box._86Box".to_string(),
            ],
            source: DosboxSource::Flatpak,
        };
        let conf_path = Path::new("/path/to/game/86box_adapted.cfg");
        let game_dir = Path::new("/path/to/game");
        let cmd = build_command(&dosbox, conf_path, game_dir, None);
        let program = cmd.get_program();
        assert_eq!(program, "flatpak");
        let args: Vec<_> = cmd.get_args().collect();
        // Flatpak gets --filesystem grant before app ID
        assert_eq!(args[0], "run");
        assert_eq!(args[1], "--filesystem=/path/to/game");
        assert_eq!(args[2], "net._86box._86Box");
        // Then 86Box-specific args
        assert_eq!(args[3], "--vmpath");
        assert_eq!(args[4], "/path/to/game");
        assert_eq!(args[5], "--config");
        assert_eq!(args[6], "86box_adapted.cfg");
        assert_eq!(args[7], "--noconfirm");
    }

    #[test]
    #[cfg(unix)]
    fn test_describe_exit_status_normal_exit() {
        use std::os::unix::process::ExitStatusExt;
        let status = ExitStatus::from_raw(1 << 8); // exit code 1
        assert_eq!(describe_exit_status(&status), "status 1");
    }

    #[test]
    #[cfg(unix)]
    fn test_describe_exit_status_signal() {
        use std::os::unix::process::ExitStatusExt;
        let status = ExitStatus::from_raw(9); // killed by SIGKILL (signal 9)
        assert_eq!(describe_exit_status(&status), "terminated by signal 9");
    }
}
