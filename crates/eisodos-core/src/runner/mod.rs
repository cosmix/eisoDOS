pub mod copy;
pub mod dosbox_conf;
pub mod dosbox_overrides;
pub mod eighty_six_box_conf;
pub mod launch;
pub mod vhd;

pub use copy::copy_game;
pub use dosbox_conf::{adapt_conf, find_conf_file};
pub use launch::{describe_exit_status, launch};

use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::cache::CacheManager;
use crate::catalog::game::Platform;
use crate::catalog::Game;
use crate::catalog::GameIndex;
use crate::resolver::{DosboxVariant, EmulatorRequirement, ResolvedDosbox};
use crate::{EisodosConfig, EisodosError};

/// Result of preparing a game for launch.
pub struct PreparedGame {
    /// Path to the adapted DOSBox configuration file.
    pub conf_path: PathBuf,
    /// Path to the cached game directory (working directory for DOSBox).
    pub cached_dir: PathBuf,
    /// Whether game files were freshly copied/extracted (vs already cached).
    pub was_downloaded: bool,
    /// The emulator this game requires. For Win9x games, determined by config
    /// file type (.cfg = 86Box, .conf = DOSBox-X) and always `Specific` — an
    /// incompatible substitute (e.g. Staging for a DOSBox-X-only VHD `vhdmake`
    /// autoexec) must not be launched. For DOS/Win3x games, any DOSBox variant
    /// works, so this is `AnyDosbox`.
    pub emulator_requirement: EmulatorRequirement,
    /// MT-32 ROM directory from config, carried through to the launch step so a
    /// Flatpak-sandboxed emulator can be granted read access to it.
    pub mt32_rom_dir: Option<PathBuf>,
}

fn validate_games_root(path: &Path) -> Result<(), EisodosError> {
    if !path.is_dir() {
        return if path.exists() {
            Err(EisodosError::Runner(format!(
                "Games path is not a directory: {}",
                path.display()
            )))
        } else {
            Err(EisodosError::Runner(format!(
                "Games directory not found: {}. Is the drive mounted?",
                path.display()
            )))
        };
    }
    let is_empty = path.read_dir().map_err(EisodosError::Io)?.next().is_none();
    if is_empty {
        return Err(EisodosError::Runner(format!(
            "Games directory is empty: {}. Is the drive mounted?",
            path.display()
        )));
    }
    Ok(())
}

/// Returns the platform-appropriate games root from config.
fn resolved_root_for_platform<'a>(game: &Game, config: &'a EisodosConfig) -> Option<&'a Path> {
    match game.platform {
        Platform::Win3x => config.resolved_win3x_root(),
        Platform::Win9x => config.resolved_win9x_root(),
        _ => config.resolved_games_root(),
    }
}

/// Prepare a game for launch: validate paths, copy/extract game files, adapt DOSBox config.
///
/// The `on_progress` callback, if provided, is called for each file extracted from the
/// game data zip as `(current_file, total_files, bytes_extracted, total_bytes)`.
/// Use this to display extraction progress to the user.
pub fn prepare_game(
    game: &Game,
    config: &EisodosConfig,
    on_progress: Option<&dyn Fn(usize, usize, u64, u64)>,
) -> Result<PreparedGame, EisodosError> {
    let cache_manager = CacheManager::new(config);
    let was_cached = cache_manager.is_cached(game);

    let games_root_for_platform = resolved_root_for_platform(game, config);

    if !was_cached {
        let games_root = games_root_for_platform.ok_or_else(|| match game.platform {
            Platform::Win3x => EisodosError::Runner("win3x_source_path not configured".to_string()),
            Platform::Win9x => EisodosError::Runner("win9x_source_path not configured".to_string()),
            _ => EisodosError::Runner("source_path not configured".to_string()),
        })?;
        validate_games_root(games_root)?;
    }

    // For Win3x games, ensure the shared Win3.1 base exists before copying.
    // This is best-effort — failures are warned but do not abort the launch.
    let win31_base = if game.platform == Platform::Win3x {
        if let Some(games_root) = games_root_for_platform {
            match copy::ensure_win31_base(&config.cache_dir, games_root) {
                Ok(base) => Some(base),
                Err(e) => {
                    tracing::warn!("Could not create Win3.1 base: {}", e);
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    // For Win9x games, ensure the shared parent VHDs exist before copying.
    // This is best-effort — failures are warned but do not abort the launch.
    let win9x_base = if game.platform == Platform::Win9x {
        if let Some(games_root) = games_root_for_platform {
            match copy::ensure_win9x_parents(&config.cache_dir, games_root, on_progress) {
                Ok(base) => Some(base),
                Err(e) => {
                    tracing::warn!("Could not create Win9x parent VHDs: {}", e);
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    tracing::info!("Copying game files for '{}'", game.title);
    let cached_dir = copy::copy_game(game, config, on_progress)?;

    // Apply hardlinks for Win3x games to save disk space.
    if let Some(ref base_dir) = win31_base {
        match copy::apply_win31_hardlinks(&cached_dir, base_dir) {
            Ok(count) if count > 0 => {
                tracing::info!(
                    "Hardlinked {} Win3.1 base files for '{}'",
                    count,
                    game.title
                );
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!("Failed to apply Win3.1 hardlinks: {}", e);
            }
        }
    }

    // Apply hardlinks for Win9x parent VHDs (DOSBox-X path) to save disk space.
    if let Some(ref base_dir) = win9x_base {
        match copy::apply_win9x_parent_links(&cached_dir, base_dir) {
            Ok(count) if count > 0 => {
                tracing::info!(
                    "Hardlinked {} Win9x parent VHDs for '{}'",
                    count,
                    game.title
                );
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!("Failed to apply Win9x parent hardlinks: {}", e);
            }
        }

        // Apply hardlinks for Win9x parent VHDs (86Box path) to save disk space.
        match copy::apply_86box_parent_links(&cached_dir, base_dir) {
            Ok(count) if count > 0 => {
                tracing::info!(
                    "Hardlinked {} 86Box parent VHDs for '{}'",
                    count,
                    game.title
                );
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!("Failed to apply 86Box parent hardlinks: {}", e);
            }
        }
    }

    // Use the platform-appropriate games root for adapt_conf. Falls back to
    // cached_dir when source is unavailable (e.g. unmounted drive).
    let (conf_path, emulator_requirement) = if game.platform == Platform::Win9x {
        // Detect emulator type from config files present in the cached game directory.
        match eighty_six_box_conf::find_cfg_file(&cached_dir)? {
            Some(_) => {
                // .cfg file found → 86Box path
                tracing::info!("Detected 86Box config, adapting for 86Box");
                let cfg = eighty_six_box_conf::adapt_cfg(&cached_dir)?;

                // Create child VHDs before launch
                vhd::create_child_vhds(&cached_dir, &cfg)?;

                (
                    cfg,
                    EmulatorRequirement::Specific(DosboxVariant::EightySixBox),
                )
            }
            None => {
                // No .cfg → DOSBox-X path (use standard dosbox conf adapter)
                tracing::info!("No 86Box config found, adapting for DOSBox-X");
                let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
                let root_folder_normalized = root_folder.replace('\\', "/");
                let game_source_dir = games_root_for_platform
                    .map(|root| root.join(&root_folder_normalized))
                    .unwrap_or_else(|| cached_dir.clone());
                let conf = dosbox_conf::adapt_conf_win9x(
                    &game_source_dir,
                    &cached_dir,
                    config.mt32_rom_dir.as_deref(),
                )?;

                // Pre-execute vhdmake operations on the host.  DOSBox-X's
                // vhdmake on Linux creates differencing VHDs with broken
                // parent locator paths (the W2ku locator points to the child
                // instead of the parent).  We copy the parent VHD to the
                // child path and comment out the vhdmake line so DOSBox-X
                // skips the broken command.
                vhd::preexecute_vhdmake(&conf)?;

                // This game's [autoexec] relies on DOSBox-X's vhdmake/VHD
                // differencing — a DOSBox-X-exclusive feature. Staging/Classic
                // cannot run it, so the requirement is exact, not "any DOSBox".
                (conf, EmulatorRequirement::Specific(DosboxVariant::DosboxX))
            }
        }
    } else {
        let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
        let root_folder_normalized = root_folder.replace('\\', "/");
        let game_source_dir = games_root_for_platform
            .map(|root| root.join(&root_folder_normalized))
            .unwrap_or_else(|| cached_dir.clone());

        tracing::info!("Adapting DOSBox configuration");
        let conf = dosbox_conf::adapt_conf(
            &game_source_dir,
            &cached_dir,
            config.mt32_rom_dir.as_deref(),
        )?;
        // DOS/Win3x: any DOSBox variant works; the resolver applies its usual
        // DosboxX > Staging > Classic priority.
        (conf, EmulatorRequirement::AnyDosbox)
    };

    Ok(PreparedGame {
        conf_path,
        cached_dir,
        was_downloaded: !was_cached,
        emulator_requirement,
        mt32_rom_dir: config.mt32_rom_dir.clone(),
    })
}

/// Launch a previously prepared game with the given DOSBox installation.
pub fn launch_game(
    prepared: &PreparedGame,
    dosbox: &ResolvedDosbox,
) -> Result<ExitStatus, EisodosError> {
    tracing::info!("Launching {}", dosbox.variant);
    launch::launch(
        dosbox,
        &prepared.conf_path,
        &prepared.cached_dir,
        prepared.mt32_rom_dir.as_deref(),
    )
}

/// Convenience wrapper: prepare and launch a game in one call.
pub fn run_game(
    game: &Game,
    config: &EisodosConfig,
    dosbox: &ResolvedDosbox,
) -> Result<(), EisodosError> {
    let prepared = prepare_game(game, config, None)?;
    let status = launch_game(&prepared, dosbox)?;

    if status.success() {
        tracing::info!("Game '{}' exited successfully", game.title);
    } else {
        tracing::warn!(
            "Game '{}' exited abnormally: {}",
            game.title,
            describe_exit_status(&status)
        );
    }

    Ok(())
}

/// Re-adapt DOSBox configurations for all cached games.
///
/// Iterates every cached game directory, looks up the game in the catalog
/// to resolve its source path, and regenerates `dosbox_adapted.conf` with
/// the current eisodos settings (GL scaling, MT-32 MIDI boost, etc.).
///
/// Each game's source root is resolved per-platform: DOS games use
/// `config.resolved_games_root()`, Win3x games use `config.resolved_win3x_root()`,
/// and Win9x games use `config.resolved_win9x_root()`.
pub fn update_cached_confs(
    index: &GameIndex,
    config: &EisodosConfig,
) -> Result<usize, EisodosError> {
    let cache_manager = CacheManager::new(config);
    let cached = cache_manager.list_cached()?;

    if cached.is_empty() {
        return Ok(0);
    }

    // Validate that at least one root is available before iterating.
    let dos_root = config.resolved_games_root();
    let win3x_root = config.resolved_win3x_root();
    let win9x_root = config.resolved_win9x_root();

    if dos_root.is_none() && win3x_root.is_none() && win9x_root.is_none() {
        return Err(EisodosError::Runner(
            "source_path not configured".to_string(),
        ));
    }

    let mut updated = 0;
    for cached_game in &cached {
        let Some(game) = index.find_by_id(&cached_game.game_id) else {
            tracing::warn!(
                "Cached game '{}' not found in catalog, skipping",
                cached_game.game_id
            );
            continue;
        };

        let games_root = match game.platform {
            Platform::Win3x => win3x_root,
            Platform::Win9x => win9x_root,
            _ => dos_root,
        };

        let Some(games_root) = games_root else {
            tracing::warn!(
                "No source root configured for '{}' (platform: {}), skipping",
                game.title,
                game.platform
            );
            continue;
        };

        let update_result = if game.platform == Platform::Win9x {
            // Detect emulator type from config files present in cached directory
            match eighty_six_box_conf::find_cfg_file(&cached_game.path) {
                Ok(Some(_)) => eighty_six_box_conf::adapt_cfg(&cached_game.path),
                Ok(None) => {
                    let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
                    let root_folder_normalized = root_folder.replace('\\', "/");
                    let game_source_dir = games_root.join(&root_folder_normalized);
                    dosbox_conf::adapt_conf_win9x(
                        &game_source_dir,
                        &cached_game.path,
                        config.mt32_rom_dir.as_deref(),
                    )
                }
                // A genuine I/O failure (permission denied, dir vanished) —
                // propagate as this game's update error rather than silently
                // rerouting into the DOSBox-X adaptation path.
                Err(e) => Err(e),
            }
        } else {
            let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
            let root_folder_normalized = root_folder.replace('\\', "/");
            let game_source_dir = games_root.join(&root_folder_normalized);

            dosbox_conf::adapt_conf(
                &game_source_dir,
                &cached_game.path,
                config.mt32_rom_dir.as_deref(),
            )
        };

        match update_result {
            Ok(_) => {
                tracing::info!("Updated conf for '{}'", game.title);
                updated += 1;
            }
            Err(e) => {
                tracing::warn!("Failed to update conf for '{}': {}", cached_game.game_id, e);
            }
        }
    }

    Ok(updated)
}
