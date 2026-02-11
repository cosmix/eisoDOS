use anyhow::Result;
use eisodos_core::{resolver, EisodosConfig};

use super::util::SEPARATOR;

pub fn execute(config: &EisodosConfig) -> Result<()> {
    let all_dosbox = resolver::resolve_all(config);

    if all_dosbox.is_empty() {
        println!("No DOSBox installations found.");
        println!();
        println!("Please install one of:");
        println!("  - DOSBox-X (recommended): https://dosbox-x.com");
        println!("  - DOSBox Staging: https://dosbox-staging.github.io");
        println!("  - DOSBox: https://www.dosbox.com");
        return Ok(());
    }

    let selected = resolver::resolve(config);

    println!("\n{}", SEPARATOR);
    println!("DOSBox Installations");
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
        if selected.is_none() {
            println!(
                "Warning: Preferred DOSBox '{}' not found, using default priority",
                pref
            );
        }
    } else if config.dosbox_path.is_none() {
        println!("No preferred DOSBox set (using priority: DOSBox-X > Staging > Classic)");
    }

    println!();

    Ok(())
}
