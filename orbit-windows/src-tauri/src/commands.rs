use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use orbit_core::agent::AgentJob;
use tauri::State;
use crate::{AppState, error};

#[derive(Default)]
pub struct Jobs(pub Mutex<HashMap<String, Arc<AgentJob>>>);

#[tauri::command]
pub async fn command_start(state: State<'_, AppState>, jobs: State<'_, Arc<Jobs>>, server_id: String, command: String, timeout_ms: u32) -> Result<String, String> {
    if command.trim().is_empty() || command.len() > 65_536 { return Err("命令为空或过长".into()); }
    let core = state.core.clone();
    let jobs = jobs.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut registry = jobs.0.lock().map_err(error)?;
        if registry.len() >= 64 || registry.values().filter(|job| !job.is_finished()).count() >= 16 { return Err("同时执行的命令过多".into()); }
        let job = core.start_job(&server_id, command, timeout_ms, 1_048_576).map_err(error)?;
        let id = job.id().to_string();
        registry.insert(id.clone(), job);
        Ok(id)
    }).await.map_err(error)?
}

#[tauri::command]
pub fn command_poll(jobs: State<'_, Arc<Jobs>>, id: String, cursor: usize) -> Result<serde_json::Value, String> {
    let registry = jobs.0.lock().map_err(error)?;
    let job = registry.get(&id).ok_or("命令不存在")?;
    Ok(serde_json::json!({ "status": job.status_dto(), "output": job.output_dto(cursor) }))
}

#[tauri::command]
pub fn command_cancel(jobs: State<'_, Arc<Jobs>>, id: String) -> Result<(), String> {
    if let Some(job) = jobs.0.lock().map_err(error)?.get(&id) { job.cancel(); }
    Ok(())
}

#[tauri::command]
pub fn command_release(jobs: State<'_, Arc<Jobs>>, id: String) -> Result<(), String> {
    if let Some(job) = jobs.0.lock().map_err(error)?.remove(&id) { job.cancel(); }
    Ok(())
}

#[tauri::command]
pub async fn sync_remote(
    state: State<'_, AppState>,
    config: serde_json::Value,
    passphrase: String,
) -> Result<serde_json::Value, String> {
    use std::time::Duration;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(error)?;

    let mut retries = 0usize;
    for attempt in 0..2 {
        let core = state.core.clone();
        let cfg_clone = config.clone();
        let pull_spec = tauri::async_runtime::spawn_blocking(move || {
            core.request("sync.prepare_pull", serde_json::json!({ "config": cfg_clone }))
        })
        .await
        .map_err(error)?
        .map_err(error)?;

        let (pull_status, pull_etag, pull_bytes) = send_sync_http(&client, &pull_spec).await?;
        let pull_b64 = base64_encode_bytes(&pull_bytes);

        let core = state.core.clone();
        let cfg_clone = config.clone();
        let pass_clone = passphrase.clone();
        let etag_clone = pull_etag.clone();
        let apply_res = tauri::async_runtime::spawn_blocking(move || {
            core.request(
                "sync.apply_and_prepare_push",
                serde_json::json!({
                    "config": cfg_clone,
                    "passphrase": pass_clone,
                    "remote_status": pull_status,
                    "remote_body_b64": pull_b64,
                    "remote_etag": etag_clone
                }),
            )
        })
        .await
        .map_err(error)?
        .map_err(error)?;

        let report = apply_res["report"].clone();
        let push_spec = &apply_res["pushRequest"];
        if push_spec.is_null() {
            return Ok(serde_json::json!({
                "report": report,
                "pushed": false,
                "retries": retries,
                "remoteEtag": pull_etag
            }));
        }

        let (push_status, push_etag, _) = send_sync_http(&client, push_spec).await?;
        if (200..=299).contains(&push_status) {
            return Ok(serde_json::json!({
                "report": report,
                "pushed": true,
                "retries": retries,
                "remoteEtag": push_etag.or(pull_etag)
            }));
        }
        if push_status == 412 && attempt == 0 {
            retries += 1;
            continue;
        }
        return Err(format!("上传远端加密同步包失败 (HTTP {push_status})"));
    }
    Err("远端同步包持续并发冲突 (HTTP 412)，请稍后重试".into())
}

async fn send_sync_http(
    client: &reqwest::Client,
    spec: &serde_json::Value,
) -> Result<(u16, Option<String>, Vec<u8>), String> {
    let method = spec["method"].as_str().ok_or("缺少 HTTP method")?;
    let url = spec["url"].as_str().ok_or("缺少同步 URL")?;
    let req_method = reqwest::Method::from_bytes(method.as_bytes()).map_err(error)?;
    let mut builder = client.request(req_method, url);
    if let Some(headers) = spec["headers"].as_array() {
        for pair in headers {
            if let (Some(k), Some(v)) = (pair[0].as_str(), pair[1].as_str()) {
                builder = builder.header(k, v);
            }
        }
    }
    if let Some(b64) = spec["bodyB64"].as_str() {
        let bytes = base64_decode_bytes(b64)?;
        builder = builder.body(bytes);
    }
    let response = builder.send().await.map_err(error)?;
    let status = response.status().as_u16();
    let etag = response
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = response.bytes().await.map_err(error)?.to_vec();
    Ok((status, etag, body))
}

fn base64_encode_bytes(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3f) as usize] as char } else { '=' });
    }
    out
}

fn base64_decode_bytes(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if clean.len() % 4 != 0 {
        return Err("Base64 长度无效".into());
    }
    let val = |c: u8| -> Result<u8, String> {
        match c {
            b'A'..=b'Z' => Ok(c - b'A'),
            b'a'..=b'z' => Ok(c - b'a' + 26),
            b'0'..=b'9' => Ok(c - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("Base64 字符无效".into()),
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks(4) {
        let v0 = val(chunk[0])? as u32;
        let v1 = val(chunk[1])? as u32;
        let v2 = if chunk[2] == b'=' { 0 } else { val(chunk[2])? as u32 };
        let v3 = if chunk[3] == b'=' { 0 } else { val(chunk[3])? as u32 };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xff) as u8);
        if chunk[2] != b'=' { out.push(((n >> 8) & 0xff) as u8); }
        if chunk[3] != b'=' { out.push((n & 0xff) as u8); }
    }
    Ok(out)
}
