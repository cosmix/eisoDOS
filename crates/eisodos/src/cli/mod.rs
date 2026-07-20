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

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum PlatformFilter {
    All,
    Dos,
    #[value(name = "win3x")]
    Win3x,
    #[value(name = "win9x")]
    Win9x,
}

impl PlatformFilter {
    pub fn matches(self, platform: eisodos_core::Platform) -> bool {
        match self {
            PlatformFilter::All => true,
            PlatformFilter::Dos => platform == eisodos_core::Platform::Dos,
            PlatformFilter::Win3x => platform == eisodos_core::Platform::Win3x,
            PlatformFilter::Win9x => platform == eisodos_core::Platform::Win9x,
        }
    }
}

#[derive(Subcommand)]
pub enum Command {
    List {
        #[arg(help = "Filter games by fuzzy search")]
        filter: Option<String>,
        #[arg(long, value_enum, default_value = "all", help = "Filter by platform")]
        platform: PlatformFilter,
    },
    Run {
        #[arg(help = "Game title or search query")]
        game: String,
        #[arg(long, value_enum, default_value = "all", help = "Filter by platform")]
        platform: PlatformFilter,
    },
    Info {
        #[arg(help = "Game title or search query")]
        game: String,
        #[arg(long, value_enum, default_value = "all", help = "Filter by platform")]
        platform: PlatformFilter,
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
    /// Remove cached Win3.1/Win9x shared base files (VHD parents)
    ClearBases,
}

pub fn execute(command: Command, config: &EisodosConfig) -> Result<()> {
    match command {
        Command::List { filter, platform } => list::execute(config, filter, platform),
        Command::Run { game, platform } => run::execute(config, &game, platform),
        Command::Info { game, platform } => info::execute(config, &game, platform),
        Command::Cache { command } => cache::execute(config, command),
        Command::Config { command } => config::execute(config, command),
        Command::Scan => scan::execute(config),
        Command::Resolve => resolve::execute(config),
    }
}
