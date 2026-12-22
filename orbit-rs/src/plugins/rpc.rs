use crate::agent;
use crate::db::Database;
use crate::plugins::manifest::PluginManifest;
use crate::redact::redact_text;
use crate::transport::SessionPool;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path};
use std::process::Stdio;
use std::sync::mpsc;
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

pub fn invoke_plugin(
    plugin_dir: &Path,
    manifest: &PluginManifest,
    config: &Value,
    data_dir: &Path,
    method: &str,
    params: Value,
    db: &Database,
    pool: &SessionPool,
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
            let cb_id = msg.get("id").cloned();
            let cb_params = msg.get("params").cloned().unwrap_or(Value::Null);
            let cb_result = handle_host_callback(
                callback_method,
                cb_params,
                manifest,
                data_dir,
                db,
                pool,
                redact_secrets,
                toasts,
            );
            if let Some(id_val) = cb_id {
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

fn handle_host_callback(
    method: &str,
    params: Value,
    manifest: &PluginManifest,
    data_dir: &Path,
    db: &Database,
    pool: &SessionPool,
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

            let local = Path::new(local_path);
            if !local.is_absolute() {
                bail!("localPath 必须是绝对路径");
            }
            let meta = std::fs::metadata(local)
                .map_err(|e| anyhow!("无法读取本地文件 {}: {}", local_path, e))?;
            if !meta.is_file() {
                bail!("localPath 不是普通文件: {}", local_path);
            }
            let remote_path = validate_remote_abs_path(remote_path)?;
            let server = db.get_server(server_id)?;
            crate::sftp_transfer::transfer(
                db,
                &server,
                &crate::sftp_transfer::TransferRequest {
                    id: String::new(),
                    server_id: server.id.clone(),
                    local_path: local_path.to_string(),
                    remote_path: remote_path.to_string(),
                    upload: true,
                    overwrite,
                },
                &crate::sftp_transfer::TransferControl::default(),
                None,
            )?;
            Ok(json!({ "ok": true, "bytes": meta.len() }))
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
