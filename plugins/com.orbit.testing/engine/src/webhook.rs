use crate::curl::build_curl_command;
use crate::http_exec::build_client;
use crate::models::{FlowContext, SentRequestSnapshot, StepOutput, WebhookChannel};
use crate::template::{detect_unreplaced_vars, render_string};
use anyhow::{anyhow, Result};
use base64::Engine;
use chrono::Utc;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE, USER_AGENT};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::str::FromStr;
use std::time::Instant;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureDetail {
    pub node_id: String,
    pub node_key: String,
    pub node_title: String,
    pub http_status: Option<u16>,
    pub duration_ms: u64,
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct WebhookDispatchInput {
    pub event: String,
    pub level: String,
    pub message_format: String,
    pub title: String,
    pub content: String,
    pub at_all: bool,
    pub at_mobiles: Vec<String>,
    pub project_id: String,
    pub project_name: String,
    pub env_name: String,
    pub flow_id: String,
    pub flow_name: String,
    pub run_id: String,
    pub run_mode: String,
    pub run_status: String,
    pub started_at: String,
    pub finished_at: String,
    pub duration_ms: u64,
    pub passed_count: usize,
    pub failed_count: usize,
    pub failures: Vec<FailureDetail>,
}

pub fn hmac_sha256_bytes(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let mut h = Sha256::new();
        h.update(key);
        let d = h.finalize();
        key_block[..d.len()].copy_from_slice(&d);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let out = outer.finalize();
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&out);
    bytes
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

pub fn dingtalk_sign(timestamp_ms: i64, secret: &str) -> String {
    let string_to_sign = format!("{}\n{}", timestamp_ms, secret);
    let mac = hmac_sha256_bytes(secret.as_bytes(), string_to_sign.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(mac)
}

pub fn feishu_sign(timestamp_sec: i64, secret: &str) -> String {
    let string_to_sign = format!("{}\n{}", timestamp_sec, secret);
    let mac = hmac_sha256_bytes(string_to_sign.as_bytes(), b"");
    base64::engine::general_purpose::STANDARD.encode(mac)
}

pub fn custom_webhook_sign(timestamp_ms: i64, raw_body: &str, secret: &str) -> String {
    let signing_payload = format!("{}.{}", timestamp_ms, raw_body);
    let mac = hmac_sha256_bytes(secret.as_bytes(), signing_payload.as_bytes());
    format!("sha256={}", hex_lower(&mac))
}

pub fn merge_mobiles(primary: &[String], secondary: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in primary.iter().chain(secondary.iter()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !out.iter().any(|item| item == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn build_default_title(input: &WebhookDispatchInput, channel_name: &str) -> String {
    match input.event.as_str() {
        "channel.test" => format!("【Hostwren 连通性测试】{}", channel_name),
        "flow.passed" => format!("【测试通过】{} · {} 全部通过", input.project_name, input.flow_name),
        "flow.failed" => format!("【测试告警】{} · {} 执行失败", input.project_name, input.flow_name),
        _ if input.level == "error" => {
            format!("【测试告警】{} · {} 执行异常", input.project_name, input.flow_name)
        }
        _ if input.level == "success" => {
            format!("【测试通过】{} · {} 执行完成", input.project_name, input.flow_name)
        }
        _ => format!("【测试通知】{} · {}", input.project_name, input.flow_name),
    }
}

pub fn build_default_markdown(input: &WebhookDispatchInput, channel: &WebhookChannel) -> String {
    if input.event == "channel.test" {
        return format!(
            "### ✅ Hostwren 测试工作台通知连通性验证\n\n- **渠道名称**：{}\n- **通道类型**：{}\n- **所属项目**：{}\n- **当前环境**：{}\n- **测试时间**：{}",
            channel.name,
            provider_label(&channel.provider),
            input.project_name,
            input.env_name,
            Utc::now().to_rfc3339()
        );
    }
    let heading = if input.level == "error" {
        format!("### ❌ {} · 功能测试告警", input.project_name)
    } else if input.level == "success" {
        format!("### ✅ {} · 功能测试通过", input.project_name)
    } else {
        format!("### ℹ️ {} · 功能测试通知", input.project_name)
    };
    let mut lines = vec![
        heading,
        String::new(),
        format!("- **所属项目**：{}", input.project_name),
        format!("- **运行环境**：{}", input.env_name),
        format!("- **功能编排**：{}", input.flow_name),
        format!(
            "- **节点统计**：通过 {} / 失败 {}（耗时 {} ms）",
            input.passed_count, input.failed_count, input.duration_ms
        ),
    ];
    if !input.failures.is_empty() {
        lines.push(String::new());
        lines.push("**失败节点明细**：".to_string());
        for f in &input.failures {
            let status_txt = f
                .http_status
                .map(|c| format!("HTTP {}", c))
                .unwrap_or_else(|| "无响应".to_string());
            lines.push(format!(
                "- **[{}] {}** ({})：{}",
                f.node_key, f.node_title, status_txt, f.error
            ));
        }
    }
    lines.join("\n")
}

pub fn provider_label(provider: &str) -> &'static str {
    match provider {
        "dingtalk" => "钉钉机器人",
        "feishu" => "飞书机器人",
        "custom" => "自定义 Webhook",
        _ => "Webhook",
    }
}

pub async fn send_webhook(
    channel: &WebhookChannel,
    input: &WebhookDispatchInput,
    ctx: &FlowContext,
    socks5_port: Option<u16>,
) -> Result<StepOutput> {
    let raw_url = render_string(channel.url.trim(), ctx);
    let raw_url = raw_url.trim();
    if raw_url.is_empty() {
        return Err(anyhow!("Webhook 地址不能为空"));
    }
    let secret = render_string(channel.secret.trim(), ctx);
    let secret = secret.trim();
    let mut redact_secrets = ctx.secrets.clone();
    if !secret.is_empty() {
        redact_secrets.insert("__webhook_secret__".to_string(), secret.to_string());
    }
    if let Some(sid) = channel
        .egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if socks5_port.is_none() {
            return Err(anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid));
        }
    }
    let provider = channel.provider.trim().to_lowercase();
    let at_all = channel.default_at_all || input.at_all;
    let mobiles = merge_mobiles(&channel.default_at_mobiles, &input.at_mobiles);
    let title = if input.title.trim().is_empty() {
        build_default_title(input, &channel.name)
    } else {
        input.title.clone()
    };
    let content = if input.content.trim().is_empty() {
        build_default_markdown(input, channel)
    } else {
        input.content.clone()
    };

    let client = build_client(true, true, 15_000, socks5_port)?;
    let mut parsed_url = url::Url::parse(raw_url).map_err(|e| {
        anyhow!(
            "无效的 Webhook URL ({}): {}",
            crate::curl::redact_url_query(raw_url, &redact_secrets),
            e
        )
    })?;
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );

    let ts_ms = Utc::now().timestamp_millis();
    let raw_body = match provider.as_str() {
        "dingtalk" => {
            if !secret.is_empty() {
                let sign = dingtalk_sign(ts_ms, secret);
                parsed_url
                    .query_pairs_mut()
                    .append_pair("timestamp", &ts_ms.to_string())
                    .append_pair("sign", &sign);
            }
            let payload = if input.message_format == "text" {
                json!({
                    "msgtype": "text",
                    "text": { "content": format!("{}\n{}", title, content) },
                    "at": { "atMobiles": mobiles, "isAtAll": at_all },
                })
            } else {
                let mut md_text = content.clone();
                let missing: Vec<String> = mobiles
                    .iter()
                    .filter(|m| !md_text.contains(&format!("@{}", m)))
                    .map(|m| format!("@{}", m))
                    .collect();
                if !missing.is_empty() {
                    md_text.push_str("\n\n");
                    md_text.push_str(&missing.join(" "));
                }
                json!({
                    "msgtype": "markdown",
                    "markdown": { "title": title, "text": md_text },
                    "at": { "atMobiles": mobiles, "isAtAll": at_all },
                })
            };
            serde_json::to_string(&payload)?
        }
        "feishu" => {
            let ts_sec = Utc::now().timestamp();
            let color = match input.level.as_str() {
                "error" => "red",
                "success" => "green",
                _ => "blue",
            };
            let mut payload = if input.message_format == "text" {
                let mut text_body = content.clone();
                if at_all {
                    text_body.push_str("\n<at user_id=\"all\">所有人</at>");
                }
                json!({
                    "msg_type": "text",
                    "content": { "text": format!("{}\n{}", title, text_body) },
                })
            } else {
                let mut md_body = content.clone();
                if at_all {
                    md_body.push_str("\n<at id=all></at>");
                }
                json!({
                    "msg_type": "interactive",
                    "card": {
                        "config": { "wide_screen_mode": true },
                        "header": {
                            "template": color,
                            "title": { "tag": "plain_text", "content": title },
                        },
                        "elements": [
                            {
                                "tag": "div",
                                "text": { "tag": "lark_md", "content": md_body },
                            }
                        ],
                    },
                })
            };
            if !secret.is_empty() {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("timestamp".to_string(), json!(ts_sec.to_string()));
                    obj.insert("sign".to_string(), json!(feishu_sign(ts_sec, secret)));
                }
            }
            serde_json::to_string(&payload)?
        }
        _ => {
            let payload = json!({
                "specVersion": "hostwren.webhook/v1",
                "event": input.event,
                "level": input.level,
                "timestamp": Utc::now().to_rfc3339(),
                "timestampMs": ts_ms,
                "title": title,
                "content": content,
                "mentions": {
                    "atAll": at_all,
                    "mobiles": mobiles,
                },
                "project": {
                    "id": input.project_id,
                    "name": input.project_name,
                    "environment": input.env_name,
                },
                "flow": {
                    "id": input.flow_id,
                    "name": input.flow_name,
                    "runId": input.run_id,
                    "mode": input.run_mode,
                    "status": input.run_status,
                    "startedAt": input.started_at,
                    "finishedAt": input.finished_at,
                    "durationMs": input.duration_ms,
                    "passedCount": input.passed_count,
                    "failedCount": input.failed_count,
                },
                "failures": input.failures,
            });
            let body = serde_json::to_string(&payload)?;
            headers.insert(USER_AGENT, HeaderValue::from_static("Hostwren-Testing-Webhook/1.0"));
            if let Ok(v) = HeaderValue::from_str(&input.event) {
                headers.insert(HeaderName::from_static("x-hostwren-event"), v);
            }
            if let Ok(v) = HeaderValue::from_str(&ts_ms.to_string()) {
                headers.insert(HeaderName::from_static("x-hostwren-timestamp"), v);
            }
            let delivery_id = format!("whd-{}", Uuid::new_v4());
            if let Ok(v) = HeaderValue::from_str(&delivery_id) {
                headers.insert(HeaderName::from_static("x-hostwren-delivery"), v);
            }
            if !secret.is_empty() {
                let sig = custom_webhook_sign(ts_ms, &body, secret);
                if let Ok(v) = HeaderValue::from_str(&sig) {
                    headers.insert(HeaderName::from_static("x-hostwren-signature"), v);
                }
            }
            for h in &channel.custom_headers {
                if !h.enabled || h.key.trim().is_empty() {
                    continue;
                }
                let k = render_string(h.key.trim(), ctx);
                let v = render_string(&h.value, ctx);
                if let (Ok(name), Ok(val)) = (HeaderName::from_str(&k), HeaderValue::from_str(&v)) {
                    headers.insert(name, val);
                }
            }
            body
        }
    };

    let egress_label = channel
        .egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|sid| format!("ssh:{}", sid))
        .unwrap_or_else(|| "local".to_string());

    let mut header_pairs: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|vs| (k.to_string(), vs.to_string())))
        .collect();
    header_pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let url_str = parsed_url.to_string();
    let unreplaced_vars = detect_unreplaced_vars(&[raw_url, &raw_body]);
    let curl = build_curl_command(
        "POST",
        &url_str,
        &header_pairs,
        "json",
        &raw_body,
        &[],
        true,
        true,
        false,
        &redact_secrets,
    );
    let mut curl_redacted = build_curl_command(
        "POST",
        &url_str,
        &header_pairs,
        "json",
        &raw_body,
        &[],
        true,
        true,
        true,
        &redact_secrets,
    );
    if provider == "feishu" && !secret.is_empty() {
        if let Ok(mut parsed_body) = serde_json::from_str::<Value>(&raw_body) {
            if let Some(obj) = parsed_body.as_object_mut() {
                if obj.contains_key("sign") {
                    obj.insert("sign".to_string(), json!("***"));
                    let masked_body = serde_json::to_string(&parsed_body).unwrap_or_else(|_| raw_body.clone());
                    curl_redacted = build_curl_command(
                        "POST",
                        &url_str,
                        &header_pairs,
                        "json",
                        &masked_body,
                        &[],
                        true,
                        true,
                        true,
                        &redact_secrets,
                    );
                }
            }
        }
    }
    let sent_request = SentRequestSnapshot {
        method: "POST".to_string(),
        url: url_str,
        headers: header_pairs,
        body_mode: "json".to_string(),
        body_text: raw_body.clone(),
        egress: egress_label.clone(),
        curl,
        curl_redacted,
        unreplaced_vars,
    };

    let started = Instant::now();
    let resp = client
        .post(parsed_url)
        .headers(headers)
        .body(raw_body)
        .send()
        .await
        .map_err(|e| {
            anyhow!(
                "Webhook 发送失败: {}",
                crate::curl::redact_urls_in_text(&e.without_url().to_string(), &redact_secrets)
            )
        })?;
    let status = resp.status().as_u16();
    let mut resp_headers = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(val) = v.to_str() {
            resp_headers.insert(k.to_string(), val.to_string());
        }
    }
    let bytes = resp.bytes().await.map_err(|e| {
        anyhow!(
            "读取 Webhook 响应失败: {}",
            crate::curl::redact_urls_in_text(&e.without_url().to_string(), &redact_secrets)
        )
    })?;
    let duration_ms = started.elapsed().as_millis() as u64;
    let size_bytes = bytes.len();
    let body_text = String::from_utf8_lossy(&bytes).to_string();
    let body = serde_json::from_str::<Value>(&body_text).unwrap_or(Value::Null);

    let output = StepOutput {
        status,
        duration_ms,
        size_bytes,
        egress: egress_label,
        headers: resp_headers,
        body,
        body_text: body_text.clone(),
        body_is_base64: false,
        extracted: HashMap::new(),
        assertions: vec![],
        sent_request: Some(sent_request),
        script_logs: vec![],
        env_updates: HashMap::new(),
        cookies_saved: vec![],
    };

    if !(200..300).contains(&status) {
        let snippet = if body_text.len() > 200 {
            &body_text[..body_text.floor_char_boundary(200)]
        } else {
            &body_text
        };
        return Err(anyhow!(
            "Webhook HTTP {}: {}",
            status,
            crate::curl::redact_urls_in_text(snippet, &redact_secrets)
        ));
    }

    if provider == "dingtalk" {
        let errcode = output.body.get("errcode").and_then(Value::as_i64).unwrap_or(0);
        if errcode != 0 {
            let errmsg = output
                .body
                .get("errmsg")
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(anyhow!(
                "钉钉机器人返回错误 ({}): {}",
                errcode,
                crate::curl::redact_urls_in_text(errmsg, &redact_secrets)
            ));
        }
    } else if provider == "feishu" {
        let code = output
            .body
            .get("code")
            .or_else(|| output.body.get("StatusCode"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if code != 0 {
            let msg = output
                .body
                .get("msg")
                .or_else(|| output.body.get("StatusMessage"))
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(anyhow!(
                "飞书机器人返回错误 ({}): {}",
                code,
                crate::curl::redact_urls_in_text(msg, &redact_secrets)
            ));
        }
    }

    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_capture_server(response_body: &'static str) -> (String, tokio::sync::oneshot::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = vec![0u8; 65536];
                let mut total = 0usize;
                loop {
                    let n = stream.read(&mut buf[total..]).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    total += n;
                    let s = String::from_utf8_lossy(&buf[..total]);
                    if let Some(pos) = s.find("\r\n\r\n") {
                        let header_part = &s[..pos];
                        let content_len = header_part
                            .lines()
                            .find_map(|l| {
                                let lower = l.to_lowercase();
                                lower.strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if total >= pos + 4 + content_len {
                            break;
                        }
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]).to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    response_body.len(),
                    response_body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = tx.send(raw);
            }
        });
        (format!("http://127.0.0.1:{}/hook", addr.port()), rx)
    }

    fn sample_input(event: &str, level: &str) -> WebhookDispatchInput {
        WebhookDispatchInput {
            event: event.to_string(),
            level: level.to_string(),
            message_format: "markdown".to_string(),
            title: "测试通知标题".to_string(),
            content: "测试通知正文".to_string(),
            at_all: false,
            at_mobiles: vec!["13800001111".to_string()],
            project_id: "proj-1".to_string(),
            project_name: "BaaS".to_string(),
            env_name: "141".to_string(),
            flow_id: "flow-1".to_string(),
            flow_name: "部署联盟链".to_string(),
            run_id: "run-1".to_string(),
            run_mode: "full".to_string(),
            run_status: "failed".to_string(),
            started_at: "2026-12-25T00:00:00Z".to_string(),
            finished_at: "2026-12-25T00:00:02Z".to_string(),
            duration_ms: 2000,
            passed_count: 3,
            failed_count: 1,
            failures: vec![FailureDetail {
                node_id: "n4".to_string(),
                node_key: "step_4".to_string(),
                node_title: "查询安装包".to_string(),
                http_status: Some(200),
                duration_ms: 21,
                error: "断言失败: json.source eq 0".to_string(),
            }],
        }
    }

    #[test]
    fn provider_signatures_match_specs() {
        let dt = dingtalk_sign(1_700_000_000_000, "SECtest");
        assert!(!dt.is_empty());
        assert_eq!(dt.len(), 44);
        assert!(dt.ends_with('='));

        let fs = feishu_sign(1_700_000_000, "feishu-secret");
        let expected_fs = base64::engine::general_purpose::STANDARD.encode(hmac_sha256_bytes(
            b"1700000000\nfeishu-secret",
            b"",
        ));
        assert_eq!(fs, expected_fs);

        let custom = custom_webhook_sign(1_700_000_000_000, "{\"ok\":true}", "whsec");
        assert!(custom.starts_with("sha256="));
        assert_eq!(custom.len(), 7 + 64);
    }

    #[tokio::test]
    async fn dingtalk_sends_signed_markdown_and_rejects_errcode() {
        let (url, rx) = spawn_capture_server(r#"{"errcode":0,"errmsg":"ok"}"#).await;
        let ch = WebhookChannel {
            id: "c1".to_string(),
            name: "钉钉群".to_string(),
            provider: "dingtalk".to_string(),
            url,
            secret: "SECabc".to_string(),
            ..Default::default()
        };
        let out = send_webhook(&ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap();
        assert_eq!(out.status, 200);
        let raw = rx.await.unwrap();
        assert!(raw.contains("timestamp="));
        assert!(raw.contains("sign="));
        assert!(raw.contains("\"msgtype\":\"markdown\""));
        assert!(raw.contains("@13800001111"));

        let (bad_url, _rx2) = spawn_capture_server(r#"{"errcode":310000,"errmsg":"sign not match"}"#).await;
        let bad_ch = WebhookChannel { url: bad_url, ..ch };
        let err = send_webhook(&bad_ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("310000"));
    }

    #[tokio::test]
    async fn feishu_sends_signed_interactive_card_and_rejects_nonzero_code() {
        let (url, rx) = spawn_capture_server(r#"{"code":0,"msg":"success"}"#).await;
        let ch = WebhookChannel {
            id: "c2".to_string(),
            name: "飞书群".to_string(),
            provider: "feishu".to_string(),
            url,
            secret: "fs-sec".to_string(),
            default_at_all: true,
            ..Default::default()
        };
        send_webhook(&ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap();
        let raw = rx.await.unwrap();
        assert!(raw.contains("\"msg_type\":\"interactive\""));
        assert!(raw.contains("\"tag\":\"lark_md\""));
        assert!(raw.contains("\"template\":\"red\""));
        assert!(raw.contains("<at id=all></at>"));
        assert!(raw.contains("\"sign\":"));
        assert!(raw.contains("\"timestamp\":"));

        let (bad_url, _rx2) = spawn_capture_server(r#"{"code":19021,"msg":"sign match fail"}"#).await;
        let bad_ch = WebhookChannel { url: bad_url, ..ch };
        let err = send_webhook(&bad_ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("19021"));
    }

    #[tokio::test]
    async fn custom_webhook_sends_v1_payload_and_hmac_headers() {
        let (url, rx) = spawn_capture_server(r#"{"received":true}"#).await;
        let ch = WebhookChannel {
            id: "c3".to_string(),
            name: "自研告警网关".to_string(),
            provider: "custom".to_string(),
            url,
            secret: "custom-secret".to_string(),
            ..Default::default()
        };
        send_webhook(&ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap();
        let raw = rx.await.unwrap();
        let lower = raw.to_lowercase();
        assert!(lower.contains("x-hostwren-event: flow.failed"));
        assert!(lower.contains("x-hostwren-timestamp: "));
        assert!(lower.contains("x-hostwren-delivery: whd-"));
        assert!(lower.contains("x-hostwren-signature: sha256="));
        assert!(raw.contains("\"specVersion\":\"hostwren.webhook/v1\""));
        assert!(raw.contains("\"failures\":["));
    }

    #[tokio::test]
    async fn send_webhook_redacts_secret_token_on_unreachable_port() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let ch = WebhookChannel {
            id: "c-unreach".to_string(),
            name: "不可达".to_string(),
            provider: "dingtalk".to_string(),
            url: format!("http://127.0.0.1:{}/hook?access_token=SECRET", port),
            ..Default::default()
        };
        let err = send_webhook(&ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap_err();
        assert!(!err.to_string().contains("SECRET"), "leaked SECRET: {}", err);
    }

    #[tokio::test]
    async fn send_webhook_fails_closed_when_egress_port_missing() {
        let (url, mut rx) = spawn_capture_server(r#"{"errcode":0,"errmsg":"ok"}"#).await;
        let ch = WebhookChannel {
            id: "c-egress".to_string(),
            name: "隧道".to_string(),
            provider: "dingtalk".to_string(),
            url,
            egress_server_id: Some("srv-missing".to_string()),
            ..Default::default()
        };
        let err = send_webhook(&ch, &sample_input("flow.failed", "error"), &FlowContext::default(), None)
            .await
            .unwrap_err();
        assert!(err
            .to_string()
            .contains("未找到服务器 srv-missing 对应的 SSH 隧道端口"));
        assert!(rx.try_recv().is_err());
    }
}
