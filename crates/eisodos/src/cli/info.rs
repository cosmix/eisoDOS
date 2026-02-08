use anyhow::{Context, Result};
use eisodos_core::cache::CacheManager;
use eisodos_core::EisodosConfig;

use super::util::SEPARATOR;

pub fn execute(config: &EisodosConfig, game_query: &str) -> Result<()> {
    let index = config.load_index().context("Failed to load game index")?;

    let game = index
        .find_best_match(game_query)
        .ok_or_else(|| anyhow::anyhow!("Game not found: '{}'", game_query))?;

    let cache_manager = CacheManager::new(config);

    println!("\n{}", SEPARATOR);
    println!("Game Information");
    println!("{}", SEPARATOR);
    println!();
    println!("Title:        {}", game.title);
    println!("ID:           {}", game.id);
    if let Some(release) = &game.release_date {
        println!("Release:      {}", release);
    }
    if let Some(developer) = &game.developer {
        println!("Developer:    {}", developer);
    }
    if let Some(publisher) = &game.publisher {
        println!("Publisher:    {}", publisher);
    }
    if let Some(genre) = &game.genre {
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
    if let Some(root) = &game.root_folder {
        println!("Root Folder:  {}", root);
    }
    if let Some(app) = &game.application_path {
        println!("Application:  {}", app);
    }
    if let Some(notes) = &game.notes {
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
    println!("{}", SEPARATOR);
    println!();

    Ok(())
}
