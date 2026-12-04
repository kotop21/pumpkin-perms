use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::error::AppError;

/// Single permission node assignment (supports positive/negative value, context, and expiry).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PermissionNode {
    pub node: String,
    pub value: bool,
    pub context: String,
    pub expiry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}

/// Permission group definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub display_name: String,
    pub weight: i32,
    pub parents: Vec<String>,
    pub permissions: Vec<PermissionNode>,
}

/// Player/User permission record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserRecord {
    pub username: String,
    pub uuid: String,
    pub primary_group: String,
    pub groups: Vec<String>,
    pub permissions: Vec<PermissionNode>,
}

/// Audit log entry recording administrative changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: u64,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub detail: String,
}

/// Root persistent JSON database stored in `db.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermsDatabase {
    pub schema_version: u32,
    pub next_audit_id: u64,
    pub groups: Vec<Group>,
    pub users: Vec<UserRecord>,
    pub audit_logs: Vec<AuditEntry>,
}

/// Lightweight summary metrics for the dashboard header/stats cards.
#[derive(Debug, Clone)]
pub struct DashboardStats {
    pub group_count: usize,
    pub user_count: usize,
    pub total_nodes: usize,
    pub audit_count: usize,
}

/// Validates a group identifier (`[a-z0-9_-]{1,32}`).
pub fn validate_group_name(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return Err(AppError::Validation(
            "Group name must be between 1 and 32 characters".into(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Err(AppError::Validation(
            "Group name may only contain lowercase letters, digits, '-' or '_'".into(),
        ));
    }
    Ok(trimmed)
}

/// Static definition of a permission node owned by this plugin.
pub struct PluginPermissionSpec {
    pub node: &'static str,
    pub description: &'static str,
    pub children: &'static [&'static str],
}

pub const PERM_WILDCARD: &str = "perms:*";
pub const PERM_ADMIN: &str = "perms:admin";
pub const PERM_USE: &str = "perms:use";
pub const PERM_GROUP_WILDCARD: &str = "perms:group.*";
pub const PERM_COMMAND_WILDCARD: &str = "perms:command.*";
pub const PERM_COMMAND_ADD: &str = "perms:command.add";
pub const PERM_COMMAND_DEL: &str = "perms:command.del";
pub const PERM_COMMAND_SET: &str = "perms:command.set";
pub const PERM_COMMAND_INFO: &str = "perms:command.info";
pub const PERM_COMMAND_CHECK: &str = "perms:command.check";
pub const PERM_WEB_WILDCARD: &str = "perms:web.*";
pub const PERM_WEB_START: &str = "perms:web.start";
pub const PERM_WEB_STOP: &str = "perms:web.stop";
pub const PERM_WEB_STATUS: &str = "perms:web.status";
pub const PERM_WEB_RELOAD: &str = "perms:web.reload";

/// Plugin-owned permissions registered with `PermissionDefault::Op(PermissionLevel::Four)`,
/// ordered leaves-first so parent `children` reference already-registered nodes.
pub const PLUGIN_PERMISSIONS: &[PluginPermissionSpec] = &[
    PluginPermissionSpec {
        node: PERM_USE,
        description: "Allows accessing /perms, /perm, /p command root and usage help",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_GROUP_WILDCARD,
        description: "Allows managing any group via /perms (or grant perms:group.<name>)",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_COMMAND_ADD,
        description: "Allows adding a group membership to a user via /perms add",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_COMMAND_DEL,
        description: "Allows removing a group membership from a user via /perms del",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_COMMAND_SET,
        description: "Allows setting a user's primary group via /perms set",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_COMMAND_INFO,
        description: "Allows viewing a user's groups and permissions via /perms info",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_COMMAND_CHECK,
        description: "Allows checking resolved permissions via /perms check",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_WEB_START,
        description: "Allows starting the web control panel via /perms web start",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_WEB_STOP,
        description: "Allows stopping the web control panel via /perms web stop",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_WEB_STATUS,
        description: "Allows viewing web panel status via /perms web status",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_WEB_RELOAD,
        description: "Allows reloading db.json via /perms web reload",
        children: &[],
    },
    PluginPermissionSpec {
        node: PERM_COMMAND_WILDCARD,
        description: "Grants all /perms management subcommands",
        children: &[
            PERM_USE,
            PERM_COMMAND_ADD,
            PERM_COMMAND_DEL,
            PERM_COMMAND_SET,
            PERM_COMMAND_INFO,
            PERM_COMMAND_CHECK,
        ],
    },
    PluginPermissionSpec {
        node: PERM_WEB_WILDCARD,
        description: "Grants all /perms web subcommands",
        children: &[
            PERM_WEB_START,
            PERM_WEB_STOP,
            PERM_WEB_STATUS,
            PERM_WEB_RELOAD,
        ],
    },
    PluginPermissionSpec {
        node: PERM_ADMIN,
        description: "Grants full Pumpkin Perms administration commands and controls",
        children: &[
            PERM_USE,
            PERM_COMMAND_WILDCARD,
            PERM_WEB_WILDCARD,
            PERM_GROUP_WILDCARD,
        ],
    },
    PluginPermissionSpec {
        node: PERM_WILDCARD,
        description: "Grants all Pumpkin Perms commands and web panel controls",
        children: &[PERM_ADMIN],
    },
];

/// Validates a permission node (`[a-zA-Z0-9._*:-]{1,128}`).
pub fn validate_permission_node(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(AppError::Validation(
            "Permission node must be between 1 and 128 characters".into(),
        ));
    }
    if !trimmed.chars().all(|c| {
        c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '*' | ':')
    }) {
        return Err(AppError::Validation(
            "Permission node contains invalid characters".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validates a Minecraft-style username (`[a-zA-Z0-9_]{1,16}`).
pub fn validate_username(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return Err(AppError::Validation(
            "Username must be between 1 and 16 characters".into(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(AppError::Validation(
            "Username may only contain letters, digits, or '_'".into(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Returns the current UNIX timestamp in whole seconds.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Validates and parses an optional expiry duration (e.g. `30s`, `15m`, `2h`, `7d`, `2w`, `1mo`, `1y`).
/// Empty / `permanent` / `never` / `forever` clears expiry (`(None, None)`).
pub fn parse_expiry_spec(
    raw: Option<&str>,
    now_secs: u64,
) -> Result<(Option<String>, Option<u64>), AppError> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok((None, None));
    };
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "permanent" | "perm" | "never" | "forever") {
        return Ok((None, None));
    }

    let duration_secs = parse_expiry_duration_secs(&lower, trimmed)?;
    let expires_at = now_secs.saturating_add(duration_secs);
    Ok((Some(trimmed.chars().take(32).collect()), Some(expires_at)))
}

fn parse_expiry_duration_secs(lower: &str, original: &str) -> Result<u64, AppError> {
    let bytes = lower.as_bytes();
    let mut i = 0;
    let mut total: u64 = 0;
    let mut parsed_any = false;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let num_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if num_start == i {
            return Err(AppError::Validation(format!(
                "Invalid expiry duration '{original}'. Use e.g. 30s, 15m, 2h, 7d, 2w, or leave empty for permanent"
            )));
        }
        let num = lower[num_start..i].parse::<u64>().map_err(|_| {
            AppError::Validation(format!("Expiry duration '{original}' is too large"))
        })?;

        let unit_start = i;
        while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
            i += 1;
        }
        let unit = &lower[unit_start..i];
        let mult: u64 = match unit {
            "s" | "sec" | "secs" => 1,
            "m" | "min" | "mins" => 60,
            "h" | "hr" | "hrs" => 3_600,
            "d" | "day" | "days" => 86_400,
            "w" | "wk" | "wks" => 604_800,
            "mo" | "month" | "months" => 2_592_000,
            "y" | "yr" | "yrs" | "year" | "years" => 31_536_000,
            _ => {
                return Err(AppError::Validation(format!(
                    "Invalid expiry duration '{original}'. Use e.g. 30s, 15m, 2h, 7d, 2w, or leave empty for permanent"
                )));
            }
        };

        total = total.saturating_add(num.saturating_mul(mult));
        parsed_any = true;
    }

    if !parsed_any || total == 0 {
        return Err(AppError::Validation(format!(
            "Invalid expiry duration '{original}'. Must be greater than 0 (e.g. 30s, 15m, 2h, 7d)"
        )));
    }
    Ok(total)
}

/// Validates a context label (`global` or `world=<name>`).
pub fn normalize_context(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("global") {
        return Ok("global".to_string());
    }
    if trimmed.len() > 64 {
        return Err(AppError::Validation(
            "Context string cannot exceed 64 characters".into(),
        ));
    }
    if let Some(prefix) = trimmed.get(..6)
        && prefix.eq_ignore_ascii_case("world=")
    {
        let world_name = trimmed[6..].trim();
        if world_name.is_empty()
            || !world_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
        {
            return Err(AppError::Validation(format!(
                "Invalid world context '{trimmed}'. Use e.g. world=overworld or world=minecraft:the_nether"
            )));
        }
        return Ok(format!("world={world_name}"));
    }

    Err(AppError::Validation(format!(
        "Unsupported context '{trimmed}'. Supported contexts: global or world=<name>"
    )))
}
