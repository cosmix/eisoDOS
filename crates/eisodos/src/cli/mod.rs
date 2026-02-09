mod cache;
mod config;
mod info;
mod list;
mod resolve;
mod run;
mod scan;
pub(crate) mod util;

use anyhow::Result;
use clap::Subcommand;
use eisodos_core::EisodosConfig;

#[derive(Subcommand)]
pub enum Command {
    List {
        #[arg(help = "Filter games by fuzzy search")]
        filter: Option<String>,
    },
    Run {
        #[arg(help = "Game title or search query")]
        game: String,
    },
    Info {
        #[arg(help = "Game title or search query")]
        game: String,
    },
    Cache {
        #[command(subcommand)]
        command: CacheCommand,
    },
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    Scan,
    Resolve,
}

#[derive(Subcommand)]
pub enum ConfigCommand {
    Show,
    Path,
}

#[derive(Subcommand)]
pub enum CacheCommand {
    List,
    Remove {
        #[arg(help = "Game ID to remove from cache")]
        game: String,
    },
    Clear,
    /// Re-adapt DOSBox configurations for all cached games
    Update,
}

pub fn execute(command: Command, config: &EisodosConfig) -> Result<()> {
    match command {
        Command::List { filter } => list::execute(config, filter),
        Command::Run { game } => run::execute(config, &game),
        Command::Info { game } => info::execute(config, &game),
        Command::Cache { command } => cache::execute(config, command),
        Command::Config { command } => config::execute(config, command),
        Command::Scan => scan::execute(config),
        Command::Resolve => resolve::execute(config),
    }
}
