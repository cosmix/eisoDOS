mod cli;
mod tui;

use anyhow::Result;
use clap::Parser;
use eisodos_core::EisodosConfig;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "eisodos", about = "DOS game runner", version = env!("EISODOS_VERSION"))]
struct Args {
    #[command(subcommand)]
    command: Option<cli::Command>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let config = EisodosConfig::load()?;

    match args.command {
        Some(command) => {
            tracing_subscriber::fmt()
                .with_env_filter(
                    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
                )
                .with_writer(std::io::stderr)
                .init();
            cli::execute(command, &config)
        }
        None => {
            init_tui_logging(&config);
            tui::run_tui(config)
        }
    }
}

fn init_tui_logging(config: &EisodosConfig) {
    let log_path = config.cache_dir.join("eisodos.log");
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Truncate log if over 10MB
    if let Ok(meta) = std::fs::metadata(&log_path) {
        if meta.len() > 10 * 1024 * 1024 {
            let _ = std::fs::write(&log_path, b"");
        }
    }
    let file = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        Ok(f) => f,
        Err(_) => return, // silently disable logging if we can't open the file
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&log_path, std::fs::Permissions::from_mode(0o600));
    }
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::sync::Mutex::new(file))
        .with_ansi(false)
        .try_init();
}
