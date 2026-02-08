use anyhow::{Context, Result};
use eisodos_core::catalog::{self, GameIndex};
use eisodos_core::{resolver, runner, EisodosConfig};

pub fn execute(config: &EisodosConfig, game_query: &str) -> Result<()> {
    if config.source_path.as_os_str().is_empty() {
        anyhow::bail!(
            "source_path is not configured. Please edit the config file at: {}",
            EisodosConfig::config_path().display()
        );
    }

    let xml_path = catalog::resolve_xml_path(&config.source_path, &config.cache_dir)
        .context("Failed to find XML catalog")?;

    let index = GameIndex::load_or_build(&xml_path, &config.index_path)
        .context("Failed to load game index")?;

    let game = index
        .find_by_title(game_query)
        .or_else(|| {
            let results = index.search(game_query);
            results.first().map(|r| r.game)
        })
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
