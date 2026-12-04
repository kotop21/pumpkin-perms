#[cfg(target_arch = "wasm32")]
mod commands;
pub mod core;
#[cfg(target_arch = "wasm32")]
mod events;
pub mod services;
pub mod web;

#[cfg(target_arch = "wasm32")]
use pumpkin_plugin_api::{Context, Plugin, PluginMetadata, Result, permissions};

/// Root plugin descriptor wired into Pumpkin's plugin runtime.
#[cfg(target_arch = "wasm32")]
pub struct PumpkinPermsPlugin;

#[cfg(target_arch = "wasm32")]
impl Plugin for PumpkinPermsPlugin {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "perms".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["kotop21".into()],
            description: "Pumpkin Perms web console & granular permissions manager".into(),
            dependencies: vec![],
            permissions: vec![
                permissions::NETWORK_TCP_BIND.into(),
                permissions::FS_WRITE_DATA.into(),
            ],
        }
    }

    fn on_load(&self, context: Context) -> Result<()> {
        events::on_load(context)
    }

    fn on_unload(&self, context: Context) -> Result<()> {
        events::on_unload(context)
    }
}

#[cfg(target_arch = "wasm32")]
pumpkin_plugin_api::register_plugin!(PumpkinPermsPlugin);
