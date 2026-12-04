use pumpkin_plugin_api::{Context, Result};
use tracing::{info, warn};

use crate::services::{storage, website};

/// Handles plugin unload: shuts down the web server cleanly and flushes `db.json`.
pub fn handle(_context: Context) -> Result<()> {
    website::stop_on_unload();
    if let Err(err) = storage::flush() {
        warn!("[Perms] Failed to flush permissions database on unload: {err}");
    }
    info!("[Perms] Pumpkin Perms unloaded cleanly");
    Ok(())
}
