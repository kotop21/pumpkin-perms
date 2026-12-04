use std::collections::BTreeSet;

use pumpkin_plugin_api::{
    Context, Result, Server,
    command::{
        Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, CommandSuggestion,
        CommandSuggestions, ConsumedArgs, StringType, SuggestionRequest,
    },
    command_wit::Number,
    commands::{CommandHandler, CommandSuggestionHandler},
    text::{NamedColor, TextComponent},
};
use tracing::{info, warn};

use crate::{
    commands::{
        bind_command_permission, chat_prefix, clickable_url, empty_component,
        register_plugin_permissions, reply_app_error, reply_info, reply_success,
        require_group_permission, require_permission, success_prefix,
    },
    core::{
        error::AppError,
        models::{
            PERM_COMMAND_ADD, PERM_COMMAND_CHECK, PERM_COMMAND_DEL, PERM_COMMAND_INFO,
            PERM_COMMAND_SET, PERM_USE, PERM_WEB_RELOAD, PERM_WEB_START, PERM_WEB_STATUS,
            PERM_WEB_STOP, PLUGIN_PERMISSIONS,
        },
    },
    services::{storage, website},
};

struct PermsHelpHandler;
struct WebStartHandler {
    read_port_arg: bool,
}
struct WebStopHandler;
struct WebStatusHandler;
struct WebReloadHandler;
struct GroupAddHandler {
    read_primary_arg: bool,
}
struct GroupDelHandler;
struct GroupSetPrimaryHandler;
struct UserInfoHandler;
struct CheckPermHandler;

struct GroupSuggestionHandler;
struct UserSuggestionHandler;
struct NodeSuggestionHandler;

impl CommandHandler for PermsHelpHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_USE) {
            return Ok(0);
        }
        reply_info(&sender, "Usage: /perms <add|del|set|info|check|web> ...");
        reply_info(
            &sender,
            "  /perms add <group> <user> [true|false] | /perms del <group> <user> | /perms set <group> <user>",
        );
        reply_info(
            &sender,
            "  /perms info <user> | /perms check <user> <node> | /perms web <start [port]|stop|status|reload>",
        );
        Ok(1)
    }
}

impl CommandHandler for WebStartHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_WEB_START) {
            return Ok(0);
        }
        let port = if self.read_port_arg {
            let Ok(p) = parse_port_arg(&args).inspect_err(|err| reply_app_error(&sender, err)) else {
                return Ok(0);
            };
            Some(p)
        } else {
            None
        };

        let actor = sender.get_name();
        match website::start(&server, port) {
            Ok(started) => {
                info!(
                    "[Perms] Command '/perms web start' executed by '{actor}': listening on {} (port {})",
                    started.url, started.port
                );
                let msg = empty_component()
                    .add_child(chat_prefix())
                    .add_child(success_prefix())
                    .add_child(TextComponent::text("Web panel ").color_named(NamedColor::Green))
                    .add_child(
                        TextComponent::text("started")
                            .color_named(NamedColor::Green)
                            .bold(true),
                    )
                    .add_child(TextComponent::text(" at ").color_named(NamedColor::Green))
                    .add_child(clickable_url(&started.url));
                sender.send_message(msg);
                Ok(1)
            }
            Err(err) => {
                warn!("[Perms] Command '/perms web start' failed for '{actor}': {err}");
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandHandler for WebStopHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_WEB_STOP) {
            return Ok(0);
        }
        let actor = sender.get_name();
        match website::stop() {
            Ok(stopped) => {
                if let Err(err) = storage::flush() {
                    warn!("[Perms] Failed to flush storage after stopping web panel: {err}");
                }
                info!(
                    "[Perms] Command '/perms web stop' executed by '{actor}': stopped {} ({} requests)",
                    stopped.url, stopped.requests_served
                );
                let msg = empty_component()
                    .add_child(chat_prefix())
                    .add_child(success_prefix())
                    .add_child(TextComponent::text("Web panel ").color_named(NamedColor::Green))
                    .add_child(
                        TextComponent::text("stopped")
                            .color_named(NamedColor::Red)
                            .bold(true),
                    )
                    .add_child(
                        TextComponent::text(&format!(" ({})", stopped.url))
                            .color_named(NamedColor::Gray),
                    );
                sender.send_message(msg);
                Ok(1)
            }
            Err(err) => {
                warn!("[Perms] Command '/perms web stop' failed for '{actor}': {err}");
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandHandler for WebStatusHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_WEB_STATUS) {
            return Ok(0);
        }
        let status = match website::status() {
            Ok(s) => s,
            Err(err) => {
                reply_app_error(&sender, &err);
                return Ok(0);
            }
        };

        let msg = if let Some(url) = status.url {
            let mut base = empty_component()
                .add_child(chat_prefix())
                .add_child(TextComponent::text("Web panel: ").color_named(NamedColor::Aqua))
                .add_child(
                    TextComponent::text("RUNNING")
                        .color_named(NamedColor::Green)
                        .bold(true),
                )
                .add_child(TextComponent::text(" at ").color_named(NamedColor::Aqua))
                .add_child(clickable_url(&url))
                .add_child(
                    TextComponent::text(&format!(" | db={}", status.db_path))
                        .color_named(NamedColor::Aqua),
                );
            if storage::is_dirty() {
                base = base.add_child(
                    TextComponent::text(" | unsaved changes").color_named(NamedColor::Yellow),
                );
            }
            base
        } else {
            empty_component()
                .add_child(chat_prefix())
                .add_child(TextComponent::text("Web panel: ").color_named(NamedColor::Aqua))
                .add_child(
                    TextComponent::text("STOPPED")
                        .color_named(NamedColor::Red)
                        .bold(true),
                )
                .add_child(
                    TextComponent::text(&format!(" | db={}", status.db_path))
                        .color_named(NamedColor::Aqua),
                )
        };
        sender.send_message(msg);
        Ok(1)
    }
}

impl CommandHandler for WebReloadHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_WEB_RELOAD) {
            return Ok(0);
        }
        let Ok(stats) = storage::reload().inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };
        let status = match website::status() {
            Ok(s) => s,
            Err(err) => {
                reply_app_error(&sender, &err);
                return Ok(0);
            }
        };

        info!(
            "[Perms] Reloaded permission database: {} groups, {} users",
            stats.group_count, stats.user_count
        );

        let state_badge = if status.running {
            TextComponent::text("RUNNING")
                .color_named(NamedColor::Green)
                .bold(true)
        } else {
            TextComponent::text("STOPPED")
                .color_named(NamedColor::Red)
                .bold(true)
        };

        let msg = empty_component()
            .add_child(chat_prefix())
            .add_child(success_prefix())
            .add_child(TextComponent::text("Reloaded db.json ").color_named(NamedColor::Green))
            .add_child(TextComponent::text("(").color_named(NamedColor::Gray))
            .add_child(state_badge)
            .add_child(TextComponent::text(")").color_named(NamedColor::Gray));
        sender.send_message(msg);
        Ok(1)
    }
}

impl CommandHandler for GroupAddHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        let Ok(group) = parse_string_arg(&args, "group").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };
        if !require_group_permission(&sender, &server, PERM_COMMAND_ADD, &group) {
            return Ok(0);
        }
        let Ok(user) = parse_string_arg(&args, "user").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };
        let make_primary = if self.read_primary_arg {
            let Ok(b) = parse_bool_arg(&args, "primary").inspect_err(|err| reply_app_error(&sender, err)) else {
                return Ok(0);
            };
            b
        } else {
            false
        };

        let actor = sender.get_name();
        match storage::assign_user_group_persistent(&user, &group, make_primary, &actor) {
            Ok(updated) => {
                info!(
                    "[Perms] Command '/perms add {group} {} {make_primary}' by '{actor}'",
                    updated.username
                );
                if make_primary {
                    reply_success(
                        &sender,
                        &format!(
                            "Added '{group}' to {} and set as primary",
                            updated.username
                        ),
                    );
                } else {
                    reply_success(
                        &sender,
                        &format!(
                            "Added '{group}' to {} (primary: '{}')",
                            updated.username, updated.primary_group
                        ),
                    );
                }
                Ok(1)
            }
            Err(err) => {
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandHandler for GroupDelHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        let Ok(group) = parse_string_arg(&args, "group").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };
        if !require_group_permission(&sender, &server, PERM_COMMAND_DEL, &group) {
            return Ok(0);
        }
        let Ok(user) = parse_string_arg(&args, "user").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };

        let actor = sender.get_name();
        match storage::remove_user_group_persistent(&user, &group, &actor) {
            Ok(updated) => {
                info!("[Perms] Command '/perms del {group} {}' by '{actor}'", updated.username);
                let primary_label = if updated.primary_group.is_empty() {
                    "none"
                } else {
                    &updated.primary_group
                };
                reply_success(
                    &sender,
                    &format!(
                        "Removed '{group}' from {} (primary: '{primary_label}')",
                        updated.username
                    ),
                );
                Ok(1)
            }
            Err(err) => {
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandHandler for GroupSetPrimaryHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        let Ok(group) = parse_string_arg(&args, "group").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };
        if !require_group_permission(&sender, &server, PERM_COMMAND_SET, &group) {
            return Ok(0);
        }
        let Ok(user) = parse_string_arg(&args, "user").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };

        let actor = sender.get_name();
        match storage::assign_user_group_persistent(&user, &group, true, &actor) {
            Ok(updated) => {
                info!("[Perms] Command '/perms set {group} {}' by '{actor}'", updated.username);
                reply_success(
                    &sender,
                    &format!(
                        "Set primary group of {} to '{}'",
                        updated.username, updated.primary_group
                    ),
                );
                Ok(1)
            }
            Err(err) => {
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandHandler for UserInfoHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_COMMAND_INFO) {
            return Ok(0);
        }
        let Ok(user) = parse_string_arg(&args, "user").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };

        match storage::get_user(&user) {
            Ok(record) => {
                reply_info(
                    &sender,
                    &format!(
                        "User {} | primary='{}' | groups=[{}] | direct_nodes={}",
                        record.username,
                        record.primary_group,
                        record.groups.join(", "),
                        record.permissions.len()
                    ),
                );
                Ok(1)
            }
            Err(err) => {
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandHandler for CheckPermHandler {
    fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> std::result::Result<i32, CommandError> {
        if !require_permission(&sender, &server, PERM_COMMAND_CHECK) {
            return Ok(0);
        }
        let Ok(user) = parse_string_arg(&args, "user").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };
        let Ok(node) = parse_string_arg(&args, "node").inspect_err(|err| reply_app_error(&sender, err)) else {
            return Ok(0);
        };

        let online_player = server.get_player_by_name(&user);
        let world_name = online_player.as_ref().map(|p| p.get_world().get_name());

        match storage::resolve_permission(&user, None, &node, world_name.as_deref()) {
            Ok(Some((allowed, source))) => {
                let value_badge = if allowed {
                    TextComponent::text("true")
                        .color_named(NamedColor::Green)
                        .bold(true)
                } else {
                    TextComponent::text("false")
                        .color_named(NamedColor::Red)
                        .bold(true)
                };
                let msg = empty_component()
                    .add_child(chat_prefix())
                    .add_child(
                        TextComponent::text(&format!("Check {user} -> '{node}' = "))
                            .color_named(NamedColor::Aqua),
                    )
                    .add_child(value_badge)
                    .add_child(
                        TextComponent::text(&format!(" ({source})"))
                            .color_named(NamedColor::Gray),
                    );
                sender.send_message(msg);
                Ok(1)
            }
            Ok(None) => {
                let msg = empty_component()
                    .add_child(chat_prefix())
                    .add_child(
                        TextComponent::text(&format!("Check {user} -> '{node}' = "))
                            .color_named(NamedColor::Aqua),
                    )
                    .add_child(
                        TextComponent::text("UNSET")
                            .color_named(NamedColor::Aqua)
                            .bold(true),
                    )
                    .add_child(
                        TextComponent::text(" (uses server default)")
                            .color_named(NamedColor::Gray),
                    );
                sender.send_message(msg);
                Ok(1)
            }
            Err(err) => {
                reply_app_error(&sender, &err);
                Ok(0)
            }
        }
    }
}

impl CommandSuggestionHandler for GroupSuggestionHandler {
    fn suggest(
        &self,
        _sender: CommandSender,
        _server: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let prefix = request.remaining.to_ascii_lowercase();
        let values = storage::list_groups()
            .unwrap_or_default()
            .into_iter()
            .filter(|g| g.name.to_ascii_lowercase().starts_with(&prefix))
            .map(|g| CommandSuggestion {
                value: g.name,
                tooltip: Some(TextComponent::text(&format!(
                    "{} (weight {})",
                    g.display_name, g.weight
                ))),
            })
            .collect();

        CommandSuggestions {
            start: request.start,
            length: request.remaining.len() as u32,
            values,
        }
    }
}

impl CommandSuggestionHandler for UserSuggestionHandler {
    fn suggest(
        &self,
        _sender: CommandSender,
        server: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let prefix = request.remaining.to_ascii_lowercase();
        let mut names = BTreeSet::new();

        for player in server.get_all_players() {
            names.insert(player.get_name());
        }
        if let Ok(users) = storage::list_users() {
            for u in users {
                names.insert(u.username);
            }
        }

        let values = names
            .into_iter()
            .filter(|name| name.to_ascii_lowercase().starts_with(&prefix))
            .map(|name| CommandSuggestion {
                value: name,
                tooltip: None,
            })
            .collect();

        CommandSuggestions {
            start: request.start,
            length: request.remaining.len() as u32,
            values,
        }
    }
}

impl CommandSuggestionHandler for NodeSuggestionHandler {
    fn suggest(
        &self,
        _sender: CommandSender,
        _server: Server,
        request: SuggestionRequest,
    ) -> CommandSuggestions {
        let prefix = request.remaining.to_ascii_lowercase();
        let values = storage::known_permissions()
            .unwrap_or_default()
            .into_iter()
            .filter(|node| node.to_ascii_lowercase().contains(&prefix))
            .take(40)
            .map(|node| CommandSuggestion {
                value: node,
                tooltip: None,
            })
            .collect();

        CommandSuggestions {
            start: request.start,
            length: request.remaining.len() as u32,
            values,
        }
    }
}

fn parse_port_arg(args: &ConsumedArgs) -> std::result::Result<u16, AppError> {
    match args.get_value("port") {
        Arg::Num(Ok(Number::Int32(n))) => u16::try_from(n)
            .map_err(|_| AppError::Validation("Port must be between 1024 and 65535".into())),
        Arg::Num(Ok(Number::Int64(n))) => u16::try_from(n)
            .map_err(|_| AppError::Validation("Port must be between 1024 and 65535".into())),
        Arg::Num(Err(_)) => Err(AppError::Validation(
            "Port must be between 1024 and 65535".into(),
        )),
        _ => Err(AppError::Validation("Invalid port argument".into())),
    }
}

fn parse_string_arg(args: &ConsumedArgs, key: &str) -> std::result::Result<String, AppError> {
    match args.get_value(key) {
        Arg::Simple(s) | Arg::Msg(s) if !s.trim().is_empty() => Ok(s.trim().to_string()),
        _ => Err(AppError::Validation(format!("Missing or invalid '{key}' argument"))),
    }
}

fn parse_bool_arg(args: &ConsumedArgs, key: &str) -> std::result::Result<bool, AppError> {
    match args.get_value(key) {
        Arg::Bool(b) => Ok(b),
        _ => Err(AppError::Validation(format!("Invalid boolean '{key}' argument"))),
    }
}

fn build_web_branch() -> CommandNode {
    let start_node = CommandNode::literal("start")
        .then(
            CommandNode::argument("port", &ArgumentType::Integer((Some(1024), Some(65535))))
                .execute(WebStartHandler {
                    read_port_arg: true,
                }),
        )
        .execute(WebStartHandler {
            read_port_arg: false,
        });

    CommandNode::literal("web")
        .then(start_node)
        .then(CommandNode::literal("stop").execute(WebStopHandler))
        .then(CommandNode::literal("status").execute(WebStatusHandler))
        .then(CommandNode::literal("reload").execute(WebReloadHandler))
}

/// Registers the unified `/perms` command tree with tab-completion.
pub fn register(context: &Context) -> Result<()> {
    let word = ArgumentType::String(StringType::SingleWord);

    let add_branch = CommandNode::literal("add").then(
        CommandNode::argument("group", &word)
            .suggest(GroupSuggestionHandler)
            .then(
                CommandNode::argument("user", &word)
                    .suggest(UserSuggestionHandler)
                    .then(
                        CommandNode::argument("primary", &ArgumentType::Bool)
                            .execute(GroupAddHandler {
                                read_primary_arg: true,
                            }),
                    )
                    .execute(GroupAddHandler {
                        read_primary_arg: false,
                    }),
            ),
    );

    let del_branch = CommandNode::literal("del").then(
        CommandNode::argument("group", &word)
            .suggest(GroupSuggestionHandler)
            .then(
                CommandNode::argument("user", &word)
                    .suggest(UserSuggestionHandler)
                    .execute(GroupDelHandler),
            ),
    );

    let set_branch = CommandNode::literal("set").then(
        CommandNode::argument("group", &word)
            .suggest(GroupSuggestionHandler)
            .then(
                CommandNode::argument("user", &word)
                    .suggest(UserSuggestionHandler)
                    .execute(GroupSetPrimaryHandler),
            ),
    );

    let info_branch = CommandNode::literal("info").then(
        CommandNode::argument("user", &word)
            .suggest(UserSuggestionHandler)
            .execute(UserInfoHandler),
    );

    let check_branch = CommandNode::literal("check").then(
        CommandNode::argument("user", &word)
            .suggest(UserSuggestionHandler)
            .then(
                CommandNode::argument("node", &ArgumentType::String(StringType::Greedy))
                    .suggest(NodeSuggestionHandler)
                    .execute(CheckPermHandler),
            ),
    );

    let command = Command::new(
        &["perms".to_string(), "perm".to_string(), "p".to_string()],
        "Manage Pumpkin Perms groups, users, and web panel",
    )
    .then(add_branch)
    .then(del_branch)
    .then(set_branch)
    .then(info_branch)
    .then(check_branch)
    .then(build_web_branch())
    .execute(PermsHelpHandler);

    register_plugin_permissions(context, PLUGIN_PERMISSIONS)?;
    bind_command_permission(context, PERM_USE, command);
    Ok(())
}
