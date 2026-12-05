# AGENTS.md — Development Guidelines for `pumpkin-perms` (`Pumpkin Perms` / `perms`)

This document defines the architectural, technical, UI, and Git workflow rules for `pumpkin-perms`. Every agent or contributor must follow these constraints when modifying the codebase.

### Naming Scheme
- **External Brand / Package**: **`Pumpkin Perms`**, package & repository **`pumpkin-perms`**, release artifact **`pumpkin-perms.wasm`**, Web UI and README title (`# Pumpkin Perms`).
- **Internal Runtime ID**: **`perms`** (`PluginMetadata.name = "perms"`), console log prefix **`[Perms]`**, commands **`/perms`**, **`/perm`**, **`/p`**, data/config locations **`plugins/perms/`** and **`config/perms.toml`**, permission namespace **`perms:*`**, **`perms:admin`**, **`perms:use`**, **`perms:group.<name>`** (Pumpkin enforces the `<plugin_id>:` colon prefix), and environment overrides **`PERMS_*`**.

---

## 1. Tech Stack & Target Environment

- **Language**: Rust (`edition = "2024"`).
- **Plugin Runtime Target**: WebAssembly Component Model **WASI 0.2** (`wasm32-wasip2`, **never** `wasm32-wasip3` — Pumpkin accepts WASI 0.2 components).
- **Pumpkin API Version Binding**: Driven solely by `pumpkin-plugin-api` in `Cargo.toml` / `Cargo.lock`. `build.rs` exposes `PUMPKIN_API_VERSION` and `PUMPKIN_API_FULL_VERSION` at compile time, while plugin version always comes from `CARGO_PKG_VERSION`.
- **Task Runner**: `mise` (`mise.toml`).
- **Local Debugging**: Native binary `dev-server` (`src/bin/dev_server.rs`) on `std::net::TcpListener` with `.env` support, requiring neither `.wasm` compilation nor a running Minecraft server.
- **Web UI**: **HTMX v2** + **DaisyUI v5** + **Tailwind CSS v4** (via CDN, minimal custom CSS).
- **Reference Docs**: Always verify exact signatures, events, and APIs against the installed `pumpkin-plugin-api` crate and official Pumpkin Plugin API documentation.

---

## 2. Architecture & Strict Separation of Concerns

The project follows a modular Bukkit-style structure where infrastructure, events, commands, domain logic, and the web layer are strictly separated:

- `src/lib.rs` — **Plugin entrypoint only**:
  - Module declarations (`mod` / `pub mod`);
  - `PumpkinPermsPlugin` and `PluginMetadata` (manifest `id = "perms"`, `authors = ["kotop21"]`, capabilities `network.tcp.bind` and `fs.write.data`);
  - Delegates `on_load` / `on_unload` to `events::on_load` / `events::on_unload`;
  - `pumpkin_plugin_api::register_plugin!(PumpkinPermsPlugin);`.
  - **Forbidden** in `lib.rs`: command handlers, event listeners, HTTP routes, business logic, or helpers.
- `src/events/` — **Event Manager** (`#[cfg(target_arch = "wasm32")]`):
  - Single `on_load` (`load.rs`) and `on_unload` (`unload.rs`);
  - Centralized listener registration in `events/mod.rs` (`register_events`);
  - **One event per file** (`server_load.rs`, `player_join.rs`, `player_permission_check.rs`, etc.).
- `src/commands/` — **Command Manager** (`#[cfg(target_arch = "wasm32")]`):
  - Centralized permission registration (`perms:*`, `perms:admin`, `perms:use`, `perms:group.*`, `perms:command.*`, `perms:web.*`, default `Op(4)`) and shared reply helpers in `commands/mod.rs`;
  - **One root command file** (`perms.rs` — `/perms`, `/perm`, `/p` bound to `perms:use`, subcommands `add`, `del`, `set`, `info`, `check`, `web` checking `perms:*` / `perms:group.<name>` with tab-completion; commands persist immediately, and chat replies start directly with `✔` success, `!` warn, `✖` error, or info without a `[Perms]` chat prefix).
  - Commands only parse arguments, call `services/`, log with `[Perms]`, and reply to the sender.
- `src/core/` — Pure domain layer decoupled from HTMX and Pumpkin commands:
  - `models.rs` — `PermsDatabase`, `Group`, `UserRecord`, `PermissionNode`, `AuditEntry`, `DashboardStats`, validators (`validate_group_name`, `validate_permission_node`, `validate_username`, `normalize_context`), and `parse_expiry_spec`;
  - `config.rs` — `PluginConfig` (`from_sources`, `load`, `load_with_env`; reads `config/perms.toml`, `<data_folder>/perms.toml`, `.env` in `dev-server`, and `PERMS_*` env vars; default `127.0.0.1:8080`);
  - `error.rs` — unified `AppError` mapping to HTTP statuses and `CommandError` (`cfg(target_arch = "wasm32")`).
- `src/services/` — Independent business logic:
  - `storage.rs` — CRUD over `db.json`, thread-safe `Mutex`, atomic `.tmp` + `fs::rename` writes, cycle detection, real `expires_at` pruning, and `known_permissions()` (`perms:*` + `db.json` nodes + runtime-discovered nodes in `discovered_permissions.json`);
  - `website.rs` — `WebsiteSnapshot` and WASM web server runtime (`init`, `start`, `stop`, `status`, `stop_on_unload`) polled via `SchedulerExt::schedule_repeating_task`.
- `src/web/` — HTTP & UI layer:
  - `http.rs` (`#[cfg(target_arch = "wasm32")]`) — non-blocking HTTP/1.1 server on WASI 0.2 sockets (`wasip2`);
  - `router.rs` — Axum-style router (`HttpRequest` -> `HttpResponse`), returning HTML/OOB fragments (`HX-Reswap: none` on HTMX errors) or JSON (`/health`);
  - `templates/layout.rs`, `templates/dashboard.rs` — HTML rendering with strict XSS escaping (`escape_html`, `encode_segment`).
- `src/bin/dev_server.rs` — native dev runner + interactive REPL (`start [port]`, `stop`, `status`, `save`, `reload`, `player join <name>`, `help`, `quit`).

---

## 3. WASM / WASI 0.2 Constraints (Mandatory)

1. **No `tokio` / `axum` / `actix-web` / `std::thread` in `.wasm`**:
   - In `Cargo.toml`, `pumpkin-plugin-api` and `wasip2` belong only under `[target.'cfg(target_arch = "wasm32")'.dependencies]`, while `tracing-subscriber` belongs only under `[target.'cfg(not(target_arch = "wasm32"))'.dependencies]`.
   - The HTTP server runs strictly non-blockingly inside Pumpkin's tick scheduler.
2. **Never recursively lock `std::sync::Mutex`**:
   - On `wasm32-wasip2`, re-locking an already-held `Mutex` on the same call stack panics (`cannot recursively acquire mutex`).
   - In `tick_server()`, take `HttpServer` out of `RUNTIME` and drop the lock before calling `server.poll_once(&snapshot)`.
   - `router::handle` receives `WebsiteSnapshot` and must never call `services::website`.
   - Public functions in `services::storage` must never call each other (to avoid re-locking `STORAGE`).
3. **WASI resource drop order**:
   - In `ClientConn`, child streams `InputStream` and `OutputStream` must be dropped strictly **before** parent `TcpSocket`.
4. **`cdylib` + `rlib` isolation**:
   - `Cargo.toml` sets `crate-type = ["cdylib", "rlib"]` so `dev-server` and `tests/integration.rs` link directly against the library crate.

---

## 4. Database (`db.json`) & Validation Rules

- **Initial State**: On first startup (when `db.json` is absent), initialize a database with **one empty `default` group** (`weight: 0`, no permissions, parents, users, or seed fixtures).
- **`default` Group Rules**:
  - `default` cannot be deleted (`storage::delete_group` rejects it; `Group Settings` shows `Protected Group`); its inheritance starts empty.
  - Group `prefix` and `suffix` fields are omitted everywhere (no PAPI/chat formatter).
  - New users receive `default` initially, and admins may remove `default` via `User Settings -> Group Memberships` (when all groups are removed, `primary_group` becomes empty and `resolve_permission` checks only the user's real groups).
- **Acyclic Inheritance**: `add_group_parent` must run `would_create_cycle` and reject cycles.
- **Validation**: Web ports must be `1024..=65535`; group IDs, permission nodes, and usernames are strictly validated before state mutation. `Context` only accepts `global` and `world=<name>`. `Expiry` (`30s`, `15m`, `2h`, `7d`, `2w`, etc.) computes a real UNIX timestamp `expires_at`, and expired nodes are automatically ignored and pruned.

---

## 5. Web UI Rules (HTMX + DaisyUI)

- **Branding**: Always use **`Pumpkin Perms`** (no third-party permission plugin names).
- **Styling**: Prefer stock **DaisyUI v5** classes (`drawer`, `navbar`, `menu`, `card`, `table`, `badge`, `modal`, `toast`, `dropdown`, `theme-controller`) without bloat.
- **No Badge Colors**: Groups have no color fields or badge color pickers.
- **Navbar & Notifications**:
  - Left: `Pumpkin Perms` title + `#save-actions` (`Save` + outline `Reset` -> `POST /discard`, shown **only** when `dirty == true`, guarded by `beforeunload`);
  - Right: `Audit Log` and theme dropdown covering **all 35 built-in DaisyUI themes** (persisted in `localStorage`);
  - Toasts (`#toast-region`) render top-right (`toast-end toast-top`).
- **Sidebar & Stats**:
  - Desktop sidebar toggle (`#sidebar-toggle-btn`) persists in `localStorage` (`pumpkin_sidebar_collapsed`) and collapses with `display: none` so the editor uses full width;
  - Stats (`Groups`, `Users`, `Nodes`) and section headers show left icons (`stroke="currentColor"`, `text-base-content/60`);
  - Joining players auto-register in `db.json` and `Users` (`PlayerJoinEvent`), with **no** online/offline tracking or status dot anywhere;
  - Strictly one active item (`menu-active`) at a time (cleared on `Audit Log` via `hx-swap-oob`);
  - List items show a settings gear button instead of an inline delete button;
  - `#create-user-primary-group` stays synced via `hx-swap-oob` when groups are created/deleted.
- **Settings Modals**:
  - Group Settings (`#group_settings_modal`): `{DisplayName} Settings` (capitalized, no `@name` badge), combining `Group Metadata` (Display Name, Weight), `Inheritance (Parents)` (no `<none>`, hidden entirely if no parents and no candidates), and `Delete Group`.
  - User Settings (`#user_settings_modal`): `{Username} Settings` (capitalized, no badge), combining `Group Memberships` (primary first as green `(Primary)` badge, others gray; drag-to-first-slot reorders via `POST /users/{user}/groups/reorder`; drag hint shown only when `> 1` group; add form shown only when candidates exist; entire section hidden if empty) and `Delete User`.
- **Deferred Web UI Audit Log**:
  - Web UI mutations buffer in `pending_audit` and flush to `Audit Log` (`db.json`) **only on `Save`**; `Reset` (`POST /discard`) discards them cleanly.
- **Unified `Nodes` Editors & XSS Safety**:
  - Group and user headers follow matching alignment/spacing (`gap-4 opacity-70`, no `·` separators); both tables are titled `Nodes` with columns `Node | Value | Expiry | Context | Action` and 3-state client sorting (`ppSortPermTable`, session-only);
  - Sticky bottom add bar (`render_bottom_add_bar`) supports multi-node chip input (`Space` / click), `<datalist>` context presets (`global`, `world=*`), and compact `Expiry` / `Context` / `Value` controls;
  - All user/stored text must pass through `escape_html` and URL segments through `encode_segment`.

---

## 6. Build, CI/CD & Dev Policy (`dev` vs `release`)

- **Rule #1 — `dev` by default**: Routine checks, tests, and local debugging run natively (`mise run check`, `mise run test`, `mise run dev`). For local server smoke-testing, prefer `mise run build-dev`.
- **Rule #2 — Do not rebuild/copy `.wasm` on every tiny edit**: Only rebuild `.wasm` when verifying in Pumpkin or when explicitly requested.
- **Rule #3 — `release` only when needed**: Size-optimized release builds (`mise run build-release`, `lto = true`, `opt-level = "s"`, `codegen-units = 1`, `strip = "debuginfo"`) run on explicit request or via tag CI.
- **GitHub Actions Workflows**:
  - `.github/workflows/ci.yml`: Runs on every branch push and pull request; executes native tests (`cargo test`), builds `wasm32-wasip2`, and prints plugin & `pumpkin-plugin-api` versions in the step summary.
  - `.github/workflows/release.yml`: Triggers on pushing a `v*` tag (`v1.0.0`, etc.), verifies `tag == v<Cargo.toml version>`, runs tests, builds release `pumpkin-perms.wasm` + `.sha256`, and **always creates a Draft GitHub Release** titled with the tag and `pumpkin-plugin-api` version, listing `## Build` info and `## Changes` (every commit subject with a clickable commit hash link).
- **Available `mise` tasks**:
  - `mise run check` — fast native typecheck without `.wasm` build;
  - `mise run test` — run isolated native integration tests (`tests/integration.rs`);
  - `mise run dev` — launch native `dev-server` (`http://127.0.0.1:8080`, supports `.env`);
  - `mise run build-dev` — fast incremental WASI 0.2 debug build;
  - `mise run build-release` — optimized WASI 0.2 release build;
  - `mise run set-api <ver>` — update `pumpkin-plugin-api` version in `Cargo.toml` and `Cargo.lock`;
  - `mise run release <ver>` — strip `v`, set `Cargo.toml` `version`, update `Cargo.lock`, run tests, commit `chore(release): v<ver>`, and create annotated tag `v<ver>`.

---

## 7. Git & Commit Conventions

- **Meaningful Conventional Commits**: Every commit message must clearly summarize *what* changed and *why* using Conventional Commits:
  - `feat(scope): ...` — new feature or capability
  - `fix(scope): ...` — bug fix
  - `refactor(scope): ...` — code restructuring without behavior change
  - `build(scope): ...` — Cargo, WASI target, or build script changes
  - `ci(scope): ...` — GitHub Actions workflows and automation
  - `docs(scope): ...` — README, AGENTS, CONTRIBUTING, NOTICE updates
  - `test(scope): ...` — test suite additions or improvements
  - `chore(scope): ...` — repo hygiene, `.gitignore`, formatting
- **Avoid vague titles**: Never commit generic messages like `"update"`, `"fix"`, `"wip"`, or `"changes"`, because tag release changelogs (`## Changes`) are generated directly from commit titles. Keep commits small, focused, and easy to revert.

---

## 8. Code Quality, Portability & Privacy

- Follow production-ready engineering: avoid duplicated logic, log clearly with `[Perms]` via `tracing` in runtime/console logs, and handle errors explicitly.
- **Zero machine/developer coupling**: Never store or commit external server plugin paths, OS home directories, private usernames/keys/tokens, hardcoded host triples (`<arch>-<os>-<env>`), or local build/runtime artifacts (`target/`, `dist/`, `dev-data/`, `.DS_Store`, `.env` are excluded via `.gitignore`).
