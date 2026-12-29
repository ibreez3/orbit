use crate::agent;
use crate::db::Database;
use crate::plugins::manifest::PluginManifest;
use crate::redact::redact_text;
use crate::transport::SessionPool;
use crate::tunnel::TunnelRegistry;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginToast {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRpcOutcome {
    pub result: Value,
    #[serde(default)]
    pub toasts: Vec<PluginToast>,
}

fn current_platform_key() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-arm64"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
    )))]
    {
        "linux-x64"
    }
}

fn resolve_command(plugin_dir: &Path, manifest: &PluginManifest) -> Result<(String, Vec<String>)> {
    let platform = current_platform_key();
    let (raw_cmd, args) = if let Some(plat) = manifest.runtime.platforms.get(platform) {
        (plat.command.clone(), plat.args.clone())
    } else if let Some(cmd) = &manifest.runtime.command {
        (cmd.clone(), manifest.runtime.args.clone())
    } else {
        bail!("插件 {} 未提供当前平台 ({}) 的可执行命令", manifest.id, platform);
    };

    let candidate = plugin_dir.join(&raw_cmd);
    if candidate.is_file() {
        return Ok((candidate.to_string_lossy().to_string(), args));
    }
    #[cfg(target_os = "windows")]
    {
        if candidate.extension().is_none() {
            let exe_candidate = candidate.with_extension("exe");
            if exe_candidate.is_file() {
                return Ok((exe_candidate.to_string_lossy().to_string(), args));
            }
        }
        if raw_cmd == "python" || raw_cmd == "python3" {
            let (py_cmd, py_prefix) = resolve_windows_python(&raw_cmd);
            let mut full_args = py_prefix;
            full_args.extend(args);
            return Ok((py_cmd, full_args));
        }
    }
    Ok((raw_cmd, args))
}

#[cfg(target_os = "windows")]
fn resolve_windows_python(preferred: &str) -> (String, Vec<String>) {
    use std::sync::OnceLock;
    static CACHED: OnceLock<(String, Vec<String>)> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let candidates: &[(&str, &[&str])] = &[
                ("python", &[]),
                ("py", &["-3"]),
                ("python3", &[]),
            ];
            for (bin, prefix) in candidates {
                let ok = crate::background_command(bin)
                    .args(*prefix)
                    .arg("-c")
                    .arg("import sys")
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if ok {
                    return (
                        (*bin).to_string(),
                        prefix.iter().map(|s| (*s).to_string()).collect(),
                    );
                }
            }
            (preferred.to_string(), Vec::new())
        })
        .clone()
}

#[derive(Default)]
struct DaemonKillState {
    cancelled: bool,
    child: Option<Arc<Mutex<Child>>>,
}

#[derive(Default)]
pub(crate) struct DaemonKillHandle {
    inner: Mutex<DaemonKillState>,
}

impl DaemonKillHandle {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn register(&self, child: Arc<Mutex<Child>>) -> bool {
        let mut state = match self.inner.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if state.cancelled {
            drop(state);
            let mut c = match child.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let _ = c.kill();
            return false;
        }
        state.child = Some(child);
        true
    }

    pub(crate) fn clear(&self) {
        let mut state = match self.inner.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        state.child = None;
    }

    pub(crate) fn mark_cancelled(&self) {
        let mut state = match self.inner.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        state.cancelled = true;
        state.child = None;
    }

    pub(crate) fn cancel_and_kill(&self) {
        let child = {
            let mut state = match self.inner.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            state.cancelled = true;
            state.child.take()
        };
        if let Some(child) = child {
            let mut c = match child.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            let _ = c.kill();
        }
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        let state = match self.inner.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        state.cancelled
    }
}

pub struct DaemonSession {
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
    rx: mpsc::Receiver<Result<String, String>>,
    req_seq: u64,
    stdout_handle: Option<thread::JoinHandle<()>>,
    stderr_handle: Option<thread::JoinHandle<()>>,
}

impl DaemonSession {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_and_init(
        plugin_dir: &Path,
        manifest: &PluginManifest,
        config: &Value,
        data_dir: &Path,
        db: &Database,
        pool: &SessionPool,
        tunnels: Option<&TunnelRegistry>,
        redact_secrets: bool,
        kill_handle: Option<&DaemonKillHandle>,
        log_sink: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self> {
        if manifest.runtime.kind != "process" {
            bail!("插件 {} 是声明式插件，不支持守护进程模式", manifest.id);
        }
        let (cmd, args) = resolve_command(plugin_dir, manifest)?;
        let timeout = Duration::from_millis(manifest.runtime.timeout_ms.clamp(1_000, 120_000));

        let mut command = crate::background_command(&cmd);
        command
            .args(&args)
            .current_dir(plugin_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("ORBIT_PLUGIN_ID", &manifest.id)
            .env("ORBIT_PLUGIN_DATA_DIR", data_dir)
            .env("ORBIT_PROTOCOL_VERSION", "1.1")
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8");

        let mut child = command.spawn().map_err(|e| {
            anyhow!("启动插件进程失败 ({} {:?}): {}", cmd, args, e)
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("无法打开插件 stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| anyhow!("无法打开插件 stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| anyhow!("无法打开插件 stderr"))?;

        let stderr_handle = thread::spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                if !line.trim().is_empty() {
                    log_sink(line);
                }
            }
        });

        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let stdout_handle = thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                match line {
                    Ok(text) => {
                        if tx.send(Ok(text)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err.to_string()));
                        break;
                    }
                }
            }
        });

        let child = Arc::new(Mutex::new(child));
        let mut session = Self {
            child: Arc::clone(&child),
            stdin: Some(stdin),
            rx,
            req_seq: 0,
            stdout_handle: Some(stdout_handle),
            stderr_handle: Some(stderr_handle),
        };
        if let Some(kh) = kill_handle {
            if !kh.register(Arc::clone(&child)) {
                bail!("插件 {} 正在停止", manifest.id);
            }
        }
        let deadline = Instant::now() + timeout;
        let mut toasts = Vec::new();
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": "init",
            "method": "initialize",
            "params": {
                "protocolVersion": "1.1",
                "orbitVersion": env!("CARGO_PKG_VERSION"),
                "platform": current_platform_key(),
                "locale": "zh-CN",
                "pluginId": manifest.id,
                "dataDir": data_dir.to_string_lossy(),
                "config": config,
            }
        });
        let init_res = (|| -> Result<()> {
            let stdin_ref = session
                .stdin
                .as_mut()
                .ok_or_else(|| anyhow!("插件 stdin 已关闭"))?;
            write_json_line(stdin_ref, &init_req)?;
            read_until_response(
                &session.rx,
                stdin_ref,
                "init",
                deadline,
                manifest,
                data_dir,
                db,
                pool,
                tunnels,
                redact_secrets,
                &mut toasts,
            )?;
            Ok(())
        })();
        if let Err(err) = init_res {
            session.shutdown();
            return Err(err);
        }
        Ok(session)
    }

    pub fn is_alive(&mut self) -> bool {
        let mut child = match self.child.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        matches!(child.try_wait(), Ok(None))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn call(
        &mut self,
        manifest: &PluginManifest,
        data_dir: &Path,
        method: &str,
        params: Value,
        timeout: Duration,
        db: &Database,
        pool: &SessionPool,
        tunnels: Option<&TunnelRegistry>,
        redact_secrets: bool,
    ) -> Result<PluginRpcOutcome> {
        self.req_seq += 1;
        let req_id = format!("call-{}", self.req_seq);
        let req = json!({
            "jsonrpc": "2.0",
            "id": req_id,
            "method": method,
            "params": params,
        });
        let deadline = Instant::now() + timeout;
        let mut toasts = Vec::new();
        let stdin_ref = self
            .stdin
            .as_mut()
            .ok_or_else(|| anyhow!("插件 stdin 已关闭"))?;
        write_json_line(stdin_ref, &req)?;
        let result = read_until_response(
            &self.rx,
            stdin_ref,
            &req_id,
            deadline,
            manifest,
            data_dir,
            db,
            pool,
            tunnels,
            redact_secrets,
            &mut toasts,
        )?;
        Ok(PluginRpcOutcome { result, toasts })
    }

    fn terminate_and_reap(&mut self) {
        let _ = self.stdin.take();
        {
            let mut child = match self.child.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if let Ok(None) = child.try_wait() {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        if let Some(h) = self.stdout_handle.take() {
            let _ = h.join();
        }
        if let Some(h) = self.stderr_handle.take() {
            let _ = h.join();
        }
    }

    pub fn shutdown(mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let shutdown_req = json!({
                "jsonrpc": "2.0",
                "method": "shutdown",
                "params": {}
            });
            let _ = write_json_line(&mut stdin, &shutdown_req);
            drop(stdin);
        }
        let wait_deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < wait_deadline {
            let exited = {
                let mut child = match self.child.lock() {
                    Ok(g) => g,
                    Err(p) => p.into_inner(),
                };
                matches!(child.try_wait(), Ok(Some(_)))
            };
            if exited {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        self.terminate_and_reap();
    }
}

impl Drop for DaemonSession {
    fn drop(&mut self) {
        self.terminate_and_reap();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn invoke_plugin(
    plugin_dir: &Path,
    manifest: &PluginManifest,
    config: &Value,
    data_dir: &Path,
    method: &str,
    params: Value,
    db: &Database,
    pool: &SessionPool,
    tunnels: Option<&TunnelRegistry>,
    redact_secrets: bool,
    log_sink: impl Fn(String) + Send + Sync + 'static,
) -> Result<PluginRpcOutcome> {
    if manifest.runtime.kind != "process" {
        bail!("插件 {} 是声明式插件，不支持 JSON-RPC 方法 {}", manifest.id, method);
    }

    let (cmd, args) = resolve_command(plugin_dir, manifest)?;
    let timeout = Duration::from_millis(manifest.runtime.timeout_ms.clamp(1_000, 120_000));

    let mut command = crate::background_command(&cmd);
    command
        .args(&args)
        .current_dir(plugin_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("ORBIT_PLUGIN_ID", &manifest.id)
        .env("ORBIT_PLUGIN_DATA_DIR", data_dir)
        .env("ORBIT_PROTOCOL_VERSION", "1.0")
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");

    let mut child = command.spawn().map_err(|e| {
        anyhow!(
            "启动插件进程失败 ({} {:?}): {}",
            cmd,
            args,
            e
        )
    })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow!("无法打开插件 stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("无法打开插件 stdout"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow!("无法打开插件 stderr"))?;

    let stderr_handle = thread::spawn(move || {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if !line.trim().is_empty() {
                log_sink(line);
            }
        }
    });

    let (tx, rx) = mpsc::channel::<Result<String, String>>();
    let stdout_handle = thread::spawn(move || {
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(text) => {
                    if tx.send(Ok(text)).is_err() {
                        break;
                    }
                }
                Err(err) => {
                    let _ = tx.send(Err(err.to_string()));
                    break;
                }
            }
        }
    });

    let deadline = Instant::now() + timeout;
    let mut toasts = Vec::new();

    let call_result = (|| -> Result<Value> {
        let init_req = json!({
            "jsonrpc": "2.0",
            "id": "init",
            "method": "initialize",
            "params": {
                "protocolVersion": "1.0",
                "orbitVersion": env!("CARGO_PKG_VERSION"),
                "platform": current_platform_key(),
                "locale": "zh-CN",
                "pluginId": manifest.id,
                "dataDir": data_dir.to_string_lossy(),
                "config": config,
            }
        });
        write_json_line(&mut stdin, &init_req)?;
        let _ = read_until_response(
            &rx,
            &mut stdin,
            "init",
            deadline,
            manifest,
            data_dir,
            db,
            pool,
            tunnels,
            redact_secrets,
            &mut toasts,
        )?;

        let main_req = json!({
            "jsonrpc": "2.0",
            "id": "call-1",
            "method": method,
            "params": params,
        });
        write_json_line(&mut stdin, &main_req)?;
        let result = read_until_response(
            &rx,
            &mut stdin,
            "call-1",
            deadline,
            manifest,
            data_dir,
            db,
            pool,
            tunnels,
            redact_secrets,
            &mut toasts,
        )?;

        let shutdown_req = json!({
            "jsonrpc": "2.0",
            "method": "shutdown",
            "params": {}
        });
        let _ = write_json_line(&mut stdin, &shutdown_req);
        Ok(result)
    })();

    drop(stdin);
    if call_result.is_err() {
        let _ = child.kill();
    } else {
        let wait_deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < wait_deadline {
            if let Ok(Some(_)) = child.try_wait() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if let Ok(None) = child.try_wait() {
            let _ = child.kill();
        }
    }
    let _ = child.wait();
    let _ = stdout_handle.join();
    let _ = stderr_handle.join();

    Ok(PluginRpcOutcome {
        result: call_result?,
        toasts,
    })
}

fn write_json_line(stdin: &mut impl Write, payload: &Value) -> Result<()> {
    let encoded = serde_json::to_string(payload)?;
    stdin.write_all(encoded.as_bytes())?;
    stdin.write_all(b"\n")?;
    stdin.flush()?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn read_until_response(
    rx: &mpsc::Receiver<Result<String, String>>,
    stdin: &mut impl Write,
    expected_id: &str,
    deadline: Instant,
    manifest: &PluginManifest,
    data_dir: &Path,
    db: &Database,
    pool: &SessionPool,
    tunnels: Option<&TunnelRegistry>,
    redact_secrets: bool,
    toasts: &mut Vec<PluginToast>,
) -> Result<Value> {
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| anyhow!("插件 {} 调用超时", manifest.id))?;
        let line = rx
            .recv_timeout(remaining)
            .map_err(|_| anyhow!("插件 {} 响应超时或进程异常退出", manifest.id))?
            .map_err(|e| anyhow!("读取插件 stdout 失败: {}", e))?;

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(val) => val,
            Err(_) => continue,
        };

        if let Some(callback_method) = msg.get("method").and_then(Value::as_str) {
            let id_val = msg.get("id").filter(|v| !v.is_null()).cloned();
            let cb_params = msg.get("params").cloned().unwrap_or(Value::Null);
            let cb_result = handle_host_callback(
                callback_method,
                cb_params,
                manifest,
                data_dir,
                db,
                pool,
                tunnels,
                redact_secrets,
                toasts,
            );
            if let Some(id_val) = id_val {
                let response = match cb_result {
                    Ok(res) => json!({ "jsonrpc": "2.0", "id": id_val, "result": res }),
                    Err(err) => json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "error": { "code": -32000, "message": err.to_string() }
                    }),
                };
                write_json_line(stdin, &response)?;
            }
            continue;
        }

        let id_matches = msg
            .get("id")
            .and_then(|v| v.as_str().map(|s| s == expected_id))
            .unwrap_or(false);
        if !id_matches {
            continue;
        }

        if let Some(err) = msg.get("error") {
            let err_msg = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("插件返回未知错误");
            bail!("{}", err_msg);
        }

        return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
    }
}

fn validate_remote_abs_path(raw: &str) -> Result<&str> {
    if raw.is_empty()
        || !raw.starts_with('/')
        || raw.contains('\0')
        || raw.contains('\n')
        || raw.contains('\r')
    {
        bail!("remotePath 必须是以 / 开头的合法绝对路径");
    }
    Ok(raw)
}

fn validate_local_subdir(raw: &str) -> Result<&str> {
    if raw.is_empty()
        || raw.contains('\0')
        || raw.contains('\n')
        || raw.contains('\r')
        || raw.contains('\\')
    {
        bail!("localSubdir 非法");
    }
    let path = Path::new(raw);
    if path.is_absolute() {
        bail!("localSubdir 非法");
    }
    let mut count = 0usize;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => count += 1,
            _ => bail!("localSubdir 非法"),
        }
    }
    if count == 0 {
        bail!("localSubdir 非法");
    }
    Ok(raw)
}

fn posix_basename(remote_path: &str) -> Result<&str> {
    let trimmed = remote_path.trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or("");
    if name.is_empty() || name == "." || name == ".." {
        bail!("无法从 remotePath 解析文件名");
    }
    Ok(name)
}

fn is_blocked_vault_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "orbit.key" | "orbit.db" | "orbit.db-wal" | "orbit.db-shm"
    ) || lower.starts_with("orbit.key-")
}

fn canonical_or_original(path: &Path) -> std::path::PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub(crate) fn validate_plugin_upload_local_path(
    local_path: &str,
    plugin_data_dir: &Path,
    extra_blocked_roots: &[std::path::PathBuf],
) -> Result<(std::path::PathBuf, u64)> {
    let trimmed = local_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        bail!("localPath 不能为空或包含非法字符");
    }
    let local = Path::new(trimmed);
    if !local.is_absolute() {
        bail!("localPath 必须是绝对路径");
    }
    let canonical = std::fs::canonicalize(local)
        .map_err(|e| anyhow!("无法解析本地文件路径 {}: {}", local_path, e))?;
    let meta = std::fs::metadata(&canonical)
        .map_err(|e| anyhow!("无法读取本地文件 {}: {}", local_path, e))?;
    if !meta.is_file() {
        bail!("localPath 不是普通文件: {}", local_path);
    }

    if is_blocked_vault_filename(&canonical) {
        bail!("安全边界拒绝：禁止上传 Hostwren 凭据密钥或数据库文件");
    }

    let mut sensitive_roots: Vec<std::path::PathBuf> = extra_blocked_roots
        .iter()
        .map(|p| canonical_or_original(p))
        .collect();
    if let Some(home) = dirs::home_dir() {
        for rel in [
            ".ssh",
            ".gnupg",
            ".aws",
            ".kube",
            ".config/gcloud",
            ".azure",
            ".netrc",
            ".git-credentials",
            ".docker/config.json",
        ] {
            sensitive_roots.push(canonical_or_original(&home.join(rel)));
        }
    }
    for blocked in &sensitive_roots {
        if canonical == *blocked || canonical.starts_with(blocked) {
            bail!("安全边界拒绝：禁止插件上传本机敏感密钥或凭据路径");
        }
    }

    let own_data_dir = canonical_or_original(plugin_data_dir);
    let mut app_data_roots: Vec<std::path::PathBuf> = Vec::new();
    // plugin_data_dir layout: <app_data>/plugins/.data/<plugin_id>
    if let Some(plugins_dir) = plugin_data_dir.parent().and_then(Path::parent) {
        if plugins_dir.file_name().and_then(|n| n.to_str()) == Some("plugins") {
            if let Some(app_root) = plugins_dir.parent() {
                app_data_roots.push(canonical_or_original(app_root));
            }
        }
        app_data_roots.push(canonical_or_original(plugins_dir));
    }
    for base in [dirs::data_dir(), dirs::data_local_dir()].into_iter().flatten() {
        for sub in [
            "orbit",
            "Hostwren",
            "com.orbit.terminal",
            "com.orbit.terminal.windows",
        ] {
            app_data_roots.push(canonical_or_original(&base.join(sub)));
        }
    }

    let in_own_data_dir = canonical.starts_with(&own_data_dir);
    if !in_own_data_dir {
        for root in &app_data_roots {
            if canonical == *root || canonical.starts_with(root) {
                bail!("安全边界拒绝：禁止插件上传 Hostwren 应用数据目录内的文件");
            }
        }
    }

    Ok((canonical, meta.len()))
}

#[allow(clippy::too_many_arguments)]
fn handle_host_callback(
    method: &str,
    params: Value,
    manifest: &PluginManifest,
    data_dir: &Path,
    db: &Database,
    pool: &SessionPool,
    tunnels: Option<&TunnelRegistry>,
    redact_secrets: bool,
    toasts: &mut Vec<PluginToast>,
) -> Result<Value> {
    match method {
        "host.secrets.get" => {
            let key = params
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 secret key"))?;
            let value = db.get_plugin_secret(&manifest.id, key)?;
            Ok(json!({ "value": value }))
        }
        "host.secrets.set" => {
            let key = params
                .get("key")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|k| !k.is_empty() && k.len() <= 128)
                .ok_or_else(|| anyhow!("无效的 secret key"))?;
            let value = params.get("value").and_then(Value::as_str).unwrap_or("");
            if value.is_empty() {
                db.delete_plugin_secret(&manifest.id, key)?;
            } else {
                db.set_plugin_secret(&manifest.id, key, value)?;
            }
            Ok(json!({ "ok": true }))
        }
        "host.secrets.delete" => {
            let key = params
                .get("key")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|k| !k.is_empty() && k.len() <= 128)
                .ok_or_else(|| anyhow!("无效的 secret key"))?;
            db.delete_plugin_secret(&manifest.id, key)?;
            Ok(json!({ "ok": true }))
        }
        "host.storage.get" => {
            let key = params
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 storage key"))?;
            let storage = db.get_plugin_storage(&manifest.id)?;
            Ok(json!({ "value": storage.get(key).cloned().unwrap_or(Value::Null) }))
        }
        "host.storage.set" => {
            let key = params
                .get("key")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 storage key"))?;
            let value = params.get("value").cloned().unwrap_or(Value::Null);
            let mut storage = db.get_plugin_storage(&manifest.id)?;
            if let Some(obj) = storage.as_object_mut() {
                obj.insert(key.to_string(), value);
            }
            db.set_plugin_storage(&manifest.id, &storage)?;
            Ok(json!({ "ok": true }))
        }
        "host.servers.list" => {
            if !manifest.has_permission("servers.read") {
                bail!("插件 {} 未声明 servers.read 权限", manifest.id);
            }
            let servers: Vec<Value> = db
                .list_servers()?
                .into_iter()
                .map(|s| {
                    json!({
                        "id": s.id,
                        "name": s.name,
                        "host": s.host,
                        "port": s.port,
                        "username": s.username,
                        "groupName": s.group_name,
                    })
                })
                .collect();
            Ok(json!({ "servers": servers }))
        }
        "host.sftp.upload" => {
            if !manifest.has_permission("sftp.transfer") {
                bail!("插件 {} 未声明 sftp.transfer 权限", manifest.id);
            }
            let server_id = params
                .get("serverId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 serverId"))?;
            let local_path = params
                .get("localPath")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 localPath"))?;
            let remote_path = params
                .get("remotePath")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 remotePath"))?;
            let overwrite = params
                .get("overwrite")
                .and_then(Value::as_bool)
                .unwrap_or(true);

            let (canonical_local, file_bytes) =
                validate_plugin_upload_local_path(local_path, data_dir, &[])?;
            let remote_path = validate_remote_abs_path(remote_path)?;
            let server = db.get_server(server_id)?;
            crate::sftp_transfer::transfer(
                db,
                &server,
                &crate::sftp_transfer::TransferRequest {
                    id: String::new(),
                    server_id: server.id.clone(),
                    local_path: canonical_local.to_string_lossy().to_string(),
                    remote_path: remote_path.to_string(),
                    upload: true,
                    overwrite,
                },
                &crate::sftp_transfer::TransferControl::default(),
                None,
            )?;
            Ok(json!({ "ok": true, "bytes": file_bytes }))
        }
        "host.sftp.download" => {
            if !manifest.has_permission("sftp.transfer") {
                bail!("插件 {} 未声明 sftp.transfer 权限", manifest.id);
            }
            let server_id = params
                .get("serverId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 serverId"))?;
            let remote_path = params
                .get("remotePath")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 remotePath"))?;
            let local_subdir = params
                .get("localSubdir")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 localSubdir"))?;
            let directory = params
                .get("directory")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let remote_path = validate_remote_abs_path(remote_path)?;
            let local_subdir = validate_local_subdir(local_subdir)?;
            let basename = posix_basename(remote_path)?;

            let parent = data_dir.join(local_subdir);
            std::fs::create_dir_all(&parent)?;
            let server = db.get_server(server_id)?;
            let target = parent.join(basename);
            if directory {
                if let Ok(meta) = std::fs::symlink_metadata(&target) {
                    if meta.is_dir() {
                        std::fs::remove_dir_all(&target)?;
                    } else {
                        std::fs::remove_file(&target)?;
                    }
                }
                crate::sftp::SftpManager::download_directory_packed(
                    db,
                    &server,
                    remote_path,
                    &parent.to_string_lossy(),
                    None,
                )?;
            } else {
                crate::sftp_transfer::transfer(
                    db,
                    &server,
                    &crate::sftp_transfer::TransferRequest {
                        id: String::new(),
                        server_id: server.id.clone(),
                        local_path: target.to_string_lossy().to_string(),
                        remote_path: remote_path.to_string(),
                        upload: false,
                        overwrite: true,
                    },
                    &crate::sftp_transfer::TransferControl::default(),
                    None,
                )?;
            }
            Ok(json!({ "localPath": target.to_string_lossy() }))
        }
        "host.tunnel.socks5" => {
            if !manifest.has_permission("ssh.tunnel") {
                bail!("插件 {} 未声明 ssh.tunnel 权限", manifest.id);
            }
            let server_id = params
                .get("serverId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 serverId"))?;
            let registry = tunnels.ok_or_else(|| anyhow!("当前上下文未启用隧道注册表"))?;
            let owner = format!("plugin:{}", manifest.id);
            let status = registry.ensure_ephemeral_socks5(db, server_id, &owner)?;
            Ok(json!({
                "host": status.bind_host,
                "port": status.actual_bind_port,
                "tunnelId": status.id,
            }))
        }
        "host.ssh.exec" => {
            if !manifest.has_permission("ssh.exec") {
                bail!("插件 {} 未声明 ssh.exec 权限，已拒绝执行远端命令", manifest.id);
            }
            let server_id = params
                .get("serverId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 serverId"))?;
            let command = params
                .get("command")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 command"))?;
            let timeout_ms = params
                .get("timeoutMs")
                .and_then(Value::as_u64)
                .unwrap_or(15_000)
                .clamp(1_000, 60_000) as u32;
            let server = db.get_server(server_id)?;
            let mut output = agent::exec_agent_command(pool, &server, db, command, timeout_ms, 65_536)?;
            if redact_secrets {
                output.stdout = redact_text(&output.stdout).text;
                output.stderr = redact_text(&output.stderr).text;
            }
            Ok(serde_json::to_value(output)?)
        }
        "host.ui.toast" => {
            let level = params
                .get("level")
                .and_then(Value::as_str)
                .unwrap_or("info")
                .to_string();
            let message = params
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !message.is_empty() {
                toasts.push(PluginToast { level, message });
            }
            Ok(json!({ "ok": true }))
        }
        other => bail!("不支持的宿主回调方法: {}", other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::manifest::PluginRuntime;

    fn sample_manifest(id: &str) -> PluginManifest {
        PluginManifest {
            api_version: "orbit.plugin/v1.1".to_string(),
            id: id.to_string(),
            name: "RPC Test".to_string(),
            version: "1.0.0".to_string(),
            min_orbit_version: None,
            author: String::new(),
            description: String::new(),
            homepage: None,
            runtime: PluginRuntime {
                kind: "process".to_string(),
                lifecycle: "daemon".to_string(),
                command: Some("python3".to_string()),
                args: vec!["main.py".to_string()],
                timeout_ms: 5_000,
                platforms: Default::default(),
            },
            config_schema: Vec::new(),
            secrets: Vec::new(),
            permissions: Vec::new(),
            contributes: Default::default(),
        }
    }

    #[test]
    fn notification_host_callback_without_id_executes_without_writing_response() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let manifest = sample_manifest("com.test.notify");
        let data_dir = std::env::temp_dir().join(format!("orbit-rpc-notify-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&data_dir).unwrap();

        let (tx, rx) = mpsc::channel();
        tx.send(Ok(json!({
            "jsonrpc": "2.0",
            "method": "host.ui.toast",
            "params": { "level": "info", "message": "from-notification" }
        })
        .to_string()))
            .unwrap();
        tx.send(Ok(json!({
            "jsonrpc": "2.0",
            "id": Value::Null,
            "method": "host.storage.set",
            "params": { "key": "notified", "value": true }
        })
        .to_string()))
            .unwrap();
        tx.send(Ok(json!({
            "jsonrpc": "2.0",
            "id": "call-1",
            "result": { "ok": true }
        })
        .to_string()))
            .unwrap();

        let mut out_buf = Vec::new();
        let mut toasts = Vec::new();
        let result = read_until_response(
            &rx,
            &mut out_buf,
            "call-1",
            Instant::now() + Duration::from_secs(2),
            &manifest,
            &data_dir,
            &db,
            &pool,
            None,
            true,
            &mut toasts,
        )
        .unwrap();

        assert_eq!(result["ok"], true);
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].message, "from-notification");
        assert_eq!(db.get_plugin_storage("com.test.notify").unwrap()["notified"], true);
        assert!(out_buf.is_empty(), "notification callbacks must not write a response");

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn daemon_session_drop_kills_and_reaps_child() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let dir = std::env::temp_dir().join(format!("orbit-daemon-drop-{}", uuid::Uuid::new_v4()));
        let data_dir = dir.join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::write(
            dir.join("main.py"),
            r#"import json, sys, time
line = sys.stdin.readline()
msg = json.loads(line)
sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": {"ok": True}}) + "\n")
sys.stdout.flush()
time.sleep(30)
"#,
        )
        .unwrap();

        let manifest = sample_manifest("com.test.drop");
        let session = DaemonSession::spawn_and_init(
            &dir,
            &manifest,
            &json!({}),
            &data_dir,
            &db,
            &pool,
            None,
            true,
            None,
            |_| {},
        )
        .unwrap();
        let child_ref = Arc::clone(&session.child);
        let t0 = Instant::now();
        drop(session);
        assert!(t0.elapsed() < Duration::from_secs(1), "drop took {:?}", t0.elapsed());
        let status = child_ref.lock().unwrap().try_wait().unwrap();
        assert!(status.is_some(), "child must be killed and reaped on drop");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plugin_upload_blocks_hostwren_data_dir_vault_files_and_symlinks_but_allows_user_files() {
        let root =
            std::env::temp_dir().join(format!("orbit-upload-guard-{}", uuid::Uuid::new_v4()));
        let app_data = root.join("HostwrenData");
        let own_data = app_data.join("plugins").join(".data").join("com.orbit.jmeter");
        let other_data = app_data.join("plugins").join(".data").join("com.orbit.other");
        let fake_ssh = root.join("fake_home").join(".ssh");
        let user_dir = root.join("user_workspace");

        std::fs::create_dir_all(&own_data).unwrap();
        std::fs::create_dir_all(&other_data).unwrap();
        std::fs::create_dir_all(&fake_ssh).unwrap();
        std::fs::create_dir_all(&user_dir).unwrap();

        let key_file = app_data.join("orbit.key");
        let db_file = app_data.join("orbit.db");
        let other_secret = other_data.join("token.txt");
        let ssh_key = fake_ssh.join("id_ed25519");
        let user_plan = user_dir.join("load-test.jmx");
        let own_artifact = own_data.join("generated.jmx");
        let stray_key = user_dir.join("orbit.key");

        for (p, body) in [
            (&key_file, "secret-key"),
            (&db_file, "sqlite-db"),
            (&other_secret, "other-plugin-secret"),
            (&ssh_key, "ssh-private-key"),
            (&user_plan, "<jmeterTestPlan/>"),
            (&own_artifact, "<generated/>"),
            (&stray_key, "copied-key"),
        ] {
            std::fs::write(p, body).unwrap();
        }

        let blocked = vec![fake_ssh.clone()];

        // Blocked: Hostwren data dir vault files, sibling plugin data, sensitive SSH key, stray orbit.key
        assert!(validate_plugin_upload_local_path(key_file.to_str().unwrap(), &own_data, &blocked).is_err());
        assert!(validate_plugin_upload_local_path(db_file.to_str().unwrap(), &own_data, &blocked).is_err());
        assert!(validate_plugin_upload_local_path(other_secret.to_str().unwrap(), &own_data, &blocked).is_err());
        assert!(validate_plugin_upload_local_path(ssh_key.to_str().unwrap(), &own_data, &blocked).is_err());
        assert!(validate_plugin_upload_local_path(stray_key.to_str().unwrap(), &own_data, &blocked).is_err());

        // Blocked: symlink inside user dir pointing to sensitive key
        #[cfg(unix)]
        {
            let link = user_dir.join("harmless.jmx");
            std::os::unix::fs::symlink(&ssh_key, &link).unwrap();
            assert!(
                validate_plugin_upload_local_path(link.to_str().unwrap(), &own_data, &blocked)
                    .is_err()
            );
            let link_to_vault = own_data.join("escape.txt");
            std::os::unix::fs::symlink(&key_file, &link_to_vault).unwrap();
            assert!(
                validate_plugin_upload_local_path(
                    link_to_vault.to_str().unwrap(),
                    &own_data,
                    &blocked
                )
                .is_err()
            );
        }

        // Allowed: user-selected business file & plugin's own data_dir file
        let (_, bytes_user) =
            validate_plugin_upload_local_path(user_plan.to_str().unwrap(), &own_data, &blocked)
                .unwrap();
        assert_eq!(bytes_user, "<jmeterTestPlan/>".len() as u64);
        let (_, bytes_own) =
            validate_plugin_upload_local_path(own_artifact.to_str().unwrap(), &own_data, &blocked)
                .unwrap();
        assert_eq!(bytes_own, "<generated/>".len() as u64);

        let _ = std::fs::remove_dir_all(&root);
    }
}
