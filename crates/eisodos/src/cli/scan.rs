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

    index
        .save_to_cache(&config.index_path)
        .context("Failed to write index cache")?;

    println!("Index rebuilt: {} game(s)", index.games().len());
    println!("Cache written to: {}", config.index_path.display());

    Ok(())
}
