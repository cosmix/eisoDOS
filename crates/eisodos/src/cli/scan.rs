use anyhow::{Context, Result};
use eisodos_core::EisodosConfig;

pub fn execute(config: &EisodosConfig) -> Result<()> {
    if config.source_path.as_os_str().is_empty() {
        anyhow::bail!(
            "source_path is not configured. Please edit the config file at: {}",
            EisodosConfig::config_path().display()
        );
    }

    println!("Rebuilding game index...");

    let index = config.load_index().context("Failed to load game index")?;

    index
        .save_to_cache(&config.index_path)
        .context("Failed to write index cache")?;

    println!("Index rebuilt: {} game(s)", index.games().len());
    println!("Cache written to: {}", config.index_path.display());

    Ok(())
}
