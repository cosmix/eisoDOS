use anyhow::{Context, Result};
use eisodos_core::cache::{CacheManager, CachedGame};
use eisodos_core::runner;
use eisodos_core::EisodosConfig;

use super::util::{confirm, format_bytes, truncate};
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
            let title_for = |game_id: &str| -> Option<String> {
                index
                    .as_ref()
                    .and_then(|idx| idx.find_by_id(game_id))
                    .map(|g| g.title.clone())
            };

            // Titled entries sort by title (case-insensitive, ascending);
            // entries with no resolved title sort after, by game ID.
            let mut rows: Vec<(CachedGame, Option<String>)> = cached
                .into_iter()
                .map(|game| {
                    let title = title_for(&game.game_id);
                    (game, title)
                })
                .collect();
            rows.sort_by(|(a, a_title), (b, b_title)| {
                let a_key = a_title.as_deref().unwrap_or(&a.game_id).to_lowercase();
                let b_key = b_title.as_deref().unwrap_or(&b.game_id).to_lowercase();
                b_title
                    .is_some()
                    .cmp(&a_title.is_some())
                    .then_with(|| a_key.cmp(&b_key))
            });

            println!("{:<50} {:<40} {:>12}", "Title", "Game ID", "Size");
            println!("{}", "-".repeat(102));

            let total: u64 = rows.iter().map(|(game, _)| game.size_bytes).sum();

            for (game, title) in &rows {
                let title = title.as_deref().unwrap_or("(unknown)");

                println!(
                    "{:<50} {:<40} {:>12}",
                    truncate(title, 50),
                    truncate(&game.game_id, 40),
                    format_bytes(game.size_bytes)
                );
            }

            println!();
            println!("Total: {} game(s), {}", rows.len(), format_bytes(total));
        }
        CacheCommand::Remove { game } => {
            let title = config
                .load_index()
                .ok()
                .and_then(|idx| idx.find_by_id(&game).map(|g| g.title.clone()));

            let removed = cache_manager
                .remove(&game)
                .context("Failed to remove game from cache")?;

            if !removed {
                println!("'{}' is not in the cache", game);
            } else {
                match title {
                    Some(t) => println!("Removed '{}' ({}) from cache", t, game),
                    None => println!("Removed '{}' from cache", game),
                }
            }
        }
        CacheCommand::Clear => {
            if confirm("Are you sure you want to clear the entire cache?")? {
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

            let prompt = format!(
                "Remove cached Win3.1/Win9x base files ({})?",
                format_bytes(size)
            );
            if confirm(&prompt)? {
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
