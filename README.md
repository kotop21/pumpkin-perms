<h1 align="center">Pumpkin Perms</h1>

<p align="center">
  Web-first permissions manager for Pumpkin (<code>pumpkin-perms</code>, runtime ID <code>perms</code>) with weighted groups, inheritance, per-world contexts, timed permissions, runtime node discovery, and an embedded HTMX + DaisyUI dashboard.
</p>

## Warnings & Limitations

- **Localhost only (`127.0.0.1`)**: The embedded HTTP server binds to `127.0.0.1` (default port `8080`, or `/perms web start <port>` with `1024–65535`) and has no built-in authentication. On a remote VPS, connect through an SSH tunnel (e.g. `ssh -L 8080:127.0.0.1:8080 user@host`).
- **CDN assets**: The Web UI loads DaisyUI, Tailwind CSS, and HTMX from public CDNs (`cdn.jsdelivr.net`, `unpkg.com`), so the admin browser requires internet access.
- **No chat/PAPI metadata**: Group prefixes, suffixes, and placeholder integrations are not included.
- **Supported contexts**: Only `global` and `world=<name>` contexts are supported.

## Runtime Overview

- **Commands**: `/perms`, `/perm`, `/p`
- **Permissions**: `perms:admin`, `perms:use`, `perms:group.<name>`, `perms:command.*`, `perms:web.*`
- **Config & Data**: `config/perms.toml` (`[perms]` section), `plugins/perms/` (or Pumpkin data dir), and `PERMS_*` environment overrides (`PERMS_BIND_IP`, `PERMS_PORT`, `PERMS_DATA_DIR`, `PERMS_MAX_AUDIT_ENTRIES`)

## Build

Requires Rust with the `wasm32-wasip2` target:

```sh
rustup target add wasm32-wasip2
cargo build --lib --release
```

Output `.wasm` plugin (or via `mise run build-release`):

```text
target/wasm32-wasip2/release/pumpkin-perms.wasm
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE) — Copyright 2026 Victor.
