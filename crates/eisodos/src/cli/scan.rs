use anyhow::{Context, Result};
use eisodos_core::catalog;
use eisodos_core::EisodosConfig;

pub fn execute(config: &EisodosConfig) -> Result<()> {
    if config.source_path.as_os_str().is_empty() {
        anyhow::bail!(
            "source_path is not configured. Please edit the config file at: {}",
            EisodosConfig::config_path().display()
        );
    }

    let xml_path = catalog::resolve_xml_path(&config.source_path, &config.cache_dir)
        .context("Failed to find XML catalog")?;

    println!("Scanning XML from: {}", xml_path.display());

    let games = catalog::parse_launchbox_xml(&xml_path).context("Failed to parse LaunchBox XML")?;

    let index = catalog::GameIndex::build_index(games);

    if let Some(parent) = config.index_path.parent() {
        std::fs::create_dir_all(parent).context("Failed to create cache directory")?;
    }

    let encoded = bincode::serde::encode_to_vec(&index, bincode::config::standard())
        .map_err(|e| anyhow::anyhow!("Failed to encode index: {}", e))?;
    std::fs::write(&config.index_path, encoded).context("Failed to write index cache")?;

    println!("Index rebuilt: {} game(s)", index.games().len());
    println!("Cache written to: {}", config.index_path.display());

    Ok(())
}
