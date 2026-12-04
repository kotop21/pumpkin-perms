use std::fmt::Write;

use crate::{
    core::models::{
        AuditEntry, DashboardStats, Group, PermissionNode, UserRecord, now_unix_secs,
    },
    web::templates::layout::{
        Toast, encode_segment, escape_html, render_save_button, render_shell,
    },
};

const TRASH_ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M19 7l-.867 12.142A2 2 0 0116.138 21H7.862a2 2 0 01-1.995-1.858L5 7m5 4v6m4-6v6m1-10V4a1 1 0 00-1-1h-4a1 1 0 00-1 1v3M4 7h16" /></svg>"##;

const SETTINGS_ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z" /><path stroke-linecap="round" stroke-linejoin="round" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" /></svg>"##;

fn groups_icon_svg(cls: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" class="{cls}" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75"><path stroke-linecap="round" stroke-linejoin="round" d="M12 2.75l7 3v5.25c0 4.65-2.95 8.78-7 10.25-4.05-1.47-7-5.6-7-10.25V5.75l7-3z" /></svg>"##
    )
}

fn users_icon_svg(cls: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" class="{cls}" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75"><path stroke-linecap="round" stroke-linejoin="round" d="M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14a7 7 0 00-7 7h14a7 7 0 00-7-7z" /></svg>"##
    )
}

fn nodes_icon_svg(cls: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" class="{cls}" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75"><path stroke-linecap="round" stroke-linejoin="round" d="M15 7a2 2 0 012 2m4 0a6 6 0 01-7.743 5.743L11 17H9v2H7v2H4a1 1 0 01-1-1v-2.586a1 1 0 01.293-.707l5.964-5.964A6 6 0 1121 9z" /></svg>"##
    )
}

/// Renders the full initial Pumpkin Perms dashboard HTML page.
pub fn render_full_page(
    groups: &[Group],
    users: &[UserRecord],
    stats: &DashboardStats,
    known_perms: &[String],
    selected_group: Option<&Group>,
    dirty: bool,
) -> String {
    let active_group = selected_group.map(|g| g.name.as_str()).unwrap_or("");
    let sidebar = render_sidebar(groups, users, stats, active_group, "");

    let main = match selected_group {
        Some(group) => render_group_editor(group, known_perms),
        None => render_empty_state(),
    };

    let initial_settings = selected_group
        .map(|g| render_group_settings_body(g, groups))
        .unwrap_or_default();
    let modals = render_modals(groups, &initial_settings);
    render_shell(&sidebar, &main, &modals, dirty)
}

/// Renders the group editor plus optional OOB updates (sidebar, primary-group select, stats, save button, toast).
#[allow(clippy::too_many_arguments)]
pub fn render_group_editor_response(
    group: &Group,
    all_groups: &[Group],
    all_users: &[UserRecord],
    stats: &DashboardStats,
    known_perms: &[String],
    toast: Option<&Toast>,
    refresh_sidebar: bool,
    refresh_group_options: bool,
    dirty: bool,
) -> String {
    let mut out = render_group_editor(group, known_perms);
    if refresh_sidebar {
        let _ = write!(
            out,
            r##"<div id="groups-list" hx-swap-oob="innerHTML">{}</div>"##,
            render_group_list(all_groups, &group.name)
        );
        let _ = write!(
            out,
            r##"<div id="users-list" hx-swap-oob="innerHTML">{}</div>"##,
            render_user_list(all_users, "")
        );
    }
    if refresh_group_options {
        let _ = write!(
            out,
            r##"<select id="create-user-primary-group" name="primary_group" hx-swap-oob="innerHTML">{}</select>"##,
            render_group_select_options(all_groups)
        );
    }
    out.push_str(&render_stats_oob(stats));
    out.push_str(&render_save_button(dirty, true));
    if let Some(t) = toast {
        out.push_str(&render_toast_oob(t));
    }
    out
}

/// Renders an empty-state editor plus OOB sidebar/stats/save button/toast when all groups are deleted.
pub fn render_empty_editor_response(
    all_groups: &[Group],
    all_users: &[UserRecord],
    stats: &DashboardStats,
    toast: Option<&Toast>,
    dirty: bool,
) -> String {
    let mut out = render_empty_state();
    let _ = write!(
        out,
        r##"<div id="groups-list" hx-swap-oob="innerHTML">{}</div>"##,
        render_group_list(all_groups, "")
    );
    let _ = write!(
        out,
        r##"<div id="users-list" hx-swap-oob="innerHTML">{}</div>"##,
        render_user_list(all_users, "")
    );
    let _ = write!(
        out,
        r##"<select id="create-user-primary-group" name="primary_group" hx-swap-oob="innerHTML">{}</select>"##,
        render_group_select_options(all_groups)
    );
    out.push_str(&render_stats_oob(stats));
    out.push_str(&render_save_button(dirty, true));
    if let Some(t) = toast {
        out.push_str(&render_toast_oob(t));
    }
    out
}

/// Renders an OOB replacement for the Group Settings modal body.
pub fn render_group_settings_oob(group: &Group, all_groups: &[Group]) -> String {
    format!(
        r##"<div id="group-settings-content" hx-swap-oob="innerHTML">{}</div>"##,
        render_group_settings_body(group, all_groups)
    )
}

/// Renders an OOB replacement for the User Settings modal body.
pub fn render_user_settings_oob(user: &UserRecord, all_groups: &[Group]) -> String {
    format!(
        r##"<div id="user-settings-content" hx-swap-oob="innerHTML">{}</div>"##,
        render_user_settings_body(user, all_groups)
    )
}

/// Renders the user editor plus optional OOB updates (sidebar highlights, stats, save button, toast).
#[allow(clippy::too_many_arguments)]
pub fn render_user_editor_response(
    user: &UserRecord,
    all_groups: &[Group],
    all_users: &[UserRecord],
    stats: &DashboardStats,
    known_perms: &[String],
    toast: Option<&Toast>,
    refresh_sidebar: bool,
    dirty: bool,
) -> String {
    let mut out = render_user_editor(user, known_perms);
    if refresh_sidebar {
        let _ = write!(
            out,
            r##"<div id="users-list" hx-swap-oob="innerHTML">{}</div>"##,
            render_user_list(all_users, &user.username)
        );
        let _ = write!(
            out,
            r##"<div id="groups-list" hx-swap-oob="innerHTML">{}</div>"##,
            render_group_list(all_groups, "")
        );
    }
    out.push_str(&render_stats_oob(stats));
    out.push_str(&render_save_button(dirty, true));
    if let Some(t) = toast {
        out.push_str(&render_toast_oob(t));
    }
    out
}

/// Renders the Save button reset + success toast after saving to disk.
pub fn render_save_response(stats: &DashboardStats) -> String {
    let mut out = render_save_button(false, false);
    let toast = Toast::success(&format!(
        "Saved changes to db.json ({} groups, {} users, {} nodes)",
        stats.group_count, stats.user_count, stats.total_nodes
    ));
    out.push_str(&render_toast_oob(&toast));
    out
}

/// Renders the Audit Log panel and clears active sidebar highlights.
pub fn render_audit_response(
    logs: &[AuditEntry],
    all_groups: &[Group],
    all_users: &[UserRecord],
) -> String {
    let mut out = render_audit_table(logs);
    let _ = write!(
        out,
        r##"<div id="groups-list" hx-swap-oob="innerHTML">{}</div>"##,
        render_group_list(all_groups, "")
    );
    let _ = write!(
        out,
        r##"<div id="users-list" hx-swap-oob="innerHTML">{}</div>"##,
        render_user_list(all_users, "")
    );
    out
}

/// Renders a toast-only OOB response for validation/storage errors.
pub fn render_error_fragment(message: &str) -> String {
    render_toast_oob(&Toast::error(message))
}

/// Renders an OOB DaisyUI toast alert inside `#toast-region`.
pub fn render_toast_oob(toast: &Toast) -> String {
    let msg = escape_html(&toast.message);
    let cls = toast.alert_class;
    format!(
        r##"<div id="toast-region" hx-swap-oob="innerHTML"><div class="alert {cls} shadow-lg"><span>{msg}</span><button type="button" class="btn btn-xs btn-ghost" onclick="this.parentElement.remove()">✕</button></div></div>"##
    )
}

fn render_stats_oob(stats: &DashboardStats) -> String {
    format!(
        r##"<div id="sidebar-stats" hx-swap-oob="innerHTML">{}</div>"##,
        render_stats_cards(stats)
    )
}

fn render_stats_cards(stats: &DashboardStats) -> String {
    let g_icon = groups_icon_svg("h-8 w-8 shrink-0 text-base-content/60");
    let u_icon = users_icon_svg("h-8 w-8 shrink-0 text-base-content/60");
    let n_icon = nodes_icon_svg("h-8 w-8 shrink-0 text-base-content/60");

    format!(
        r##"<div class="stats stats-horizontal bg-base-200 w-full shadow-xs">
  <div class="stat px-2.5 py-2">
    <div class="flex items-center gap-2">
      {g_icon}
      <div class="min-w-0 leading-tight">
        <div class="stat-title text-xs text-base-content/60">Groups</div>
        <div class="stat-value text-lg leading-none">{groups}</div>
      </div>
    </div>
  </div>
  <div class="stat px-2.5 py-2">
    <div class="flex items-center gap-2">
      {u_icon}
      <div class="min-w-0 leading-tight">
        <div class="stat-title text-xs text-base-content/60">Users</div>
        <div class="stat-value text-lg leading-none">{users}</div>
      </div>
    </div>
  </div>
  <div class="stat px-2.5 py-2">
    <div class="flex items-center gap-2">
      {n_icon}
      <div class="min-w-0 leading-tight">
        <div class="stat-title text-xs text-base-content/60">Nodes</div>
        <div class="stat-value text-lg leading-none">{nodes}</div>
      </div>
    </div>
  </div>
</div>"##,
        groups = stats.group_count,
        users = stats.user_count,
        nodes = stats.total_nodes
    )
}

fn render_sidebar(
    groups: &[Group],
    users: &[UserRecord],
    stats: &DashboardStats,
    active_group: &str,
    active_user: &str,
) -> String {
    let stats_html = render_stats_cards(stats);
    let groups_html = render_group_list(groups, active_group);
    let users_html = render_user_list(users, active_user);
    let g_cat_icon = groups_icon_svg("h-3.5 w-3.5 shrink-0");
    let u_cat_icon = users_icon_svg("h-3.5 w-3.5 shrink-0");

    format!(
        r##"<div class="p-3 border-b border-base-300">
  <div id="sidebar-stats">{stats_html}</div>
</div>

<div class="flex-1 overflow-y-auto p-3 space-y-5">
  <section>
    <div class="flex items-center justify-between px-1 mb-2">
      <span class="text-xs font-semibold uppercase tracking-wider opacity-70 flex items-center gap-1.5">
        {g_cat_icon}
        <span>Groups</span>
      </span>
      <button type="button" class="btn btn-xs btn-primary" onclick="document.getElementById('create_group_modal').showModal()">+ Add Group</button>
    </div>
    <ul id="groups-list" class="menu menu-sm bg-base-200 rounded-box w-full gap-1">
      {groups_html}
    </ul>
  </section>

  <section>
    <div class="flex items-center justify-between px-1 mb-2">
      <span class="text-xs font-semibold uppercase tracking-wider opacity-70 flex items-center gap-1.5">
        {u_cat_icon}
        <span>Users</span>
      </span>
      <button type="button" class="btn btn-xs btn-secondary" onclick="document.getElementById('create_user_modal').showModal()">+ Add User</button>
    </div>
    <ul id="users-list" class="menu menu-sm bg-base-200 rounded-box w-full gap-1">
      {users_html}
    </ul>
  </section>
</div>"##
    )
}

/// Renders the sidebar group items list with a Group Settings gear button.
pub fn render_group_list(groups: &[Group], active_group: &str) -> String {
    if groups.is_empty() {
        return r##"<li class="px-2 py-2 text-xs opacity-60">No groups yet</li>"##.to_string();
    }

    let mut out = String::new();
    for g in groups {
        let display = escape_html(&g.display_name);
        let slug = encode_segment(&g.name);
        let active_cls = if g.name == active_group {
            "menu-active"
        } else {
            ""
        };

        let _ = write!(
            out,
            r##"<li class="flex flex-row items-center justify-between gap-1">
  <a class="flex-1 justify-between {active_cls}" hx-get="/partials/groups/{slug}" hx-target="#editor-panel" hx-swap="innerHTML">
    <span class="font-medium truncate">{display}</span>
    <span class="badge badge-ghost badge-xs">{count}</span>
  </a>
  <button
    type="button"
    class="btn btn-ghost btn-xs"
    title="Group Settings"
    aria-label="Group Settings"
    hx-get="/partials/groups/{slug}/settings"
    hx-target="#group-settings-content"
    hx-swap="innerHTML"
    hx-on::after-request="document.getElementById('group_settings_modal').showModal()">
    {SETTINGS_ICON_SVG}
  </button>
</li>"##,
            count = g.permissions.len()
        );
    }
    out
}

/// Renders the sidebar user items list (no online dot in sidebar) with a User Settings gear button.
pub fn render_user_list(users: &[UserRecord], active_user: &str) -> String {
    if users.is_empty() {
        return r##"<li class="px-2 py-2 text-xs opacity-60">No users yet</li>"##.to_string();
    }

    let mut out = String::new();
    for u in users {
        let username = escape_html(&u.username);
        let primary_badge = if u.primary_group.is_empty() {
            String::new()
        } else {
            format!(
                r##"<span class="badge badge-soft badge-xs">{}</span>"##,
                escape_html(&u.primary_group)
            )
        };
        let slug = encode_segment(&u.username);
        let active_cls = if u.username.eq_ignore_ascii_case(active_user) {
            "menu-active"
        } else {
            ""
        };

        let _ = write!(
            out,
            r##"<li class="flex flex-row items-center justify-between gap-1">
  <a class="flex-1 justify-between {active_cls}" hx-get="/partials/users/{slug}" hx-target="#editor-panel" hx-swap="innerHTML">
    <span class="truncate">{username}</span>
    {primary_badge}
  </a>
  <button
    type="button"
    class="btn btn-ghost btn-xs"
    title="User Settings"
    aria-label="User Settings"
    hx-get="/partials/users/{slug}/settings"
    hx-target="#user-settings-content"
    hx-swap="innerHTML"
    hx-on::after-request="document.getElementById('user_settings_modal').showModal()">
    {SETTINGS_ICON_SVG}
  </button>
</li>"##
        );
    }
    out
}

fn render_empty_state() -> String {
    r##"<div class="flex-1 p-4 md:p-6 max-w-6xl w-full mx-auto flex items-center justify-center">
  <div class="card bg-base-100 shadow-sm border border-base-300 max-w-md w-full">
    <div class="card-body items-center text-center space-y-3">
      <h2 class="card-title text-xl">No Permission Groups</h2>
      <p class="text-sm opacity-70">The database is empty. Create your first group or user to begin configuring permissions.</p>
      <div class="card-actions pt-2">
        <button type="button" class="btn btn-primary btn-sm" onclick="document.getElementById('create_group_modal').showModal()">+ Add Group</button>
        <button type="button" class="btn btn-secondary btn-sm" onclick="document.getElementById('create_user_modal').showModal()">+ Add User</button>
      </div>
    </div>
  </div>
</div>"##
        .to_string()
}

fn render_group_editor(group: &Group, known_perms: &[String]) -> String {
    let name = escape_html(&group.name);
    let display = escape_html(&group.display_name);
    let slug = encode_segment(&group.name);
    let base_perm_path = format!("/groups/{slug}/permissions");
    let table_html = render_permissions_table(
        &group.permissions,
        &base_perm_path,
        "No permission nodes assigned yet.",
    );
    let bottom_bar = render_bottom_add_bar(&base_perm_path, known_perms);

    format!(
        r##"<div class="flex-1 p-4 md:p-6 max-w-6xl w-full mx-auto space-y-4">
  <div class="card bg-base-100 shadow-sm border border-base-300">
    <div class="card-body py-4">
      <div class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 class="text-2xl font-bold flex items-center gap-2">
            {display}
            <span class="badge badge-outline badge-sm">@{name}</span>
          </h1>
          <div class="flex flex-wrap items-center gap-4 text-sm opacity-70 mt-1">
            <span>Weight: <strong>{weight}</strong></span>
            <span>Nodes: <strong>{node_count}</strong></span>
            <span>Parents: <strong>{parent_count}</strong></span>
          </div>
        </div>
        <button
          type="button"
          class="btn btn-outline btn-sm gap-2"
          hx-get="/partials/groups/{slug}/settings"
          hx-target="#group-settings-content"
          hx-swap="innerHTML"
          hx-on::after-request="document.getElementById('group_settings_modal').showModal()">
          {SETTINGS_ICON_SVG}
          <span>Group Settings</span>
        </button>
      </div>
    </div>
  </div>

  <div class="card bg-base-100 shadow-sm border border-base-300">
    <div class="card-body p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="card-title text-lg">Nodes</h2>
      </div>
      {table_html}
    </div>
  </div>
</div>
{bottom_bar}"##,
        weight = group.weight,
        node_count = group.permissions.len(),
        parent_count = group.parents.len(),
    )
}

fn capitalize_first(input: &str) -> String {
    let mut chars = input.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().to_string();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// Renders the Group Settings modal content (Metadata + Inheritance + Delete Group).
pub fn render_group_settings_body(group: &Group, all_groups: &[Group]) -> String {
    let name = escape_html(&group.name);
    let display = escape_html(&group.display_name);
    let title_name = escape_html(&capitalize_first(&group.display_name));
    let slug = encode_segment(&group.name);
    let parents_chips = render_parent_chips(group, all_groups, &slug);

    let danger_zone = if group.name != "default" {
        format!(
            r##"<div class="divider my-2"></div>
  <div class="flex items-center justify-between gap-4">
    <div>
      <h4 class="font-semibold text-error text-sm">Delete Group</h4>
      <p class="text-xs opacity-70">Removes @{name} and detaches members and parents.</p>
    </div>
    <button
      type="button"
      class="btn btn-error btn-outline btn-sm gap-2"
      title="Delete Group"
      aria-label="Delete Group"
      hx-delete="/groups/{slug}"
      hx-target="#editor-panel"
      hx-swap="innerHTML"
      hx-confirm="Delete group '{name}' and detach all members?"
      hx-on::after-request="document.getElementById('group_settings_modal').close()">
      {TRASH_ICON_SVG}
      <span>Delete</span>
    </button>
  </div>"##
        )
    } else {
        r##"<div class="divider my-2"></div>
  <div class="flex items-center justify-between">
    <span class="text-xs opacity-70">Built-in fallback group</span>
    <span class="badge badge-ghost badge-sm">Protected Group</span>
  </div>"##
            .to_string()
    };

    let inheritance_section = if parents_chips.is_empty() {
        String::new()
    } else {
        format!(
            r##"  <div class="divider my-2"></div>

  <section class="space-y-3">
    <h4 class="text-xs font-semibold uppercase tracking-wider opacity-70">Inheritance (Parents)</h4>
    <div class="flex flex-wrap gap-2">
      {parents_chips}
    </div>
  </section>"##
        )
    };

    format!(
        r##"<div class="space-y-5">
  <div class="flex items-center justify-between">
    <h3 class="font-bold text-lg">{title_name} Settings</h3>
  </div>

  <section class="space-y-3">
    <h4 class="text-xs font-semibold uppercase tracking-wider opacity-70">Group Metadata</h4>
    <form class="grid grid-cols-1 sm:grid-cols-2 gap-3" hx-post="/groups/{slug}/meta" hx-target="#editor-panel" hx-swap="innerHTML">
      <label class="form-control">
        <span class="label-text text-xs mb-1">Display Name</span>
        <input type="text" name="display_name" value="{display}" class="input input-bordered input-sm w-full" required />
      </label>
      <label class="form-control">
        <span class="label-text text-xs mb-1">Weight</span>
        <input type="number" name="weight" value="{weight}" class="input input-bordered input-sm w-full" required />
      </label>
      <div class="sm:col-span-2 flex justify-end">
        <button type="submit" class="btn btn-primary btn-sm">Save Metadata</button>
      </div>
    </form>
  </section>

{inheritance_section}

  {danger_zone}
</div>"##,
        weight = group.weight
    )
}

fn render_parent_chips(group: &Group, all_groups: &[Group], slug: &str) -> String {
    let mut out = String::new();
    for p in &group.parents {
        let p_esc = escape_html(p);
        let _ = write!(
            out,
            r##"<form class="inline-flex" hx-post="/groups/{slug}/parents/delete" hx-target="#editor-panel" hx-swap="innerHTML">
  <input type="hidden" name="parent" value="{p_esc}" />
  <span class="badge badge-soft badge-primary gap-2 py-3">
    <span>{p_esc}</span>
    <button type="submit" class="btn btn-ghost btn-xs px-1 h-auto min-h-0" title="Remove parent">✕</button>
  </span>
</form>"##
        );
    }

    let candidates: Vec<&Group> = all_groups
        .iter()
        .filter(|cand| cand.name != group.name && !group.parents.contains(&cand.name))
        .collect();

    if !candidates.is_empty() {
        let mut options = String::new();
        for cand in candidates {
            let c_esc = escape_html(&cand.name);
            let _ = write!(options, r##"<option value="{c_esc}">{c_esc}</option>"##);
        }

        let _ = write!(
            out,
            r##"<form class="join w-full mt-2" hx-post="/groups/{slug}/parents" hx-target="#editor-panel" hx-swap="innerHTML">
  <select name="parent" class="select select-bordered select-sm join-item flex-1">{options}</select>
  <button type="submit" class="btn btn-secondary btn-sm join-item">+ Inherit</button>
</form>"##
        );
    }
    out
}

fn format_remaining_duration(rem_secs: u64) -> String {
    if rem_secs == 0 {
        return "< 1s".to_string();
    }
    if rem_secs >= 86_400 {
        let d = rem_secs / 86_400;
        let h = (rem_secs % 86_400) / 3_600;
        if h > 0 {
            format!("{d}d {h}h")
        } else {
            format!("{d}d")
        }
    } else if rem_secs >= 3_600 {
        let h = rem_secs / 3_600;
        let m = (rem_secs % 3_600) / 60;
        if m > 0 {
            format!("{h}h {m}m")
        } else {
            format!("{h}h")
        }
    } else if rem_secs >= 60 {
        let m = rem_secs / 60;
        let s = rem_secs % 60;
        if rem_secs < 300 && s > 0 {
            format!("{m}m {s}s")
        } else {
            format!("{m}m")
        }
    } else {
        format!("{rem_secs}s")
    }
}

fn format_expiry_display(p: &PermissionNode, now_secs: u64) -> (String, String, i64) {
    if let Some(ts) = p.expires_at {
        let rem = ts.saturating_sub(now_secs);
        let label = format_remaining_duration(rem);
        let title = p
            .expiry
            .as_deref()
            .map(|raw| format!("Duration: {raw}"))
            .unwrap_or_else(|| "Temporary permission".to_string());
        let sort = i64::try_from(rem).unwrap_or(i64::MAX);
        return (label, title, sort);
    }
    if let Some(raw) = p.expiry.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return (raw.to_string(), "Temporary permission".to_string(), 0);
    }
    (
        "permanent".to_string(),
        "No expiration".to_string(),
        9_000_000_000_000,
    )
}

fn render_sortable_th(label: &str, col: &str) -> String {
    format!(
        r##"<th><button type="button" class="inline-flex items-center gap-1 cursor-pointer select-none hover:text-primary transition-colors" onclick="ppSortPermTable('{col}')"><span>{label}</span><span class="perm-sort-ind text-xs opacity-40" data-sort-col="{col}">⇅</span></button></th>"##
    )
}

fn render_permissions_table(
    perms: &[PermissionNode],
    base_perm_path: &str,
    empty_message: &str,
) -> String {
    let mut rows = String::new();
    if perms.is_empty() {
        let msg = escape_html(empty_message);
        let _ = write!(
            rows,
            r##"<tr><td colspan="5" class="text-center opacity-60 py-6">{msg}</td></tr>"##
        );
    } else {
        let now_secs = now_unix_secs();
        for (idx, p) in perms.iter().enumerate() {
            let node = escape_html(&p.node);
            let node_sort = escape_html(&p.node.to_ascii_lowercase());
            let ctx = escape_html(&p.context);
            let ctx_sort = escape_html(&p.context.to_ascii_lowercase());
            let (exp_raw, exp_title_raw, expiry_sort) = format_expiry_display(p, now_secs);
            let expiry = escape_html(&exp_raw);
            let expiry_title = escape_html(&exp_title_raw);
            let val_sort = i32::from(p.value);
            let val_badge = if p.value {
                r##"<span class="badge badge-success badge-sm">true</span>"##
            } else {
                r##"<span class="badge badge-error badge-sm">false</span>"##
            };

            let _ = write!(
                rows,
                r##"<tr data-perm-row="1" data-orig-index="{idx}" data-sort-node="{node_sort}" data-sort-value="{val_sort}" data-sort-expiry="{expiry_sort}" data-sort-context="{ctx_sort}">
  <td><kbd class="kbd kbd-sm">{node}</kbd></td>
  <td>
    <form hx-post="{base_perm_path}/toggle" hx-target="#editor-panel" hx-swap="innerHTML">
      <input type="hidden" name="node" value="{node}" />
      <input type="hidden" name="context" value="{ctx}" />
      <button type="submit" class="cursor-pointer" title="Click to toggle">{val_badge}</button>
    </form>
  </td>
  <td><span class="text-xs opacity-70" title="{expiry_title}">{expiry}</span></td>
  <td><span class="badge badge-outline badge-xs">{ctx}</span></td>
  <td class="text-right">
    <form hx-post="{base_perm_path}/delete" hx-target="#editor-panel" hx-swap="innerHTML">
      <input type="hidden" name="node" value="{node}" />
      <input type="hidden" name="context" value="{ctx}" />
      <button type="submit" class="btn btn-ghost btn-xs text-error" title="Remove permission" aria-label="Remove permission">{TRASH_ICON_SVG}</button>
    </form>
  </td>
</tr>"##
            );
        }
    }

    let th_node = render_sortable_th("Node", "node");
    let th_value = render_sortable_th("Value", "value");
    let th_expiry = render_sortable_th("Expiry", "expiry");
    let th_context = render_sortable_th("Context", "context");

    format!(
        r##"<div class="overflow-x-auto">
  <table class="table table-zebra table-sm">
    <thead>
      <tr>
        {th_node}
        {th_value}
        {th_expiry}
        {th_context}
        <th class="text-right">Action</th>
      </tr>
    </thead>
    <tbody id="perm-nodes-tbody">
      {rows}
    </tbody>
  </table>
</div>"##
    )
}

fn render_bottom_add_bar(base_perm_path: &str, known_perms: &[String]) -> String {
    let mut suggestion_items = String::with_capacity(known_perms.len() * 220);
    for perm in known_perms {
        let p_esc = escape_html(perm);
        let p_lower = escape_html(&perm.to_ascii_lowercase());
        let _ = write!(
            suggestion_items,
            r##"<li data-perm-item="{p_lower}"><button type="button" data-perm="{p_esc}" class="flex items-center justify-between gap-2 font-mono text-xs" onmousedown="event.preventDefault(); ppPermToggle(this.dataset.perm);"><span class="truncate">{p_esc}</span><span class="perm-check opacity-0 text-primary font-bold">✓</span></button></li>"##
        );
    }

    format!(
        r##"<div class="sticky bottom-0 z-20 bg-base-100 border-t border-base-300 shadow-lg w-full">
  <div class="max-w-6xl mx-auto p-3">
    <form class="flex flex-wrap lg:flex-nowrap items-end gap-2" hx-post="{base_perm_path}" hx-target="#editor-panel" hx-swap="innerHTML" hx-on:htmx:before-request="ppPermBeforeSubmit(event)">
      <div class="dropdown dropdown-top flex-1 min-w-[260px] w-full">
        <span class="text-[10px] font-semibold uppercase tracking-wider opacity-65 flex items-center gap-1 mb-0.5">
          <svg xmlns="http://www.w3.org/2000/svg" class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M15 7a2 2 0 012 2m4 0a6 6 0 01-7.743 5.743L11 17H9v2H7v2H4a1 1 0 01-1-1v-2.586a1 1 0 01.293-.707l5.964-5.964A6 6 0 1121 9z" /></svg>
          <span>Nodes (Space or click to add multiple)</span>
        </span>
        <div class="input input-bordered min-h-8 h-auto flex flex-wrap items-center gap-1 py-1 px-2 w-full cursor-text" onclick="document.getElementById('perm-node-input').focus()">
          <div id="perm-node-chips" class="flex flex-wrap items-center gap-1"></div>
          <input
            id="perm-node-input"
            type="text"
            autocomplete="off"
            placeholder="e.g. perms.* + Space..."
            class="flex-1 min-w-[140px] bg-transparent outline-none text-xs font-mono"
            onfocus="ppPermFilter(this)"
            oninput="ppPermFilter(this)"
            onkeydown="ppPermKey(event, this)" />
          <input id="perm-node-hidden" type="hidden" name="node" />
        </div>
        <ul id="perm-node-suggestions" tabindex="0" class="dropdown-content menu menu-sm bg-base-100 rounded-box z-50 w-full max-h-60 overflow-y-auto flex-nowrap p-1 shadow-2xl border border-base-300 mb-2">
          {suggestion_items}
        </ul>
      </div>

      <div class="flex items-end gap-1.5 shrink-0 flex-wrap sm:flex-nowrap">
        <label class="flex flex-col">
          <span class="text-[10px] font-semibold uppercase tracking-wider opacity-65 flex items-center gap-1 mb-0.5">
            <svg xmlns="http://www.w3.org/2000/svg" class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z" /></svg>
            <span>Expiry</span>
          </span>
          <input type="text" name="expiry" placeholder="7d" title="Empty = permanent, or e.g. 30s, 15m, 2h, 7d, 2w" class="input input-bordered input-xs w-20 font-mono" />
        </label>

        <label class="flex flex-col">
          <span class="text-[10px] font-semibold uppercase tracking-wider opacity-65 flex items-center gap-1 mb-0.5">
            <svg xmlns="http://www.w3.org/2000/svg" class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M3.055 11H5a2 2 0 012 2v1a2 2 0 002 2 2 2 0 012 2v2.945M8 3.935V5.5A2.5 2.5 0 0010.5 8h.5a2 2 0 012 2 2 2 0 104 0 2 2 0 012-2h1.064M15 20.488V18a2 2 0 012-2h3.064M21 12a9 9 0 11-18 0 9 9 0 0118 0z" /></svg>
            <span>Context</span>
          </span>
          <input type="text" name="context" value="global" placeholder="global" list="pp-context-presets" title="Supported: global or world=<name>" class="input input-bordered input-xs w-28 font-mono" />
          <datalist id="pp-context-presets">
            <option value="global"></option>
            <option value="world=overworld"></option>
            <option value="world=the_nether"></option>
            <option value="world=the_end"></option>
          </datalist>
        </label>

        <label class="flex flex-col">
          <span class="text-[10px] font-semibold uppercase tracking-wider opacity-65 flex items-center gap-1 mb-0.5">
            <svg xmlns="http://www.w3.org/2000/svg" class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z" /></svg>
            <span>Value</span>
          </span>
          <select name="value" class="select select-bordered select-xs w-20 font-mono">
            <option value="true" selected>true</option>
            <option value="false">false</option>
          </select>
        </label>

        <button type="submit" class="btn btn-primary btn-xs h-7 px-3">+ Add</button>
      </div>
    </form>
  </div>
</div>"##
    )
}

fn render_user_editor(user: &UserRecord, known_perms: &[String]) -> String {
    let username = escape_html(&user.username);
    let uuid = escape_html(&user.uuid);
    let primary_text = if user.primary_group.is_empty() {
        "none".to_string()
    } else {
        escape_html(&user.primary_group)
    };
    let slug = encode_segment(&user.username);

    let base_perm_path = format!("/users/{slug}/permissions");
    let table_html = render_permissions_table(
        &user.permissions,
        &base_perm_path,
        "No direct user permissions.",
    );
    let bottom_bar = render_bottom_add_bar(&base_perm_path, known_perms);

    format!(
        r##"<div class="flex-1 p-4 md:p-6 max-w-6xl w-full mx-auto space-y-4">
  <div class="card bg-base-100 shadow-sm border border-base-300">
    <div class="card-body py-4">
      <div class="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 class="text-2xl font-bold flex flex-wrap items-center gap-2">
            <span>{username}</span>
            <span class="badge badge-outline badge-sm font-mono font-normal">{uuid}</span>
          </h1>
          <div class="flex flex-wrap items-center gap-4 text-sm opacity-70 mt-1">
            <span>Primary group: <strong>{primary_text}</strong></span>
            <span>Groups: <strong>{group_count}</strong></span>
            <span>Direct nodes: <strong>{perm_count}</strong></span>
          </div>
        </div>
        <button
          type="button"
          class="btn btn-outline btn-sm gap-2"
          hx-get="/partials/users/{slug}/settings"
          hx-target="#user-settings-content"
          hx-swap="innerHTML"
          hx-on::after-request="document.getElementById('user_settings_modal').showModal()">
          {SETTINGS_ICON_SVG}
          <span>User Settings</span>
        </button>
      </div>
    </div>
  </div>

  <div class="card bg-base-100 shadow-sm border border-base-300">
    <div class="card-body p-4 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <h2 class="card-title text-lg">Nodes</h2>
      </div>
      {table_html}
    </div>
  </div>
</div>
{bottom_bar}"##,
        group_count = user.groups.len(),
        perm_count = user.permissions.len()
    )
}

/// Renders the User Settings modal content (Group Memberships + Delete User).
pub fn render_user_settings_body(user: &UserRecord, all_groups: &[Group]) -> String {
    let username = escape_html(&user.username);
    let title_name = escape_html(&capitalize_first(&user.username));
    let slug = encode_segment(&user.username);

    let mut ordered_groups: Vec<&String> = Vec::with_capacity(user.groups.len());
    if !user.primary_group.is_empty() {
        for g in &user.groups {
            if *g == user.primary_group {
                ordered_groups.push(g);
            }
        }
    }
    for g in &user.groups {
        if *g != user.primary_group {
            ordered_groups.push(g);
        }
    }

    let mut group_chips = String::new();
    let multi_groups = ordered_groups.len() > 1;
    for g in &ordered_groups {
        let g_esc = escape_html(g);
        let is_primary = **g == user.primary_group;
        let (badge_cls, primary_tag) = if is_primary {
            ("badge-success", " (Primary)")
        } else {
            ("badge-neutral", "")
        };
        let drag_attrs = if multi_groups {
            r##"draggable="true"
  ondragstart="ppGroupDragStart(event, this)"
  ondragover="ppGroupDragOver(event, this)"
  ondragend="ppGroupDragEnd(event, this)"
  ondrop="ppGroupDrop(event)""##
        } else {
            ""
        };
        let badge_cursor = if multi_groups {
            "cursor-grab active:cursor-grabbing"
        } else {
            ""
        };
        let badge_title = if multi_groups {
            r##" title="Drag to first slot to set as Primary""##
        } else {
            ""
        };
        let drag_handle = if multi_groups {
            r##"<span class="opacity-50 text-xs">⠿</span>"##
        } else {
            ""
        };
        let _ = write!(
            group_chips,
            r##"<form
  class="inline-flex pp-group-chip select-none"
  {drag_attrs}
  data-group-name="{g_esc}"
  hx-post="/users/{slug}/groups/delete"
  hx-target="#editor-panel"
  hx-swap="innerHTML">
  <input type="hidden" name="group" value="{g_esc}" />
  <span class="badge badge-soft {badge_cls} gap-1.5 py-3 {badge_cursor}"{badge_title}>
    {drag_handle}
    <span>{g_esc}{primary_tag}</span>
    <button type="submit" onmousedown="event.stopPropagation()" draggable="false" class="btn btn-ghost btn-xs px-1 h-auto min-h-0" title="Remove group">✕</button>
  </span>
</form>"##
        );
    }

    let available_groups: Vec<&Group> = all_groups
        .iter()
        .filter(|g| !user.groups.contains(&g.name))
        .collect();

    let assign_group_form = if available_groups.is_empty() {
        String::new()
    } else {
        let mut group_options = String::new();
        for g in &available_groups {
            let g_esc = escape_html(&g.name);
            let _ = write!(group_options, r##"<option value="{g_esc}">{g_esc}</option>"##);
        }
        format!(
            r##"<form class="join w-full pt-1" hx-post="/users/{slug}/groups" hx-target="#editor-panel" hx-swap="innerHTML">
  <select name="group" class="select select-bordered select-sm join-item flex-1">{group_options}</select>
  <button type="submit" class="btn btn-secondary btn-sm join-item">+ Add</button>
</form>"##
        )
    };

    let chips_block = if ordered_groups.is_empty() {
        String::new()
    } else {
        format!(
            r##"<div id="user-group-chips" data-reorder-url="/users/{slug}/groups/reorder" class="flex flex-wrap gap-2" ondragover="event.preventDefault()" ondrop="event.preventDefault()">{group_chips}</div>"##
        )
    };

    let drag_hint = if multi_groups {
        r##"<p class="text-[11px] opacity-60">Drag a group badge to the first slot to set it as Primary.</p>"##
    } else {
        ""
    };

    let memberships_section = if ordered_groups.is_empty() && assign_group_form.is_empty() {
        String::new()
    } else {
        format!(
            r##"  <section class="space-y-2.5">
    <h4 class="text-xs font-semibold uppercase tracking-wider opacity-70">Group Memberships</h4>
    {chips_block}
    {drag_hint}
    {assign_group_form}
  </section>

  <div class="divider my-2"></div>"##
        )
    };

    format!(
        r##"<div class="space-y-5">
  <div class="flex items-center justify-between">
    <h3 class="font-bold text-lg">{title_name} Settings</h3>
  </div>

{memberships_section}

  <div class="flex items-center justify-between gap-4">
    <div>
      <h4 class="font-semibold text-error text-sm">Delete User</h4>
      <p class="text-xs opacity-70">Removes {username} and all direct permissions.</p>
    </div>
    <button
      type="button"
      class="btn btn-error btn-outline btn-sm gap-2"
      title="Delete User"
      aria-label="Delete User"
      hx-delete="/users/{slug}"
      hx-target="#editor-panel"
      hx-swap="innerHTML"
      hx-confirm="Delete user '{username}'?"
      hx-on::after-request="document.getElementById('user_settings_modal').close()">
      {TRASH_ICON_SVG}
      <span>Delete</span>
    </button>
  </div>
</div>"##
    )
}

/// Renders the recent audit log table panel.
pub fn render_audit_table(logs: &[AuditEntry]) -> String {
    let mut rows = String::new();
    if logs.is_empty() {
        rows.push_str(r##"<tr><td colspan="5" class="text-center opacity-60 py-6">No audit entries recorded yet.</td></tr>"##);
    } else {
        for entry in logs {
            let actor = escape_html(&entry.actor);
            let action = escape_html(&entry.action);
            let target = escape_html(&entry.target);
            let detail = escape_html(&entry.detail);
            let _ = write!(
                rows,
                r##"<tr>
  <td class="font-mono text-xs">#{id}</td>
  <td><span class="badge badge-ghost badge-sm">{actor}</span></td>
  <td><span class="badge badge-soft badge-info badge-sm">{action}</span></td>
  <td class="font-medium">{target}</td>
  <td class="text-sm opacity-80">{detail}</td>
</tr>"##,
                id = entry.id
            );
        }
    }

    format!(
        r##"<div class="flex-1 p-4 md:p-6 max-w-6xl w-full mx-auto">
  <div class="card bg-base-100 shadow-sm border border-base-300">
    <div class="card-body space-y-4">
      <div class="flex items-center justify-between">
        <h1 class="text-2xl font-bold">Audit Log</h1>
        <button type="button" class="btn btn-sm btn-ghost" hx-get="/partials/audit" hx-target="#editor-panel" hx-swap="innerHTML">Refresh</button>
      </div>
      <div class="overflow-x-auto">
        <table class="table table-zebra table-sm">
          <thead>
            <tr>
              <th>ID</th>
              <th>Actor</th>
              <th>Action</th>
              <th>Target</th>
              <th>Details</th>
            </tr>
          </thead>
          <tbody>{rows}</tbody>
        </table>
      </div>
    </div>
  </div>
</div>"##
    )
}

fn render_group_select_options(groups: &[Group]) -> String {
    let mut group_options = String::new();
    for g in groups {
        let name = escape_html(&g.name);
        let sel = if g.name == "default" { " selected" } else { "" };
        let _ = write!(
            group_options,
            r##"<option value="{name}"{sel}>{name}</option>"##
        );
    }
    group_options
}

fn render_modals(groups: &[Group], initial_group_settings: &str) -> String {
    let group_options = render_group_select_options(groups);

    format!(
        r##"<dialog id="group_settings_modal" class="modal">
  <div class="modal-box max-w-2xl">
    <div id="group-settings-content">
      {initial_group_settings}
    </div>
    <div class="modal-action mt-4">
      <button type="button" class="btn btn-ghost btn-sm" onclick="document.getElementById('group_settings_modal').close()">Close</button>
    </div>
  </div>
  <form method="dialog" class="modal-backdrop"><button>close</button></form>
</dialog>

<dialog id="user_settings_modal" class="modal">
  <div class="modal-box max-w-2xl">
    <div id="user-settings-content"></div>
    <div class="modal-action mt-4">
      <button type="button" class="btn btn-ghost btn-sm" onclick="document.getElementById('user_settings_modal').close()">Close</button>
    </div>
  </div>
  <form method="dialog" class="modal-backdrop"><button>close</button></form>
</dialog>

<dialog id="create_group_modal" class="modal">
  <div class="modal-box">
    <h3 class="font-bold text-lg mb-4">Create Permission Group</h3>
    <form class="space-y-3" hx-post="/groups" hx-target="#editor-panel" hx-swap="innerHTML" onsubmit="document.getElementById('create_group_modal').close()">
      <label class="form-control">
        <span class="label-text text-xs mb-1">Group ID (lowercase)</span>
        <input type="text" name="name" placeholder="e.g. builder" class="input input-bordered w-full" required />
      </label>
      <label class="form-control">
        <span class="label-text text-xs mb-1">Display Name</span>
        <input type="text" name="display_name" placeholder="e.g. Builder" class="input input-bordered w-full" />
      </label>
      <label class="form-control">
        <span class="label-text text-xs mb-1">Weight</span>
        <input type="number" name="weight" value="15" class="input input-bordered w-full" />
      </label>
      <div class="modal-action">
        <button type="button" class="btn btn-ghost" onclick="document.getElementById('create_group_modal').close()">Cancel</button>
        <button type="submit" class="btn btn-primary">Create Group</button>
      </div>
    </form>
  </div>
  <form method="dialog" class="modal-backdrop"><button>close</button></form>
</dialog>

<dialog id="create_user_modal" class="modal">
  <div class="modal-box">
    <h3 class="font-bold text-lg mb-4">Add User Record</h3>
    <form class="space-y-3" hx-post="/users" hx-target="#editor-panel" hx-swap="innerHTML" onsubmit="document.getElementById('create_user_modal').close()">
      <label class="form-control">
        <span class="label-text text-xs mb-1">Minecraft Username</span>
        <input type="text" name="username" placeholder="e.g. Dinnerbone" class="input input-bordered w-full" required />
      </label>
      <label class="form-control">
        <span class="label-text text-xs mb-1">Primary Group</span>
        <select id="create-user-primary-group" name="primary_group" class="select select-bordered w-full">
          {group_options}
        </select>
      </label>
      <div class="modal-action">
        <button type="button" class="btn btn-ghost" onclick="document.getElementById('create_user_modal').close()">Cancel</button>
        <button type="submit" class="btn btn-secondary">Create User</button>
      </div>
    </form>
  </div>
  <form method="dialog" class="modal-backdrop"><button>close</button></form>
</dialog>"##
    )
}
