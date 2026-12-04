use tracing::warn;
use wasip2::{
    io::streams::{InputStream, OutputStream, StreamError},
    sockets::{
        instance_network::instance_network,
        network::{ErrorCode, IpAddressFamily, IpSocketAddress, Ipv4SocketAddress},
        tcp::{ShutdownType, TcpSocket},
        tcp_create_socket::create_tcp_socket,
    },
};

use crate::{
    core::{config::PluginConfig, error::AppError},
    services::website::WebsiteSnapshot,
    web::router::{self, HttpRequest, HttpResponse},
};

/// Non-blocking HTTP/1.1 server driven by Pumpkin's server tick scheduler over WASI 0.2 TCP sockets.
pub struct HttpServer {
    listener: TcpSocket,
    config: PluginConfig,
    connections: Vec<ClientConn>,
}

struct ClientConn {
    // Drop streams before the underlying TcpSocket resource.
    input: InputStream,
    output: OutputStream,
    socket: TcpSocket,
    read_buf: Vec<u8>,
    write_buf: Option<Vec<u8>>,
    write_offset: usize,
    flushing: bool,
    idle_ticks: u64,
}

impl HttpServer {
    /// Creates, binds, and begins listening on the configured IPv4 address and `port`.
    pub fn bind(config: PluginConfig, port: u16) -> Result<Self, AppError> {
        let network = instance_network();
        let socket = create_tcp_socket(IpAddressFamily::Ipv4).map_err(|err| {
            AppError::Network(format!(
                "Failed to create TCP socket (check 'network.tcp.bind' permission): {err:?}"
            ))
        })?;

        let addr = IpSocketAddress::Ipv4(Ipv4SocketAddress {
            port,
            address: (
                config.bind_ip[0],
                config.bind_ip[1],
                config.bind_ip[2],
                config.bind_ip[3],
            ),
        });

        socket
            .start_bind(&network, addr)
            .map_err(|err| map_socket_err("bind", port, err))?;
        loop {
            match socket.finish_bind() {
                Ok(()) => break,
                Err(ErrorCode::WouldBlock) => socket.subscribe().block(),
                Err(err) => return Err(map_socket_err("finish_bind", port, err)),
            }
        }

        socket
            .start_listen()
            .map_err(|err| map_socket_err("listen", port, err))?;
        loop {
            match socket.finish_listen() {
                Ok(()) => break,
                Err(ErrorCode::WouldBlock) => socket.subscribe().block(),
                Err(err) => return Err(map_socket_err("finish_listen", port, err)),
            }
        }

        Ok(Self {
            listener: socket,
            config,
            connections: Vec::new(),
        })
    }

    /// Number of currently open HTTP client connections.
    pub fn active_count(&self) -> usize {
        self.connections.len()
    }

    /// Accepts pending connections and advances non-blocking reads/writes for one server tick.
    /// Returns the number of HTTP responses completed on this tick.
    pub fn poll_once(&mut self, snapshot: &WebsiteSnapshot) -> u64 {
        self.accept_pending();

        let mut completed_requests = 0_u64;
        let max_request_bytes = self.config.max_request_bytes;
        let idle_timeout = self.config.idle_timeout_ticks;

        let mut i = 0;
        while i < self.connections.len() {
            let (keep, completed) = step_connection(
                &mut self.connections[i],
                snapshot,
                max_request_bytes,
                idle_timeout,
            );
            if completed {
                completed_requests += 1;
            }
            if keep {
                i += 1;
            } else {
                let conn = self.connections.swap_remove(i);
                close_conn(conn);
            }
        }

        completed_requests
    }

    /// Closes all active client sockets and drops the listening socket.
    pub fn shutdown(mut self) {
        for conn in self.connections.drain(..) {
            close_conn(conn);
        }
        let _ = self.listener.shutdown(ShutdownType::Both);
        drop(self.listener);
    }

    fn accept_pending(&mut self) {
        for _ in 0..self.config.max_accepts_per_tick {
            if self.connections.len() >= self.config.max_connections {
                break;
            }
            match self.listener.accept() {
                Ok((socket, input, output)) => {
                    self.connections.push(ClientConn {
                        input,
                        output,
                        socket,
                        read_buf: Vec::with_capacity(2048),
                        write_buf: None,
                        write_offset: 0,
                        flushing: false,
                        idle_ticks: 0,
                    });
                }
                Err(ErrorCode::WouldBlock) => break,
                Err(ErrorCode::ConnectionAborted) => continue,
                Err(err) => {
                    warn!("[Perms] HTTP accept error: {err:?}");
                    break;
                }
            }
        }
    }
}

fn close_conn(conn: ClientConn) {
    let ClientConn {
        input,
        output,
        socket,
        ..
    } = conn;
    drop(input);
    drop(output);
    let _ = socket.shutdown(ShutdownType::Both);
    drop(socket);
}

fn step_connection(
    conn: &mut ClientConn,
    snapshot: &WebsiteSnapshot,
    max_request_bytes: usize,
    idle_timeout: u64,
) -> (bool, bool) {
    // 1. If we already have a response queued, advance writing/flushing.
    if conn.write_buf.is_some() {
        return advance_write(conn, idle_timeout);
    }

    // 2. Otherwise read available bytes non-blockingly.
    let mut made_progress = false;
    loop {
        match conn.input.read(4096) {
            Ok(chunk) if chunk.is_empty() => break,
            Ok(chunk) => {
                made_progress = true;
                if conn.read_buf.len() + chunk.len() > max_request_bytes {
                    queue_response(
                        conn,
                        HttpResponse::text(413, "Payload Too Large"),
                    );
                    return advance_write(conn, idle_timeout);
                }
                conn.read_buf.extend_from_slice(&chunk);
            }
            Err(StreamError::Closed) => {
                if conn.read_buf.is_empty() {
                    return (false, false);
                }
                break;
            }
            Err(StreamError::LastOperationFailed(err)) => {
                warn!("[Perms] HTTP input stream error: {}", err.to_debug_string());
                return (false, false);
            }
        }
    }

    if made_progress {
        conn.idle_ticks = 0;
    } else {
        conn.idle_ticks += 1;
        if conn.idle_ticks >= idle_timeout {
            return (false, false);
        }
    }

    match try_parse_http_request(&conn.read_buf) {
        ParseStatus::Incomplete => (true, false),
        ParseStatus::BadRequest(msg) => {
            queue_response(conn, HttpResponse::text(400, msg));
            advance_write(conn, idle_timeout)
        }
        ParseStatus::Complete(req) => {
            let response = router::handle(&req, snapshot);
            queue_response(conn, response);
            advance_write(conn, idle_timeout)
        }
    }
}

fn queue_response(conn: &mut ClientConn, response: HttpResponse) {
    conn.write_buf = Some(response.into_http1_bytes());
    conn.write_offset = 0;
    conn.flushing = false;
    conn.idle_ticks = 0;
}

fn advance_write(conn: &mut ClientConn, idle_timeout: u64) -> (bool, bool) {
    let Some(buf) = conn.write_buf.as_ref() else {
        return (false, false);
    };

    if !conn.flushing {
        while conn.write_offset < buf.len() {
            match conn.output.check_write() {
                Ok(0) => {
                    conn.idle_ticks += 1;
                    return (conn.idle_ticks < idle_timeout, false);
                }
                Ok(permit) => {
                    let remaining = buf.len() - conn.write_offset;
                    let chunk_len = remaining.min(permit as usize).min(4096);
                    let slice = &buf[conn.write_offset..conn.write_offset + chunk_len];
                    if let Err(err) = conn.output.write(slice) {
                        warn!("[Perms] HTTP output write error: {err:?}");
                        return (false, false);
                    }
                    conn.write_offset += chunk_len;
                    conn.idle_ticks = 0;
                }
                Err(StreamError::Closed) => return (false, false),
                Err(StreamError::LastOperationFailed(err)) => {
                    warn!("[Perms] HTTP check_write failed: {}", err.to_debug_string());
                    return (false, false);
                }
            }
        }

        if let Err(err) = conn.output.blocking_flush() {
            warn!("[Perms] HTTP flush failed: {err:?}");
            return (false, false);
        }
        conn.flushing = true;
        return (false, true);
    }

    (false, true)
}

enum ParseStatus {
    Incomplete,
    BadRequest(&'static str),
    Complete(HttpRequest),
}

fn try_parse_http_request(buf: &[u8]) -> ParseStatus {
    let Some(header_end) = find_subsequence(buf, b"\r\n\r\n") else {
        return ParseStatus::Incomplete;
    };

    let header_bytes = &buf[..header_end];
    let Ok(header_str) = std::str::from_utf8(header_bytes) else {
        return ParseStatus::BadRequest("Invalid UTF-8 in HTTP headers");
    };

    let mut lines = header_str.split("\r\n");
    let Some(request_line) = lines.next() else {
        return ParseStatus::BadRequest("Empty HTTP request line");
    };

    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(raw_target), Some(version)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return ParseStatus::BadRequest("Malformed HTTP request line");
    };

    if !version.starts_with("HTTP/1.") {
        return ParseStatus::BadRequest("Unsupported HTTP version");
    }

    let mut content_length = 0_usize;
    let mut is_htmx = false;

    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let val_trimmed = val.trim();
            if name_lower == "content-length" {
                content_length = match val_trimmed.parse::<usize>() {
                    Ok(n) => n,
                    Err(_) => return ParseStatus::BadRequest("Invalid Content-Length header"),
                };
            } else if name_lower == "hx-request" && val_trimmed.eq_ignore_ascii_case("true") {
                is_htmx = true;
            }
        }
    }

    let body_start = header_end + 4;
    if buf.len() < body_start + content_length {
        return ParseStatus::Incomplete;
    }

    let (raw_path, raw_query) = match raw_target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (raw_target, ""),
    };

    let body = buf[body_start..body_start + content_length].to_vec();

    ParseStatus::Complete(HttpRequest {
        method: method.to_ascii_uppercase(),
        path: raw_path.to_string(),
        query: raw_query.to_string(),
        is_htmx,
        body,
    })
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn map_socket_err(stage: &str, port: u16, err: ErrorCode) -> AppError {
    let hint = match err {
        ErrorCode::AddressInUse => format!("Port {port} is already in use"),
        ErrorCode::AccessDenied => {
            format!("Permission denied binding port {port} (ensure 'network.tcp.bind' is allowed)")
        }
        ErrorCode::AddressNotBindable => format!("Address is not bindable on port {port}"),
        other => format!("WASI socket error during {stage}: {other:?}"),
    };
    AppError::Network(hint)
}
