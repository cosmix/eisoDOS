use anyhow::{Context, Result};
use eisodos_core::{resolver, runner, EisodosConfig};

pub fn execute(config: &EisodosConfig, game_query: &str) -> Result<()> {
    let index = config.load_index().context("Failed to load game index")?;

    let game = index
        .find_best_match(game_query)
        .ok_or_else(|| anyhow::anyhow!("Game not found: '{}'", game_query))?;

    let dosbox = resolver::resolve(config).ok_or_else(|| {
        anyhow::anyhow!(
            "No DOSBox installation found. Please install one of:\n\
             - DOSBox-X (recommended): https://dosbox-x.com\n\
             - DOSBox Staging: https://dosbox-staging.github.io\n\
             - DOSBox: https://www.dosbox.com"
        )
    })?;

    println!("Running '{}' with {}...", game.title, dosbox.variant);
    runner::run_game(game, config, &dosbox).context("Failed to run game")?;

    Ok(())
}
