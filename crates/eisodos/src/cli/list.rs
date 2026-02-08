use anyhow::{Context, Result};
use eisodos_core::catalog::{self, GameIndex};
use eisodos_core::EisodosConfig;

pub fn execute(config: &EisodosConfig, filter: Option<String>) -> Result<()> {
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

    if let Some(query) = filter {
        let results = index.search(&query);
        if results.is_empty() {
            println!("No games found matching '{}'", query);
            return Ok(());
        }

        println!(
            "{:<50} {:<20} {:<10} {:<30}",
            "Title", "Genre", "Year", "Developer"
        );
        println!("{}", "-".repeat(110));

        for result in &results {
            let game = result.game;
            let year = game
                .release_date
                .as_ref()
                .and_then(|d| d.split('-').next())
                .unwrap_or("");
            let genre = game.genre.as_deref().unwrap_or("");
            let developer = game.developer.as_deref().unwrap_or("");

            println!(
                "{:<50} {:<20} {:<10} {:<30}",
                truncate(&game.title, 50),
                truncate(genre, 20),
                year,
                truncate(developer, 30)
            );
        }
        println!("\nFound {} game(s) matching '{}'", results.len(), query);
    } else {
        let games = index.games();
        if games.is_empty() {
            println!("No games found in index");
            return Ok(());
        }

        println!(
            "{:<50} {:<20} {:<10} {:<30}",
            "Title", "Genre", "Year", "Developer"
        );
        println!("{}", "-".repeat(110));

        for game in games {
            let year = game
                .release_date
                .as_ref()
                .and_then(|d| d.split('-').next())
                .unwrap_or("");
            let genre = game.genre.as_deref().unwrap_or("");
            let developer = game.developer.as_deref().unwrap_or("");

            println!(
                "{:<50} {:<20} {:<10} {:<30}",
                truncate(&game.title, 50),
                truncate(genre, 20),
                year,
                truncate(developer, 30)
            );
        }
        println!("\nTotal: {} game(s)", games.len());
    }

    Ok(())
}

fn truncate(s: &str, max_len: usize) -> String {
    if max_len < 4 {
        return s.chars().take(max_len).collect();
    }
    if s.len() <= max_len {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(max_len - 3).collect();
        format!("{}...", truncated)
    }
}
