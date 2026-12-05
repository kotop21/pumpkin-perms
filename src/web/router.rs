use std::collections::HashMap;

use crate::{
    core::error::AppError,
    services::{storage, website::WebsiteSnapshot},
    web::templates::{dashboard, layout::Toast},
};

/// Parsed HTTP/1.1 request passed to route handlers.
#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub is_htmx: bool,
    pub body: Vec<u8>,
}

/// Outgoing HTTP/1.1 response returned by route handlers.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    pub reswap_none: bool,
}

impl HttpResponse {
    pub fn html(status: u16, body: String) -> Self {
        Self {
            status,
            content_type: "text/html; charset=utf-8",
            body,
            reswap_none: false,
        }
    }

    pub fn htmx_error(body: String) -> Self {
        Self {
            status: 200,
            content_type: "text/html; charset=utf-8",
            body,
            reswap_none: true,
        }
    }

    pub fn json(status: u16, body: String) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8",
            body,
            reswap_none: false,
        }
    }

    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: body.into(),
            reswap_none: false,
        }
    }

    pub fn into_http1_bytes(self) -> Vec<u8> {
        let reason = match self.status {
            200 => "OK",
            201 => "Created",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            409 => "Conflict",
            413 => "Payload Too Large",
            500 => "Internal Server Error",
            _ => "OK",
        };
        let bytes = self.body.as_bytes();
        let extra = if self.reswap_none {
            "HX-Reswap: none\r\n"
        } else {
            ""
        };
        let header = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n{}\r\n",
            self.status,
            reason,
            self.content_type,
            bytes.len(),
            extra
        );
        let mut out = Vec::with_capacity(header.len() + bytes.len());
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(bytes);
        out
    }
}

/// Dispatches an HTTP request through an Axum-style route table.
pub fn handle(req: &HttpRequest, snapshot: &WebsiteSnapshot) -> HttpResponse {
    let form = parse_urlencoded(std::str::from_utf8(&req.body).unwrap_or(""));
    let query = parse_urlencoded(&req.query);

    let segments: Vec<String> = req
        .path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_decode)
        .collect();

    let method = req.method.as_str();
    let result = match (method, segments.as_slice()) {
        ("GET", []) => render_home(&query, snapshot),
        ("GET", [s]) if s == "health" => handle_health(snapshot),
        ("POST", [s]) if s == "save" => handle_save(),
        ("POST", [s]) if s == "discard" => handle_discard(),

        // Groups partials & mutations
        ("GET", [a, b]) if a == "partials" && b == "groups" => render_groups_sidebar(&query),
        ("GET", [a, b, name]) if a == "partials" && b == "groups" => render_group_editor(name, None),
        ("GET", [a, b, name, c]) if a == "partials" && b == "groups" && c == "settings" => {
            render_group_settings_modal(name)
        }
        ("POST", [a]) if a == "groups" => handle_create_group(&form),
        ("DELETE", [a, name]) if a == "groups" => handle_delete_group(name),
        ("POST", [a, name, b]) if a == "groups" && b == "delete" => handle_delete_group(name),
        ("POST", [a, name, b]) if a == "groups" && b == "meta" => handle_update_group_meta(name, &form),
        ("POST", [a, name, b]) if a == "groups" && b == "permissions" => {
            handle_add_group_perm(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "groups" && b == "permissions" && c == "toggle" => {
            handle_toggle_group_perm(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "groups" && b == "permissions" && c == "delete" => {
            handle_delete_group_perm(name, &form)
        }
        ("POST", [a, name, b]) if a == "groups" && b == "parents" => {
            handle_add_group_parent(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "groups" && b == "parents" && c == "delete" => {
            handle_delete_group_parent(name, &form)
        }

        // Users partials & mutations
        ("GET", [a, b]) if a == "partials" && b == "users" => render_users_sidebar(&query),
        ("GET", [a, b, name]) if a == "partials" && b == "users" => render_user_editor(name, None),
        ("GET", [a, b, name, c]) if a == "partials" && b == "users" && c == "settings" => {
            render_user_settings_modal(name)
        }
        ("POST", [a]) if a == "users" => handle_create_user(&form),
        ("DELETE", [a, name]) if a == "users" => handle_delete_user(name),
        ("POST", [a, name, b]) if a == "users" && b == "delete" => handle_delete_user(name),
        ("POST", [a, name, b]) if a == "users" && b == "groups" => {
            handle_assign_user_group(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "users" && b == "groups" && c == "delete" => {
            handle_remove_user_group(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "users" && b == "groups" && c == "reorder" => {
            handle_reorder_user_groups(name, &form)
        }
        ("POST", [a, name, b]) if a == "users" && b == "permissions" => {
            handle_add_user_perm(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "users" && b == "permissions" && c == "toggle" => {
            handle_toggle_user_perm(name, &form)
        }
        ("POST", [a, name, b, c]) if a == "users" && b == "permissions" && c == "delete" => {
            handle_delete_user_perm(name, &form)
        }

        // Audit log
        ("GET", [a, b]) if a == "partials" && b == "audit" => render_audit_panel(),

        _ => {
            if req.is_htmx {
                return HttpResponse::html(
                    404,
                    dashboard::render_toast_oob(&Toast::error("Route not found")),
                );
            }
            return HttpResponse::text(404, "404 Not Found");
        }
    };

    match result {
        Ok(resp) => resp,
        Err(err) => {
            let status = err.http_status();
            if req.is_htmx {
                // Keep current editor DOM intact via HX-Reswap: none while swapping #toast-region OOB.
                HttpResponse::htmx_error(dashboard::render_error_fragment(&err.to_string()))
            } else {
                HttpResponse::text(status, err.to_string())
            }
        }
    }
}

fn render_home(
    query: &HashMap<String, String>,
    _snapshot: &WebsiteSnapshot,
) -> Result<HttpResponse, AppError> {
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let selected_group = query
        .get("group")
        .and_then(|name| groups.iter().find(|g| g.name == *name).cloned())
        .or_else(|| groups.first().cloned());

    let html = dashboard::render_full_page(
        &groups,
        &users,
        &stats,
        &known_perms,
        selected_group.as_ref(),
        storage::is_dirty(),
    );
    Ok(HttpResponse::html(200, html))
}

fn handle_save() -> Result<HttpResponse, AppError> {
    let stats = storage::save()?;
    Ok(HttpResponse::html(200, dashboard::render_save_response(&stats)))
}

fn handle_discard() -> Result<HttpResponse, AppError> {
    storage::reload()?;
    render_fallback_editor(Toast::info("Unsaved changes discarded"), true)
}

fn render_fallback_editor(toast: Toast, refresh_group_options: bool) -> Result<HttpResponse, AppError> {
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let dirty = storage::is_dirty();

    let html = match all_groups.first() {
        Some(fallback) => dashboard::render_group_editor_response(
            fallback,
            &all_groups,
            &all_users,
            &stats,
            &known_perms,
            Some(&toast),
            true,
            refresh_group_options,
            dirty,
        ),
        None => dashboard::render_empty_editor_response(
            &all_groups,
            &all_users,
            &stats,
            Some(&toast),
            dirty,
        ),
    };
    Ok(HttpResponse::html(200, html))
}

fn handle_health(snapshot: &WebsiteSnapshot) -> Result<HttpResponse, AppError> {
    let stats = storage::stats()?;
    let json = format!(
        r#"{{"status":"ok","version":"{}","api":"{}","running":{},"active_connections":{},"requests_served":{},"dirty":{},"groups":{},"users":{},"nodes":{},"audit":{}}}"#,
        env!("CARGO_PKG_VERSION"),
        env!("PUMPKIN_API_FULL_VERSION"),
        snapshot.running,
        snapshot.active_connections,
        snapshot.requests_served,
        storage::is_dirty(),
        stats.group_count,
        stats.user_count,
        stats.total_nodes,
        stats.audit_count
    );
    Ok(HttpResponse::json(200, json))
}

fn render_groups_sidebar(query: &HashMap<String, String>) -> Result<HttpResponse, AppError> {
    let groups = storage::list_groups()?;
    let active = query.get("selected").map(String::as_str).unwrap_or("");
    Ok(HttpResponse::html(
        200,
        dashboard::render_group_list(&groups, active),
    ))
}

fn render_group_editor(name: &str, toast: Option<Toast>) -> Result<HttpResponse, AppError> {
    let group = storage::get_group(name)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let html = dashboard::render_group_editor_response(
        &group,
        &all_groups,
        &all_users,
        &stats,
        &known_perms,
        toast.as_ref(),
        true,
        false,
        storage::is_dirty(),
    );
    Ok(HttpResponse::html(200, html))
}

fn render_group_settings_modal(name: &str) -> Result<HttpResponse, AppError> {
    let group = storage::get_group(name)?;
    let all_groups = storage::list_groups()?;
    Ok(HttpResponse::html(
        200,
        dashboard::render_group_settings_body(&group, &all_groups),
    ))
}

fn handle_create_group(form: &HashMap<String, String>) -> Result<HttpResponse, AppError> {
    let name = form.get("name").map(String::as_str).unwrap_or("");
    let display_name = form.get("display_name").map(String::as_str).unwrap_or("");
    let weight = form
        .get("weight")
        .and_then(|w| w.trim().parse::<i32>().ok())
        .unwrap_or(10);

    let created = storage::create_group(name, display_name, weight)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::success(&format!("Group '{}' created", created.name));

    Ok(HttpResponse::html(
        200,
        dashboard::render_group_editor_response(
            &created,
            &all_groups,
            &all_users,
            &stats,
            &known_perms,
            Some(&toast),
            true,
            true,
            storage::is_dirty(),
        ),
    ))
}

fn handle_delete_group(name: &str) -> Result<HttpResponse, AppError> {
    storage::delete_group(name)?;
    render_fallback_editor(Toast::info(&format!("Deleted group '{name}'")), true)
}

fn handle_update_group_meta(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let display_name = form.get("display_name").map(String::as_str).unwrap_or("");
    let weight = form
        .get("weight")
        .and_then(|w| w.trim().parse::<i32>().ok())
        .unwrap_or(1);

    let updated = storage::update_group_meta(name, display_name, weight)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::success(&format!("Saved settings for '{}'", updated.name));

    let mut html = dashboard::render_group_editor_response(
        &updated,
        &all_groups,
        &all_users,
        &stats,
        &known_perms,
        Some(&toast),
        true,
        true,
        storage::is_dirty(),
    );
    html.push_str(&dashboard::render_group_settings_oob(&updated, &all_groups));
    Ok(HttpResponse::html(200, html))
}

fn handle_add_group_perm(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let nodes_raw = form.get("node").map(String::as_str).unwrap_or("");
    let value = form
        .get("value")
        .map(|v| v == "true" || v == "1" || v == "on")
        .unwrap_or(true);
    let context = form.get("context").map(String::as_str).unwrap_or("global");
    let expiry = form.get("expiry").cloned().filter(|s| !s.trim().is_empty());

    let (updated, added) =
        storage::upsert_group_permissions(name, nodes_raw, value, context, expiry)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast_msg = if added.len() == 1 {
        format!("Added node '{}' to '{}'", added[0], updated.name)
    } else {
        format!("Added {} nodes to '{}'", added.len(), updated.name)
    };
    let toast = Toast::success(&toast_msg);

    Ok(HttpResponse::html(
        200,
        dashboard::render_group_editor_response(
            &updated,
            &all_groups,
            &all_users,
            &stats,
            &known_perms,
            Some(&toast),
            true,
            false,
            storage::is_dirty(),
        ),
    ))
}

fn handle_toggle_group_perm(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let node = form.get("node").map(String::as_str).unwrap_or("");
    let context = form.get("context").map(String::as_str).unwrap_or("global");
    let updated = storage::toggle_group_permission(name, node, context)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::info(&format!("Toggled '{node}'"));

    Ok(HttpResponse::html(
        200,
        dashboard::render_group_editor_response(
            &updated,
            &all_groups,
            &all_users,
            &stats,
            &known_perms,
            Some(&toast),
            false,
            false,
            storage::is_dirty(),
        ),
    ))
}

fn handle_delete_group_perm(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let node = form.get("node").map(String::as_str).unwrap_or("");
    let context = form.get("context").map(String::as_str).unwrap_or("global");
    let updated = storage::remove_group_permission(name, node, context)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::info(&format!("Removed '{node}'"));

    Ok(HttpResponse::html(
        200,
        dashboard::render_group_editor_response(
            &updated,
            &all_groups,
            &all_users,
            &stats,
            &known_perms,
            Some(&toast),
            true,
            false,
            storage::is_dirty(),
        ),
    ))
}

fn handle_add_group_parent(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let parent = form.get("parent").map(String::as_str).unwrap_or("");
    let (updated, toast) = if parent.trim().is_empty() || parent.trim() == "__none__" {
        let g = storage::clear_group_parents(name)?;
        let msg = format!("Cleared inheritance for '{}' (<none>)", g.name);
        (g, Toast::info(&msg))
    } else {
        let g = storage::add_group_parent(name, parent)?;
        (g, Toast::success(&format!("Added parent '{parent}'")))
    };
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;

    let mut html = dashboard::render_group_editor_response(
        &updated,
        &all_groups,
        &all_users,
        &stats,
        &known_perms,
        Some(&toast),
        false,
        false,
        storage::is_dirty(),
    );
    html.push_str(&dashboard::render_group_settings_oob(&updated, &all_groups));
    Ok(HttpResponse::html(200, html))
}

fn handle_delete_group_parent(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let parent = form.get("parent").map(String::as_str).unwrap_or("");
    let updated = storage::remove_group_parent(name, parent)?;
    let all_groups = storage::list_groups()?;
    let all_users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::info(&format!("Removed parent '{parent}'"));

    let mut html = dashboard::render_group_editor_response(
        &updated,
        &all_groups,
        &all_users,
        &stats,
        &known_perms,
        Some(&toast),
        false,
        false,
        storage::is_dirty(),
    );
    html.push_str(&dashboard::render_group_settings_oob(&updated, &all_groups));
    Ok(HttpResponse::html(200, html))
}

fn render_users_sidebar(query: &HashMap<String, String>) -> Result<HttpResponse, AppError> {
    let users = storage::list_users()?;
    let active = query.get("selected").map(String::as_str).unwrap_or("");
    Ok(HttpResponse::html(
        200,
        dashboard::render_user_list(&users, active),
    ))
}

fn render_user_editor(name: &str, toast: Option<Toast>) -> Result<HttpResponse, AppError> {
    let user = storage::get_user(name)?;
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    Ok(HttpResponse::html(
        200,
        dashboard::render_user_editor_response(
            &user,
            &groups,
            &users,
            &stats,
            &known_perms,
            toast.as_ref(),
            true,
            storage::is_dirty(),
        ),
    ))
}

fn render_user_settings_modal(name: &str) -> Result<HttpResponse, AppError> {
    let user = storage::get_user(name)?;
    let all_groups = storage::list_groups()?;
    Ok(HttpResponse::html(
        200,
        dashboard::render_user_settings_body(&user, &all_groups),
    ))
}

fn handle_create_user(form: &HashMap<String, String>) -> Result<HttpResponse, AppError> {
    let username = form.get("username").map(String::as_str).unwrap_or("");
    let primary_group = form.get("primary_group").map(String::as_str).unwrap_or("");
    let created = storage::create_user(username, primary_group)?;
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::success(&format!("User '{}' created", created.username));

    Ok(HttpResponse::html(
        200,
        dashboard::render_user_editor_response(
            &created,
            &groups,
            &users,
            &stats,
            &known_perms,
            Some(&toast),
            true,
            storage::is_dirty(),
        ),
    ))
}

fn handle_delete_user(name: &str) -> Result<HttpResponse, AppError> {
    let removed_name = storage::delete_user(name)?;
    render_fallback_editor(Toast::info(&format!("Deleted user '{removed_name}'")), false)
}

fn handle_assign_user_group(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let group = form.get("group").map(String::as_str).unwrap_or("");
    let make_primary = form
        .get("primary")
        .map(|v| v == "true" || v == "1" || v == "on")
        .unwrap_or(false);
    let updated = storage::assign_user_group(name, group, make_primary)?;
    let toast = Toast::success(&format!("Assigned '{group}' to {}", updated.username));
    render_user_membership_response(&updated, toast)
}

fn handle_remove_user_group(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let group = form.get("group").map(String::as_str).unwrap_or("");
    let updated = storage::remove_user_group(name, group)?;
    let toast = Toast::info(&format!("Removed '{group}' from {}", updated.username));
    render_user_membership_response(&updated, toast)
}

fn handle_reorder_user_groups(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let groups_raw = form.get("groups").map(String::as_str).unwrap_or("");
    let updated = storage::reorder_user_groups(name, groups_raw)?;
    let primary_label = if updated.primary_group.is_empty() {
        "none"
    } else {
        &updated.primary_group
    };
    let toast = Toast::success(&format!(
        "Primary group for {} set to '{primary_label}'",
        updated.username
    ));
    render_user_membership_response(&updated, toast)
}

fn render_user_membership_response(
    updated: &crate::core::models::UserRecord,
    toast: Toast,
) -> Result<HttpResponse, AppError> {
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let mut html = dashboard::render_user_editor_response(
        updated,
        &groups,
        &users,
        &stats,
        &known_perms,
        Some(&toast),
        true,
        storage::is_dirty(),
    );
    html.push_str(&dashboard::render_user_settings_oob(updated, &groups));
    Ok(HttpResponse::html(200, html))
}

fn handle_add_user_perm(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let nodes_raw = form.get("node").map(String::as_str).unwrap_or("");
    let value = form
        .get("value")
        .map(|v| v == "true" || v == "1" || v == "on")
        .unwrap_or(true);
    let context = form.get("context").map(String::as_str).unwrap_or("global");
    let expiry = form.get("expiry").cloned().filter(|s| !s.trim().is_empty());

    let (updated, added) =
        storage::upsert_user_permissions(name, nodes_raw, value, context, expiry)?;
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast_msg = if added.len() == 1 {
        format!("Added '{}' to {}", added[0], updated.username)
    } else {
        format!("Added {} nodes to {}", added.len(), updated.username)
    };
    let toast = Toast::success(&toast_msg);

    Ok(HttpResponse::html(
        200,
        dashboard::render_user_editor_response(
            &updated,
            &groups,
            &users,
            &stats,
            &known_perms,
            Some(&toast),
            false,
            storage::is_dirty(),
        ),
    ))
}

fn handle_toggle_user_perm(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let node = form.get("node").map(String::as_str).unwrap_or("");
    let context = form.get("context").map(String::as_str).unwrap_or("global");
    let updated = storage::toggle_user_permission(name, node, context)?;
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::info(&format!("Toggled '{node}'"));

    Ok(HttpResponse::html(
        200,
        dashboard::render_user_editor_response(
            &updated,
            &groups,
            &users,
            &stats,
            &known_perms,
            Some(&toast),
            false,
            storage::is_dirty(),
        ),
    ))
}

fn handle_delete_user_perm(
    name: &str,
    form: &HashMap<String, String>,
) -> Result<HttpResponse, AppError> {
    let node = form.get("node").map(String::as_str).unwrap_or("");
    let context = form.get("context").map(String::as_str).unwrap_or("global");
    let updated = storage::remove_user_permission(name, node, context)?;
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    let stats = storage::stats()?;
    let known_perms = storage::known_permissions()?;
    let toast = Toast::info(&format!("Removed '{node}' from {}", updated.username));

    Ok(HttpResponse::html(
        200,
        dashboard::render_user_editor_response(
            &updated,
            &groups,
            &users,
            &stats,
            &known_perms,
            Some(&toast),
            false,
            storage::is_dirty(),
        ),
    ))
}

fn render_audit_panel() -> Result<HttpResponse, AppError> {
    let logs = storage::list_audit_logs()?;
    let groups = storage::list_groups()?;
    let users = storage::list_users()?;
    Ok(HttpResponse::html(
        200,
        dashboard::render_audit_response(&logs, &groups, &users),
    ))
}

fn parse_urlencoded(input: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in input.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
