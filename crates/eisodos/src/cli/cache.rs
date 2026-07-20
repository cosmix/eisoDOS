use anyhow::{Context, Result};
use eisodos_core::cache::CacheManager;
use eisodos_core::runner;
use eisodos_core::EisodosConfig;
use std::io::{self, Write};

use super::util::{format_bytes, truncate};
use super::CacheCommand;

pub fn execute(config: &EisodosConfig, command: CacheCommand) -> Result<()> {
    let cache_manager = CacheManager::new(config);

    match command {
        CacheCommand::List => {
            let cached = cache_manager
                .list_cached()
                .context("Failed to list cached games")?;

            if cached.is_empty() {
                println!("No cached games");
                return Ok(());
            }

            let index = config.load_index().ok();

            println!("{:<50} {:<40} {:>12}", "Title", "Game ID", "Size");
            println!("{}", "-".repeat(102));

            for game in &cached {
                let title = index
                    .as_ref()
                    .and_then(|idx| idx.find_by_id(&game.game_id))
                    .map(|g| g.title.as_str())
                    .unwrap_or("(unknown)");

                println!(
                    "{:<50} {:<40} {:>12}",
                    truncate(title, 50),
                    truncate(&game.game_id, 40),
                    format_bytes(game.size_bytes)
                );
            }

            let total = cache_manager
                .total_size()
                .context("Failed to calculate total cache size")?;
            println!();
            println!("Total: {} game(s), {}", cached.len(), format_bytes(total));
        }
        CacheCommand::Remove { game } => {
            let title = config
                .load_index()
                .ok()
                .and_then(|idx| idx.find_by_id(&game).map(|g| g.title.clone()));

            cache_manager
                .remove(&game)
                .context("Failed to remove game from cache")?;

            match title {
                Some(t) => println!("Removed '{}' ({}) from cache", t, game),
                None => println!("Removed '{}' from cache", game),
            }
        }
        CacheCommand::Clear => {
            print!("Are you sure you want to clear the entire cache? [y/N]: ");
            io::stdout().flush()?;

            let mut input = String::new();
            io::stdin().read_line(&mut input)?;

            if input.trim().eq_ignore_ascii_case("y") || input.trim().eq_ignore_ascii_case("yes") {
                cache_manager.clear().context("Failed to clear cache")?;
                println!("Cache cleared");
            } else {
                println!("Cancelled");
            }
        }
        CacheCommand::Update => {
            let index = config.load_index().context("Failed to load game catalog")?;
            let updated = runner::update_cached_confs(&index, config)
                .context("Failed to update cached configurations")?;
            println!("Updated {} cached game configuration(s).", updated);
        }
        CacheCommand::ClearBases => {
            let size = cache_manager
                .bases_size()
                .context("Failed to calculate base files size")?;

            if size == 0 {
                println!("No cached base files found.");
                return Ok(());
            }

            print!(
                "Remove cached Win3.1/Win9x base files ({})? [y/N]: ",
                format_bytes(size)
            );
            io::stdout().flush()?;

            let mut input = String::new();
            io::stdin().read_line(&mut input)?;

            if input.trim().eq_ignore_ascii_case("y") || input.trim().eq_ignore_ascii_case("yes") {
                cache_manager
                    .clear_bases()
                    .context("Failed to clear base files")?;
                println!(
                    "Base files removed. They will be re-extracted on next Win9x/Win3x game launch."
                );
            } else {
                println!("Cancelled");
            }
        }
    }

    Ok(())
}
