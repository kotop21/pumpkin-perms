use std::{env, fs, path::Path};

use serde::{Deserialize, Serialize};

/// Runtime configuration for the embedded HTTP server and storage engine.
/// Loaded from `config/perms.toml`, `<data_folder>/perms.toml`, and `PERMS_*` env variables.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginConfig {
    pub bind_ip: [u8; 4],
    pub default_port: u16,
    pub max_connections: usize,
    pub max_accepts_per_tick: usize,
    pub max_request_bytes: usize,
    pub idle_timeout_ticks: u64,
    pub max_audit_entries: usize,
    pub data_dir: Option<String>,
}

impl Default for PluginConfig {
    fn default() -> Self {
        Self {
            bind_ip: [127, 0, 0, 1],
            default_port: 8080,
            max_connections: 32,
            max_accepts_per_tick: 8,
            max_request_bytes: 64 * 1024,
            idle_timeout_ticks: 200, // ~10 seconds at 20 TPS
            max_audit_entries: 100,
            data_dir: None,
        }
    }
}

impl PluginConfig {
    /// Builds configuration deterministically from explicit TOML strings and `(KEY, VALUE)` env pairs.
    /// Useful for isolated tests without reading host CWD files or OS environment variables.
    pub fn from_sources(
        global_toml: Option<&str>,
        data_toml: Option<&str>,
        env_vars: &[(&str, &str)],
    ) -> Self {
        let mut cfg = Self::default();
        if let Some(raw) = global_toml {
            cfg.apply_toml(raw);
        }
        if let Some(raw) = data_toml {
            cfg.apply_toml(raw);
        }
        for (env_key, val) in env_vars {
            cfg.apply_env_kv(env_key, val);
        }
        cfg
    }

    /// Loads configuration from `config/perms.toml`, `<data_folder>/perms.toml`,
    /// optional `.env` pairs, and `PERMS_*` OS env overrides (highest priority).
    pub fn load_with_env(data_folder: &str, dotenv_vars: &[(String, String)]) -> Self {
        let global_toml = fs::read_to_string("config/perms.toml").ok();
        let data_toml = fs::read_to_string(Path::new(data_folder).join("perms.toml")).ok();
        let mut cfg = Self::from_sources(global_toml.as_deref(), data_toml.as_deref(), &[]);
        for (k, v) in dotenv_vars {
            cfg.apply_env_kv(k, v);
        }
        cfg.apply_env();
        cfg
    }

    /// Loads configuration from `config/perms.toml`, `<data_folder>/perms.toml`, and `PERMS_*` env overrides.
    pub fn load(data_folder: &str) -> Self {
        Self::load_with_env(data_folder, &[])
    }

    fn apply_toml(&mut self, raw: &str) {
        let mut in_perms_section = true;
        for line in raw.lines() {
            let trimmed = line.split('#').next().unwrap_or("").trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                let section = trimmed[1..trimmed.len() - 1].trim();
                in_perms_section = section.eq_ignore_ascii_case("perms");
                continue;
            }
            if !in_perms_section {
                continue;
            }
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                self.apply_kv(key, val);
            }
        }
    }

    fn apply_env(&mut self) {
        for env_key in [
            "PERMS_BIND_IP",
            "PERMS_PORT",
            "PERMS_MAX_CONNECTIONS",
            "PERMS_MAX_ACCEPTS_PER_TICK",
            "PERMS_MAX_REQUEST_BYTES",
            "PERMS_IDLE_TIMEOUT_TICKS",
            "PERMS_MAX_AUDIT_ENTRIES",
            "PERMS_DATA_DIR",
        ] {
            if let Ok(val) = env::var(env_key) {
                self.apply_env_kv(env_key, &val);
            }
        }
    }

    fn apply_env_kv(&mut self, env_key: &str, val: &str) {
        let key = match env_key {
            "PERMS_BIND_IP" => "bind_ip",
            "PERMS_PORT" => "default_port",
            "PERMS_MAX_CONNECTIONS" => "max_connections",
            "PERMS_MAX_ACCEPTS_PER_TICK" => "max_accepts_per_tick",
            "PERMS_MAX_REQUEST_BYTES" => "max_request_bytes",
            "PERMS_IDLE_TIMEOUT_TICKS" => "idle_timeout_ticks",
            "PERMS_MAX_AUDIT_ENTRIES" => "max_audit_entries",
            "PERMS_DATA_DIR" => "data_dir",
            _ => return,
        };
        self.apply_kv(key, val.trim());
    }

    fn apply_kv(&mut self, key: &str, val: &str) {
        if val.is_empty() {
            return;
        }
        match key {
            "bind_ip" => {
                if let Some(ip) = parse_ipv4(val) {
                    self.bind_ip = ip;
                }
            }
            "default_port" | "port" => {
                if let Ok(p) = val.parse::<u16>()
                    && p >= 1024
                {
                    self.default_port = p;
                }
            }
            "max_connections" => {
                if let Ok(n) = val.parse::<usize>()
                    && n > 0
                {
                    self.max_connections = n;
                }
            }
            "max_accepts_per_tick" => {
                if let Ok(n) = val.parse::<usize>()
                    && n > 0
                {
                    self.max_accepts_per_tick = n;
                }
            }
            "max_request_bytes" => {
                if let Ok(n) = val.parse::<usize>()
                    && n >= 1024
                {
                    self.max_request_bytes = n;
                }
            }
            "idle_timeout_ticks" => {
                if let Ok(n) = val.parse::<u64>()
                    && n > 0
                {
                    self.idle_timeout_ticks = n;
                }
            }
            "max_audit_entries" => {
                if let Ok(n) = val.parse::<usize>()
                    && n > 0
                {
                    self.max_audit_entries = n;
                }
            }
            "data_dir" => {
                self.data_dir = Some(val.to_string());
            }
            _ => {}
        }
    }

    /// Formats the bind IPv4 address for display and HTTP Host hints.
    pub fn host_string(&self) -> String {
        format!(
            "{}.{}.{}.{}",
            self.bind_ip[0], self.bind_ip[1], self.bind_ip[2], self.bind_ip[3]
        )
    }
}

fn parse_ipv4(raw: &str) -> Option<[u8; 4]> {
    let mut parts = raw.split('.');
    let a = parts.next()?.parse::<u8>().ok()?;
    let b = parts.next()?.parse::<u8>().ok()?;
    let c = parts.next()?.parse::<u8>().ok()?;
    let d = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([a, b, c, d])
}
