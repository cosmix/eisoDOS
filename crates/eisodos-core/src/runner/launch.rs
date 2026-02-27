use std::path::Path;
use std::process::{Command, ExitStatus};

use crate::resolver::{DosboxVariant, ResolvedDosbox};
use crate::EisodosError;

pub fn launch(
    dosbox: &ResolvedDosbox,
    conf_path: &Path,
    game_dir: &Path,
) -> Result<ExitStatus, EisodosError> {
    let mut cmd = build_command(dosbox, conf_path, game_dir);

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
        tracing::warn!("{} exited with status: {:?}", dosbox.variant, status.code());
    }

    Ok(status)
}

fn build_command(dosbox: &ResolvedDosbox, conf_path: &Path, game_dir: &Path) -> Command {
    let mut cmd = if dosbox.launch_cmd.is_empty() {
        Command::new(&dosbox.path)
    } else {
        let mut command = Command::new(&dosbox.launch_cmd[0]);
        for arg in &dosbox.launch_cmd[1..] {
            command.arg(arg);
        }
        command
    };

    match dosbox.variant {
        DosboxVariant::EightySixBox => {
            cmd.arg("--vmpath");
            cmd.arg(game_dir);
            cmd.arg("--config");
            cmd.arg(conf_path);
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

        let cmd = build_command(&dosbox, conf_path, game_dir);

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

        let cmd = build_command(&dosbox, conf_path, game_dir);

        let program = cmd.get_program();
        assert_eq!(program, "flatpak");

        let args: Vec<_> = cmd.get_args().collect();
        assert!(args.len() >= 4);
        assert_eq!(args[0], "run");
        assert_eq!(args[1], "com.dosbox_x.DOSBox-X");
        assert_eq!(args[2], "-conf");
        assert_eq!(args[3], "/path/to/dosbox.conf");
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

        let cmd = build_command(&dosbox, conf_path, game_dir);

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
        let cmd = build_command(&dosbox, conf_path, game_dir);
        let program = cmd.get_program();
        assert_eq!(program, "/usr/bin/86Box");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args[0], "--vmpath");
        assert_eq!(args[1], "/path/to/game");
        assert_eq!(args[2], "--config");
        assert_eq!(args[3], "/path/to/86box_adapted.cfg");
        assert_eq!(args[4], "--noconfirm");
    }
}
