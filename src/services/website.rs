/// Lightweight snapshot passed into HTTP handlers to avoid re-entrant runtime locks.
#[derive(Debug, Clone)]
pub struct WebsiteSnapshot {
    pub running: bool,
    pub url: Option<String>,
    pub active_connections: usize,
    pub requests_served: u64,
}

#[cfg(target_arch = "wasm32")]
mod wasm_runtime {
    use std::sync::{Mutex, MutexGuard};

    use pumpkin_plugin_api::scheduler::{SchedulerExt, cancel_task};
    use tracing::{info, warn};

    use super::WebsiteSnapshot;
    use crate::{
        core::{config::PluginConfig, error::AppError},
        services::storage,
        web::http::HttpServer,
    };

    struct WebsiteRuntime {
        config: PluginConfig,
        server: Option<HttpServer>,
        task_id: Option<u32>,
        started_url: Option<String>,
        requests_served: u64,
    }

    static RUNTIME: Mutex<Option<WebsiteRuntime>> = Mutex::new(None);

    /// Returned after starting the local web server.
    #[derive(Debug, Clone)]
    pub struct StartResult {
        pub url: String,
        pub port: u16,
    }

    /// Returned after stopping the local web server.
    #[derive(Debug, Clone)]
    pub struct StopResult {
        pub url: String,
        pub requests_served: u64,
    }

    /// Current operational status of the local web server.
    #[derive(Debug, Clone)]
    pub struct WebsiteStatus {
        pub running: bool,
        pub url: Option<String>,
        pub active_connections: usize,
        pub requests_served: u64,
        pub db_path: String,
    }

    fn lock_runtime() -> Result<MutexGuard<'static, Option<WebsiteRuntime>>, AppError> {
        RUNTIME
            .lock()
            .map_err(|_| AppError::State("Website runtime mutex poisoned".into()))
    }

    /// Initializes runtime state during plugin load.
    pub fn init(config: PluginConfig) -> Result<(), AppError> {
        let mut guard = lock_runtime()?;
        *guard = Some(WebsiteRuntime {
            config,
            server: None,
            task_id: None,
            started_url: None,
            requests_served: 0,
        });
        Ok(())
    }

    /// Starts the embedded HTTP server on `port_override` (or configured default port)
    /// and schedules a 1-tick non-blocking polling task on Pumpkin's scheduler.
    pub fn start(
        server_handle: &pumpkin_plugin_api::Server,
        port_override: Option<u16>,
    ) -> Result<StartResult, AppError> {
        let mut guard = lock_runtime()?;
        let runtime = guard
            .as_mut()
            .ok_or_else(|| AppError::State("Website runtime is not initialized".into()))?;

        let port = port_override.unwrap_or(runtime.config.default_port);
        if port < 1024 {
            return Err(AppError::Validation(
                "Port must be between 1024 and 65535 (privileged ports < 1024 are disallowed)"
                    .into(),
            ));
        }

        if let Some(existing_url) = runtime.started_url.clone() {
            let suffix = format!(":{port}");
            if port_override.is_none() || existing_url.ends_with(&suffix) {
                return Err(AppError::State(format!(
                    "Web server is already running at {existing_url}"
                )));
            }
            if let Some(task_id) = runtime.task_id.take() {
                cancel_task(task_id);
            }
            if let Some(server) = runtime.server.take() {
                server.shutdown();
            }
            runtime.started_url = None;
            info!("[Perms] Restarting Pumpkin Perms web panel on port {port} (was {existing_url})");
        }

        let http_server = HttpServer::bind(runtime.config.clone(), port)?;
        let url = format!("http://{}:{port}", runtime.config.host_string());

        let task_id = server_handle.schedule_repeating_task(1, 1, move |_| {
            tick_server();
        });

        runtime.server = Some(http_server);
        runtime.task_id = Some(task_id);
        runtime.started_url = Some(url.clone());
        runtime.requests_served = 0;

        drop(guard);

        info!("[Perms] Started local Pumpkin Perms web panel at {url}");

        Ok(StartResult { url, port })
    }

    /// Stops the running HTTP server and cancels its polling task.
    pub fn stop() -> Result<StopResult, AppError> {
        let mut guard = lock_runtime()?;
        let runtime = guard
            .as_mut()
            .ok_or_else(|| AppError::State("Website runtime is not initialized".into()))?;

        let url = runtime
            .started_url
            .take()
            .ok_or_else(|| AppError::State("Web server is not currently running".into()))?;

        if let Some(task_id) = runtime.task_id.take() {
            cancel_task(task_id);
        }
        if let Some(server) = runtime.server.take() {
            server.shutdown();
        }

        let requests_served = runtime.requests_served;
        info!("[Perms] Stopped local web panel ({url}); served {requests_served} request(s)");

        Ok(StopResult {
            url,
            requests_served,
        })
    }

    /// Stops the HTTP server silently during plugin unload if it is currently active.
    pub fn stop_on_unload() {
        match lock_runtime() {
            Ok(mut guard) => {
                if let Some(runtime) = guard.as_mut() {
                    if let Some(task_id) = runtime.task_id.take() {
                        cancel_task(task_id);
                    }
                    if let Some(server) = runtime.server.take() {
                        server.shutdown();
                    }
                    if let Some(url) = runtime.started_url.take() {
                        info!("[Perms] Gracefully shut down web panel at {url} on plugin unload");
                    }
                }
            }
            Err(err) => warn!("[Perms] Failed to lock website runtime during unload: {err}"),
        }
    }

    /// Returns a snapshot of the web server status and storage path.
    pub fn status() -> Result<WebsiteStatus, AppError> {
        let db_path = storage::db_path_display()?;
        let guard = lock_runtime()?;
        let runtime = guard
            .as_ref()
            .ok_or_else(|| AppError::State("Website runtime is not initialized".into()))?;

        Ok(WebsiteStatus {
            running: runtime.server.is_some(),
            url: runtime.started_url.clone(),
            active_connections: runtime.server.as_ref().map_or(0, HttpServer::active_count),
            requests_served: runtime.requests_served,
            db_path,
        })
    }

    fn tick_server() {
        let Ok(mut guard) = lock_runtime() else {
            return;
        };
        let Some(runtime) = guard.as_mut() else {
            return;
        };
        let Some(mut server) = runtime.server.take() else {
            return;
        };

        let snapshot = WebsiteSnapshot {
            running: true,
            url: runtime.started_url.clone(),
            active_connections: server.active_count(),
            requests_served: runtime.requests_served,
        };
        drop(guard);

        let served = server.poll_once(&snapshot);

        if let Ok(mut guard) = lock_runtime()
            && let Some(runtime) = guard.as_mut()
        {
            if runtime.started_url.is_some() && runtime.server.is_none() {
                runtime.requests_served = runtime.requests_served.saturating_add(served);
                runtime.server = Some(server);
            } else {
                server.shutdown();
            }
        } else {
            server.shutdown();
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub use wasm_runtime::{init, start, status, stop, stop_on_unload};
