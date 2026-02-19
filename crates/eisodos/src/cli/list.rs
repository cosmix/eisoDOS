use anyhow::{Context, Result};
use eisodos_core::EisodosConfig;

use super::util::truncate;

pub fn execute(
    config: &EisodosConfig,
    filter: Option<String>,
    platform: super::PlatformFilter,
) -> Result<()> {
    let index = config.load_index().context("Failed to load game index")?;

    if let Some(query) = filter {
        let results = index.search(&query);
        let results: Vec<_> = results
            .into_iter()
            .filter(|r| platform.matches(r.game.platform))
            .collect();

        if results.is_empty() {
            println!("No games found matching '{}'", query);
            return Ok(());
        }

        print_header();
        for result in &results {
            print_game_row(result.game);
        }
        println!("\nFound {} game(s) matching '{}'", results.len(), query);
    } else {
        let games: Vec<_> = index
            .games()
            .iter()
            .filter(|g| platform.matches(g.platform))
            .collect();

        if games.is_empty() {
            println!("No games found in index");
            return Ok(());
        }

        print_header();
        for game in &games {
            print_game_row(game);
        }
        println!("\nTotal: {} game(s)", games.len());
    }

    Ok(())
}

fn print_header() {
    println!(
        "{:<50} {:<20} {:<10} {:<30}",
        "Title", "Genre", "Year", "Developer"
    );
    println!("{}", "-".repeat(110));
}

fn print_game_row(game: &eisodos_core::Game) {
    let year = game.year().unwrap_or("");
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
