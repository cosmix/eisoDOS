use anyhow::{Context, Result};
use eisodos_core::cache::CacheManager;
use eisodos_core::{resolver, runner, EisodosConfig, Platform};

use super::util::{find_best_match_for_platform, load_index};
use super::PlatformFilter;

pub fn execute(
    config: &EisodosConfig,
    game_query: &str,
    platform: super::PlatformFilter,
) -> Result<()> {
    let index = load_index(config)?;

    let game = find_best_match_for_platform(&index, game_query, platform).ok_or_else(|| {
        if matches!(platform, PlatformFilter::All) {
            anyhow::anyhow!("Game not found: '{}'", game_query)
        } else {
            anyhow::anyhow!("Game not found: '{}' (with platform filter)", game_query)
        }
    })?;

    // Pre-check: ensure some emulator is available for this platform before
    // doing any expensive work (file extraction, etc.).
    resolver::resolve_for_platform(config, game.platform).ok_or_else(|| {
        if game.platform == Platform::Win9x {
            anyhow::anyhow!(
                "No emulator found for Windows 9x game.\n\
                 Install 86Box or DOSBox-X, or set paths in config."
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

    // Win9x games that ship an 86Box .cfg will fail after the (expensive) prepare
    // step if 86Box isn't installed. Warn up front instead of letting the user
    // pay for extraction/VHD copy only to hit a late failure. Not a hard error:
    // some Win9x games ship a DOSBox-X .conf and still work via fallback.
    let has_86box =
        resolver::resolve_variant(config, resolver::DosboxVariant::EightySixBox).is_some();
    if game.platform == Platform::Win9x && !has_86box {
        eprintln!(
            "WARNING: 86Box not found. If '{}' ships an 86Box config, launching it will fail \
             after preparation. Set eighty_six_box_path in the config or install 86Box.",
            game.title
        );
    }

    let cache_manager = CacheManager::new(config);
    if !cache_manager.is_cached(game) {
        println!("Downloading '{}'...", game.title);
    }

    let progress_cb = |current: usize, total: usize, _bytes: u64, _total_bytes: u64| {
        eprint!("\rExtracting: {}/{} files", current, total);
        if current == total {
            eprintln!();
        }
    };
    let prepared =
        runner::prepare_game(game, config, Some(&progress_cb)).context("Failed to prepare game")?;

    // Resolve the specific emulator based on the requirement detected during preparation.
    let dosbox =
        resolver::resolve_requirement(config, prepared.emulator_requirement).ok_or_else(|| {
            anyhow::anyhow!(
                "No {} installation found for '{}'",
                prepared.emulator_requirement,
                game.title
            )
        })?;

    println!("Running '{}' with {}...", game.title, dosbox.variant);
    let status = runner::launch_game(&prepared, &dosbox).context("Failed to launch game")?;

    if !status.success() {
        eprintln!(
            "Warning: {} exited abnormally ({})",
            dosbox.variant,
            runner::describe_exit_status(&status)
        );
        std::process::exit(status.code().unwrap_or(1));
    }

    Ok(())
}
