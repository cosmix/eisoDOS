use anyhow::{Context, Result};
use eisodos_core::cache::CacheManager;
use eisodos_core::EisodosConfig;
use std::io::{self, Write};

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

            println!("{:<40} {:<60} {:>12}", "Game ID", "Path", "Size");
            println!("{}", "-".repeat(112));

            for game in &cached {
                println!(
                    "{:<40} {:<60} {:>12}",
                    truncate(&game.game_id, 40),
                    truncate(&game.path.display().to_string(), 60),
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
            cache_manager
                .remove(&game)
                .context("Failed to remove game from cache")?;
            println!("Removed '{}' from cache", game);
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

fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}
