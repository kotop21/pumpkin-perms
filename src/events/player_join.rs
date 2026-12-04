use pumpkin_plugin_api::{
    Server,
    events::{EventData, EventHandler, PlayerJoinEvent},
    uuid,
};
use tracing::warn;

use crate::services::storage;

/// Auto-registers joining players in the permission database.
pub struct PlayerJoinHandler;

impl EventHandler<PlayerJoinEvent> for PlayerJoinHandler {
    fn handle(
        &self,
        _server: Server,
        event: EventData<PlayerJoinEvent>,
    ) -> EventData<PlayerJoinEvent> {
        let name = event.player.get_name();
        let id = uuid::to_string(event.player.get_id());
        if let Err(err) = storage::register_player(&name, &id) {
            warn!("[Perms] Failed to record joining player '{name}': {err}");
        }
        event
    }
}
