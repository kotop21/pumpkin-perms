use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

use serde::Serialize;
use tracing::{info, warn};

use crate::core::{
    config::PluginConfig,
    error::AppError,
    models::{
        AuditEntry, DashboardStats, Group, PLUGIN_PERMISSIONS, PermissionNode, PermsDatabase,
        UserRecord, normalize_context, now_unix_secs, parse_expiry_spec, validate_group_name,
        validate_permission_node, validate_username,
    },
};

const DB_FILENAME: &str = "db.json";
const DB_TMP_FILENAME: &str = "db.json.tmp";
const DISCOVERED_FILENAME: &str = "discovered_permissions.json";
const DISCOVERED_TMP_FILENAME: &str = "discovered_permissions.json.tmp";

struct PendingAudit {
    actor: String,
    action: String,
    target: String,
    detail: String,
}

struct StorageState {
    db_path: PathBuf,
    tmp_path: PathBuf,
    discovered_path: PathBuf,
    discovered_tmp_path: PathBuf,
    max_audit_entries: usize,
    dirty: bool,
    db: PermsDatabase,
    pending_audit: Vec<PendingAudit>,
    own_permissions: BTreeSet<String>,
    discovered_permissions: BTreeSet<String>,
}

static STORAGE: Mutex<Option<StorageState>> = Mutex::new(None);

fn lock_storage() -> Result<MutexGuard<'static, Option<StorageState>>, AppError> {
    STORAGE
        .lock()
        .map_err(|_| AppError::Storage("Storage mutex poisoned".into()))
}

fn with_state<T, F>(f: F) -> Result<T, AppError>
where
    F: FnOnce(&mut StorageState) -> Result<T, AppError>,
{
    let mut guard = lock_storage()?;
    let state = guard
        .as_mut()
        .ok_or_else(|| AppError::State("Storage is not initialized".into()))?;
    f(state)
}

/// Initializes the JSON permission store inside `data_folder`, seeding defaults if absent.
pub fn init(data_folder: &str, config: &PluginConfig) -> Result<(), AppError> {
    let dir = PathBuf::from(data_folder);
    fs::create_dir_all(&dir).map_err(|err| {
        AppError::Storage(format!(
            "Failed to create plugin data directory '{}': {err}",
            dir.display()
        ))
    })?;

    let db_path = dir.join(DB_FILENAME);
    let tmp_path = dir.join(DB_TMP_FILENAME);
    let discovered_path = dir.join(DISCOVERED_FILENAME);
    let discovered_tmp_path = dir.join(DISCOVERED_TMP_FILENAME);

    let db = if db_path.exists() {
        let mut loaded = load_from_disk(&db_path)?;
        let now = now_unix_secs();
        let changed = backfill_legacy_expiries(&mut loaded, now) | prune_expired_in_db(&mut loaded, now);
        if changed {
            persist_json_atomic(&db_path, &tmp_path, &loaded)?;
        }
        loaded
    } else {
        let seeded = default_seed_db();
        persist_json_atomic(&db_path, &tmp_path, &seeded)?;
        info!("[Perms] Created initial permission database at {}", db_path.display());
        seeded
    };

    let own_permissions: BTreeSet<String> = PLUGIN_PERMISSIONS
        .iter()
        .map(|spec| spec.node.to_string())
        .collect();
    let discovered_permissions = load_discovered_permissions(&discovered_path);

    let mut guard = lock_storage()?;
    *guard = Some(StorageState {
        db_path,
        tmp_path,
        discovered_path,
        discovered_tmp_path,
        max_audit_entries: config.max_audit_entries,
        dirty: false,
        db,
        pending_audit: Vec::new(),
        own_permissions,
        discovered_permissions,
    });

    Ok(())
}

/// Returns whether there are unsaved Web UI edits pending in memory.
pub fn is_dirty() -> bool {
    lock_storage()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.dirty))
        .unwrap_or(false)
}

/// Commits staged audit logs, persists `db.json` to disk, and clears the dirty flag.
pub fn save() -> Result<DashboardStats, AppError> {
    with_state(|state| {
        let pending = std::mem::take(&mut state.pending_audit);
        for entry in pending {
            push_audit(
                state,
                &entry.actor,
                &entry.action,
                &entry.target,
                &entry.detail,
            );
        }
        persist_json_atomic(&state.db_path, &state.tmp_path, &state.db)?;
        state.dirty = false;
        Ok(compute_stats(&state.db))
    })
}

/// Reloads `db.json` and discovered runtime permissions from disk, discarding unsaved draft edits
/// and uncommitted audit entries.
pub fn reload() -> Result<DashboardStats, AppError> {
    with_state(|state| {
        if state.db_path.exists() {
            state.db = load_from_disk(&state.db_path)?;
            let now = now_unix_secs();
            let changed = backfill_legacy_expiries(&mut state.db, now)
                | prune_expired_in_db(&mut state.db, now);
            if changed {
                persist_json_atomic(&state.db_path, &state.tmp_path, &state.db)?;
            }
        }
        state.discovered_permissions = load_discovered_permissions(&state.discovered_path);
        state.pending_audit.clear();
        state.dirty = false;
        Ok(compute_stats(&state.db))
    })
}

/// Persists cleanly on shutdown only when there are no discarded Web UI drafts.
pub fn flush() -> Result<(), AppError> {
    with_state(|state| {
        if !state.dirty {
            persist_json_atomic(&state.db_path, &state.tmp_path, &state.db)?;
        }
        Ok(())
    })
}

/// Returns the active `db.json` path string for status reporting.
pub fn db_path_display() -> Result<String, AppError> {
    with_state(|state| Ok(state.db_path.display().to_string()))
}

/// Computes high-level summary statistics.
pub fn stats() -> Result<DashboardStats, AppError> {
    with_state(|state| {
        prune_expired_state(state, now_unix_secs())?;
        Ok(compute_stats(&state.db))
    })
}

/// Records a permission node registered by this plugin on startup.
pub fn record_registered_permission(node: &str) -> Result<(), AppError> {
    let clean = validate_permission_node(node)?;
    with_state(|state| {
        state.own_permissions.insert(clean);
        Ok(())
    })
}

/// Captures a permission node checked at runtime by the server or another plugin and persists it
/// to `discovered_permissions.json` without marking `db.json` dirty.
pub fn record_discovered_permission(raw_node: &str) -> Result<bool, AppError> {
    let Ok(clean) = validate_permission_node(raw_node) else {
        return Ok(false);
    };
    with_state(|state| {
        if state.own_permissions.contains(&clean) || state.discovered_permissions.contains(&clean) {
            return Ok(false);
        }
        state.discovered_permissions.insert(clean);
        persist_json_atomic(
            &state.discovered_path,
            &state.discovered_tmp_path,
            &state.discovered_permissions,
        )?;
        Ok(true)
    })
}

/// Returns a sorted deduplicated list of this plugin's own permissions, runtime-discovered
/// server/plugin permissions, and permissions already configured in `db.json`.
pub fn known_permissions() -> Result<Vec<String>, AppError> {
    with_state(|state| {
        prune_expired_state(state, now_unix_secs())?;
        let mut set: BTreeSet<String> = state.own_permissions.clone();
        set.extend(state.discovered_permissions.iter().cloned());
        for g in &state.db.groups {
            for p in &g.permissions {
                set.insert(p.node.clone());
            }
        }
        for u in &state.db.users {
            for p in &u.permissions {
                set.insert(p.node.clone());
            }
        }
        Ok(set.into_iter().collect())
    })
}

/// Lists all groups ordered by descending weight, then ascending name.
pub fn list_groups() -> Result<Vec<Group>, AppError> {
    with_state(|state| {
        prune_expired_state(state, now_unix_secs())?;
        let mut groups = state.db.groups.clone();
        groups.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.name.cmp(&b.name)));
        Ok(groups)
    })
}

/// Fetches a single group by identifier.
pub fn get_group(name: &str) -> Result<Group, AppError> {
    let clean = validate_group_name(name)?;
    with_state(|state| {
        prune_expired_state(state, now_unix_secs())?;
        state
            .db
            .groups
            .iter()
            .find(|g| g.name == clean)
            .cloned()
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean}' does not exist")))
    })
}

/// Creates a new group with validation and persists immediately.
pub fn create_group(name: &str, display_name: &str, weight: i32) -> Result<Group, AppError> {
    let clean_name = validate_group_name(name)?;
    let clean_display = if display_name.trim().is_empty() {
        clean_name.clone()
    } else {
        display_name.trim().chars().take(48).collect()
    };

    with_state(|state| {
        if state.db.groups.iter().any(|g| g.name == clean_name) {
            return Err(AppError::Conflict(format!(
                "Group '{clean_name}' already exists"
            )));
        }

        let group = Group {
            name: clean_name.clone(),
            display_name: clean_display,
            weight: weight.clamp(-10_000, 10_000),
            parents: Vec::new(),
            permissions: Vec::new(),
        };

        state.db.groups.push(group.clone());
        stage_audit(
            state,
            "WebUI",
            "GROUP_CREATE",
            &clean_name,
            &format!("Created group with weight {}", group.weight),
        );
        state.dirty = true;
        Ok(group)
    })
}

/// Deletes a group (protects `default`) and cleans references from parents and users.
pub fn delete_group(name: &str) -> Result<(), AppError> {
    let clean = validate_group_name(name)?;
    if clean == "default" {
        return Err(AppError::Validation(
            "Cannot delete the built-in 'default' group".into(),
        ));
    }

    with_state(|state| {
        let before = state.db.groups.len();
        state.db.groups.retain(|g| g.name != clean);
        if state.db.groups.len() == before {
            return Err(AppError::NotFound(format!("Group '{clean}' does not exist")));
        }

        for g in &mut state.db.groups {
            g.parents.retain(|p| p != &clean);
        }
        for u in &mut state.db.users {
            u.groups.retain(|g| g != &clean);
            if u.primary_group == clean {
                u.primary_group = u.groups.first().cloned().unwrap_or_default();
            }
        }

        stage_audit(
            state,
            "WebUI",
            "GROUP_DELETE",
            &clean,
            "Deleted group and cleaned references",
        );
        state.dirty = true;
        Ok(())
    })
}

/// Updates group metadata (display name and weight).
pub fn update_group_meta(
    name: &str,
    display_name: &str,
    weight: i32,
) -> Result<Group, AppError> {
    let clean = validate_group_name(name)?;
    with_state(|state| {
        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean}' does not exist")))?;

        if !display_name.trim().is_empty() {
            group.display_name = display_name.trim().chars().take(48).collect();
        }
        group.weight = weight.clamp(-10_000, 10_000);
        let updated = group.clone();

        stage_audit(
            state,
            "WebUI",
            "GROUP_META",
            &clean,
            &format!("Updated meta (weight={})", updated.weight),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Adds or updates one or more permission nodes (comma/whitespace-separated) on a group.
pub fn upsert_group_permissions(
    group_name: &str,
    raw_nodes: &str,
    value: bool,
    raw_context: &str,
    expiry: Option<String>,
) -> Result<(Group, Vec<String>), AppError> {
    let clean_group = validate_group_name(group_name)?;
    let clean_nodes = parse_permission_nodes_batch(raw_nodes)?;
    let clean_context = normalize_context(raw_context)?;
    let (clean_expiry, expires_at) = parse_expiry_spec(expiry.as_deref(), now_unix_secs())?;

    with_state(|state| {
        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean_group)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean_group}' does not exist")))?;

        upsert_permission_nodes(
            &mut group.permissions,
            &clean_nodes,
            value,
            &clean_context,
            &clean_expiry,
            expires_at,
        );
        let updated = group.clone();
        let joined = clean_nodes.join(", ");
        let detail = match &clean_expiry {
            Some(exp) => format!("{joined}={value} ({clean_context}, exp={exp})"),
            None => format!("{joined}={value} ({clean_context})"),
        };

        stage_audit(
            state,
            "WebUI",
            "GROUP_PERM_SET",
            &clean_group,
            &detail,
        );
        state.dirty = true;
        Ok((updated, clean_nodes))
    })
}

/// Adds or updates a single permission node on a group.
pub fn upsert_group_permission(
    group_name: &str,
    raw_node: &str,
    value: bool,
    raw_context: &str,
    expiry: Option<String>,
) -> Result<Group, AppError> {
    upsert_group_permissions(group_name, raw_node, value, raw_context, expiry).map(|(g, _)| g)
}

/// Toggles the boolean value of an existing permission node on a group.
pub fn toggle_group_permission(
    group_name: &str,
    raw_node: &str,
    raw_context: &str,
) -> Result<Group, AppError> {
    let clean_group = validate_group_name(group_name)?;
    let clean_node = validate_permission_node(raw_node)?;
    let clean_context = normalize_context(raw_context)?;

    with_state(|state| {
        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean_group)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean_group}' does not exist")))?;

        let perm = group
            .permissions
            .iter_mut()
            .find(|p| p.node == clean_node && p.context == clean_context)
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Permission '{clean_node}' ({clean_context}) not found on '{clean_group}'"
                ))
            })?;

        perm.value = !perm.value;
        let new_val = perm.value;
        let updated = group.clone();

        stage_audit(
            state,
            "WebUI",
            "GROUP_PERM_TOGGLE",
            &clean_group,
            &format!("{clean_node} -> {new_val}"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Removes a permission node from a group.
pub fn remove_group_permission(
    group_name: &str,
    raw_node: &str,
    raw_context: &str,
) -> Result<Group, AppError> {
    let clean_group = validate_group_name(group_name)?;
    let clean_node = validate_permission_node(raw_node)?;
    let clean_context = normalize_context(raw_context)?;

    with_state(|state| {
        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean_group)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean_group}' does not exist")))?;

        let before = group.permissions.len();
        group
            .permissions
            .retain(|p| !(p.node == clean_node && p.context == clean_context));
        if group.permissions.len() == before {
            return Err(AppError::NotFound(format!(
                "Permission '{clean_node}' ({clean_context}) not found"
            )));
        }
        let updated = group.clone();

        stage_audit(
            state,
            "WebUI",
            "GROUP_PERM_UNSET",
            &clean_group,
            &format!("Removed {clean_node} ({clean_context})"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Adds a parent group with cycle prevention.
pub fn add_group_parent(group_name: &str, parent_name: &str) -> Result<Group, AppError> {
    let clean_group = validate_group_name(group_name)?;
    let clean_parent = validate_group_name(parent_name)?;
    if clean_group == clean_parent {
        return Err(AppError::Validation("A group cannot inherit from itself".into()));
    }

    with_state(|state| {
        if !state.db.groups.iter().any(|g| g.name == clean_parent) {
            return Err(AppError::NotFound(format!(
                "Parent group '{clean_parent}' does not exist"
            )));
        }
        if !state.db.groups.iter().any(|g| g.name == clean_group) {
            return Err(AppError::NotFound(format!(
                "Group '{clean_group}' does not exist"
            )));
        }
        if would_create_cycle(&state.db.groups, &clean_group, &clean_parent) {
            return Err(AppError::Validation(format!(
                "Adding parent '{clean_parent}' to '{clean_group}' would create a cycle"
            )));
        }

        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean_group)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean_group}' does not exist")))?;

        if group.parents.contains(&clean_parent) {
            return Err(AppError::Conflict(format!(
                "'{clean_group}' already inherits from '{clean_parent}'"
            )));
        }
        group.parents.push(clean_parent.clone());
        let updated = group.clone();

        stage_audit(
            state,
            "WebUI",
            "GROUP_PARENT_ADD",
            &clean_group,
            &format!("Added parent '{clean_parent}'"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Removes all inherited parent groups from `group_name` (sets inheritance to `<none>`).
pub fn clear_group_parents(group_name: &str) -> Result<Group, AppError> {
    let clean_group = validate_group_name(group_name)?;
    with_state(|state| {
        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean_group)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean_group}' does not exist")))?;

        group.parents.clear();
        let updated = group.clone();

        stage_audit(
            state,
            "WebUI",
            "GROUP_PARENT_CLEAR",
            &clean_group,
            "Cleared inherited parents (<none>)",
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Removes a parent group from a group.
pub fn remove_group_parent(group_name: &str, parent_name: &str) -> Result<Group, AppError> {
    let clean_group = validate_group_name(group_name)?;
    let clean_parent = validate_group_name(parent_name)?;

    with_state(|state| {
        let group = state
            .db
            .groups
            .iter_mut()
            .find(|g| g.name == clean_group)
            .ok_or_else(|| AppError::NotFound(format!("Group '{clean_group}' does not exist")))?;

        let before = group.parents.len();
        group.parents.retain(|p| p != &clean_parent);
        if group.parents.len() == before {
            return Err(AppError::NotFound(format!(
                "'{clean_parent}' is not a parent of '{clean_group}'"
            )));
        }
        let updated = group.clone();

        stage_audit(
            state,
            "WebUI",
            "GROUP_PARENT_REMOVE",
            &clean_group,
            &format!("Removed parent '{clean_parent}'"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Lists all users sorted alphabetically by username.
pub fn list_users() -> Result<Vec<UserRecord>, AppError> {
    with_state(|state| {
        prune_expired_state(state, now_unix_secs())?;
        let mut users = state.db.users.clone();
        users.sort_by(|a, b| a.username.to_lowercase().cmp(&b.username.to_lowercase()));
        Ok(users)
    })
}

/// Fetches a single user record by username (case-insensitive).
pub fn get_user(username: &str) -> Result<UserRecord, AppError> {
    let clean = validate_username(username)?;
    with_state(|state| {
        prune_expired_state(state, now_unix_secs())?;
        state
            .db
            .users
            .iter()
            .find(|u| u.username.eq_ignore_ascii_case(&clean))
            .cloned()
            .ok_or_else(|| AppError::NotFound(format!("User '{clean}' not found")))
    })
}

/// Auto-registers a joining player if absent or syncs username if already present.
pub fn register_player(username: &str, uuid: &str) -> Result<(), AppError> {
    let clean_name = validate_username(username)?;
    with_state(|state| {
        if let Some(user) = state
            .db
            .users
            .iter_mut()
            .find(|u| u.uuid == uuid || u.username.eq_ignore_ascii_case(&clean_name))
        {
            if user.username == clean_name {
                return Ok(());
            }
            user.username = clean_name;
        } else {
            let groups = vec!["default".to_string()];
            let primary = if state.db.groups.iter().any(|g| g.name == "default") {
                "default".to_string()
            } else {
                state
                    .db
                    .groups
                    .first()
                    .map(|g| g.name.clone())
                    .unwrap_or_default()
            };

            state.db.users.push(UserRecord {
                username: clean_name.clone(),
                uuid: uuid.to_string(),
                primary_group: primary,
                groups,
                permissions: Vec::new(),
            });
            if state.dirty {
                stage_audit(
                    state,
                    "ServerEvent",
                    "USER_DISCOVERED",
                    &clean_name,
                    "Auto-registered joining player",
                );
            } else {
                push_audit(
                    state,
                    "ServerEvent",
                    "USER_DISCOVERED",
                    &clean_name,
                    "Auto-registered joining player",
                );
            }
        }
        if !state.dirty {
            persist_to_disk(&state.db_path, &state.tmp_path, &state.db)?;
        }
        Ok(())
    })
}

/// Creates a user manually from the web dashboard.
pub fn create_user(username: &str, primary_group: &str) -> Result<UserRecord, AppError> {
    let clean_name = validate_username(username)?;
    let raw_group = if primary_group.trim().is_empty() {
        "default"
    } else {
        primary_group.trim()
    };
    let clean_group = validate_group_name(raw_group)?;

    with_state(|state| {
        if !state.db.groups.iter().any(|g| g.name == clean_group) {
            return Err(AppError::NotFound(format!(
                "Group '{clean_group}' does not exist"
            )));
        }
        if state
            .db
            .users
            .iter()
            .any(|u| u.username.eq_ignore_ascii_case(&clean_name))
        {
            return Err(AppError::Conflict(format!(
                "User '{clean_name}' already exists"
            )));
        }

        let groups = if clean_group == "default" {
            vec!["default".to_string()]
        } else {
            vec![clean_group.clone(), "default".to_string()]
        };

        let user = UserRecord {
            username: clean_name.clone(),
            uuid: synthetic_uuid(&clean_name),
            primary_group: clean_group.clone(),
            groups,
            permissions: Vec::new(),
        };
        state.db.users.push(user.clone());
        stage_audit(
            state,
            "WebUI",
            "USER_CREATE",
            &clean_name,
            &format!("Created user with primary group '{clean_group}'"),
        );
        state.dirty = true;
        Ok(user)
    })
}

/// Deletes a user record from the database.
pub fn delete_user(username: &str) -> Result<String, AppError> {
    let clean = validate_username(username)?;
    with_state(|state| {
        let idx = state
            .db
            .users
            .iter()
            .position(|u| u.username.eq_ignore_ascii_case(&clean))
            .ok_or_else(|| AppError::NotFound(format!("User '{clean}' not found")))?;

        let removed = state.db.users.remove(idx);
        stage_audit(
            state,
            "WebUI",
            "USER_DELETE",
            &removed.username,
            "Deleted user record",
        );
        state.dirty = true;
        Ok(removed.username)
    })
}

/// Assigns a group to a user (optionally setting it as primary).
pub fn assign_user_group(
    username: &str,
    group_name: &str,
    make_primary: bool,
) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let clean_group = validate_group_name(group_name)?;

    with_state(|state| {
        if !state.db.groups.iter().any(|g| g.name == clean_group) {
            return Err(AppError::NotFound(format!(
                "Group '{clean_group}' does not exist"
            )));
        }
        let user = state
            .db
            .users
            .iter_mut()
            .find(|u| u.username.eq_ignore_ascii_case(&clean_user))
            .ok_or_else(|| AppError::NotFound(format!("User '{clean_user}' not found")))?;

        if make_primary || user.primary_group.is_empty() {
            user.groups.retain(|g| g != &clean_group);
            user.groups.insert(0, clean_group.clone());
            user.primary_group = clean_group.clone();
        } else if !user.groups.contains(&clean_group) {
            user.groups.push(clean_group.clone());
        }
        let updated = user.clone();

        stage_audit(
            state,
            "WebUI",
            "USER_GROUP_ADD",
            &updated.username,
            &format!("Assigned '{clean_group}' (primary={make_primary})"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Command-driven group assignment: creates the user record if absent and persists immediately.
pub fn assign_user_group_persistent(
    username: &str,
    group_name: &str,
    make_primary: bool,
    actor: &str,
) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let clean_group = validate_group_name(group_name)?;

    with_state(|state| {
        if !state.db.groups.iter().any(|g| g.name == clean_group) {
            return Err(AppError::NotFound(format!(
                "Group '{clean_group}' does not exist"
            )));
        }

        let user = if let Some(existing) = state
            .db
            .users
            .iter_mut()
            .find(|u| u.username.eq_ignore_ascii_case(&clean_user))
        {
            existing
        } else {
            state.db.users.push(UserRecord {
                username: clean_user.clone(),
                uuid: synthetic_uuid(&clean_user),
                primary_group: "default".to_string(),
                groups: vec!["default".to_string()],
                permissions: Vec::new(),
            });
            state.db.users.last_mut().expect("just pushed")
        };

        if make_primary || user.primary_group.is_empty() {
            user.groups.retain(|g| g != &clean_group);
            user.groups.insert(0, clean_group.clone());
            user.primary_group = clean_group.clone();
        } else if !user.groups.contains(&clean_group) {
            user.groups.push(clean_group.clone());
        }
        let updated = user.clone();

        push_audit(
            state,
            actor,
            "CMD_USER_GROUP_ADD",
            &updated.username,
            &format!("Assigned '{clean_group}' (primary={make_primary})"),
        );
        persist_to_disk(&state.db_path, &state.tmp_path, &state.db)?;
        state.dirty = false;
        Ok(updated)
    })
}

/// Reorders a user's assigned groups and promotes the first group in the new order to Primary.
pub fn reorder_user_groups(username: &str, raw_groups: &str) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let mut requested = Vec::new();
    for part in raw_groups.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let clean = validate_group_name(trimmed)?;
        if !requested.contains(&clean) {
            requested.push(clean);
        }
    }

    with_state(|state| {
        let user = state
            .db
            .users
            .iter_mut()
            .find(|u| u.username.eq_ignore_ascii_case(&clean_user))
            .ok_or_else(|| AppError::NotFound(format!("User '{clean_user}' not found")))?;

        let mut reordered = Vec::with_capacity(user.groups.len());
        for g in requested {
            if user.groups.contains(&g) && !reordered.contains(&g) {
                reordered.push(g);
            }
        }
        for existing in &user.groups {
            if !reordered.contains(existing) {
                reordered.push(existing.clone());
            }
        }

        user.groups = reordered;
        user.primary_group = user.groups.first().cloned().unwrap_or_default();
        let updated = user.clone();
        let primary_label = if updated.primary_group.is_empty() {
            "none"
        } else {
            &updated.primary_group
        };

        stage_audit(
            state,
            "WebUI",
            "USER_PRIMARY_SET",
            &updated.username,
            &format!("Set primary group to '{primary_label}'"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

fn remove_user_group_inner(
    state: &mut StorageState,
    clean_user: &str,
    clean_group: &str,
) -> Result<UserRecord, AppError> {
    let user = state
        .db
        .users
        .iter_mut()
        .find(|u| u.username.eq_ignore_ascii_case(clean_user))
        .ok_or_else(|| AppError::NotFound(format!("User '{clean_user}' not found")))?;

    let before = user.groups.len();
    user.groups.retain(|g| g != clean_group);
    if user.groups.len() == before {
        return Err(AppError::NotFound(format!(
            "User '{}' is not a member of '{clean_group}'",
            user.username
        )));
    }
    if user.primary_group == clean_group {
        user.primary_group = user.groups.first().cloned().unwrap_or_default();
    }
    Ok(user.clone())
}

/// Removes a group membership from a user (including `default`, allowing group-less or
/// custom-only setups).
pub fn remove_user_group(username: &str, group_name: &str) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let clean_group = validate_group_name(group_name)?;

    with_state(|state| {
        let updated = remove_user_group_inner(state, &clean_user, &clean_group)?;
        stage_audit(
            state,
            "WebUI",
            "USER_GROUP_REMOVE",
            &updated.username,
            &format!("Removed group '{clean_group}'"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Command-driven group removal that persists immediately.
pub fn remove_user_group_persistent(
    username: &str,
    group_name: &str,
    actor: &str,
) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let clean_group = validate_group_name(group_name)?;

    with_state(|state| {
        let updated = remove_user_group_inner(state, &clean_user, &clean_group)?;
        push_audit(
            state,
            actor,
            "CMD_USER_GROUP_DEL",
            &updated.username,
            &format!("Removed group '{clean_group}'"),
        );
        persist_to_disk(&state.db_path, &state.tmp_path, &state.db)?;
        state.dirty = false;
        Ok(updated)
    })
}

/// Upserts one or more direct permission nodes (comma/whitespace-separated) on a user.
pub fn upsert_user_permissions(
    username: &str,
    raw_nodes: &str,
    value: bool,
    raw_context: &str,
    expiry: Option<String>,
) -> Result<(UserRecord, Vec<String>), AppError> {
    let clean_user = validate_username(username)?;
    let clean_nodes = parse_permission_nodes_batch(raw_nodes)?;
    let clean_context = normalize_context(raw_context)?;
    let (clean_expiry, expires_at) = parse_expiry_spec(expiry.as_deref(), now_unix_secs())?;

    with_state(|state| {
        let user = state
            .db
            .users
            .iter_mut()
            .find(|u| u.username.eq_ignore_ascii_case(&clean_user))
            .ok_or_else(|| AppError::NotFound(format!("User '{clean_user}' not found")))?;

        upsert_permission_nodes(
            &mut user.permissions,
            &clean_nodes,
            value,
            &clean_context,
            &clean_expiry,
            expires_at,
        );
        let updated = user.clone();
        let joined = clean_nodes.join(", ");
        let detail = match &clean_expiry {
            Some(exp) => format!("{joined}={value} ({clean_context}, exp={exp})"),
            None => format!("{joined}={value} ({clean_context})"),
        };

        stage_audit(
            state,
            "WebUI",
            "USER_PERM_SET",
            &updated.username,
            &detail,
        );
        state.dirty = true;
        Ok((updated, clean_nodes))
    })
}

/// Upserts a single direct permission node on a user.
pub fn upsert_user_permission(
    username: &str,
    raw_node: &str,
    value: bool,
    raw_context: &str,
    expiry: Option<String>,
) -> Result<UserRecord, AppError> {
    upsert_user_permissions(username, raw_node, value, raw_context, expiry).map(|(u, _)| u)
}

/// Toggles the boolean value of an existing direct permission node on a user.
pub fn toggle_user_permission(
    username: &str,
    raw_node: &str,
    raw_context: &str,
) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let clean_node = validate_permission_node(raw_node)?;
    let clean_context = normalize_context(raw_context)?;

    with_state(|state| {
        let user = state
            .db
            .users
            .iter_mut()
            .find(|u| u.username.eq_ignore_ascii_case(&clean_user))
            .ok_or_else(|| AppError::NotFound(format!("User '{clean_user}' not found")))?;

        let perm = user
            .permissions
            .iter_mut()
            .find(|p| p.node == clean_node && p.context == clean_context)
            .ok_or_else(|| {
                AppError::NotFound(format!(
                    "Permission '{clean_node}' ({clean_context}) not found on '{}'",
                    user.username
                ))
            })?;

        perm.value = !perm.value;
        let new_val = perm.value;
        let updated = user.clone();

        stage_audit(
            state,
            "WebUI",
            "USER_PERM_TOGGLE",
            &updated.username,
            &format!("{clean_node} -> {new_val}"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Removes a direct permission node from a user.
pub fn remove_user_permission(
    username: &str,
    raw_node: &str,
    raw_context: &str,
) -> Result<UserRecord, AppError> {
    let clean_user = validate_username(username)?;
    let clean_node = validate_permission_node(raw_node)?;
    let clean_context = normalize_context(raw_context)?;

    with_state(|state| {
        let user = state
            .db
            .users
            .iter_mut()
            .find(|u| u.username.eq_ignore_ascii_case(&clean_user))
            .ok_or_else(|| AppError::NotFound(format!("User '{clean_user}' not found")))?;

        user.permissions
            .retain(|p| !(p.node == clean_node && p.context == clean_context));
        let updated = user.clone();

        stage_audit(
            state,
            "WebUI",
            "USER_PERM_UNSET",
            &updated.username,
            &format!("Removed {clean_node} ({clean_context})"),
        );
        state.dirty = true;
        Ok(updated)
    })
}

/// Resolves an effective permission for a player considering direct nodes, weighted groups,
/// parent inheritance, world context, expiry timestamps, and wildcard patterns (`*`, `prefix.*`, `prefix:*`).
/// Automatically prunes expired permission nodes before resolving.
pub fn resolve_permission(
    username: &str,
    uuid: Option<&str>,
    permission: &str,
    world_name: Option<&str>,
) -> Result<Option<(bool, String)>, AppError> {
    resolve_permission_at(username, uuid, permission, world_name, now_unix_secs())
}

/// Same as [`resolve_permission`], evaluated against an explicit UNIX timestamp `now_secs`.
pub fn resolve_permission_at(
    username: &str,
    uuid: Option<&str>,
    permission: &str,
    world_name: Option<&str>,
    now_secs: u64,
) -> Result<Option<(bool, String)>, AppError> {
    with_state(|state| {
        prune_expired_state(state, now_secs)?;

        let user = state.db.users.iter().find(|u| {
            uuid.is_some_and(|id| !id.is_empty() && u.uuid == id)
                || u.username.eq_ignore_ascii_case(username)
        });

        // 1. Direct user permissions take precedence over groups.
        if let Some(u) = user
            && let Some((val, node, ctx)) =
                match_best_permission(&u.permissions, permission, world_name, now_secs)
        {
            return Ok(Some((val, format!("user:{} ({node} @ {ctx})", u.username))));
        }

        // 2. Collect user's groups (or `default` only for untracked players) + inherited parents.
        let seed_groups: Vec<String> = match user {
            Some(u) => u.groups.clone(),
            None => vec!["default".to_string()],
        };
        let mut collected = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = seed_groups;

        while let Some(gname) = stack.pop() {
            if !seen.insert(gname.clone()) {
                continue;
            }
            if let Some(group) = state.db.groups.iter().find(|g| g.name == gname) {
                collected.push(group);
                for parent in &group.parents {
                    stack.push(parent.clone());
                }
            }
        }

        // Higher weight wins; tie-breaker by name for determinism.
        collected.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.name.cmp(&b.name)));

        for group in collected {
            if let Some((val, node, ctx)) =
                match_best_permission(&group.permissions, permission, world_name, now_secs)
            {
                return Ok(Some((
                    val,
                    format!("group:{} [w={}] ({node} @ {ctx})", group.name, group.weight),
                )));
            }
        }

        Ok(None)
    })
}

fn match_best_permission(
    nodes: &[PermissionNode],
    target: &str,
    world_name: Option<&str>,
    now_secs: u64,
) -> Option<(bool, String, String)> {
    // Rank: (specificity_tier, prefix_len, context_specificity, deny_priority) -> higher wins.
    let mut best: Option<((u8, u16, u8, u8), bool, String, String)> = None;

    for p in nodes {
        if is_expired(p, now_secs) {
            continue;
        }
        let Some(ctx_rank) = context_match_rank(&p.context, world_name) else {
            continue;
        };
        let Some((node_tier, prefix_len)) = node_match_rank(&p.node, target) else {
            continue;
        };
        let deny_rank = if p.value { 0 } else { 1 };
        let rank = (node_tier, prefix_len, ctx_rank, deny_rank);

        let replace = match &best {
            Some((best_rank, _, _, _)) => rank > *best_rank,
            None => true,
        };
        if replace {
            best = Some((rank, p.value, p.node.clone(), p.context.clone()));
        }
    }

    best.map(|(_, val, node, ctx)| (val, node, ctx))
}

fn context_match_rank(node_ctx: &str, world_name: Option<&str>) -> Option<u8> {
    if node_ctx == "global" {
        return Some(1);
    }
    if let Some(world_val) = node_ctx.strip_prefix("world=")
        && let Some(actual_world) = world_name
    {
        let normalized_actual = actual_world
            .rsplit_once(':')
            .map(|(_, short)| short)
            .unwrap_or(actual_world);
        if world_val.eq_ignore_ascii_case(actual_world)
            || world_val.eq_ignore_ascii_case(normalized_actual)
        {
            return Some(2);
        }
    }
    None
}

fn node_match_rank(pattern: &str, target: &str) -> Option<(u8, u16)> {
    if pattern == target {
        return Some((3, u16::try_from(target.len()).unwrap_or(u16::MAX)));
    }
    if let Some(prefix) = pattern.strip_suffix(".*") {
        let with_dot = format!("{prefix}.");
        if target.starts_with(&with_dot) || target == prefix {
            return Some((2, u16::try_from(prefix.len()).unwrap_or(u16::MAX)));
        }
    }
    if let Some(prefix) = pattern.strip_suffix(":*") {
        let with_colon = format!("{prefix}:");
        if target.starts_with(&with_colon) || target == prefix {
            return Some((2, u16::try_from(prefix.len()).unwrap_or(u16::MAX)));
        }
    }
    if pattern == "*" {
        return Some((1, 0));
    }
    None
}

/// Returns recent audit log entries (newest first).
pub fn list_audit_logs() -> Result<Vec<AuditEntry>, AppError> {
    with_state(|state| {
        let mut logs = state.db.audit_logs.clone();
        logs.reverse();
        Ok(logs)
    })
}

fn stage_audit(state: &mut StorageState, actor: &str, action: &str, target: &str, detail: &str) {
    state.pending_audit.push(PendingAudit {
        actor: actor.to_string(),
        action: action.to_string(),
        target: target.to_string(),
        detail: detail.to_string(),
    });
}

fn push_audit(state: &mut StorageState, actor: &str, action: &str, target: &str, detail: &str) {
    let id = state.db.next_audit_id;
    state.db.next_audit_id += 1;
    state.db.audit_logs.push(AuditEntry {
        id,
        actor: actor.to_string(),
        action: action.to_string(),
        target: target.to_string(),
        detail: detail.to_string(),
    });
    if state.db.audit_logs.len() > state.max_audit_entries {
        let excess = state.db.audit_logs.len() - state.max_audit_entries;
        state.db.audit_logs.drain(0..excess);
    }
}

fn is_expired(p: &PermissionNode, now_secs: u64) -> bool {
    p.expires_at.is_some_and(|ts| ts <= now_secs)
}

fn backfill_legacy_expiries(db: &mut PermsDatabase, now_secs: u64) -> bool {
    let mut changed = false;
    for group in &mut db.groups {
        for p in &mut group.permissions {
            changed |= backfill_node_expiry(p, now_secs);
        }
    }
    for user in &mut db.users {
        for p in &mut user.permissions {
            changed |= backfill_node_expiry(p, now_secs);
        }
    }
    changed
}

fn backfill_node_expiry(p: &mut PermissionNode, now_secs: u64) -> bool {
    if p.expires_at.is_some() || p.expiry.is_none() {
        return false;
    }
    match parse_expiry_spec(p.expiry.as_deref(), now_secs) {
        Ok((label, expires_at)) => {
            p.expiry = label;
            p.expires_at = expires_at;
        }
        Err(_) => {
            p.expiry = None;
            p.expires_at = None;
        }
    }
    true
}

fn prune_expired_in_db(db: &mut PermsDatabase, now_secs: u64) -> bool {
    let mut changed = false;
    for group in &mut db.groups {
        let before = group.permissions.len();
        group.permissions.retain(|p| !is_expired(p, now_secs));
        if group.permissions.len() != before {
            changed = true;
        }
    }
    for user in &mut db.users {
        let before = user.permissions.len();
        user.permissions.retain(|p| !is_expired(p, now_secs));
        if user.permissions.len() != before {
            changed = true;
        }
    }
    changed
}

fn prune_expired_state(state: &mut StorageState, now_secs: u64) -> Result<(), AppError> {
    if prune_expired_in_db(&mut state.db, now_secs) && !state.dirty {
        persist_to_disk(&state.db_path, &state.tmp_path, &state.db)?;
    }
    Ok(())
}

fn parse_permission_nodes_batch(raw_nodes: &str) -> Result<Vec<String>, AppError> {
    let mut nodes = Vec::new();
    for part in raw_nodes.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let clean = validate_permission_node(trimmed)?;
        if !nodes.contains(&clean) {
            nodes.push(clean);
        }
    }
    if nodes.is_empty() {
        return Err(AppError::Validation(
            "Enter or select at least one permission node".into(),
        ));
    }
    Ok(nodes)
}

fn upsert_permission_nodes(
    target: &mut Vec<PermissionNode>,
    clean_nodes: &[String],
    value: bool,
    clean_context: &str,
    clean_expiry: &Option<String>,
    expires_at: Option<u64>,
) {
    for clean_node in clean_nodes {
        if let Some(existing) = target
            .iter_mut()
            .find(|p| p.node == *clean_node && p.context == clean_context)
        {
            existing.value = value;
            existing.expiry = clean_expiry.clone();
            existing.expires_at = expires_at;
        } else {
            target.push(PermissionNode {
                node: clean_node.clone(),
                value,
                context: clean_context.to_string(),
                expiry: clean_expiry.clone(),
                expires_at,
            });
        }
    }
}

fn compute_stats(db: &PermsDatabase) -> DashboardStats {
    let group_nodes: usize = db.groups.iter().map(|g| g.permissions.len()).sum();
    let user_nodes: usize = db.users.iter().map(|u| u.permissions.len()).sum();
    DashboardStats {
        group_count: db.groups.len(),
        user_count: db.users.len(),
        total_nodes: group_nodes + user_nodes,
        audit_count: db.audit_logs.len(),
    }
}

fn would_create_cycle(groups: &[Group], target_child: &str, candidate_parent: &str) -> bool {
    let mut visited = HashSet::new();
    let mut stack = vec![candidate_parent.to_string()];
    while let Some(curr) = stack.pop() {
        if curr == target_child {
            return true;
        }
        if !visited.insert(curr.clone()) {
            continue;
        }
        if let Some(group) = groups.iter().find(|g| g.name == curr) {
            for p in &group.parents {
                stack.push(p.clone());
            }
        }
    }
    false
}

fn synthetic_uuid(username: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in username.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        (hash >> 32) as u32,
        (hash >> 16) as u16,
        (hash & 0x0fff) as u16,
        ((hash >> 4) & 0x0fff) as u16,
        hash & 0xffff_ffff_ffff
    )
}

fn load_from_disk(path: &Path) -> Result<PermsDatabase, AppError> {
    let raw = fs::read_to_string(path).map_err(|err| {
        AppError::Storage(format!("Failed to read '{}': {err}", path.display()))
    })?;
    serde_json::from_str(&raw).map_err(|err| {
        warn!("[Perms] Corrupt JSON in {}: {err}", path.display());
        AppError::Storage(format!("Invalid JSON in '{}': {err}", path.display()))
    })
}

fn persist_to_disk(path: &Path, tmp_path: &Path, db: &PermsDatabase) -> Result<(), AppError> {
    persist_json_atomic(path, tmp_path, db)
}

fn persist_json_atomic<T: Serialize>(
    path: &Path,
    tmp_path: &Path,
    value: &T,
) -> Result<(), AppError> {
    let payload = serde_json::to_string_pretty(value)
        .map_err(|err| AppError::Storage(format!("Failed to serialize JSON: {err}")))?;

    let mut file = fs::File::create(tmp_path).map_err(|err| {
        AppError::Storage(format!("Failed to create '{}': {err}", tmp_path.display()))
    })?;
    file.write_all(payload.as_bytes()).map_err(|err| {
        AppError::Storage(format!("Failed to write '{}': {err}", tmp_path.display()))
    })?;
    file.sync_all().map_err(|err| {
        AppError::Storage(format!("Failed to sync '{}': {err}", tmp_path.display()))
    })?;
    drop(file);

    fs::rename(tmp_path, path).map_err(|err| {
        AppError::Storage(format!(
            "Failed to replace '{}' from '{}': {err}",
            path.display(),
            tmp_path.display()
        ))
    })
}

fn load_discovered_permissions(path: &Path) -> BTreeSet<String> {
    if !path.exists() {
        return BTreeSet::new();
    }
    match fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<BTreeSet<String>>(&raw).ok())
    {
        Some(list) => list
            .into_iter()
            .filter_map(|node| validate_permission_node(&node).ok())
            .collect(),
        None => {
            warn!("[Perms] Ignoring unreadable or corrupt {}", path.display());
            BTreeSet::new()
        }
    }
}

fn default_seed_db() -> PermsDatabase {
    PermsDatabase {
        schema_version: 1,
        next_audit_id: 1,
        groups: vec![Group {
            name: "default".into(),
            display_name: "Default".into(),
            weight: 0,
            parents: Vec::new(),
            permissions: Vec::new(),
        }],
        users: Vec::new(),
        audit_logs: Vec::new(),
    }
}
