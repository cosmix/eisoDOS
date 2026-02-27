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
        let pref_lower = pref.to_lowercase();
        let pref_matches = selected.as_ref().is_some_and(|s| match s.variant {
            eisodos_core::resolver::DosboxVariant::DosboxX => {
                pref_lower == "dosbox-x" || pref_lower == "dosboxx"
            }
            eisodos_core::resolver::DosboxVariant::Staging => {
                pref_lower == "staging" || pref_lower == "dosbox-staging"
            }
            eisodos_core::resolver::DosboxVariant::Classic => {
                pref_lower == "dosbox" || pref_lower == "classic"
            }
            eisodos_core::resolver::DosboxVariant::EightySixBox => {
                pref_lower == "86box" || pref_lower == "eightysixbox"
            }
        });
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
    } else if config.dosbox_path.is_none() {
        println!("No preferred DOSBox set (using priority: DOSBox-X > Staging > Classic)");
        println!("Note: Windows 9x games automatically prefer 86Box when available.");
    }

    println!();

    Ok(())
}
