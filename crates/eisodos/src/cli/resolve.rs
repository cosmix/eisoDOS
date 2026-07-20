use anyhow::Result;
use eisodos_core::{resolver, EisodosConfig};

use super::util::SEPARATOR;

pub fn execute(config: &EisodosConfig) -> Result<()> {
    let all_dosbox = resolver::resolve_all(config);

    if all_dosbox.is_empty() {
        println!("No emulator installations found.");
        println!();
        println!("Please install one of:");
        println!("  - DOSBox-X (recommended for DOS): https://dosbox-x.com");
        println!("  - DOSBox Staging: https://dosbox-staging.github.io");
        println!("  - DOSBox: https://www.dosbox.com");
        println!("  - 86Box (for Windows 9x games): https://86box.net");
        return Ok(());
    }

    let selected = resolver::resolve(config);

    println!("\n{}", SEPARATOR);
    println!("Emulator Installations");
    println!("{}", SEPARATOR);
    println!();

    for dosbox in &all_dosbox {
        let is_selected = selected
            .as_ref()
            .map(|s| s.path == dosbox.path)
            .unwrap_or(false);

        let marker = if is_selected { " [SELECTED]" } else { "" };

        println!("Variant:     {}{}", dosbox.variant, marker);
        println!("Source:      {}", dosbox.source);
        println!("Path:        {}", dosbox.path.display());
        println!("Launch cmd:  {}", dosbox.launch_cmd.join(" "));
        println!();
    }

    println!("{}", SEPARATOR);
    println!();

    if let Some(ref dosbox_path) = config.dosbox_path {
        println!(
            "DOSBox path:      {} (user-configured)",
            dosbox_path.display()
        );
    }

    if let Some(ref pref) = config.preferred_dosbox {
        println!("Preferred DOSBox: {}", pref);

        // `resolve()` checks `dosbox_path` before `preferred_dosbox` at all
        // (resolver/mod.rs's `resolve_from_explicit_path` short-circuits the
        // whole preference lookup) — when that's what decided `selected`, a
        // preference/selection mismatch doesn't mean the preference wasn't
        // found, it means `dosbox_path` intentionally overrode it.
        let dosbox_path_decided = config
            .dosbox_path
            .as_ref()
            .zip(selected.as_ref())
            .is_some_and(|(configured, sel)| sel.path == *configured);

        if !dosbox_path_decided {
            let pref_matches = selected
                .as_ref()
                .is_some_and(|s| s.variant.matches_preference(pref));
            if !pref_matches {
                println!(
                    "Warning: Preferred DOSBox '{}' not found, using {}",
                    pref,
                    selected
                        .as_ref()
                        .map(|s| s.variant.to_string())
                        .unwrap_or_else(|| "default priority".to_string())
                );
            }
        }
    } else if config.dosbox_path.is_none() {
        println!("No preferred DOSBox set (using priority: DOSBox-X > Staging > Classic)");
        println!("Note: Windows 9x games automatically prefer 86Box when available.");
    }

    println!();

    Ok(())
}
