#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod local_terminal;
mod commands;
mod ai;
mod gateway;
mod agent_transport;
mod agent_shell;

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use orbit_core::desktop::{DesktopCore, ServerInput, ServerSummary, FileEntry, TransferRequest, TemporaryConnectionInput};
use orbit_core::plugins::PluginWebviewAssetResult;
use serde::Serialize;
use tauri::{http, ipc::Channel, Emitter, Manager, State};

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum TerminalEvent {
    Data { bytes: Vec<u8> },
    Closed,
}

#[derive(Default)]
struct Flow {
    state: Mutex<(usize, bool)>,
    ready: Condvar,
}

impl Flow {
    fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.1 = true;
            self.ready.notify_all();
        }
    }

    fn send(&self, channel: &Channel<TerminalEvent>, bytes: &[u8]) {
        let Ok(mut state) = self.state.lock() else { return };
        while state.0 >= 256 * 1024 && !state.1 {
            let Ok(next) = self.ready.wait(state) else { return };
            state = next;
        }
        if state.1 { return; }
        state.0 += bytes.len();
        drop(state);
        if channel.send(TerminalEvent::Data { bytes: bytes.to_vec() }).is_err() {
            self.stop();
        }
    }
}

struct Connection {
    flow: Arc<Flow>,
    session: Option<String>,
}

struct AppState {
    core: Arc<DesktopCore>,
    connections: Mutex<HashMap<String, Connection>>,
    locals: Mutex<HashMap<String, Arc<local_terminal::LocalTerminal>>>,
}

fn error(value: impl std::fmt::Display) -> String { value.to_string() }

#[tauri::command]
async fn servers(state: State<'_, AppState>) -> Result<Vec<ServerSummary>, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.servers().map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn add_server(state: State<'_, AppState>, input: ServerInput) -> Result<String, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.add_server(&input).map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn delete_server(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.delete_server(&id).map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn connect(state: State<'_, AppState>, token: String, server_id: String, output: Channel<TerminalEvent>, temporary: Option<TemporaryConnectionInput>) -> Result<String, String> {
    let flow = Arc::new(Flow::default());
    {
        let mut connections = state.connections.lock().map_err(error)?;
        if connections.contains_key(&token) { return Err("连接已存在".into()); }
        connections.insert(token.clone(), Connection { flow: flow.clone(), session: None });
    }
    if server_id == "__local__" {
        let local_flow = flow.clone();
        let result = tauri::async_runtime::spawn_blocking(move || local_terminal::LocalTerminal::start(local_flow, output)).await.map_err(error).and_then(|result| result);
        let mut connections = state.connections.lock().map_err(error)?;
        return match result {
            Ok(local) => {
                if let Some(connection) = connections.get_mut(&token) {
                    let id = format!("local:{}", token);
                    state.locals.lock().map_err(error)?.insert(id.clone(), Arc::new(local));
                    connection.session = Some(id.clone());
                    Ok(id)
                } else { flow.stop(); local.stop(); Err("连接已取消".into()) }
            }
            Err(message) => { connections.remove(&token); flow.stop(); Err(message) }
        };
    }
    let core = state.core.clone();
    let data_flow = flow.clone();
    let closed_output = output.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let data = Box::new(move |_: &str, bytes: &[u8]| data_flow.send(&output, bytes));
        let closed = Box::new(move |_: &str| { let _ = closed_output.send(TerminalEvent::Closed); });
        match temporary {
            Some(input) => core.connect_temporary(input, data, closed),
            None => core.connect(&server_id, data, closed),
        }.map_err(error)
    }).await.map_err(error).and_then(|result| result);
    let mut connections = state.connections.lock().map_err(error)?;
    match result {
        Ok(session) => {
            if let Some(connection) = connections.get_mut(&token) {
                connection.session = Some(session.clone());
                Ok(session)
            } else {
                drop(connections);
                flow.stop();
                let _ = state.core.disconnect(&session);
                Err("连接已取消".into())
            }
        }
        Err(message) => {
            connections.remove(&token);
            flow.stop();
            Err(message)
        }
    }
}

#[tauri::command]
fn acknowledge(state: State<'_, AppState>, token: String, bytes: usize) -> Result<(), String> {
    if let Some(connection) = state.connections.lock().map_err(error)?.get(&token) {
        let mut flow = connection.flow.state.lock().map_err(error)?;
        flow.0 = flow.0.saturating_sub(bytes);
        connection.flow.ready.notify_all();
    }
    Ok(())
}

#[tauri::command]
async fn disconnect(state: State<'_, AppState>, token: String) -> Result<(), String> {
    let connection = state.connections.lock().map_err(error)?.remove(&token);
    if let Some(connection) = connection {
        connection.flow.stop();
        if let Some(id) = connection.session {
            if let Some(local) = state.locals.lock().map_err(error)?.remove(&id) { local.stop(); return Ok(()); }
            let core = state.core.clone();
            tauri::async_runtime::spawn_blocking(move || core.disconnect(&id).map_err(error)).await.map_err(error)??;
        }
    }
    Ok(())
}

#[tauri::command]
async fn terminal_write(state: State<'_, AppState>, id: String, bytes: Vec<u8>) -> Result<(), String> {
    let local = state.locals.lock().map_err(error)?.get(&id).cloned();
    if let Some(local) = local { return tauri::async_runtime::spawn_blocking(move || local.write(&bytes)).await.map_err(error)?; }
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.write(&id, &bytes).map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn resize(state: State<'_, AppState>, id: String, cols: u32, rows: u32) -> Result<(), String> {
    if cols == 0 || rows == 0 || cols > 1000 || rows > 1000 { return Err("终端尺寸无效".into()); }
    let local = state.locals.lock().map_err(error)?.get(&id).cloned();
    if let Some(local) = local { return tauri::async_runtime::spawn_blocking(move || local.resize(cols, rows)).await.map_err(error)?; }
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.resize(&id, cols, rows).map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn resolve_host_key(state: State<'_, AppState>, id: String, trust: bool) -> Result<(), String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.resolve_host_key(&id, trust).map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn files(state: State<'_, AppState>, server_id: String, path: String) -> Result<Vec<FileEntry>, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.files(&server_id, &path).map_err(error)).await.map_err(error)?
}

#[tauri::command]
fn reserve_transfer(state: State<'_, AppState>) -> Result<String, String> { state.core.reserve_transfer().map_err(error) }

#[tauri::command]
fn cancel_transfer(state: State<'_, AppState>, id: String) -> Result<(), String> { state.core.cancel_transfer(&id).map_err(error) }

#[tauri::command]
async fn transfer(state: State<'_, AppState>, request: TransferRequest, progress: Channel<(u64, u64)>) -> Result<(), String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.transfer(&request, Box::new(move |done, total| { let _ = progress.send((done, total)); })).map_err(error)).await.map_err(error)?
}

#[tauri::command]
async fn transfer_dir_packed(state: State<'_, AppState>, id: String, server_id: String, local_path: String, remote_path: String, upload: bool, progress: Channel<(u64, u64)>) -> Result<(), String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.transfer_dir_packed(&id, &server_id, &local_path, &remote_path, upload, Box::new(move |done, total| { let _ = progress.send((done, total)); })).map_err(error)).await.map_err(error)?
}

fn validate_plugin_open_path(plugins_dir: &std::path::Path, path: &str) -> Result<std::path::PathBuf, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("目标路径无效".into());
    }
    let data_root = std::fs::canonicalize(plugins_dir.join(".data"))
        .map_err(|_| "插件数据目录不存在".to_string())?;
    let target = std::fs::canonicalize(trimmed).map_err(|_| "目标文件不存在".to_string())?;
    if !target.is_file() {
        return Err("目标路径不是普通文件".into());
    }
    if !target.starts_with(&data_root) {
        return Err("安全边界拒绝：仅允许打开插件数据目录内的文件".into());
    }
    Ok(target)
}

#[cfg(any(windows, test))]
fn strip_windows_verbatim_prefix(path: &std::path::Path) -> std::path::PathBuf {
    let raw = path.to_string_lossy();
    if raw
        .as_bytes()
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(br"\\?\UNC\"))
    {
        std::path::PathBuf::from(format!(r"\\{}", &raw[8..]))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        std::path::PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

#[tauri::command]
fn open_local_path(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let safe_path = validate_plugin_open_path(state.core.plugins_dir(), &path)?;
    #[cfg(windows)]
    {
        let explorer_path = strip_windows_verbatim_prefix(&safe_path);
        std::process::Command::new("explorer").arg(&explorer_path).spawn().map_err(error)?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&safe_path).spawn().map_err(error)?;
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&safe_path).spawn().map_err(error)?;
    }
    Ok(())
}

fn validate_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err("URL 无效".into());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL 包含非法字符".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err("仅允许打开 http/https 链接".into());
    }
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    validate_external_url(&url)?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer").arg(url.trim()).spawn().map_err(error)?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url.trim()).spawn().map_err(error)?;
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(url.trim()).spawn().map_err(error)?;
    }
    Ok(())
}

fn parse_plugin_uri(host: Option<&str>, path: &str) -> Option<(String, String)> {
    let trimmed_path = path.trim_start_matches('/');
    let use_path_plugin_id = match host {
        None => true,
        Some(h) if h.is_empty() => true,
        Some(h) if h.eq_ignore_ascii_case("orbit-plugin.localhost") || h.eq_ignore_ascii_case("localhost") => true,
        Some(_) => false,
    };
    if use_path_plugin_id {
        if trimmed_path.is_empty() {
            return None;
        }
        let mut parts = trimmed_path.splitn(2, '/');
        let plugin_id = parts.next()?.trim();
        if plugin_id.is_empty() {
            return None;
        }
        let rel = parts.next().unwrap_or("").to_string();
        Some((plugin_id.to_string(), rel))
    } else {
        let plugin_id = host?.trim();
        if plugin_id.is_empty() {
            return None;
        }
        Some((plugin_id.to_string(), trimmed_path.to_string()))
    }
}

fn mime_type_for_path(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

fn plugin_webview_csp() -> &'static str {
    "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; form-action 'none'; base-uri 'none'; frame-src 'none'; frame-ancestors 'self' http://tauri.localhost https://tauri.localhost tauri://localhost http://127.0.0.1:1420;"
}

fn inject_orbit_bridge_html(html: &str) -> String {
    let bridge = r#"<script>
(function(){
  if (window.orbit && window.__orbitBridgeInstalled) return;
  window.__orbitBridgeInstalled = true;
  var token = new URLSearchParams(window.location.search).get('__orbit_token') || '';
  var pending = new Map();
  var seq = 0;
  var currentTheme = {};
  window.addEventListener('message', function(event) {
    if (event.source !== window.parent) return;
    var data = event.data;
    if (!data || data.__orbitBridge !== true || data.token !== token) return;
    if (data.kind === 'resolve') {
      var entry = pending.get(data.id);
      if (!entry) return;
      pending.delete(data.id);
      if (data.ok) entry.resolve(data.payload);
      else entry.reject(new Error(typeof data.payload === 'string' ? data.payload : JSON.stringify(data.payload)));
      return;
    }
    if (data.kind === 'theme') {
      currentTheme = data.theme || currentTheme;
      window.dispatchEvent(new CustomEvent('orbit:theme', { detail: currentTheme }));
    }
  });
  function post(msg) {
    window.parent.postMessage(Object.assign({ __orbitBridge: true, token: token }, msg), '*');
  }
  window.orbit = {
    call: function(method, params) {
      return new Promise(function(resolve, reject) {
        var id = 'r-' + (++seq);
        pending.set(id, { resolve: resolve, reject: reject });
        post({ id: id, kind: 'rpc', method: String(method || ''), params: params || {} });
      });
    },
    copyText: function(text) {
      return new Promise(function(resolve, reject) {
        var id = 'c-' + (++seq);
        pending.set(id, { resolve: resolve, reject: reject });
        post({ id: id, kind: 'clipboard_write', text: String(text || '') });
      });
    },
    readClipboard: function() {
      return new Promise(function(resolve, reject) {
        var id = 'p-' + (++seq);
        pending.set(id, { resolve: resolve, reject: reject });
        post({ id: id, kind: 'clipboard_read' });
      });
    },
    getTheme: function() {
      return currentTheme;
    }
  };
  document.addEventListener('click', function(event) {
    var el = event.target && event.target.closest ? event.target.closest('a[href]') : null;
    if (!el) return;
    var href = el.getAttribute('href') || '';
    if (/^https?:\/\//i.test(href)) {
      event.preventDefault();
      post({ kind: 'open_external', url: href });
    }
  }, true);
  post({ kind: 'ready' });
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', function() { post({ kind: 'ready' }); }, { once: true });
  }
})();
</script>"#;
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.find("<head") {
        if let Some(close_rel) = lower[pos..].find('>') {
            let insert_at = pos + close_rel + 1;
            let mut out = String::with_capacity(html.len() + bridge.len());
            out.push_str(&html[..insert_at]);
            out.push_str(bridge);
            out.push_str(&html[insert_at..]);
            return out;
        }
    }
    format!("{bridge}{html}")
}

fn plugin_http_response(status: u16, content_type: &str, body: Vec<u8>) -> http::Response<Vec<u8>> {
    http::Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-cache")
        .header("Content-Security-Policy", plugin_webview_csp())
        .body(body)
        .unwrap_or_else(|_| http::Response::new(b"Internal Error".to_vec()))
}

#[tauri::command]
async fn request(state: State<'_, AppState>, action: String, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let core = state.core.clone();
    tauri::async_runtime::spawn_blocking(move || core.request(&action, args).map_err(|error| format!("{error:#}"))).await.map_err(error)?
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_uri_scheme_protocol("orbit-plugin", |ctx, req| {
            let uri = req.uri();
            let Some((plugin_id, rel_path)) = parse_plugin_uri(uri.host(), uri.path()) else {
                return plugin_http_response(400, "text/plain; charset=utf-8", b"Bad Plugin URI".to_vec());
            };
            let state = ctx.app_handle().state::<AppState>();
            match state.core.resolve_plugin_webview_asset(&plugin_id, &rel_path) {
                Ok(PluginWebviewAssetResult::Found(asset)) => {
                    let mime = mime_type_for_path(&asset.path);
                    let body = if mime.starts_with("text/html") {
                        match String::from_utf8(asset.bytes) {
                            Ok(html) => inject_orbit_bridge_html(&html).into_bytes(),
                            Err(err) => err.into_bytes(),
                        }
                    } else {
                        asset.bytes
                    };
                    plugin_http_response(200, mime, body)
                }
                Ok(PluginWebviewAssetResult::Forbidden(msg)) => {
                    plugin_http_response(403, "text/plain; charset=utf-8", msg.into_bytes())
                }
                Ok(PluginWebviewAssetResult::NotFound) => {
                    plugin_http_response(404, "text/plain; charset=utf-8", b"Not Found".to_vec())
                }
                Err(err) => {
                    plugin_http_response(500, "text/plain; charset=utf-8", format!("{err:#}").into_bytes())
                }
            }
        })
        .setup(|app| {
            let directory = app.path().app_local_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            let core = Arc::new(DesktopCore::new(&directory.join("orbit.db").to_string_lossy())?);
            let handle = app.handle().clone();
            core.on_host_key(Arc::new(move |json| {
                if let Ok(payload) = serde_json::from_str::<serde_json::Value>(&json) {
                    let _ = handle.emit("host-key", payload);
                }
            }))?;
            app.manage(Arc::new(gateway::Gateway::new(core.clone(), app.handle().clone())?));
            app.manage(ai::Requests::default());
            app.manage(Arc::new(commands::Jobs::default()));
            app.manage(AppState { core, connections: Mutex::new(HashMap::new()), locals: Mutex::new(HashMap::new()) });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![commands::command_start, commands::command_poll, commands::command_cancel, commands::command_release, commands::sync_remote, gateway::gateway_snapshot, gateway::gateway_approve, gateway::gateway_revoke, gateway::gateway_expose, gateway::gateway_expose_batch, gateway::gateway_save_plugin_policy, gateway::gateway_enable, gateway::gateway_redact_secrets, ai::ai_config, ai::ai_save_config, ai::ai_chat, ai::ai_cancel, open_local_path, open_external_url, request, servers, add_server, delete_server, connect, acknowledge, disconnect, terminal_write, resize, resolve_host_key, files, reserve_transfer, cancel_transfer, transfer, transfer_dir_packed])
        .build(tauri::generate_context!())
        .expect("无法启动 Hostwren");
    app.run(|app, event| {
        if let tauri::RunEvent::Exit = event {
            let state = app.state::<AppState>();
            if let Ok(connections) = state.connections.lock() {
                for connection in connections.values() { connection.flow.stop(); }
            }
            if let Ok(mut locals) = state.locals.lock() { for local in locals.values() { local.stop(); } locals.clear(); }
            app.state::<Arc<gateway::Gateway>>().stop();
            if let Ok(jobs) = app.state::<Arc<commands::Jobs>>().0.lock() { for job in jobs.values() { job.cancel(); } }
            state.core.shutdown();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn closing_terminal_releases_a_blocked_output_worker() {
        let flow = Arc::new(Flow::default());
        let (sent, received) = mpsc::channel();
        let channel = Channel::new(move |_| { sent.send(()).unwrap(); Ok(()) });
        flow.send(&channel, &vec![0; 256 * 1024]);
        received.recv_timeout(Duration::from_secs(1)).unwrap();
        let worker_flow = flow.clone();
        let (finished, completion) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            worker_flow.send(&channel, b"blocked");
            finished.send(()).unwrap();
        });
        assert!(completion.recv_timeout(Duration::from_millis(100)).is_err());
        flow.stop();
        completion.recv_timeout(Duration::from_secs(2)).unwrap();
        worker.join().unwrap();
        assert!(received.try_recv().is_err());
    }

    #[test]
    fn parse_plugin_uri_supports_windows_and_custom_scheme_forms() {
        assert_eq!(
            parse_plugin_uri(Some("orbit-plugin.localhost"), "/com.orbit.testing/ui/index.html"),
            Some(("com.orbit.testing".into(), "ui/index.html".into()))
        );
        assert_eq!(
            parse_plugin_uri(Some("com.orbit.testing"), "/assets/app.js"),
            Some(("com.orbit.testing".into(), "assets/app.js".into()))
        );
        assert_eq!(
            parse_plugin_uri(None, "/com.orbit.testing/"),
            Some(("com.orbit.testing".into(), "".into()))
        );
        assert_eq!(parse_plugin_uri(Some("orbit-plugin.localhost"), "/"), None);
    }

    #[test]
    fn inject_orbit_bridge_places_script_inside_head_and_handles_missing_head() {
        let with_head = "<!doctype html><html><head><title>Test</title></head><body>ok</body></html>";
        let injected = inject_orbit_bridge_html(with_head);
        assert!(injected.contains("window.orbit"));
        assert!(injected.find("window.orbit").unwrap() < injected.find("<title>").unwrap());

        let without_head = "<body>ok</body>";
        let fallback = inject_orbit_bridge_html(without_head);
        assert!(fallback.starts_with("<script>"));
        assert!(fallback.ends_with("<body>ok</body>"));
    }

    #[test]
    fn validate_external_url_allows_only_clean_http_and_https() {
        assert!(validate_external_url("https://example.com/docs").is_ok());
        assert!(validate_external_url("http://127.0.0.1:8080/health").is_ok());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("https://example.com/bad url").is_err());
        assert!(validate_external_url("https://example.com/\nfoo").is_err());
    }

    #[test]
    fn validate_plugin_open_path_confines_to_plugin_data_dir() {
        let root = std::env::temp_dir().join(format!("orbit-open-path-{}", uuid::Uuid::new_v4()));
        let plugins_dir = root.join("plugins");
        let plugin_data = plugins_dir.join(".data").join("com.orbit.testing");
        std::fs::create_dir_all(&plugin_data).unwrap();

        let allowed = plugin_data.join("report.html");
        let outside = root.join("orbit.key");
        std::fs::write(&allowed, "<html>ok</html>").unwrap();
        std::fs::write(&outside, "secret").unwrap();

        assert!(validate_plugin_open_path(&plugins_dir, allowed.to_str().unwrap()).is_ok());
        assert!(validate_plugin_open_path(&plugins_dir, outside.to_str().unwrap()).is_err());
        assert!(validate_plugin_open_path(&plugins_dir, plugin_data.to_str().unwrap()).is_err());
        let traversal = plugin_data.join("..").join("..").join("..").join("orbit.key");
        assert!(validate_plugin_open_path(&plugins_dir, traversal.to_str().unwrap()).is_err());

        #[cfg(unix)]
        {
            let link = plugin_data.join("sneaky.html");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(validate_plugin_open_path(&plugins_dir, link.to_str().unwrap()).is_err());
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn strip_windows_verbatim_prefix_handles_drive_and_unc_paths() {
        assert_eq!(
            strip_windows_verbatim_prefix(std::path::Path::new(r"\\?\C:\Users\dev\report.html")),
            std::path::PathBuf::from(r"C:\Users\dev\report.html")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(std::path::Path::new(r"\\?\D:\测试\report.html")),
            std::path::PathBuf::from(r"D:\测试\report.html")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(std::path::Path::new(r"\\?\UNC\server\share\report.html")),
            std::path::PathBuf::from(r"\\server\share\report.html")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(std::path::Path::new(r"\\?\unc\服务器\共享\报告.html")),
            std::path::PathBuf::from(r"\\服务器\共享\报告.html")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(std::path::Path::new(r"C:\Users\dev\report.html")),
            std::path::PathBuf::from(r"C:\Users\dev\report.html")
        );
        assert_eq!(
            strip_windows_verbatim_prefix(std::path::Path::new("中文路径/报告.html")),
            std::path::PathBuf::from("中文路径/报告.html")
        );
    }
}
