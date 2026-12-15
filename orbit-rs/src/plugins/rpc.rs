use crate::agent;
use crate::db::Database;
use crate::plugins::manifest::PluginManifest;
use crate::redact::redact_text;
use crate::transport::SessionPool;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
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
    let resolved_cmd = if candidate.is_file() {
        candidate.to_string_lossy().to_string()
    } else {
        raw_cmd
    };
    Ok((resolved_cmd, args))
}

pub fn invoke_plugin(
    plugin_dir: &Path,
    manifest: &PluginManifest,
    config: &Value,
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
        .env("ORBIT_PROTOCOL_VERSION", "1.0")
        .env("PYTHONUNBUFFERED", "1");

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

fn handle_host_callback(
    method: &str,
    params: Value,
    manifest: &PluginManifest,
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
