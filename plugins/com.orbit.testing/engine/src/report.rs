use crate::models::{AssertionResult, FlowNode, FlowRunSnapshot, FunctionalFlow};
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const DEFAULT_MAX_HISTORY: usize = 30;
const MAX_BODY_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowRunHistoryMeta {
    pub run_id: String,
    pub flow_id: String,
    pub flow_name: String,
    pub trigger: String,
    pub mode: String,
    pub env_name: String,
    pub status: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: u64,
    pub passed_count: usize,
    pub failed_count: usize,
    pub iteration_count: usize,
}

pub fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn is_group_node(node: &FlowNode) -> bool {
    matches!(node.kind.as_str(), "parallel_group" | "group")
}

fn parse_rfc3339_ms(raw: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.timestamp_millis())
}

fn started_ms_or_now(raw: &str) -> u64 {
    parse_rfc3339_ms(raw)
        .unwrap_or_else(|| Utc::now().timestamp_millis())
        .max(0) as u64
}

fn compute_duration_ms(flow: &FunctionalFlow, snap: &FlowRunSnapshot) -> u64 {
    if let (Some(start), Some(end)) = (
        parse_rfc3339_ms(&snap.started_at),
        snap.finished_at.as_deref().and_then(parse_rfc3339_ms),
    ) {
        return end.saturating_sub(start).max(0) as u64;
    }
    if !snap.iterations.is_empty() {
        return snap.iterations.iter().map(|i| i.duration_ms).sum();
    }
    flow.nodes
        .iter()
        .filter(|n| !is_group_node(n))
        .filter_map(|n| snap.node_states.get(&n.id))
        .map(|s| s.duration_ms)
        .sum()
}

fn compute_counts(flow: &FunctionalFlow, snap: &FlowRunSnapshot) -> (usize, usize, usize, usize) {
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    let mut total = 0usize;
    for node in flow.nodes.iter().filter(|n| !is_group_node(n)) {
        total += 1;
        let status = snap
            .node_states
            .get(&node.id)
            .map(|s| s.status.as_str())
            .unwrap_or("pending");
        match status {
            "passed" => passed += 1,
            "failed" => failed += 1,
            "skipped" | "cancelled" | "pending" => skipped += 1,
            _ => {}
        }
    }
    if passed == 0 && failed == 0 && !snap.iterations.is_empty() {
        passed = snap.iterations.iter().map(|i| i.passed_count).sum();
        failed = snap.iterations.iter().map(|i| i.failed_count).sum();
    }
    (passed, failed, skipped, total)
}

fn format_pass_rate(passed: usize, failed: usize) -> String {
    let denom = passed + failed;
    if denom == 0 {
        return "-".to_string();
    }
    format!("{:.1}%", (passed as f64) * 100.0 / (denom as f64))
}

fn format_duration_ms(ms: u64) -> String {
    if ms < 1_000 {
        format!("{}ms", ms)
    } else if ms < 60_000 {
        format!("{:.2}s", ms as f64 / 1000.0)
    } else {
        let mins = ms / 60_000;
        let secs = (ms % 60_000) as f64 / 1000.0;
        format!("{}m {:.1}s", mins, secs)
    }
}

fn normalize_trigger(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "manual"
    } else {
        trimmed
    }
}

fn history_dir(data_dir: &Path, flow_id: &str) -> PathBuf {
    data_dir
        .join("runs")
        .join("history")
        .join(sanitize_id(flow_id))
}

fn redacted_snapshot(snap: &FlowRunSnapshot) -> FlowRunSnapshot {
    snap.redacted_clone()
}

fn list_history_files_desc(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().to_string();
            Some((name, path))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, p)| p).collect()
}

fn find_history_file(data_dir: &Path, flow_id: &str, run_id: &str) -> Option<(PathBuf, FlowRunSnapshot)> {
    let dir = history_dir(data_dir, flow_id);
    let suffix = format!("_{}.json", sanitize_id(run_id));
    for path in list_history_files_desc(&dir) {
        let matches_suffix = path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.ends_with(&suffix));
        if !matches_suffix {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(snap) = serde_json::from_slice::<FlowRunSnapshot>(&bytes) {
                if snap.run_id == run_id {
                    return Some((path, snap));
                }
            }
        }
    }
    None
}

pub fn archive_flow_run(
    data_dir: &Path,
    snap: &FlowRunSnapshot,
    max_keep: usize,
) -> Result<PathBuf> {
    let keep = if max_keep == 0 {
        DEFAULT_MAX_HISTORY
    } else {
        max_keep
    };
    let dir = history_dir(data_dir, &snap.flow_id);
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("创建历史目录失败: {}", dir.display()))?;
    let ts_ms = started_ms_or_now(&snap.started_at);
    let safe_run = sanitize_id(&snap.run_id);
    let path = dir.join(format!("{:013}_{}.json", ts_ms, safe_run));
    let clean = redacted_snapshot(snap);
    let bytes = serde_json::to_vec_pretty(&clean).context("序列化运行历史失败")?;
    std::fs::write(&path, bytes)
        .with_context(|| format!("写入运行历史失败: {}", path.display()))?;
    let files = list_history_files_desc(&dir);
    for old in files.into_iter().skip(keep) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}

pub fn list_flow_history(data_dir: &Path, flow: &FunctionalFlow) -> Vec<FlowRunHistoryMeta> {
    let dir = history_dir(data_dir, &flow.id);
    let mut rows: Vec<(i64, String, FlowRunHistoryMeta)> = vec![];
    for path in list_history_files_desc(&dir) {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(snap) = serde_json::from_slice::<FlowRunSnapshot>(&bytes) else {
            continue;
        };
        let (passed_count, failed_count, _, _) = compute_counts(flow, &snap);
        let sort_ts = parse_rfc3339_ms(&snap.started_at).unwrap_or(0);
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let duration_ms = compute_duration_ms(flow, &snap);
        let meta = FlowRunHistoryMeta {
            run_id: snap.run_id,
            flow_id: snap.flow_id,
            flow_name: flow.name.clone(),
            trigger: normalize_trigger(&snap.trigger).to_string(),
            mode: snap.mode.clone(),
            env_name: snap.env_name.clone(),
            status: snap.status.clone(),
            started_at: snap.started_at.clone(),
            finished_at: snap.finished_at.clone(),
            duration_ms,
            passed_count,
            failed_count,
            iteration_count: snap.iterations.len(),
        };
        rows.push((sort_ts, file_name, meta));
    }
    rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    rows.into_iter().map(|(_, _, m)| m).collect()
}

pub fn load_flow_history_run(
    data_dir: &Path,
    flow_id: &str,
    run_id: &str,
) -> Result<FlowRunSnapshot> {
    find_history_file(data_dir, flow_id, run_id)
        .map(|(_, snap)| snap)
        .ok_or_else(|| anyhow::anyhow!("未找到历史运行记录: {} ({})", run_id, flow_id))
}

pub fn delete_flow_history_run(data_dir: &Path, flow_id: &str, run_id: &str) -> Result<bool> {
    let Some((path, _)) = find_history_file(data_dir, flow_id, run_id) else {
        return Ok(false);
    };
    std::fs::remove_file(&path)
        .with_context(|| format!("删除历史运行记录失败: {}", path.display()))?;
    Ok(true)
}

struct NodeReportRow {
    key: String,
    title: String,
    kind: String,
    status: String,
    attempts: u32,
    http_status: Option<u16>,
    duration_ms: u64,
    error: String,
    curl_redacted: String,
    unreplaced_vars: Vec<String>,
    assertions: Vec<AssertionResult>,
    response_body: String,
    body_truncated: bool,
}

fn truncate_utf8_bytes(raw: &str, max_bytes: usize) -> (String, bool) {
    if raw.len() <= max_bytes {
        return (raw.to_string(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    (raw[..end].to_string(), true)
}

fn redact_curl_snapshot(
    req: &crate::models::SentRequestSnapshot,
    secrets: &HashMap<String, String>,
) -> (String, Vec<String>) {
    let mut candidate = req.clone();
    if candidate.curl_redacted.is_empty() && !candidate.curl.is_empty() {
        candidate.curl_redacted = candidate.curl.clone();
    }
    let redacted = candidate.redacted_clone(secrets);
    (redacted.curl_redacted, redacted.unreplaced_vars)
}

fn collect_node_rows(flow: &FunctionalFlow, snap: &FlowRunSnapshot) -> Vec<NodeReportRow> {
    let secrets = &snap.context.secrets;
    flow.nodes
        .iter()
        .filter(|n| !is_group_node(n))
        .map(|node| {
            let state = snap.node_states.get(&node.id);
            let last_att = state.and_then(|s| s.attempts.last());
            let step_out = snap
                .context
                .nodes
                .get(&node.key)
                .or_else(|| snap.context.steps.get(&node.key));
            let status = state
                .map(|s| s.status.as_str())
                .unwrap_or("pending")
                .to_string();
            let attempts = state
                .map(|s| {
                    if s.attempts.is_empty() {
                        s.attempt
                    } else {
                        s.attempts.len() as u32
                    }
                })
                .unwrap_or(0);
            let http_status = state
                .and_then(|s| s.http_status)
                .or_else(|| last_att.and_then(|a| a.status))
                .or_else(|| step_out.map(|o| o.status).filter(|&st| st > 0));
            let duration_ms = state.map(|s| s.duration_ms).unwrap_or(0);
            let error = state
                .and_then(|s| s.error.as_deref())
                .or_else(|| last_att.and_then(|a| a.error.as_deref()))
                .unwrap_or("")
                .to_string();
            let (curl_redacted, unreplaced_vars) = last_att
                .and_then(|a| a.sent_request.as_ref())
                .or_else(|| step_out.and_then(|o| o.sent_request.as_ref()))
                .map(|req| redact_curl_snapshot(req, secrets))
                .unwrap_or_default();
            let assertions = if let Some(att) = last_att {
                if !att.assertions.is_empty() {
                    att.assertions.clone()
                } else {
                    step_out.map(|o| o.assertions.clone()).unwrap_or_default()
                }
            } else {
                step_out.map(|o| o.assertions.clone()).unwrap_or_default()
            };
            let raw_body = last_att
                .map(|a| {
                    if !a.response_body.is_empty() {
                        a.response_body.as_str()
                    } else {
                        a.body_preview.as_str()
                    }
                })
                .filter(|s| !s.is_empty())
                .or_else(|| step_out.map(|o| o.body_text.as_str()))
                .unwrap_or("");
            let (response_body, body_truncated) = truncate_utf8_bytes(raw_body, MAX_BODY_BYTES);
            NodeReportRow {
                key: node.key.clone(),
                title: node.title.clone(),
                kind: node.kind.clone(),
                status,
                attempts,
                http_status,
                duration_ms,
                error,
                curl_redacted,
                unreplaced_vars,
                assertions,
                response_body,
                body_truncated,
            }
        })
        .collect()
}

fn format_row_pairs(row: &HashMap<String, String>) -> String {
    let mut pairs: Vec<(&str, &str)> = row.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    pairs
        .into_iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<_>>()
        .join(", ")
}

fn escape_md_cell(raw: &str) -> String {
    raw.replace('|', "\\|")
        .replace('\r', " ")
        .replace('\n', " ")
}

fn markdown_fence(content: &str) -> String {
    let mut max_run = 0usize;
    let mut cur = 0usize;
    for ch in content.chars() {
        if ch == '`' {
            cur += 1;
            if cur > max_run {
                max_run = cur;
            }
        } else {
            cur = 0;
        }
    }
    "`".repeat((max_run + 1).max(3))
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(ch),
            c if c.is_control() => {}
            _ => out.push(ch),
        }
    }
    out
}

fn display_env(env_name: &str) -> &str {
    let trimmed = env_name.trim();
    if trimmed.is_empty() {
        "-"
    } else {
        trimmed
    }
}

fn status_class(status: &str) -> &'static str {
    match status {
        "passed" => "status-passed",
        "failed" => "status-failed",
        "skipped" | "cancelled" => "status-skipped",
        "running" => "status-running",
        _ => "status-pending",
    }
}

pub fn build_markdown_report(
    project_name: &str,
    flow: &FunctionalFlow,
    snap: &FlowRunSnapshot,
) -> String {
    let clean = snap.redacted_clone();
    let snap = &clean;
    let (passed, failed, _, _) = compute_counts(flow, snap);
    let duration = compute_duration_ms(flow, snap);
    let pass_rate = format_pass_rate(passed, failed);
    let trigger = normalize_trigger(&snap.trigger);
    let env_name = display_env(&snap.env_name);
    let finished = snap.finished_at.as_deref().unwrap_or("-");
    let nodes = collect_node_rows(flow, snap);

    let mut out = String::new();
    out.push_str(&format!("# 测试报告：{}\n\n", escape_md_cell(&flow.name)));
    out.push_str("| 项 | 值 |\n| --- | --- |\n");
    out.push_str(&format!("| 项目 | {} |\n", escape_md_cell(project_name)));
    out.push_str(&format!("| 编排 | {} (`{}`) |\n", escape_md_cell(&flow.name), escape_md_cell(&flow.id)));
    out.push_str(&format!("| 环境 | {} |\n", escape_md_cell(env_name)));
    out.push_str(&format!("| 触发方式 | {} |\n", escape_md_cell(trigger)));
    out.push_str(&format!("| 运行模式 | {} |\n", escape_md_cell(&snap.mode)));
    out.push_str(&format!("| 状态 | **{}** |\n", escape_md_cell(&snap.status)));
    out.push_str(&format!("| 运行 ID | `{}` |\n", escape_md_cell(&snap.run_id)));
    out.push_str(&format!("| 开始时间 | {} |\n", escape_md_cell(&snap.started_at)));
    out.push_str(&format!("| 结束时间 | {} |\n", escape_md_cell(finished)));
    out.push_str(&format!("| 总耗时 | {} |\n", format_duration_ms(duration)));
    out.push_str(&format!(
        "| 通过率 | {} (通过 {} / 失败 {}) |\n\n",
        pass_rate, passed, failed
    ));

    if let Some(err) = snap.error.as_deref().filter(|s| !s.trim().is_empty()) {
        out.push_str(&format!("> 编排错误：{}\n\n", escape_md_cell(err)));
    }

    if !snap.iterations.is_empty() {
        out.push_str("## 数据集迭代\n\n");
        out.push_str("| # | 状态 | 耗时 | 通过 | 失败 | 参数 | 错误 |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- | --- |\n");
        for iter in &snap.iterations {
            let params = format_row_pairs(&iter.row);
            let err = iter.error.as_deref().unwrap_or("");
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} |\n",
                iter.index,
                escape_md_cell(&iter.status),
                format_duration_ms(iter.duration_ms),
                iter.passed_count,
                iter.failed_count,
                escape_md_cell(&params),
                escape_md_cell(err),
            ));
        }
        out.push('\n');
    }

    out.push_str("## 节点摘要\n\n");
    out.push_str("| Key | 标题 | 类型 | 状态 | 尝试 | HTTP | 耗时 | 错误 |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- | --- | --- |\n");
    for node in &nodes {
        let http = node
            .http_status
            .map(|c| c.to_string())
            .unwrap_or_else(|| "-".to_string());
        out.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} | {} | {} |\n",
            escape_md_cell(&node.key),
            escape_md_cell(&node.title),
            escape_md_cell(&node.kind),
            escape_md_cell(&node.status),
            node.attempts,
            http,
            format_duration_ms(node.duration_ms),
            escape_md_cell(&node.error),
        ));
    }
    out.push('\n');

    out.push_str("## 节点详情\n\n");
    for node in &nodes {
        let http = node
            .http_status
            .map(|c| c.to_string())
            .unwrap_or_else(|| "-".to_string());
        out.push_str(&format!(
            "### {} (`{}`)\n\n- 类型: `{}` | 状态: **{}** | 尝试: {} | HTTP: {} | 耗时: {}\n\n",
            escape_md_cell(&node.title),
            escape_md_cell(&node.key),
            escape_md_cell(&node.kind),
            escape_md_cell(&node.status),
            node.attempts,
            http,
            format_duration_ms(node.duration_ms),
        ));
        if !node.error.trim().is_empty() {
            out.push_str(&format!("> 错误：{}\n\n", escape_md_cell(&node.error)));
        }
        if !node.unreplaced_vars.is_empty() {
            out.push_str(&format!(
                "> 未替换变量：`{}`\n\n",
                escape_md_cell(&node.unreplaced_vars.join(", "))
            ));
        }
        if !node.curl_redacted.is_empty() {
            let fence = markdown_fence(&node.curl_redacted);
            out.push_str("<details><summary>cURL (脱敏)</summary>\n\n");
            out.push_str(&format!("{}bash\n{}\n{}\n\n", fence, node.curl_redacted, fence));
            out.push_str("</details>\n\n");
        }
        if !node.assertions.is_empty() {
            let a_pass = node.assertions.iter().filter(|a| a.passed).count();
            let a_fail = node.assertions.len() - a_pass;
            let open_attr = if a_fail > 0 { " open" } else { "" };
            out.push_str(&format!(
                "<details{}><summary>断言结果 (通过 {} / 失败 {})</summary>\n\n",
                open_attr, a_pass, a_fail
            ));
            for a in &node.assertions {
                let mark = if a.passed { "PASS" } else { "FAIL" };
                let detail = if a.message.is_empty() {
                    format!(
                        "{} {} {} expected={} actual={}",
                        a.source, a.path, a.operator, a.expected, a.actual
                    )
                } else {
                    a.message.clone()
                };
                out.push_str(&format!("- **[{}]** {}\n", mark, escape_md_cell(&detail)));
            }
            out.push_str("\n</details>\n\n");
        }
        if !node.response_body.is_empty() {
            let lang = if serde_json::from_str::<Value>(&node.response_body).is_ok() {
                "json"
            } else {
                "text"
            };
            let fence = markdown_fence(&node.response_body);
            let notice = if node.body_truncated {
                "\n... [已截断，仅展示前 16KB]"
            } else {
                ""
            };
            out.push_str("<details><summary>响应体</summary>\n\n");
            out.push_str(&format!(
                "{}{}\n{}{}\n{}\n\n",
                fence, lang, node.response_body, notice, fence
            ));
            out.push_str("</details>\n\n");
        }
    }

    out
}

pub fn build_html_report(
    project_name: &str,
    flow: &FunctionalFlow,
    snap: &FlowRunSnapshot,
) -> String {
    let clean = snap.redacted_clone();
    let snap = &clean;
    let (passed, failed, _, _) = compute_counts(flow, snap);
    let duration = compute_duration_ms(flow, snap);
    let pass_rate = format_pass_rate(passed, failed);
    let trigger = normalize_trigger(&snap.trigger);
    let env_name = display_env(&snap.env_name);
    let finished = snap.finished_at.as_deref().unwrap_or("-");
    let nodes = collect_node_rows(flow, snap);

    let mut html = String::with_capacity(8192);
    html.push_str("<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\">");
    html.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">");
    html.push_str(&format!("<title>测试报告 - {}</title>", escape_html(&flow.name)));
    html.push_str("<style>");
    html.push_str(":root{color-scheme:light dark;--bg:#f5f6f8;--card:#ffffff;--border:#e2e5ea;--text:#181b20;--muted:#5e6673;--code-bg:#f0f2f5;--ok:#15803d;--ok-bg:#dcfce7;--fail:#b91c1c;--fail-bg:#fee2e2;--skip:#4b5563;--skip-bg:#e5e7eb;--warn:#92400e;--warn-bg:#fef3c7;--accent:#1d4ed8;--accent-bg:#dbeafe;}");
    html.push_str("@media (prefers-color-scheme: dark){:root{--bg:#0f1115;--card:#171a21;--border:#2a303c;--text:#edf0f5;--muted:#9aa3b2;--code-bg:#11141a;--ok:#4ade80;--ok-bg:#123322;--fail:#f87171;--fail-bg:#3b1618;--skip:#cbd5e1;--skip-bg:#272c36;--warn:#fbbf24;--warn-bg:#3a2b10;--accent:#60a5fa;--accent-bg:#172b4d;}}");
    html.push_str("*{box-sizing:border-box;}body{margin:0;padding:24px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,'Helvetica Neue',Arial,sans-serif;background:var(--bg);color:var(--text);line-height:1.5;}");
    html.push_str(".container{max-width:1120px;margin:0 auto;}header{margin-bottom:20px;}h1{margin:0 0 8px;font-size:24px;}h2{margin:28px 0 12px;font-size:18px;}");
    html.push_str(".meta{color:var(--muted);font-size:13px;display:flex;flex-wrap:wrap;gap:14px;}.kpis{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px;margin:18px 0;}");
    html.push_str(".kpi{background:var(--card);border:1px solid var(--border);border-radius:10px;padding:14px 16px;}.kpi-label{font-size:12px;color:var(--muted);margin-bottom:6px;}.kpi-value{font-size:22px;font-weight:700;}");
    html.push_str(".badge{display:inline-flex;align-items:center;padding:2px 8px;border-radius:999px;font-size:12px;font-weight:600;white-space:nowrap;}");
    html.push_str(".status-passed{color:var(--ok);background:var(--ok-bg);}.status-failed{color:var(--fail);background:var(--fail-bg);}.status-skipped,.status-pending{color:var(--skip);background:var(--skip-bg);}.status-running{color:var(--accent);background:var(--accent-bg);}.badge-warn{color:var(--warn);background:var(--warn-bg);}.badge-neutral{color:var(--muted);background:var(--code-bg);}");
    html.push_str(".banner-error{background:var(--fail-bg);color:var(--fail);border:1px solid var(--fail);border-radius:8px;padding:12px 14px;margin:14px 0;font-size:13px;}");
    html.push_str("table{width:100%;border-collapse:collapse;background:var(--card);border:1px solid var(--border);border-radius:10px;overflow:hidden;font-size:13px;}th,td{text-align:left;padding:10px 12px;border-bottom:1px solid var(--border);vertical-align:top;}th{color:var(--muted);font-weight:600;background:var(--code-bg);}tr:last-child td{border-bottom:none;}");
    html.push_str(".node-card{background:var(--card);border:1px solid var(--border);border-radius:10px;padding:16px;margin-bottom:12px;}.node-head{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:10px;margin-bottom:8px;}.node-title{display:flex;flex-wrap:wrap;align-items:center;gap:8px;font-size:15px;font-weight:600;}.node-stats{display:flex;flex-wrap:wrap;align-items:center;gap:8px;font-size:12px;color:var(--muted);}");
    html.push_str("details{margin-top:10px;border:1px solid var(--border);border-radius:8px;background:var(--bg);padding:8px 12px;}summary{cursor:pointer;font-size:13px;font-weight:600;}");
    html.push_str("pre{margin:10px 0 2px;padding:12px;background:var(--code-bg);border-radius:6px;overflow:auto;max-height:420px;font-size:12px;font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;white-space:pre-wrap;word-break:break-word;}");
    html.push_str(".assert-list{list-style:none;padding:0;margin:10px 0 2px;display:flex;flex-direction:column;gap:6px;}.assert-item{display:flex;flex-wrap:wrap;align-items:center;gap:8px;font-size:12px;}.err-text{color:var(--fail);font-size:13px;margin:8px 0 0;}");
    html.push_str("</style></head><body><div class=\"container\">");

    html.push_str("<header>");
    html.push_str(&format!("<h1>测试报告：{}</h1>", escape_html(&flow.name)));
    html.push_str("<div class=\"meta\">");
    html.push_str(&format!("<span>项目：{}</span>", escape_html(project_name)));
    html.push_str(&format!("<span>编排 ID：{}</span>", escape_html(&flow.id)));
    html.push_str(&format!("<span>环境：{}</span>", escape_html(env_name)));
    html.push_str(&format!("<span>触发方式：{}</span>", escape_html(trigger)));
    html.push_str(&format!("<span>模式：{}</span>", escape_html(&snap.mode)));
    html.push_str(&format!("<span>运行 ID：{}</span>", escape_html(&snap.run_id)));
    html.push_str(&format!("<span>开始：{}</span>", escape_html(&snap.started_at)));
    html.push_str(&format!("<span>结束：{}</span>", escape_html(finished)));
    html.push_str("</div></header>");

    html.push_str("<section class=\"kpis\">");
    html.push_str(&format!(
        "<div class=\"kpi\"><div class=\"kpi-label\">状态</div><div class=\"kpi-value\"><span class=\"badge {}\">{}</span></div></div>",
        status_class(&snap.status),
        escape_html(&snap.status),
    ));
    html.push_str(&format!(
        "<div class=\"kpi\"><div class=\"kpi-label\">通过率</div><div class=\"kpi-value\">{}</div></div>",
        escape_html(&pass_rate),
    ));
    html.push_str(&format!(
        "<div class=\"kpi\"><div class=\"kpi-label\">通过</div><div class=\"kpi-value\" style=\"color:var(--ok)\">{}</div></div>",
        passed,
    ));
    html.push_str(&format!(
        "<div class=\"kpi\"><div class=\"kpi-label\">失败</div><div class=\"kpi-value\" style=\"color:var(--fail)\">{}</div></div>",
        failed,
    ));
    html.push_str(&format!(
        "<div class=\"kpi\"><div class=\"kpi-label\">总耗时</div><div class=\"kpi-value\">{}</div></div>",
        escape_html(&format_duration_ms(duration)),
    ));
    html.push_str("</section>");

    if let Some(err) = snap.error.as_deref().filter(|s| !s.trim().is_empty()) {
        html.push_str(&format!(
            "<div class=\"banner-error\">编排错误：{}</div>",
            escape_html(err)
        ));
    }

    if !snap.iterations.is_empty() {
        html.push_str("<h2>数据集迭代</h2><table><thead><tr>");
        html.push_str("<th>#</th><th>状态</th><th>耗时</th><th>通过</th><th>失败</th><th>参数</th><th>错误</th>");
        html.push_str("</tr></thead><tbody>");
        for iter in &snap.iterations {
            let params = format_row_pairs(&iter.row);
            let err = iter.error.as_deref().unwrap_or("");
            html.push_str(&format!(
                "<tr><td>{}</td><td><span class=\"badge {}\">{}</span></td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                iter.index,
                status_class(&iter.status),
                escape_html(&iter.status),
                escape_html(&format_duration_ms(iter.duration_ms)),
                iter.passed_count,
                iter.failed_count,
                escape_html(&params),
                escape_html(err),
            ));
        }
        html.push_str("</tbody></table>");
    }

    html.push_str("<h2>节点详情</h2>");
    for node in &nodes {
        html.push_str("<section class=\"node-card\"><div class=\"node-head\"><div class=\"node-title\">");
        html.push_str(&format!("<span class=\"badge badge-neutral\">{}</span>", escape_html(&node.key)));
        html.push_str(&format!("<span>{}</span>", escape_html(&node.title)));
        html.push_str(&format!("<span class=\"badge badge-neutral\">{}</span>", escape_html(&node.kind)));
        if !node.unreplaced_vars.is_empty() {
            html.push_str(&format!(
                "<span class=\"badge badge-warn\">未替换变量: {}</span>",
                escape_html(&node.unreplaced_vars.join(", "))
            ));
        }
        html.push_str("</div><div class=\"node-stats\">");
        html.push_str(&format!(
            "<span class=\"badge {}\">{}</span>",
            status_class(&node.status),
            escape_html(&node.status),
        ));
        if let Some(code) = node.http_status {
            html.push_str(&format!("<span class=\"badge badge-neutral\">HTTP {}</span>", code));
        }
        html.push_str(&format!("<span>尝试 {}</span>", node.attempts));
        html.push_str(&format!("<span>{}</span>", escape_html(&format_duration_ms(node.duration_ms))));
        html.push_str("</div></div>");

        if !node.error.trim().is_empty() {
            html.push_str(&format!("<div class=\"err-text\">错误：{}</div>", escape_html(&node.error)));
        }
        if !node.curl_redacted.is_empty() {
            html.push_str(&format!(
                "<details><summary>cURL (脱敏)</summary><pre><code>{}</code></pre></details>",
                escape_html(&node.curl_redacted)
            ));
        }
        if !node.assertions.is_empty() {
            let a_pass = node.assertions.iter().filter(|a| a.passed).count();
            let a_fail = node.assertions.len() - a_pass;
            let open_attr = if a_fail > 0 { " open" } else { "" };
            html.push_str(&format!(
                "<details{}><summary>断言结果 (通过 {} / 失败 {})</summary><ul class=\"assert-list\">",
                open_attr, a_pass, a_fail
            ));
            for a in &node.assertions {
                let (cls, label) = if a.passed {
                    ("status-passed", "PASS")
                } else {
                    ("status-failed", "FAIL")
                };
                let text = if a.message.is_empty() {
                    format!(
                        "{} {} {} expected={} actual={}",
                        a.source, a.path, a.operator, a.expected, a.actual
                    )
                } else {
                    a.message.clone()
                };
                html.push_str(&format!(
                    "<li class=\"assert-item\"><span class=\"badge {}\">{}</span><span>{}</span></li>",
                    cls,
                    label,
                    escape_html(&text)
                ));
            }
            html.push_str("</ul></details>");
        }
        if !node.response_body.is_empty() {
            let notice = if node.body_truncated {
                "\n... [已截断，仅展示前 16KB]"
            } else {
                ""
            };
            html.push_str(&format!(
                "<details><summary>响应体</summary><pre><code>{}{}</code></pre></details>",
                escape_html(&node.response_body),
                escape_html(notice)
            ));
        }
        html.push_str("</section>");
    }

    html.push_str("</div></body></html>");
    html
}

pub fn build_junit_xml(
    project_name: &str,
    flow: &FunctionalFlow,
    snap: &FlowRunSnapshot,
) -> String {
    let clean = snap.redacted_clone();
    let snap = &clean;
    let nodes = collect_node_rows(flow, snap);
    let tests = nodes.len();
    let failures = nodes.iter().filter(|n| n.status == "failed").count();
    let skipped = nodes
        .iter()
        .filter(|n| matches!(n.status.as_str(), "skipped" | "cancelled" | "pending"))
        .count();
    let total_secs = compute_duration_ms(flow, snap) as f64 / 1000.0;
    let suite_name = if project_name.trim().is_empty() {
        flow.name.clone()
    } else {
        format!("{} / {}", project_name, flow.name)
    };
    let classname = format!("{}.{}", project_name.trim(), flow.id.trim())
        .trim_matches('.')
        .to_string();

    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" errors=\"0\" skipped=\"{}\" time=\"{:.3}\" timestamp=\"{}\">\n",
        escape_xml(&suite_name),
        tests,
        failures,
        skipped,
        total_secs,
        escape_xml(&snap.started_at),
    ));
    for node in &nodes {
        let node_secs = node.duration_ms as f64 / 1000.0;
        let case_name = format!("{} ({})", node.title, node.key);
        let attrs = format!(
            "classname=\"{}\" name=\"{}\" time=\"{:.3}\"",
            escape_xml(&classname),
            escape_xml(&case_name),
            node_secs,
        );
        if node.status == "failed" {
            let mut detail_parts = vec![];
            if !node.error.trim().is_empty() {
                detail_parts.push(node.error.clone());
            }
            for a in node.assertions.iter().filter(|a| !a.passed) {
                let msg = if a.message.is_empty() {
                    format!(
                        "{} {} {} expected={} actual={}",
                        a.source, a.path, a.operator, a.expected, a.actual
                    )
                } else {
                    a.message.clone()
                };
                detail_parts.push(format!("ASSERT FAIL: {}", msg));
            }
            let message = if !node.error.trim().is_empty() {
                node.error.clone()
            } else {
                detail_parts
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "node failed".to_string())
            };
            let body = detail_parts.join("\n");
            xml.push_str(&format!(
                "  <testcase {}><failure message=\"{}\">{}</failure></testcase>\n",
                attrs,
                escape_xml(&message),
                escape_xml(&body),
            ));
        } else if node.status == "skipped" {
            xml.push_str(&format!("  <testcase {}><skipped/></testcase>\n", attrs));
        } else if matches!(node.status.as_str(), "cancelled" | "pending") {
            xml.push_str(&format!(
                "  <testcase {}><skipped message=\"{}\"/></testcase>\n",
                attrs,
                escape_xml(&node.status),
            ));
        } else {
            xml.push_str(&format!("  <testcase {}/>\n", attrs));
        }
    }
    xml.push_str("</testsuite>\n");
    xml
}

pub fn export_report_to_data_dir(
    data_dir: &Path,
    project_name: &str,
    flow: &FunctionalFlow,
    snap: &FlowRunSnapshot,
    format: &str,
) -> Result<(PathBuf, String)> {
    let (ext, content) = match format.trim().to_ascii_lowercase().as_str() {
        "html" | "htm" => ("html", build_html_report(project_name, flow, snap)),
        "md" | "markdown" => ("md", build_markdown_report(project_name, flow, snap)),
        "junit" | "xml" => ("xml", build_junit_xml(project_name, flow, snap)),
        other => bail!("不支持的报告格式: {}", other),
    };
    let reports_dir = data_dir.join("reports");
    std::fs::create_dir_all(&reports_dir)
        .with_context(|| format!("创建报告目录失败: {}", reports_dir.display()))?;
    let safe_name = sanitize_id(&flow.name);
    let safe_flow = if safe_name.chars().any(|c| c.is_ascii_alphanumeric()) {
        safe_name
    } else {
        let safe_id = sanitize_id(&flow.id);
        if safe_id.is_empty() {
            "flow".to_string()
        } else {
            safe_id
        }
    };
    let ts = Local::now().format("%Y%m%d-%H%M%S");
    let path = reports_dir.join(format!("Hostwren-TestReport-{}-{}.{}", safe_flow, ts, ext));
    std::fs::write(&path, content.as_bytes())
        .with_context(|| format!("写入报告文件失败: {}", path.display()))?;
    let canonical = std::fs::canonicalize(&path).unwrap_or(path);
    Ok((canonical, content))
}

pub fn parse_dataset_rows(format: &str, raw: &str) -> Result<Vec<HashMap<String, String>>> {
    let cleaned = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if cleaned.trim().is_empty() {
        return Ok(vec![]);
    }
    match format.trim().to_ascii_lowercase().as_str() {
        "json" => parse_json_dataset(cleaned),
        "csv" => parse_csv_dataset(cleaned),
        other => bail!("不支持的数据集格式: {}", other),
    }
}

fn parse_json_dataset(raw: &str) -> Result<Vec<HashMap<String, String>>> {
    let val: Value = serde_json::from_str(raw.trim()).context("解析 JSON 数据集失败")?;
    let arr = val
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("JSON 数据集必须是对象数组"))?;
    let mut rows = Vec::with_capacity(arr.len());
    for (idx, item) in arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("JSON 数据集第 {} 行不是对象", idx + 1))?;
        let mut row = HashMap::with_capacity(obj.len());
        for (k, v) in obj {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                Value::Array(_) | Value::Object(_) => serde_json::to_string(v)?,
            };
            row.insert(k.clone(), text);
        }
        rows.push(row);
    }
    Ok(rows)
}

fn parse_csv_records(raw: &str) -> Result<Vec<Vec<String>>> {
    let mut records: Vec<Vec<String>> = vec![];
    let mut row: Vec<String> = vec![];
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' => {
                in_quotes = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut row));
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut row));
            }
            other => {
                field.push(other);
            }
        }
    }
    if in_quotes {
        bail!("CSV 数据集存在未闭合的双引号");
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        records.push(row);
    }
    Ok(records)
}

fn is_blank_csv_row(row: &[String]) -> bool {
    row.iter().all(|cell| cell.trim().is_empty())
}

fn parse_csv_dataset(raw: &str) -> Result<Vec<HashMap<String, String>>> {
    let records = parse_csv_records(raw)?;
    let mut iter = records.into_iter().filter(|r| !is_blank_csv_row(r));
    let Some(header_row) = iter.next() else {
        return Ok(vec![]);
    };
    let headers: Vec<String> = header_row.into_iter().map(|h| h.trim().to_string()).collect();
    let mut out = vec![];
    for record in iter {
        let mut map = HashMap::new();
        for (idx, header) in headers.iter().enumerate() {
            if header.is_empty() {
                continue;
            }
            let val = record.get(idx).cloned().unwrap_or_default();
            map.insert(header.clone(), val);
        }
        out.push(map);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AttemptSnapshot, DatasetIterationResult, FlowContext, NodeRunState, SentRequestSnapshot,
        StepOutput,
    };
    use chrono::Duration;
    use uuid::Uuid;

    fn sample_flow() -> FunctionalFlow {
        FunctionalFlow {
            id: "flow-demo".to_string(),
            name: "核心支付流程".to_string(),
            nodes: vec![
                FlowNode {
                    id: "grp-1".to_string(),
                    key: "grp".to_string(),
                    kind: "parallel_group".to_string(),
                    title: "并发组".to_string(),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-1".to_string(),
                    key: "login".to_string(),
                    kind: "api_step".to_string(),
                    title: "登录".to_string(),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-2".to_string(),
                    key: "pay".to_string(),
                    kind: "api_step".to_string(),
                    title: "下单支付".to_string(),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-3".to_string(),
                    key: "notify".to_string(),
                    kind: "webhook_notify".to_string(),
                    title: "告警通知".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }

    fn sample_snapshot(flow_id: &str, run_id: &str, started: DateTime<Utc>) -> FlowRunSnapshot {
        let mut secrets = HashMap::new();
        secrets.insert("apiToken".to_string(), "super-secret-token-123".to_string());
        let mut context = FlowContext {
            secrets,
            ..Default::default()
        };
        context.insert_node_output(
            "login".to_string(),
            StepOutput {
                status: 200,
                duration_ms: 120,
                body_text: "ok".to_string(),
                ..Default::default()
            },
        );
        let long_body = "a".repeat(MAX_BODY_BYTES + 256);
        let mut node_states = HashMap::new();
        node_states.insert(
            "grp-1".to_string(),
            NodeRunState {
                status: "passed".to_string(),
                attempt: 1,
                max_attempts: 1,
                duration_ms: 200,
                http_status: None,
                error: None,
                attempts: vec![],
            },
        );
        node_states.insert(
            "n-1".to_string(),
            NodeRunState {
                status: "passed".to_string(),
                attempt: 1,
                max_attempts: 1,
                duration_ms: 120,
                http_status: Some(200),
                error: None,
                attempts: vec![AttemptSnapshot {
                    attempt: 1,
                    timestamp: started.to_rfc3339(),
                    status: Some(200),
                    duration_ms: 120,
                    passed: true,
                    fail_fast_hit: false,
                    error: None,
                    body_preview: String::new(),
                    assertions: vec![AssertionResult {
                        rule_id: "r1".to_string(),
                        passed: true,
                        source: "status".to_string(),
                        path: String::new(),
                        operator: "eq".to_string(),
                        expected: "200".to_string(),
                        actual: "200".to_string(),
                        message: String::new(),
                    }],
                    sent_request: Some(SentRequestSnapshot {
                        method: "POST".to_string(),
                        url: "example.com".to_string(),
                        curl: "curl -H 'Authorization: Bearer super-secret-token-123' example.com".to_string(),
                        curl_redacted: "curl -H 'Authorization: Bearer super-secret-token-123' example.com".to_string(),
                        unreplaced_vars: vec!["env.missing".to_string()],
                        ..Default::default()
                    }),
                    response_headers: HashMap::new(),
                    response_body: long_body,
                }],
            },
        );
        node_states.insert(
            "n-2".to_string(),
            NodeRunState {
                status: "failed".to_string(),
                attempt: 2,
                max_attempts: 2,
                duration_ms: 340,
                http_status: Some(500),
                error: Some("<script>alert(1)</script> & \"bad\"".to_string()),
                attempts: vec![AttemptSnapshot {
                    attempt: 2,
                    timestamp: started.to_rfc3339(),
                    status: Some(500),
                    duration_ms: 180,
                    passed: false,
                    fail_fast_hit: false,
                    error: Some("<script>alert(1)</script> & \"bad\"".to_string()),
                    body_preview: "<script>xss()</script>".to_string(),
                    assertions: vec![AssertionResult {
                        rule_id: "r2".to_string(),
                        passed: false,
                        source: "json".to_string(),
                        path: "code".to_string(),
                        operator: "eq".to_string(),
                        expected: "0".to_string(),
                        actual: "500".to_string(),
                        message: "expected 0 got <500>".to_string(),
                    }],
                    sent_request: None,
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                }],
            },
        );
        node_states.insert(
            "n-3".to_string(),
            NodeRunState {
                status: "skipped".to_string(),
                attempt: 0,
                max_attempts: 1,
                duration_ms: 0,
                http_status: None,
                error: None,
                attempts: vec![],
            },
        );
        let mut iter_row = HashMap::new();
        iter_row.insert("user".to_string(), "alice<1>".to_string());
        FlowRunSnapshot {
            run_id: run_id.to_string(),
            flow_id: flow_id.to_string(),
            mode: "full".to_string(),
            status: "failed".to_string(),
            started_at: started.to_rfc3339(),
            finished_at: Some((started + Duration::milliseconds(650)).to_rfc3339()),
            error: None,
            context,
            node_states,
            edge_states: HashMap::new(),
            notifications: vec![],
            trigger: "schedule".to_string(),
            env_name: "staging".to_string(),
            iterations: vec![DatasetIterationResult {
                index: 1,
                row: iter_row,
                status: "passed".to_string(),
                duration_ms: 650,
                passed_count: 1,
                failed_count: 0,
                error: None,
            }],
        }
    }

    #[test]
    fn sanitize_id_replaces_unsafe_chars() {
        assert_eq!(sanitize_id("flow/a:b 1-2_3"), "flow_a_b_1-2_3");
    }

    #[test]
    fn history_archive_prunes_and_supports_load_delete() {
        let base_dir = std::env::temp_dir().join(format!("orbit-report-test-{}", Uuid::new_v4()));
        let flow = sample_flow();
        let base_ts = DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        for i in 0..35 {
            let snap = sample_snapshot(
                &flow.id,
                &format!("run-{}", i),
                base_ts + Duration::seconds(i as i64),
            );
            archive_flow_run(&base_dir, &snap, 30).unwrap();
        }
        let hist = list_flow_history(&base_dir, &flow);
        assert_eq!(hist.len(), 30);
        assert_eq!(hist[0].run_id, "run-34");
        assert_eq!(hist[29].run_id, "run-5");
        assert_eq!(hist[0].trigger, "schedule");
        assert_eq!(hist[0].env_name, "staging");
        assert_eq!(hist[0].iteration_count, 1);

        let loaded = load_flow_history_run(&base_dir, &flow.id, "run-34").unwrap();
        assert_eq!(loaded.context.secrets.get("apiToken").map(String::as_str), Some("***"));
        let curl = loaded.node_states["n-1"].attempts[0]
            .sent_request
            .as_ref()
            .unwrap()
            .curl_redacted
            .clone();
        assert!(!curl.contains("super-secret-token-123"));
        assert!(load_flow_history_run(&base_dir, &flow.id, "run-0").is_err());

        assert!(delete_flow_history_run(&base_dir, &flow.id, "run-34").unwrap());
        assert!(!delete_flow_history_run(&base_dir, &flow.id, "run-34").unwrap());
        assert_eq!(list_flow_history(&base_dir, &flow).len(), 29);

        let extra = sample_snapshot(&flow.id, "run-99", base_ts + Duration::seconds(99));
        archive_flow_run(&base_dir, &extra, 0).unwrap();
        assert_eq!(list_flow_history(&base_dir, &flow).len(), 30);

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn builds_markdown_html_and_junit_reports_with_escaping() {
        let flow = sample_flow();
        let started = DateTime::parse_from_rfc3339("2026-02-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let snap = sample_snapshot(&flow.id, "run-html", started);

        let md = build_markdown_report("项目<A>", &flow, &snap);
        assert!(md.contains("数据集迭代"));
        assert!(md.contains("cURL (脱敏)"));
        assert!(md.contains("env.missing"));
        assert!(md.contains("已截断"));
        assert!(!md.contains("super-secret-token-123"));
        assert!(!md.contains("### 并发组"));

        let html = build_html_report("项目<A>", &flow, &snap);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("@media (prefers-color-scheme: dark)"));
        assert!(html.contains("cURL (脱敏)"));
        assert!(html.contains("env.missing"));
        assert!(html.contains("alice&lt;1&gt;"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("super-secret-token-123"));

        let xml = build_junit_xml("项目<A>", &flow, &snap);
        assert!(xml.contains("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("tests=\"3\" failures=\"1\" errors=\"0\" skipped=\"1\""));
        assert!(xml.contains("<failure message=\"&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;bad&quot;\">"));
        assert!(xml.contains("<skipped/>"));
        assert!(!xml.contains("<script>"));
    }

    #[test]
    fn parses_csv_and_json_datasets() {
        let csv = "name,note,city\r\n\"Alice, Jr.\",\"says \"\"hi\"\"\",Beijing\r\nBob,\"line1\nline2\",\r\n\r\n";
        let rows = parse_dataset_rows("csv", csv).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("name").map(String::as_str), Some("Alice, Jr."));
        assert_eq!(rows[0].get("note").map(String::as_str), Some("says \"hi\""));
        assert_eq!(rows[0].get("city").map(String::as_str), Some("Beijing"));
        assert_eq!(rows[1].get("note").map(String::as_str), Some("line1\nline2"));
        assert_eq!(rows[1].get("city").map(String::as_str), Some(""));
        assert!(parse_dataset_rows("csv", "a,b\n\"unclosed,1").is_err());

        let json_raw = r#"[{"id":1,"ok":true,"empty":null,"meta":{"k":"v"},"tags":["x","y"],"name":"z"}]"#;
        let json_rows = parse_dataset_rows("json", json_raw).unwrap();
        assert_eq!(json_rows.len(), 1);
        assert_eq!(json_rows[0].get("id").map(String::as_str), Some("1"));
        assert_eq!(json_rows[0].get("ok").map(String::as_str), Some("true"));
        assert_eq!(json_rows[0].get("empty").map(String::as_str), Some(""));
        assert_eq!(json_rows[0].get("meta").map(String::as_str), Some("{\"k\":\"v\"}"));
        assert_eq!(json_rows[0].get("tags").map(String::as_str), Some("[\"x\",\"y\"]"));
        assert_eq!(json_rows[0].get("name").map(String::as_str), Some("z"));
        assert!(parse_dataset_rows("json", r#"{"not":"array"}"#).is_err());
    }

    #[test]
    fn reports_and_archive_redact_secret_tokens_in_node_and_notification_errors() {
        let base_dir = std::env::temp_dir().join(format!("orbit-report-redact-{}", Uuid::new_v4()));
        let flow = sample_flow();
        let started = DateTime::parse_from_rfc3339("2026-02-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut snap = sample_snapshot(&flow.id, "run-redact", started);
        snap.node_states.get_mut("n-2").unwrap().error = Some(
            "Webhook 发送失败: http://127.0.0.1:9/hook?access_token=SECRET super-secret-token-123"
                .to_string(),
        );
        snap.notifications
            .push(crate::models::NotificationDeliveryResult {
                channel_id: "ch1".to_string(),
                channel_name: "钉钉".to_string(),
                provider: "dingtalk".to_string(),
                event: "flow.failed".to_string(),
                ok: false,
                error: Some(
                    "http://127.0.0.1:9/fb?access_token=SECRET super-secret-token-123".to_string(),
                ),
                timestamp: started.to_rfc3339(),
                ..Default::default()
            });

        let archived = archive_flow_run(&base_dir, &snap, 30).unwrap();
        let raw_archived = std::fs::read_to_string(&archived).unwrap();
        assert!(!raw_archived.contains("SECRET"));
        assert!(!raw_archived.contains("super-secret-token-123"));

        let md = build_markdown_report("项目", &flow, &snap);
        assert!(!md.contains("SECRET"));
        assert!(!md.contains("super-secret-token-123"));

        let html = build_html_report("项目", &flow, &snap);
        assert!(!html.contains("SECRET"));
        assert!(!html.contains("super-secret-token-123"));

        let xml = build_junit_xml("项目", &flow, &snap);
        assert!(!xml.contains("SECRET"));
        assert!(!xml.contains("super-secret-token-123"));

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn export_report_to_data_dir_writes_inside_data_dir_reports() {
        let base_dir = std::env::temp_dir().join(format!("orbit-report-export-{}", Uuid::new_v4()));
        let flow = sample_flow();
        let started = DateTime::parse_from_rfc3339("2026-02-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let snap = sample_snapshot(&flow.id, "run-export", started);

        let (html_path, html_content) =
            export_report_to_data_dir(&base_dir, "项目", &flow, &snap, "html").unwrap();
        let (md_path, md_content) =
            export_report_to_data_dir(&base_dir, "项目", &flow, &snap, "md").unwrap();

        let canon_reports = std::fs::canonicalize(base_dir.join("reports")).unwrap();
        assert!(html_path.starts_with(&canon_reports));
        assert!(md_path.starts_with(&canon_reports));
        assert!(html_path.is_file());
        assert!(md_path.is_file());
        assert!(!html_content.contains("super-secret-token-123"));
        assert!(!md_content.contains("super-secret-token-123"));
        assert_eq!(std::fs::read_to_string(&html_path).unwrap(), html_content);
        assert_eq!(std::fs::read_to_string(&md_path).unwrap(), md_content);

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[test]
    fn redacted_snapshot_masks_headers_and_env() {
        let flow = sample_flow();
        let started = DateTime::parse_from_rfc3339("2026-02-01T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut snap = sample_snapshot(&flow.id, "run-snap-redact", started);
        snap.context
            .env
            .insert("adminPassword".to_string(), "pw-secret".to_string());
        snap.context
            .env
            .insert("apiToken".to_string(), "tok-secret".to_string());
        snap.node_states
            .get_mut("n-1")
            .unwrap()
            .attempts[0]
            .response_headers
            .insert("Set-Cookie".to_string(), "sid=abc".to_string());
        let clean = redacted_snapshot(&snap);
        assert_eq!(clean.context.env.get("adminPassword").map(String::as_str), Some("***"));
        assert_eq!(clean.context.env.get("apiToken").map(String::as_str), Some("***"));
        assert_eq!(
            clean.node_states["n-1"].attempts[0]
                .response_headers
                .get("Set-Cookie")
                .map(String::as_str),
            Some("***")
        );
    }
}
