use pumpkin_plugin_api::{
    Server,
    events::{EventData, EventHandler, ServerLoadEvent},
};
use tracing::info;

/// Listener for Pumpkin's `ServerLoadEvent`.
pub struct ServerLoadHandler;

impl EventHandler<ServerLoadEvent> for ServerLoadHandler {
    fn handle(&self, _server: Server, event: EventData<ServerLoadEvent>) -> EventData<ServerLoadEvent> {
        info!(
            "[Perms] ServerLoadEvent received (type: {:?}); /perms web start [port] is ready",
            event.load_type
        );
        event
    }
}
