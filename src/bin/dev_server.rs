use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use pumpkin_perms::{
    core::config::PluginConfig,
    services::{storage, website::WebsiteSnapshot},
    web::router::{self, HttpRequest, HttpResponse},
};
use tracing::{error, info, warn};

struct DevHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
    url: String,
    requests_served: Arc<AtomicU64>,
    active_connections: Arc<AtomicU64>,
}

struct DevArgs {
    port: u16,
    port_set: bool,
    data_dir: String,
    autostart: bool,
}

fn main() {
    init_tracing();

    let args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => return,
        Err(msg) => {
            eprintln!("Error: {msg}");
            std::process::exit(2);
        }
    };

    let dotenv_vars = load_dotenv(".env");
    let mut config = PluginConfig::load_with_env(&args.data_dir, &dotenv_vars);
    if args.port_set {
        config.default_port = args.port;
    }
    let data_dir = config.data_dir.clone().unwrap_or(args.data_dir);

    if let Err(err) = storage::init(&data_dir, &config) {
        error!("[Perms] Failed to initialize storage: {err}");
        std::process::exit(1);
    }

    let db_path = storage::db_path_display().unwrap_or_else(|_| data_dir);
    info!("[Perms] Native dev-server ready (db: {db_path})");

    let active_server: Arc<Mutex<Option<DevHandle>>> = Arc::new(Mutex::new(None));

    if args.autostart {
        if let Err(err) = start_server(&active_server, &config, config.default_port) {
            error!("[Perms] Failed to autostart HTTP server: {err}");
        }
    }

    print_help();
    run_repl(&active_server, &config);

    stop_server(&active_server, true);
    if let Err(err) = storage::flush() {
        warn!("[Perms] Failed to flush db.json on exit: {err}");
    }
    info!("[Perms] Dev server exited cleanly.");
}

fn load_dotenv(path: &str) -> Vec<(String, String)> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                return None;
            }
            let cleaned = trimmed.strip_prefix("export ").unwrap_or(trimmed);
            let (k, v) = cleaned.split_once('=')?;
            let val = v.trim().trim_matches('"').trim_matches('\'');
            Some((k.trim().to_string(), val.to_string()))
        })
        .collect()
}

fn init_tracing() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let filter = env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string());
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .try_init();
    }
}

fn parse_args() -> Result<Option<DevArgs>, String> {
    let mut port = 8080_u16;
    let mut port_set = false;
    let mut data_dir = "dev-data".to_string();
    let mut autostart = true;

    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "Pumpkin Perms Native Dev Server (no .wasm build required)\n\n\
                     USAGE:\n  dev-server [--port <1024..65535>] [--data <dir>] [--no-autostart]"
                );
                return Ok(None);
            }
            "--port" => {
                let val = it.next().ok_or("Missing value for --port")?;
                port = val
                    .parse::<u16>()
                    .map_err(|_| format!("Invalid port '{val}'"))?;
                if port < 1024 {
                    return Err("Port must be between 1024 and 65535".into());
                }
                port_set = true;
            }
            "--data" => {
                data_dir = it.next().ok_or("Missing value for --data")?;
            }
            "--no-autostart" => {
                autostart = false;
            }
            other => {
                return Err(format!("Unknown argument '{other}' (try --help)"));
            }
        }
    }

    Ok(Some(DevArgs {
        port,
        port_set,
        data_dir,
        autostart,
    }))
}

fn run_repl(active_server: &Arc<Mutex<Option<DevHandle>>>, config: &PluginConfig) {
    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();

    loop {
        print!("dev> ");
        let _ = io::stdout().flush();

        let Some(Ok(line)) = lines.next() else {
            break;
        };

        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.is_empty() {
            continue;
        }

        match parts.as_slice() {
            ["start"] => {
                if let Err(err) = start_server(active_server, config, config.default_port) {
                    error!("{err}");
                }
            }
            ["start", raw_port] => match raw_port.parse::<u16>() {
                Ok(port) if port >= 1024 => {
                    if let Err(err) = start_server(active_server, config, port) {
                        error!("{err}");
                    }
                }
                _ => warn!("Invalid port '{raw_port}'. Expected integer in 1024..65535."),
            },
            ["stop"] => stop_server(active_server, false),
            ["status"] => print_status(active_server),
            ["save"] => match storage::save() {
                Ok(stats) => info!(
                    "Saved db.json ({} groups, {} users, {} nodes)",
                    stats.group_count, stats.user_count, stats.total_nodes
                ),
                Err(err) => error!("Save failed: {err}"),
            },
            ["reload"] => match storage::reload() {
                Ok(stats) => info!(
                    "Reloaded db.json ({} groups, {} users, {} nodes)",
                    stats.group_count, stats.user_count, stats.total_nodes
                ),
                Err(err) => error!("Reload failed: {err}"),
            },
            ["player", "join", name] => {
                let uuid = format!("dev-{name}");
                match storage::register_player(name, &uuid) {
                    Ok(()) => info!("Simulated player join: {name}"),
                    Err(err) => error!("Failed: {err}"),
                }
            }
            ["help"] => print_help(),
            ["quit"] | ["exit"] => break,
            _ => {
                warn!("Unknown command '{}'. Type 'help' for usage.", line.trim());
            }
        }
    }
}

fn print_help() {
    println!(
        "\nCommands:\n  \
         start [port]          Start local HTTP server (default port from --port)\n  \
         stop                  Stop local HTTP server\n  \
         status                Show server & database stats\n  \
         save                  Save pending Web UI changes to db.json\n  \
         reload                Reload db.json from disk\n  \
         player join <name>    Simulate PlayerJoinEvent in db.json\n  \
         help                  Show this help\n  \
         quit | exit           Shutdown cleanly\n"
    );
}

fn start_server(
    active_server: &Arc<Mutex<Option<DevHandle>>>,
    config: &PluginConfig,
    port: u16,
) -> Result<(), String> {
    let mut guard = active_server
        .lock()
        .map_err(|_| "Dev server mutex poisoned".to_string())?;
    if let Some(existing) = guard.as_ref() {
        return Err(format!("Server is already running at {}", existing.url));
    }

    let addr = format!("{}:{port}", config.host_string());
    let listener =
        TcpListener::bind(&addr).map_err(|err| format!("Failed to bind {addr}: {err}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|err| format!("Failed to configure nonblocking listener: {err}"))?;

    let url = format!("http://{addr}");
    let stop_flag = Arc::new(AtomicBool::new(false));
    let requests_served = Arc::new(AtomicU64::new(0));
    let active_connections = Arc::new(AtomicU64::new(0));

    let thread_stop = Arc::clone(&stop_flag);
    let thread_served = Arc::clone(&requests_served);
    let thread_active = Arc::clone(&active_connections);
    let thread_url = url.clone();
    let max_request_bytes = config.max_request_bytes;

    let join_handle = thread::Builder::new()
        .name("dev-http-accept".into())
        .spawn(move || {
            accept_loop(
                listener,
                thread_stop,
                thread_served,
                thread_active,
                thread_url,
                max_request_bytes,
            );
        })
        .map_err(|err| format!("Failed to spawn HTTP accept thread: {err}"))?;

    let stats = storage::stats().map_err(|e| e.to_string())?;
    info!(
        "Native web server started at {url} ({} groups, {} users)",
        stats.group_count, stats.user_count
    );

    *guard = Some(DevHandle {
        stop_flag,
        join_handle: Some(join_handle),
        url,
        requests_served,
        active_connections,
    });
    Ok(())
}

fn stop_server(active_server: &Arc<Mutex<Option<DevHandle>>>, silent_if_stopped: bool) {
    let Ok(mut guard) = active_server.lock() else {
        return;
    };
    let Some(mut handle) = guard.take() else {
        if !silent_if_stopped {
            warn!("Web server is not currently running");
        }
        return;
    };

    handle.stop_flag.store(true, Ordering::SeqCst);
    if let Some(jh) = handle.join_handle.take() {
        let _ = jh.join();
    }
    let served = handle.requests_served.load(Ordering::Relaxed);
    info!("Stopped native web server ({}; served {served} request(s))", handle.url);
}

fn print_status(active_server: &Arc<Mutex<Option<DevHandle>>>) {
    let stats = storage::stats();
    let db_path = storage::db_path_display().unwrap_or_else(|_| "unknown".into());
    let guard = active_server.lock().ok();
    let running = guard.as_ref().and_then(|g| g.as_ref());

    match (running, stats) {
        (Some(h), Ok(s)) => {
            info!(
                "RUNNING at {} | active={} | served={} | groups={} | users={} | nodes={} | db={}",
                h.url,
                h.active_connections.load(Ordering::Relaxed),
                h.requests_served.load(Ordering::Relaxed),
                s.group_count,
                s.user_count,
                s.total_nodes,
                db_path
            );
        }
        (None, Ok(s)) => {
            info!(
                "STOPPED | groups={} | users={} | nodes={} | db={}",
                s.group_count, s.user_count, s.total_nodes, db_path
            );
        }
        (_, Err(err)) => error!("Failed to query status: {err}"),
    }
}

fn accept_loop(
    listener: TcpListener,
    stop_flag: Arc<AtomicBool>,
    requests_served: Arc<AtomicU64>,
    active_connections: Arc<AtomicU64>,
    url: String,
    max_request_bytes: usize,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                let served = Arc::clone(&requests_served);
                let active = Arc::clone(&active_connections);
                let base_url = url.clone();
                thread::spawn(move || {
                    active.fetch_add(1, Ordering::Relaxed);
                    handle_connection(stream, &served, &active, &base_url, max_request_bytes);
                    active.fetch_sub(1, Ordering::Relaxed);
                });
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(15));
            }
            Err(err) => {
                warn!("Accept error: {err}");
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    requests_served: &AtomicU64,
    active_connections: &AtomicU64,
    url: &str,
    max_request_bytes: usize,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let response = match read_http_request(&mut stream, max_request_bytes) {
        Ok(Some(req)) => {
            let snapshot = WebsiteSnapshot {
                running: true,
                url: Some(url.to_string()),
                active_connections: active_connections.load(Ordering::Relaxed) as usize,
                requests_served: requests_served.load(Ordering::Relaxed),
            };
            let resp = router::handle(&req, &snapshot);
            info!("{} {} -> {} ({} bytes)", req.method, req.path, resp.status, resp.body.len());
            requests_served.fetch_add(1, Ordering::Relaxed);
            resp
        }
        Ok(None) => return,
        Err((status, msg)) => HttpResponse::text(status, msg),
    };

    let bytes = response.into_http1_bytes();
    let _ = stream.write_all(&bytes);
    let _ = stream.flush();
}

fn read_http_request(
    stream: &mut TcpStream,
    max_request_bytes: usize,
) -> Result<Option<HttpRequest>, (u16, &'static str)> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0_u8; 4096];

    let header_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) => {
                if buf.is_empty() {
                    return Ok(None);
                }
                return Err((400, "Incomplete HTTP request"));
            }
            Ok(n) => {
                if buf.len() + n > max_request_bytes {
                    return Err((413, "Payload Too Large"));
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
                    break pos;
                }
            }
            Err(err) => {
                warn!("Read error: {err}");
                return Err((400, "Socket read error"));
            }
        }
    };

    let (method, raw_path, raw_query, content_length, is_htmx) = {
        let header_str =
            std::str::from_utf8(&buf[..header_end]).map_err(|_| (400, "Invalid UTF-8 headers"))?;
        let mut lines = header_str.split("\r\n");
        let request_line = lines.next().ok_or((400, "Empty request line"))?;
        let mut parts = request_line.split_whitespace();
        let (Some(method), Some(raw_target), Some(version)) =
            (parts.next(), parts.next(), parts.next())
        else {
            return Err((400, "Malformed request line"));
        };
        if !version.starts_with("HTTP/1.") {
            return Err((400, "Unsupported HTTP version"));
        }

        let mut content_length = 0_usize;
        let mut is_htmx = false;
        for line in lines {
            if let Some((name, val)) = line.split_once(':') {
                let name_lower = name.trim().to_ascii_lowercase();
                let val_trimmed = val.trim();
                if name_lower == "content-length" {
                    content_length = val_trimmed
                        .parse::<usize>()
                        .map_err(|_| (400, "Invalid Content-Length"))?;
                } else if name_lower == "hx-request" && val_trimmed.eq_ignore_ascii_case("true") {
                    is_htmx = true;
                }
            }
        }

        let (raw_path, raw_query) = match raw_target.split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (raw_target.to_string(), String::new()),
        };

        (
            method.to_ascii_uppercase(),
            raw_path,
            raw_query,
            content_length,
            is_htmx,
        )
    };

    let body_start = header_end + 4;
    if body_start + content_length > max_request_bytes {
        return Err((413, "Payload Too Large"));
    }

    while buf.len() < body_start + content_length {
        match stream.read(&mut chunk) {
            Ok(0) => return Err((400, "Truncated HTTP body")),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return Err((400, "Failed reading HTTP body")),
        }
    }

    Ok(Some(HttpRequest {
        method,
        path: raw_path,
        query: raw_query,
        is_htmx,
        body: buf[body_start..body_start + content_length].to_vec(),
    }))
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
