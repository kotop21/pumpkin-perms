pub mod load;
pub mod player_join;
pub mod player_permission_check;
pub mod server_load;
pub mod unload;

use pumpkin_plugin_api::{
    Context, Result,
    events::{EventPriority, PlayerJoinEvent, PlayerPermissionCheckEvent, ServerLoadEvent},
};
use tracing::info;

use crate::events::{
    player_join::PlayerJoinHandler, player_permission_check::PlayerPermissionCheckHandler,
    server_load::ServerLoadHandler,
};

/// Single `on_load` entrypoint delegated from `lib.rs` (Bukkit-style plugin lifecycle).
pub fn on_load(context: Context) -> Result<()> {
    load::handle(context)
}

/// Single `on_unload` entrypoint delegated from `lib.rs` (Bukkit-style plugin lifecycle).
pub fn on_unload(context: Context) -> Result<()> {
    unload::handle(context)
}

/// Centralized event registration manager: registers every event listener once on startup.
pub fn register_events(context: &Context) -> Result<()> {
    context.register_event_handler::<ServerLoadEvent, _>(
        ServerLoadHandler,
        EventPriority::Normal,
        false,
    )?;
    context.register_event_handler::<PlayerJoinEvent, _>(
        PlayerJoinHandler,
        EventPriority::Normal,
        false,
    )?;
    context.register_event_handler::<PlayerPermissionCheckEvent, _>(
        PlayerPermissionCheckHandler,
        EventPriority::Normal,
        true,
    )?;

    info!(
        "[Perms] EventManager registered 3 runtime listeners (ServerLoad, PlayerJoin, PlayerPermissionCheck)"
    );
    Ok(())
}
