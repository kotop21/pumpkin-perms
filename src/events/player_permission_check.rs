use pumpkin_plugin_api::{
    Server,
    events::{EventData, EventHandler, PlayerPermissionCheckEvent},
    uuid,
};
use tracing::warn;

use crate::services::storage;

/// Evaluates player permission checks against the Pumpkin Perms store (including VEssentials nodes).
pub struct PlayerPermissionCheckHandler;

impl EventHandler<PlayerPermissionCheckEvent> for PlayerPermissionCheckHandler {
    fn handle(
        &self,
        _server: Server,
        mut event: EventData<PlayerPermissionCheckEvent>,
    ) -> EventData<PlayerPermissionCheckEvent> {
        let username = event.player.get_name();
        let player_uuid = uuid::to_string(event.player.get_id());
        let world_name = event.player.get_world().get_name();

        if let Err(err) = storage::record_discovered_permission(&event.permission) {
            warn!(
                "[Perms] Failed to record discovered permission '{}': {err}",
                event.permission
            );
        }

        match storage::resolve_permission(
            &username,
            Some(&player_uuid),
            &event.permission,
            Some(&world_name),
        ) {
            Ok(Some((allowed, _source))) => {
                event.permission_result = allowed;
            }
            Ok(None) => {}
            Err(err) => {
                warn!(
                    "[Perms] Failed to resolve permission '{}' for '{}': {err}",
                    event.permission, username
                );
            }
        }

        event
    }
}
