use anyhow::Result;
use eisodos_core::EisodosConfig;

use super::ConfigCommand;

pub fn execute(config: &EisodosConfig, command: ConfigCommand) -> Result<()> {
    match command {
        ConfigCommand::Show => {
            let config_path = EisodosConfig::config_path();

            println!("\n{}", "=".repeat(70));
            println!("Configuration");
            println!("{}", "=".repeat(70));
            println!();
            println!("Config file: {}", config_path.display());
            println!();
            println!("Current settings:");
            println!();

            let toml = toml::to_string_pretty(config)?;
            println!("{}", toml);

            println!("{}", "=".repeat(70));
            println!();
        }
        ConfigCommand::Path => {
            println!("{}", EisodosConfig::config_path().display());
        }
    }

    Ok(())
}
