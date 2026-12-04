mod perms;

use pumpkin_plugin_api::{
    Context, Result, Server,
    command::{Command, CommandSender},
    permission::{Permission, PermissionChild, PermissionDefault, PermissionLevel},
    text::{NamedColor, TextComponent},
};
use tracing::info;

use crate::{
    core::{
        error::AppError,
        models::{PERM_USE, PluginPermissionSpec},
    },
    services::storage,
};

/// Registers all plugin commands and their permissions through a unified manager.
pub fn register_all(context: &Context) -> Result<()> {
    perms::register(context)?;
    info!("[Perms] CommandManager registered /perms (/perm, /p) command tree");
    Ok(())
}

/// Registers every permission node in `specs` with `OP(4)` default and records them in storage.
pub fn register_plugin_permissions(
    context: &Context,
    specs: &[PluginPermissionSpec],
) -> Result<()> {
    for spec in specs {
        let children = spec
            .children
            .iter()
            .map(|child| PermissionChild {
                node: (*child).to_string(),
                value: true,
            })
            .collect();
        context.register_permission(&Permission {
            node: spec.node.to_string(),
            description: spec.description.to_string(),
            default: PermissionDefault::Op(PermissionLevel::Four),
            children,
        })?;
        if let Err(err) = storage::record_registered_permission(spec.node) {
            return Err(err.to_string());
        }
    }
    Ok(())
}

/// Verifies that `sender` has `node` (or is console); otherwise sends a red error reply.
pub fn require_permission(sender: &CommandSender, server: &Server, node: &str) -> bool {
    if sender.is_console() || sender.has_permission(server, node) {
        return true;
    }
    reply_error(sender, &format!("Permission denied (missing '{node}')"));
    false
}

/// Verifies group-targeted permission (`cmd_node` or `perms.use` + `perms.group.<group>`).
pub fn require_group_permission(
    sender: &CommandSender,
    server: &Server,
    cmd_node: &str,
    group: &str,
) -> bool {
    let group_node = format!("perms.group.{}", group.trim().to_ascii_lowercase());
    if sender.is_console()
        || sender.has_permission(server, cmd_node)
        || (sender.has_permission(server, PERM_USE) && sender.has_permission(server, &group_node))
    {
        return true;
    }
    reply_error(
        sender,
        &format!("Permission denied (missing '{cmd_node}' or '{group_node}')"),
    );
    false
}

/// Binds an already-registered permission node to a root command.
pub fn bind_command_permission(context: &Context, permission_node: &str, command: Command) {
    context.register_command(command, permission_node);
}

/// Builds an unstyled root component so prefix formatting does not bleed into message text.
pub fn empty_component() -> TextComponent {
    TextComponent::text("")
}

/// Builds the `[Perms] ` prefix component for chat responses.
pub fn chat_prefix() -> TextComponent {
    TextComponent::text("[Perms] ")
        .color_named(NamedColor::Gold)
        .bold(true)
}

/// Builds a bold green `✔ ` prefix component for success messages.
pub fn success_prefix() -> TextComponent {
    TextComponent::text("✔ ")
        .color_named(NamedColor::Green)
        .bold(true)
}

/// Builds a bold yellow `! ` prefix component for warning messages.
pub fn warn_prefix() -> TextComponent {
    TextComponent::text("! ")
        .color_named(NamedColor::Yellow)
        .bold(true)
}

/// Builds a bold red `✖ ` prefix component for error messages.
pub fn error_prefix() -> TextComponent {
    TextComponent::text("✖ ")
        .color_named(NamedColor::Red)
        .bold(true)
}

/// Builds an underlined clickable URL component that opens the user's browser on click.
pub fn clickable_url(url: &str) -> TextComponent {
    TextComponent::text(url)
        .color_named(NamedColor::Aqua)
        .underlined(true)
        .click_open_url(url)
        .hover_show_text(TextComponent::text("Click to open Pumpkin Perms in browser"))
}

/// Appends `text` to `root`, styling any `(...)` segments in gray and keeping text non-bold.
pub fn append_colored_with_gray_parens(
    mut root: TextComponent,
    text: &str,
    base_color: NamedColor,
) -> TextComponent {
    let mut rest = text;
    while let Some(open_idx) = rest.find('(') {
        if open_idx > 0 {
            root = root.add_child(TextComponent::text(&rest[..open_idx]).color_named(base_color));
        }
        let after_open = &rest[open_idx..];
        if let Some(close_rel) = after_open.find(')') {
            let end_idx = open_idx + close_rel + 1;
            root = root.add_child(
                TextComponent::text(&rest[open_idx..end_idx]).color_named(NamedColor::Gray),
            );
            rest = &rest[end_idx..];
        } else {
            root = root.add_child(TextComponent::text(after_open).color_named(base_color));
            rest = "";
            break;
        }
    }
    if !rest.is_empty() {
        root = root.add_child(TextComponent::text(rest).color_named(base_color));
    }
    root
}

/// Sends a green success message prefixed by `[Perms] ✔ ` (with any `(...)` in gray).
pub fn reply_success(sender: &CommandSender, text: &str) {
    let root = empty_component()
        .add_child(chat_prefix())
        .add_child(success_prefix());
    sender.send_message(append_colored_with_gray_parens(
        root,
        text,
        NamedColor::Green,
    ));
}

/// Sends a yellow warning message prefixed by `[Perms] ! ` (with any `(...)` in gray).
pub fn reply_warn(sender: &CommandSender, text: &str) {
    let root = empty_component()
        .add_child(chat_prefix())
        .add_child(warn_prefix());
    sender.send_message(append_colored_with_gray_parens(
        root,
        text,
        NamedColor::Yellow,
    ));
}

/// Sends a red error message prefixed by `[Perms] ✖ ` (with any `(...)` in gray).
pub fn reply_error(sender: &CommandSender, text: &str) {
    let root = empty_component()
        .add_child(chat_prefix())
        .add_child(error_prefix());
    sender.send_message(append_colored_with_gray_parens(
        root,
        text,
        NamedColor::Red,
    ));
}

/// Routes domain errors to either warning (`!`) or error (`✖`) chat formatting.
pub fn reply_app_error(sender: &CommandSender, err: &AppError) {
    match err {
        AppError::State(msg) | AppError::Conflict(msg) => reply_warn(sender, msg),
        other => reply_error(sender, &other.to_string()),
    }
}

/// Sends an aqua informational message prefixed by `[Perms] ` (with any `(...)` in gray).
pub fn reply_info(sender: &CommandSender, text: &str) {
    let root = empty_component().add_child(chat_prefix());
    sender.send_message(append_colored_with_gray_parens(root, text, NamedColor::Aqua));
}
