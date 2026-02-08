use anyhow::{Context, Result};
use eisodos_core::cache::CacheManager;
use eisodos_core::catalog::{self, GameIndex};
use eisodos_core::EisodosConfig;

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

    let cache_manager = CacheManager::new(config);

    println!("\n{}", "=".repeat(70));
    println!("Game Information");
    println!("{}", "=".repeat(70));
    println!();
    println!("Title:        {}", game.title);
    println!("ID:           {}", game.id);
    if let Some(ref release) = game.release_date {
        println!("Release:      {}", release);
    }
    if let Some(ref developer) = game.developer {
        println!("Developer:    {}", developer);
    }
    if let Some(ref publisher) = game.publisher {
        println!("Publisher:    {}", publisher);
    }
    if let Some(ref genre) = game.genre {
        println!("Genre:        {}", genre);
    }
    println!("Platform:     {}", game.platform);
    if let Some(players) = game.max_players {
        println!("Max Players:  {}", players);
    }
    if let Some(rating) = game.rating {
        println!("Rating:       {:.1}/5.0", rating);
    }
    println!(
        "Completed:    {}",
        if game.completed { "Yes" } else { "No" }
    );
    if let Some(ref root) = game.root_folder {
        println!("Root Folder:  {}", root);
    }
    if let Some(ref app) = game.application_path {
        println!("Application:  {}", app);
    }
    if let Some(ref notes) = game.notes {
        if !notes.is_empty() {
            println!("\nNotes:");
            println!("{}", notes);
        }
    }

    println!();
    if cache_manager.is_cached(game) {
        println!(
            "Cache Status: Cached at {}",
            cache_manager.cache_path(game).display()
        );
    } else {
        println!("Cache Status: Not cached");
    }
    println!("{}", "=".repeat(70));
    println!();

    Ok(())
}
