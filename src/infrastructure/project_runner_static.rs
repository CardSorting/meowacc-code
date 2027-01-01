// [LAYER: INFRASTRUCTURE]
use meow_joy::infrastructure::project_discovery::bind_free_loopback_listener;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
const MAX_STATIC_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Handle for a running in-process sovereign HTTP static preview server.
/// Dropping or calling `shutdown()` releases the bound TCP socket immediately.
pub(crate) struct StaticServerHandle {
    pub addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
}

impl StaticServerHandle {
    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

impl Drop for StaticServerHandle {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

/// Starts the in-process sovereign HTTP static preview server confined strictly to `root_dir`.
pub(crate) fn start_static_preview_server<F>(
    root_dir: PathBuf,
    preferred_port: Option<u16>,
    on_log: F,
) -> Result<(StaticServerHandle, bool), String>
where
    F: Fn(String) + Send + Sync + 'static,
{
    let canonical_root = root_dir
        .canonicalize()
        .map_err(|e| format!("Invalid static preview root '{}': {e}", root_dir.display()))?;
    let (std_listener, reassigned) = bind_free_loopback_listener(preferred_port)?;
    let addr = std_listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect bound preview address: {e}"))?;
    let tokio_listener = TcpListener::from_std(std_listener)
        .map_err(|e| format!("Failed to attach async preview listener: {e}"))?;

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let root = Arc::new(canonical_root);
    let logger: Arc<dyn Fn(String) + Send + Sync> = Arc::new(on_log);

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                accept_res = tokio_listener.accept() => {
                    match accept_res {
                        Ok((stream, _peer)) => {
                            let root_clone = Arc::clone(&root);
                            let log_clone = Arc::clone(&logger);
                            tokio::spawn(async move {
                                handle_http_connection(stream, root_clone, log_clone).await;
                            });
                        }
                        Err(_) => {
                            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                        }
                    }
                }
            }
        }
    });

    Ok((StaticServerHandle { addr, shutdown_tx }, reassigned))
}

async fn handle_http_connection(
    mut stream: TcpStream,
    root: Arc<PathBuf>,
    logger: Arc<dyn Fn(String) + Send + Sync>,
) {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let read_deadline = std::time::Duration::from_secs(5);
    loop {
        match tokio::time::timeout(read_deadline, stream.read(&mut chunk)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= MAX_HTTP_HEADER_BYTES {
                    break;
                }
            }
            _ => return,
        }
    }

    let req_text = String::from_utf8_lossy(&buf);
    let first_line = req_text.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");

    if !matches!(method, "GET" | "HEAD") {
        let _ = write_http_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain; charset=utf-8",
            b"Method Not Allowed",
            false,
        )
        .await;
        return;
    }

    let path_only = raw_target.split(['?', '#']).next().unwrap_or("/");
    let decoded = percent_decode_path(path_only);
    let resolved = resolve_confined_static_path(&root, &decoded);

    match resolved {
        Ok(Some(file_path)) => {
            let meta = match tokio::fs::metadata(&file_path).await {
                Ok(m) if m.is_file() => m,
                _ => {
                    let _ = write_http_response(
                        &mut stream,
                        "404 Not Found",
                        "text/plain; charset=utf-8",
                        b"Not Found",
                        method == "HEAD",
                    )
                    .await;
                    return;
                }
            };
            if meta.len() > MAX_STATIC_FILE_BYTES {
                let _ = write_http_response(
                    &mut stream,
                    "413 Payload Too Large",
                    "text/plain; charset=utf-8",
                    b"Static asset exceeds 64 MiB preview limit",
                    method == "HEAD",
                )
                .await;
                return;
            }
            match tokio::fs::read(&file_path).await {
                Ok(body) => {
                    let mime = mime_for_path(&file_path);
                    let _ =
                        write_http_response(&mut stream, "200 OK", mime, &body, method == "HEAD")
                            .await;
                    logger(format!(
                        "[HTTP] {method} {path_only} -> 200 ({} B)\n",
                        body.len()
                    ));
                }
                Err(_) => {
                    let _ = write_http_response(
                        &mut stream,
                        "500 Internal Server Error",
                        "text/plain; charset=utf-8",
                        b"Failed to read file",
                        method == "HEAD",
                    )
                    .await;
                }
            }
        }
        Ok(None) => {
            let _ = write_http_response(
                &mut stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"Not Found",
                method == "HEAD",
            )
            .await;
            logger(format!("[HTTP] {method} {path_only} -> 404\n"));
        }
        Err(_) => {
            let _ = write_http_response(
                &mut stream,
                "403 Forbidden",
                "text/plain; charset=utf-8",
                b"Forbidden",
                method == "HEAD",
            )
            .await;
            logger(format!("[HTTP] {method} {path_only} -> 403\n"));
        }
    }
}

async fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store, no-cache, must-revalidate\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !head_only && !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn resolve_confined_static_path(root: &Path, decoded_path: &str) -> Result<Option<PathBuf>, ()> {
    if decoded_path.contains('\0') {
        return Err(());
    }
    let rel = decoded_path.trim_start_matches('/');
    let mut candidate = root.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(seg) => candidate.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(()),
        }
    }
    if candidate.is_dir() {
        candidate.push("index.html");
    }
    if !candidate.exists() {
        return Ok(None);
    }
    let canon = candidate.canonicalize().map_err(|_| ())?;
    if !canon.starts_with(root) {
        return Err(());
    }
    Ok(Some(canon))
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs" | "cjs") => "application/javascript; charset=utf-8",
        Some("json" | "map") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("wasm") => "application/wasm",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml; charset=utf-8",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        Some("pdf") => "application/pdf",
        _ => "application/octet-stream",
    }
}
