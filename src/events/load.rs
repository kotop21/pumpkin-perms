use pumpkin_plugin_api::{Context, Result};
use tracing::info;

use crate::{
    commands,
    core::config::PluginConfig,
    events,
    services::{storage, website},
};

/// Handles initial plugin load: initializes config, storage, commands, and event listeners.
pub fn handle(context: Context) -> Result<()> {
    let raw_data_folder = context.get_data_folder();
    let config = PluginConfig::load(&raw_data_folder);
    let data_folder = config.data_dir.clone().unwrap_or(raw_data_folder);

    storage::init(&data_folder, &config).map_err(|e| e.to_string())?;
    website::init(config).map_err(|e| e.to_string())?;

    commands::register_all(&context)?;
    events::register_events(&context)?;

    info!(
        "[Perms] Pumpkin Perms v{} loaded (api: {}, data: {data_folder})",
        env!("CARGO_PKG_VERSION"),
        env!("PUMPKIN_API_FULL_VERSION")
    );
    Ok(())
}
