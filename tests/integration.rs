use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use pumpkin_perms::{
    core::config::PluginConfig,
    services::{storage, website::WebsiteSnapshot},
    web::router::{self, HttpRequest},
};

static TEST_STORAGE_LOCK: Mutex<()> = Mutex::new(());
static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

/// Serializes access to global `storage` state across parallel test threads and cleans up its temp directory on drop.
struct IsolatedTestEnv {
    dir: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

impl IsolatedTestEnv {
    fn new(name: &str) -> Self {
        let guard = TEST_STORAGE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("pumpkin_perms_test_{name}_{pid}_{nanos}_{seq}"));
        fs::create_dir_all(&dir).expect("create isolated temp dir");
        storage::init(dir.to_str().unwrap(), &PluginConfig::default()).expect("storage init");
        Self { dir, _guard: guard }
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for IsolatedTestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn sample_snapshot() -> WebsiteSnapshot {
    WebsiteSnapshot {
        running: true,
        url: Some("http://127.0.0.1:8080".into()),
        active_connections: 1,
        requests_served: 0,
    }
}

#[test]
fn config_from_sources_respects_toml_and_env_precedence() {
    let global_toml = "[other]\ndefault_port = 1111\n[perms]\nbind_ip = \"127.0.0.1\"\ndefault_port = 8081\nmax_audit_entries = 25\n";
    let data_toml = "[perms]\ndefault_port = 9091\nmax_connections = 64\n";
    let env_vars = [
        ("PERMS_PORT", "9095"),
        ("PERMS_MAX_AUDIT_ENTRIES", "50"),
        ("PERMS_BIND_IP", "not-an-ip"),
    ];

    let cfg = PluginConfig::from_sources(Some(global_toml), Some(data_toml), &env_vars);
    assert_eq!(cfg.bind_ip, [127, 0, 0, 1]);
    assert_eq!(cfg.default_port, 9095);
    assert_eq!(cfg.max_connections, 64);
    assert_eq!(cfg.max_audit_entries, 50);
}

#[test]
fn fresh_db_home_and_default_group_protection() {
    let _env = IsolatedTestEnv::new("fresh_db");
    let snap = sample_snapshot();

    let health = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/health".into(),
            query: String::new(),
            is_htmx: false,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(health.status, 200);
    assert!(health.body.contains(&format!(r#""version":"{}""#, env!("CARGO_PKG_VERSION"))));
    assert!(health.body.contains(&format!(r#""api":"{}""#, env!("PUMPKIN_API_FULL_VERSION"))));
    assert!(health.body.contains(r#""groups":1"#));
    assert!(health.body.contains(r#""users":0"#));
    assert!(health.body.contains(r#""nodes":0"#));

    let home = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/".into(),
            query: String::new(),
            is_htmx: false,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(home.status, 200);
    assert!(home.body.contains("Pumpkin Perms"));
    assert!(home.body.contains("@default"));
    assert!(home.body.contains("theme-controller"));
    assert!(home.body.contains(r#"id="save-changes-btn""#));
    assert!(home.body.contains(r#"id="discard-changes-btn""#));
    assert!(home.body.contains(r#"id="sidebar-toggle-btn""#));
    assert!(home.body.contains("pumpkin_sidebar_collapsed"));
    assert!(home.body.contains(r#"toast-top"#));
    assert!(home.body.contains(r#"data-dirty="false""#));
    assert!(home.body.contains("beforeunload"));
    assert!(!home.body.contains(r#"<span class="status "#));
    assert!(!home.body.contains('·'));
    assert!(home.body.contains("grid-column-start: 1 !important"));
    assert!(home.body.contains("ppSortPermTable"));

    let delete_default = router::handle(
        &HttpRequest {
            method: "DELETE".into(),
            path: "/groups/default".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert!(delete_default.body.contains("Cannot delete"));

    let default_settings = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/partials/groups/default/settings".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert!(default_settings.body.contains("Protected Group"));
    assert!(!default_settings.body.contains("Inheritance (Parents)"));
}

#[test]
fn group_crud_metadata_xss_save_reset_and_deferred_audit() {
    let _env = IsolatedTestEnv::new("group_crud");
    let snap = sample_snapshot();

    let create_group = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/groups".into(),
            query: String::new(),
            is_htmx: true,
            body: b"name=test&display_name=%3Cscript%3ETest&weight=15".to_vec(),
        },
        &snap,
    );
    assert_eq!(create_group.status, 200);
    assert!(!create_group.body.contains("<script>"));
    assert!(!create_group.body.contains("Chat Prefix"));
    assert!(create_group.body.contains("Group Settings"));
    assert!(create_group.body.contains("sticky bottom-0"));
    assert!(create_group.body.contains("perm-node-suggestions"));
    assert!(create_group.body.contains("perms:command.add"));
    assert!(!create_group.body.contains("minecraft:command.gamemode"));
    assert!(create_group.body.contains(r#"id="create-user-primary-group""#));
    assert!(create_group.body.contains(r#"<option value="test">test</option>"#));
    assert!(create_group.body.contains(r#"data-dirty="true""#));

    let save_resp = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/save".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(save_resp.status, 200);
    assert!(save_resp.body.contains(r#"data-dirty="false""#));
    assert!(save_resp.body.contains("hidden"));
    assert!(!storage::is_dirty());

    let settings = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/partials/groups/test/settings".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(settings.status, 200);
    assert!(settings.body.contains("Test Settings"));
    assert!(!settings.body.contains("Group Settings"));
    assert!(settings.body.contains("Group Metadata"));
    assert!(!settings.body.contains(r#"name="prefix""#));
    assert!(!settings.body.contains(r#"name="suffix""#));
    assert!(settings.body.contains("Inheritance (Parents)"));
    assert!(!settings.body.contains("&lt;none&gt;"));
    assert!(settings.body.contains("Delete Group"));

    let meta_update = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/groups/test/meta".into(),
            query: String::new(),
            is_htmx: true,
            body: b"display_name=Moderator&weight=25".to_vec(),
        },
        &snap,
    );
    assert_eq!(meta_update.status, 200);
    assert!(meta_update.body.contains("Moderator"));
    assert!(meta_update.body.contains("Weight: <strong>25</strong>"));

    let add_batch = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/groups/test/permissions".into(),
            query: String::new(),
            is_htmx: true,
            body: b"node=perms:command.add,perms:command.del&expiry=1d&context=global&value=true"
                .to_vec(),
        },
        &snap,
    );
    assert!(add_batch.body.contains("perms:command.add"));
    assert!(add_batch.body.contains("perms:command.del"));
    assert!(storage::is_dirty());
    assert_eq!(storage::list_audit_logs().unwrap().len(), 1);

    let discard_resp = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/discard".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(discard_resp.status, 200);
    assert!(!storage::is_dirty());
    assert!(discard_resp.body.contains(r#"data-dirty="false""#));
    assert!(!discard_resp.body.contains("<kbd class=\"kbd kbd-sm\">perms:command.del</kbd>"));
    assert!(storage::get_group("test").unwrap().permissions.is_empty());
    assert_eq!(storage::get_group("test").unwrap().weight, 15);
    assert_eq!(storage::list_audit_logs().unwrap().len(), 1);

    // Deleting 'test' falls back to 'default' and saving commits staged audit log
    let delete_test = router::handle(
        &HttpRequest {
            method: "DELETE".into(),
            path: "/groups/test".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert!(delete_test.body.contains("@default"));

    let final_save = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/save".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(final_save.status, 200);
    assert!(storage::list_audit_logs().unwrap().len() >= 2);
}

#[test]
fn validation_errors_and_not_found_preserve_editor_state() {
    let _env = IsolatedTestEnv::new("validation_errors");
    let snap = sample_snapshot();

    let add_group_perm = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/groups/default/permissions".into(),
            query: String::new(),
            is_htmx: true,
            body: b"node=minecraft.aboba&expiry=7d&context=world%3Dnether&value=true".to_vec(),
        },
        &snap,
    );
    assert!(add_group_perm.body.contains("minecraft.aboba"));
    assert!(add_group_perm.body.contains("Duration: 7d"));
    assert!(add_group_perm.body.contains("world=nether"));
    assert!(add_group_perm.body.contains(r#"data-sort-expiry=""#));
    assert!(add_group_perm.body.contains(r#"data-sort-node="minecraft.aboba""#));
    assert!(add_group_perm.body.contains(r#"data-orig-index="0""#));

    for bad_body in [
        b"node=minecraft.test&expiry=invalid&context=global&value=true".as_slice(),
        b"node=minecraft.test&expiry=0s&context=global&value=true".as_slice(),
    ] {
        let resp = router::handle(
            &HttpRequest {
                method: "POST".into(),
                path: "/groups/default/permissions".into(),
                query: String::new(),
                is_htmx: true,
                body: bad_body.to_vec(),
            },
            &snap,
        );
        assert_eq!(resp.status, 200);
        assert!(resp.reswap_none);
        assert!(resp.body.contains("Invalid expiry duration"));
    }

    let bad_ctx = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/groups/default/permissions".into(),
            query: String::new(),
            is_htmx: true,
            body: b"node=minecraft.test&expiry=&context=server%3Dlobby&value=true".to_vec(),
        },
        &snap,
    );
    assert_eq!(bad_ctx.status, 200);
    assert!(bad_ctx.reswap_none);
    assert!(bad_ctx.body.contains("Unsupported context"));

    let missing_route = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/unknown/route".into(),
            query: String::new(),
            is_htmx: false,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(missing_route.status, 404);
}

#[test]
fn user_lifecycle_drag_primary_and_empty_modal_cleanup() {
    let _env = IsolatedTestEnv::new("user_lifecycle");
    let snap = sample_snapshot();
    storage::create_group("test", "Test", 15).expect("create test group");

    let create_user = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/users".into(),
            query: String::new(),
            is_htmx: true,
            body: b"username=Steve&primary_group=test".to_vec(),
        },
        &snap,
    );
    assert_eq!(create_user.status, 200);
    assert!(create_user.body.contains("User Settings"));
    assert!(create_user.body.contains(r#"<h2 class="card-title text-lg">Nodes</h2>"#));
    assert!(!create_user.body.contains("Direct User Permissions"));
    assert!(!create_user.body.contains("Permission Nodes"));
    assert!(create_user.body.contains("Primary group: <strong>test</strong>"));
    assert!(create_user.body.contains("badge badge-outline badge-sm font-mono font-normal"));
    assert!(create_user.body.contains("ppSortPermTable('expiry')"));
    assert!(!create_user.body.contains(">Offline<"));
    assert!(!create_user.body.contains(">Online<"));
    assert!(!create_user.body.contains("bg-success"));
    assert!(!create_user.body.contains(r#"<span class="status "#));
    assert!(create_user.body.contains("perm-node-chips"));
    assert!(create_user.body.contains("sticky bottom-0"));
    assert!(create_user.body.contains("perm-node-suggestions"));

    let groups_oob = create_user
        .body
        .split(r#"id="groups-list""#)
        .nth(1)
        .unwrap_or("");
    let groups_oob_end = groups_oob.find("</div>").unwrap_or(groups_oob.len());
    assert!(!groups_oob[..groups_oob_end].contains("menu-active"));

    storage::register_player("JoinedPlayer", "00000000-0000-0000-0000-000000000042")
        .expect("register joining player");
    assert!(storage::get_user("JoinedPlayer").is_ok());

    let user_settings = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/partials/users/Steve/settings".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(user_settings.status, 200);
    assert!(user_settings.body.contains("Steve Settings"));
    assert!(!user_settings.body.contains("User Settings"));
    assert!(!user_settings.body.contains("Quick add:"));
    assert!(user_settings.body.contains("Group Memberships"));
    assert!(user_settings.body.contains("Delete User"));
    assert!(user_settings.body.contains("test (Primary)"));
    assert!(user_settings.body.contains("badge-soft badge-success"));
    assert!(user_settings.body.contains("badge-soft badge-neutral"));
    let test_pos = user_settings.body.find("test (Primary)").unwrap();
    let default_pos = user_settings.body.find("<span>default</span>").unwrap();
    assert!(test_pos < default_pos);
    assert!(user_settings.body.contains("ppGroupDragStart"));
    assert!(!user_settings.body.contains("Set as primary"));
    assert!(!user_settings.body.contains("All available groups are already assigned."));
    assert!(!user_settings.body.contains("No groups available to assign."));
    assert!(!user_settings.body.contains("&lt;none&gt;"));

    let reorder_resp = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/users/Steve/groups/reorder".into(),
            query: String::new(),
            is_htmx: true,
            body: b"groups=default,test".to_vec(),
        },
        &snap,
    );
    assert_eq!(reorder_resp.status, 200);
    assert!(reorder_resp.body.contains("Primary group: <strong>default</strong>"));
    assert!(reorder_resp.body.contains("default (Primary)"));
    assert_eq!(storage::get_user("Steve").unwrap().primary_group, "default");

    storage::upsert_group_permission("default", "vessentials:command.fly", false, "global", None)
        .expect("deny fly in default");
    let remove_default_user_group = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/users/Steve/groups/delete".into(),
            query: String::new(),
            is_htmx: true,
            body: b"group=default".to_vec(),
        },
        &snap,
    );
    assert!(remove_default_user_group.body.contains("Removed"));
    assert!(
        storage::resolve_permission("Steve", None, "vessentials:command.fly", None)
            .expect("resolve")
            .is_none()
    );

    let single_group_settings = router::handle(
        &HttpRequest {
            method: "GET".into(),
            path: "/partials/users/Steve/settings".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert_eq!(single_group_settings.status, 200);
    assert!(!single_group_settings.body.contains("Drag a group badge"));
    assert!(!single_group_settings.body.contains("ppGroupDragStart"));
    assert!(single_group_settings.body.contains("+ Add"));

    let add_user_perm = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/users/Steve/permissions".into(),
            query: String::new(),
            is_htmx: true,
            body: b"node=custom.user.fly&expiry=3d&context=global&value=true".to_vec(),
        },
        &snap,
    );
    assert!(add_user_perm.body.contains("custom.user.fly"));
    assert!(add_user_perm.body.contains("3d"));

    let toggle_user_perm = router::handle(
        &HttpRequest {
            method: "POST".into(),
            path: "/users/Steve/permissions/toggle".into(),
            query: String::new(),
            is_htmx: true,
            body: b"node=custom.user.fly&context=global".to_vec(),
        },
        &snap,
    );
    assert!(toggle_user_perm.body.contains("badge-error"));

    let delete_user = router::handle(
        &HttpRequest {
            method: "DELETE".into(),
            path: "/users/Steve".into(),
            query: String::new(),
            is_htmx: true,
            body: Vec::new(),
        },
        &snap,
    );
    assert!(delete_user.body.contains("Deleted user"));
}

#[test]
fn permission_resolution_cycles_backfill_and_expiry_pruning() {
    let env = IsolatedTestEnv::new("resolve");

    storage::create_group("vip", "VIP", 20).expect("create vip");
    storage::add_group_parent("vip", "default").expect("parent default");
    assert!(storage::add_group_parent("default", "vip").is_err());
    assert!(storage::add_group_parent("vip", "vip").is_err());

    storage::upsert_group_permission("default", "vessentials:command.home", true, "global", None)
        .expect("default home");
    storage::upsert_group_permission("vip", "vessentials:command.*", true, "global", None)
        .expect("vip wildcard");
    storage::upsert_group_permission(
        "vip",
        "vessentials:command.fly",
        false,
        "world=the_nether",
        None,
    )
    .expect("deny fly in nether");

    let user = storage::assign_user_group_persistent("Alex", "vip", true, "Console")
        .expect("assign vip primary");
    assert_eq!(user.primary_group, "vip");
    assert!(user.groups.contains(&"default".to_string()));
    assert!(!storage::is_dirty());

    let fly_overworld = storage::resolve_permission(
        "Alex",
        None,
        "vessentials:command.fly",
        Some("minecraft:overworld"),
    )
    .expect("resolve")
    .expect("matched");
    assert!(fly_overworld.0);

    let fly_nether = storage::resolve_permission(
        "Alex",
        None,
        "vessentials:command.fly",
        Some("minecraft:the_nether"),
    )
    .expect("resolve")
    .expect("matched");
    assert!(!fly_nether.0);

    storage::upsert_user_permission("Alex", "vessentials:command.fly", true, "world=the_nether", None)
        .expect("direct override");
    let fly_nether_override = storage::resolve_permission(
        "Alex",
        None,
        "vessentials:command.fly",
        Some("minecraft:the_nether"),
    )
    .expect("resolve")
    .expect("matched");
    assert!(fly_nether_override.0);

    let removed = storage::remove_user_group_persistent("Alex", "vip", "Console").expect("del vip");
    assert_eq!(removed.primary_group, "default");

    assert!(!storage::is_dirty());
    assert!(
        storage::record_discovered_permission("vessentials:command.fly").expect("discover fly")
    );
    assert!(
        storage::record_discovered_permission("minecraft:command.op").expect("discover op")
    );
    assert!(
        !storage::record_discovered_permission("vessentials:command.fly").expect("dedup fly")
    );
    assert!(!storage::is_dirty());
    storage::reload().expect("reload db & discovered");
    let known = storage::known_permissions().expect("known_permissions");
    assert!(known.contains(&"perms:*".to_string()));
    assert!(known.contains(&"perms:admin".to_string()));
    assert!(known.contains(&"perms:use".to_string()));
    assert!(known.contains(&"perms:group.*".to_string()));
    assert!(known.contains(&"perms:command.add".to_string()));
    assert!(known.contains(&"perms:web.start".to_string()));
    assert!(known.contains(&"vessentials:command.fly".to_string()));
    assert!(known.contains(&"minecraft:command.op".to_string()));

    storage::upsert_group_permission("default", "perms:*", false, "global", None)
        .expect("deny perms:*");
    storage::upsert_group_permission("default", "perms:command.*", true, "global", None)
        .expect("allow perms:command.*");
    let cmd_add = storage::resolve_permission("Alex", None, "perms:command.add", None)
        .expect("resolve perms:command.add")
        .expect("matched perms:command.*");
    assert!(cmd_add.0);
    let web_start = storage::resolve_permission("Alex", None, "perms:web.start", None)
        .expect("resolve perms:web.start")
        .expect("matched perms:*");
    assert!(!web_start.0);

    // Real Expiry timestamp + automatic exclusion & pruning once expired
    let temp_user = storage::upsert_user_permission(
        "Alex",
        "temp.vip.kit",
        true,
        "world=overworld",
        Some("10s".into()),
    )
    .expect("grant temporary permission");
    let temp_node = temp_user
        .permissions
        .iter()
        .find(|p| p.node == "temp.vip.kit")
        .expect("temp node saved");
    let exp_ts = temp_node.expires_at.expect("expires_at populated");
    assert!(
        storage::resolve_permission_at(
            "Alex",
            None,
            "temp.vip.kit",
            Some("minecraft:overworld"),
            exp_ts - 1
        )
        .expect("resolve before expiry")
        .is_some_and(|(allowed, _)| allowed)
    );
    assert!(
        storage::resolve_permission_at(
            "Alex",
            None,
            "temp.vip.kit",
            Some("minecraft:overworld"),
            exp_ts + 1
        )
        .expect("resolve after expiry")
        .is_none()
    );
    assert!(
        !storage::get_user("Alex")
            .expect("reload Alex")
            .permissions
            .iter()
            .any(|p| p.node == "temp.vip.kit")
    );

    // Backfill legacy db.json node that had `expiry: "1h"` without `expires_at`
    storage::save().expect("save clean db");
    let db_path = env.path().join("db.json");
    let raw_db = fs::read_to_string(&db_path).expect("read db.json");
    let patched = raw_db.replacen(
        "\"node\": \"perms:*\",\n          \"value\": false,\n          \"context\": \"global\",\n          \"expiry\": null",
        "\"node\": \"perms:*\",\n          \"value\": false,\n          \"context\": \"global\",\n          \"expiry\": \"1h\"",
        1,
    );
    assert_ne!(raw_db, patched);
    fs::write(&db_path, patched).expect("write legacy db.json");
    storage::reload().expect("reload legacy db.json");
    let reloaded_default = storage::get_group("default").expect("get default");
    let backfilled = reloaded_default
        .permissions
        .iter()
        .find(|p| p.node == "perms:*")
        .expect("perms:* node");
    assert!(backfilled.expires_at.is_some());
}
