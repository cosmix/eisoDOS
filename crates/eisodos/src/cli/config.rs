use anyhow::Result;
use eisodos_core::EisodosConfig;

use super::util::SEPARATOR;
use super::ConfigCommand;

pub fn execute(config: &EisodosConfig, command: ConfigCommand) -> Result<()> {
    match command {
        ConfigCommand::Show => {
            let config_path = EisodosConfig::config_path();

            println!("\n{}", SEPARATOR);
            println!("Configuration");
            println!("{}", SEPARATOR);
            println!();
            println!("Config file: {}", config_path.display());
            println!();
            println!("Current settings:");
            println!();

            let toml = config.to_toml()?;
            println!("{}", toml);

            println!("{}", SEPARATOR);
            println!();
        }
        ConfigCommand::Path => {
            println!("{}", EisodosConfig::config_path().display());
        }
    }

    Ok(())
}
