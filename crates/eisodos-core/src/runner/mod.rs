pub mod copy;
pub mod dosbox_conf;
pub mod launch;

pub use copy::copy_game;
pub use dosbox_conf::adapt_conf;
pub use launch::launch;

use crate::catalog::Game;
use crate::resolver::ResolvedDosbox;
use crate::{EisodosConfig, EisodosError};

pub fn run_game(
    game: &Game,
    config: &EisodosConfig,
    dosbox: &ResolvedDosbox,
) -> Result<(), EisodosError> {
    tracing::info!("Copying game files for '{}'", game.title);
    let cached_dir = copy::copy_game(game, config)?;

    let games_root = config.resolved_games_root().ok_or_else(|| {
        EisodosError::Runner("games_root / source_path not configured".to_string())
    })?;

    let root_folder = game.root_folder.as_deref().unwrap_or(&game.id);
    let root_folder_normalized = root_folder.replace('\\', "/");
    let game_source_dir = games_root.join(&root_folder_normalized);

    tracing::info!("Adapting DOSBox configuration");
    let conf_path = dosbox_conf::adapt_conf(
        &game_source_dir,
        &cached_dir,
        config.mt32_rom_dir.as_deref(),
    )?;

    tracing::info!("Launching {} for '{}'", dosbox.variant, game.title);
    let status = launch::launch(dosbox, &conf_path, &cached_dir)?;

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
