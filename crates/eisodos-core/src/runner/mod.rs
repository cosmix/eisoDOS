pub mod copy;
pub mod dosbox_conf;
pub mod dosbox_overrides;
pub mod launch;

pub use copy::copy_game;
pub use dosbox_conf::{adapt_conf, find_conf_file};
pub use launch::launch;

use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use crate::cache::CacheManager;
use crate::catalog::Game;
use crate::catalog::GameIndex;
use crate::resolver::ResolvedDosbox;
use crate::{EisodosConfig, EisodosError};

/// Result of preparing a game for launch.
pub struct PreparedGame {
    /// Path to the adapted DOSBox configuration file.
    pub conf_path: PathBuf,
    /// Path to the cached game directory (working directory for DOSBox).
    pub cached_dir: PathBuf,
    /// Whether game files were freshly copied/extracted (vs already cached).
    pub was_downloaded: bool,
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

/// Prepare a game for launch: validate paths, copy/extract game files, adapt DOSBox config.
///
/// The `on_progress` callback, if provided, is called for each file extracted from the
/// game data zip as `(current_entry, total_entries)`. Use this to display extraction
/// progress to the user.
pub fn prepare_game(
    game: &Game,
    config: &EisodosConfig,
    on_progress: Option<&dyn Fn(usize, usize)>,
) -> Result<PreparedGame, EisodosError> {
    let cache_manager = CacheManager::new(config);
    let was_cached = cache_manager.is_cached(game);

    if !was_cached {
        let games_root = config.resolved_games_root().ok_or_else(|| {
            EisodosError::Runner("games_root / source_path not configured".to_string())
        })?;
        validate_games_root(games_root)?;
    }

    tracing::info!("Copying game files for '{}'", game.title);
    let cached_dir = copy::copy_game(game, config, on_progress)?;

    // Use games_root for adapt_conf if available, otherwise fall back to
    // cached_dir (for cached games when source is unavailable).
    let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
    let root_folder_normalized = root_folder.replace('\\', "/");
    let game_source_dir = config
        .resolved_games_root()
        .map(|root| root.join(&root_folder_normalized))
        .unwrap_or_else(|| cached_dir.clone());

    tracing::info!("Adapting DOSBox configuration");
    let conf_path = dosbox_conf::adapt_conf(
        &game_source_dir,
        &cached_dir,
        config.mt32_rom_dir.as_deref(),
    )?;

    Ok(PreparedGame {
        conf_path,
        cached_dir,
        was_downloaded: !was_cached,
    })
}

/// Launch a previously prepared game with the given DOSBox installation.
pub fn launch_game(
    prepared: &PreparedGame,
    dosbox: &ResolvedDosbox,
) -> Result<ExitStatus, EisodosError> {
    tracing::info!("Launching {}", dosbox.variant);
    launch::launch(dosbox, &prepared.conf_path, &prepared.cached_dir)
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
            "Game '{}' exited with status: {:?}",
            game.title,
            status.code()
        );
    }

    Ok(())
}

/// Re-adapt DOSBox configurations for all cached games.
///
/// Iterates every cached game directory, looks up the game in the catalog
/// to resolve its source path, and regenerates `dosbox_adapted.conf` with
/// the current eisodos settings (GL scaling, MT-32 MIDI boost, etc.).
pub fn update_cached_confs(
    index: &GameIndex,
    config: &EisodosConfig,
) -> Result<usize, EisodosError> {
    let cache_manager = CacheManager::new(config);
    let cached = cache_manager.list_cached()?;

    if cached.is_empty() {
        return Ok(0);
    }

    let games_root = config.resolved_games_root().ok_or_else(|| {
        EisodosError::Runner("games_root / source_path not configured".to_string())
    })?;
    validate_games_root(games_root)?;

    let mut updated = 0;
    for cached_game in &cached {
        let Some(game) = index.find_by_id(&cached_game.game_id) else {
            tracing::warn!(
                "Cached game '{}' not found in catalog, skipping",
                cached_game.game_id
            );
            continue;
        };

        let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
        let root_folder_normalized = root_folder.replace('\\', "/");
        let game_source_dir = games_root.join(&root_folder_normalized);

        match dosbox_conf::adapt_conf(
            &game_source_dir,
            &cached_game.path,
            config.mt32_rom_dir.as_deref(),
        ) {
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
