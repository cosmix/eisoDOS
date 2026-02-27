use anyhow::{Context, Result};
use eisodos_core::cache::CacheManager;
use eisodos_core::{resolver, runner, EisodosConfig, Platform};

pub fn execute(
    config: &EisodosConfig,
    game_query: &str,
    platform: super::PlatformFilter,
) -> Result<()> {
    let index = config.load_index().context("Failed to load game index")?;

    let game = index
        .find_best_match(game_query)
        .filter(|g| platform.matches(g.platform))
        .ok_or_else(|| {
            anyhow::anyhow!("Game not found: '{}' (with platform filter)", game_query)
        })?;

    let dosbox = resolver::resolve_for_platform(config, game.platform).ok_or_else(|| {
        if game.platform == Platform::Win9x {
            anyhow::anyhow!(
                "No 86Box installation found for Windows 9x game.\n\
                 Install 86Box or set eighty_six_box_path in config."
            )
        } else {
            anyhow::anyhow!(
                "No DOSBox installation found. Please install one of:\n\
                 - DOSBox-X (recommended): https://dosbox-x.com\n\
                 - DOSBox Staging: https://dosbox-staging.github.io\n\
                 - DOSBox: https://www.dosbox.com"
            )
        }
    })?;

    let cache_manager = CacheManager::new(config);
    if !cache_manager.is_cached(game) {
        println!("Downloading '{}'...", game.title);
    }

    let progress_cb = |current: usize, total: usize| {
        eprint!("\rExtracting: {}/{} files", current, total);
        if current == total {
            eprintln!();
        }
    };
    let prepared =
        runner::prepare_game(game, config, Some(&progress_cb)).context("Failed to prepare game")?;

    println!("Running '{}' with {}...", game.title, dosbox.variant);
    let status = runner::launch_game(&prepared, &dosbox).context("Failed to launch game")?;

    if !status.success() {
        if let Some(code) = status.code() {
            eprintln!("DOSBox exited with status {}", code);
        }
    }

    Ok(())
}
