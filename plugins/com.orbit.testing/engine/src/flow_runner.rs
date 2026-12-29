use crate::curl::{redact_urls_in_text, replace_secrets, shell_single_quote};
use crate::db_exec::execute_db_node;
use crate::http_exec::{
    execute_request_with_hooks, resolve_inherited_request, JsSingleflight, ScriptCatalog,
    SessionCookieJar,
};
use crate::models::{
    ApiRequestSpec, AssertionResult, AttemptSnapshot, DatasetIterationResult, FlowContext,
    FlowEdge, FlowNode, FlowRunSnapshot, FunctionalFlow, JsScriptSpec, NodeRunState,
    NotificationDeliveryResult, SentRequestSnapshot, StepOutput, TestProject, WebhookChannel,
};
use crate::template::{
    detect_unreplaced_vars, evaluate_assertions, extract_referenced_js_keys_any,
    extract_referenced_js_keys_from_texts, extract_referenced_node_keys,
    extract_referenced_node_keys_any, extract_referenced_node_keys_from_texts, render_string,
    resolve_expr,
};
use crate::webhook::{
    build_default_markdown, build_default_title, send_webhook, FailureDetail, WebhookDispatchInput,
};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{watch, Semaphore};

pub type HostInvoker = Arc<dyn Fn(&str, Value) -> Result<Value> + Send + Sync>;

#[derive(Clone)]
pub struct SharedHostInvoker(pub HostInvoker);

impl std::fmt::Debug for SharedHostInvoker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedHostInvoker")
    }
}

#[derive(Debug)]
pub enum SubFlowSyncEvent {
    Started {
        flow_id: String,
        run_id: String,
        shared: Arc<Mutex<FlowRunSnapshot>>,
        cancel_tx: Option<watch::Sender<bool>>,
    },
    Finished {
        flow_id: String,
        snapshot: FlowRunSnapshot,
    },
}

#[derive(Clone)]
pub struct SubFlowObserver {
    pub events: Arc<Mutex<std::collections::VecDeque<SubFlowSyncEvent>>>,
    pub persist: Arc<dyn Fn(&FlowRunSnapshot) + Send + Sync>,
    pub cancel_tx: Option<watch::Sender<bool>>,
}

impl std::fmt::Debug for SubFlowObserver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SubFlowObserver")
    }
}

#[derive(Debug, Clone, Default)]
pub struct FlowMeta {
    pub project_id: String,
    pub project_name: String,
    pub env_name: String,
    pub trigger: String,
    pub project_defaults: Option<TestProject>,
    pub all_flows: Vec<FunctionalFlow>,
    pub dataset_rows: Vec<HashMap<String, String>>,
    pub host_invoker: Option<SharedHostInvoker>,
    pub sub_flow_depth: usize,
    pub js_singleflight: JsSingleflight,
    pub sub_flow_observer: Option<SubFlowObserver>,
    pub allowed_upload_dirs: Vec<std::path::PathBuf>,
}

fn resolve_required_tunnel_port(
    egress_server_id: Option<&str>,
    tunnel_ports: &HashMap<String, u16>,
) -> Result<Option<u16>> {
    let Some(sid) = egress_server_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Ok(None);
    };
    tunnel_ports
        .get(sid)
        .copied()
        .map(Some)
        .ok_or_else(|| anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid))
}

fn collect_needed_egress_inner(
    flow: &FunctionalFlow,
    project: &TestProject,
    webhook_channels: &[WebhookChannel],
    visited_flows: &mut HashSet<String>,
    needed: &mut HashSet<String>,
) {
    if !visited_flows.insert(flow.id.clone()) {
        return;
    }
    if let Some(sid) = flow
        .default_egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        needed.insert(sid.to_string());
    }
    for node in &flow.nodes {
        match node.kind.as_str() {
            "api_step" => {
                if let Ok(req) = resolve_node_request(node, &project.requests) {
                    if let Some(sid) = req
                        .settings
                        .egress_server_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        needed.insert(sid.to_string());
                    }
                }
            }
            "webhook_notify" => {
                if let Some(cid) = node
                    .notify
                    .as_ref()
                    .and_then(|n| n.channel_id.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(ch) = webhook_channels.iter().find(|c| c.id == cid) {
                        if let Some(sid) = ch
                            .egress_server_id
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            needed.insert(sid.to_string());
                        }
                    }
                }
            }
            "db_query" => {
                if let Some(cid) = node
                    .db
                    .as_ref()
                    .and_then(|d| d.connection_id.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if let Some(conn) = project.db_connections.iter().find(|c| c.id == cid) {
                        if let Some(sid) = conn
                            .egress_server_id
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        {
                            needed.insert(sid.to_string());
                        }
                    }
                }
            }
            "sub_flow" => {
                if let Some(fid) = node
                    .sub_flow
                    .as_ref()
                    .map(|s| s.flow_id.trim())
                    .filter(|s| !s.is_empty())
                {
                    if let Some(sub) = project.flows.iter().find(|f| f.id == fid) {
                        collect_needed_egress_inner(
                            sub,
                            project,
                            webhook_channels,
                            visited_flows,
                            needed,
                        );
                    }
                }
            }
            _ => {}
        }
    }
    for cid in &flow.notify_policy.channel_ids {
        if let Some(ch) = webhook_channels.iter().find(|c| &c.id == cid) {
            if let Some(sid) = ch
                .egress_server_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                needed.insert(sid.to_string());
            }
        }
    }
}

pub fn collect_needed_egress_server_ids(
    flow: &FunctionalFlow,
    project: &TestProject,
    webhook_channels: &[WebhookChannel],
) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut needed = HashSet::new();
    collect_needed_egress_inner(flow, project, webhook_channels, &mut visited, &mut needed);
    needed
}

fn script_reads_all_nodes(code: &str) -> bool {
    code.contains("Object.values(inputs.nodes")
        || code.contains("Object.entries(inputs.nodes")
        || code.contains("Object.keys(inputs.nodes")
        || code.contains("Object.values(nodes")
        || code.contains("Object.entries(nodes")
        || code.contains("Object.keys(nodes")
}

fn invalidate_dependent_js_scripts(
    snap: &mut FlowRunSnapshot,
    singleflight: &JsSingleflight,
    node_key: &str,
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    evaluated_js: &HashMap<String, Value>,
) {
    let dep_marker = format!("nodes.{}", node_key);
    let is_single = snap.mode == "single";
    for script in project_scripts.iter().chain(global_scripts.iter()) {
        if evaluated_js.contains_key(&script.key) {
            continue;
        }
        let dependent = script.code.contains(&dep_marker)
            || (is_single && script_reads_all_nodes(&script.code));
        if dependent {
            snap.context.js.remove(&script.key);
            singleflight.invalidate(&script.key);
        }
    }
}

pub fn resolve_node_request(node: &FlowNode, saved_requests: &[ApiRequestSpec]) -> Result<ApiRequestSpec> {
    if let Some(inline) = &node.request {
        return Ok(inline.clone());
    }
    if let Some(ref_id) = &node.ref_request_id {
        if let Some(found) = saved_requests.iter().find(|r| &r.id == ref_id) {
            return Ok(found.clone());
        }
        bail!("节点 {} 引用的接口 {} 不存在", node.key, ref_id);
    }
    bail!("节点 {} 未配置请求定义", node.key)
}

pub fn compute_allowed_upstream_keys(flow: &FunctionalFlow, node_id: &str) -> HashSet<String> {
    let mut allowed = HashSet::new();
    let Some(target) = flow.nodes.iter().find(|n| n.id == node_id) else {
        return allowed;
    };
    let start_top_id = target.parent_id.as_deref().unwrap_or(target.id.as_str());
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    for edge in &flow.edges {
        if edge.target == start_top_id {
            queue.push_back(edge.source.as_str());
        }
    }
    while let Some(cur_id) = queue.pop_front() {
        if !visited.insert(cur_id) {
            continue;
        }
        if let Some(node) = flow.nodes.iter().find(|n| n.id == cur_id) {
            allowed.insert(node.key.clone());
            if node.kind == "parallel_group" {
                for child in flow
                    .nodes
                    .iter()
                    .filter(|c| c.parent_id.as_deref() == Some(node.id.as_str()))
                {
                    allowed.insert(child.key.clone());
                }
            }
        }
        for edge in &flow.edges {
            if edge.target == cur_id {
                queue.push_back(edge.source.as_str());
            }
        }
    }
    allowed
}

pub fn validate_flow_with_project(flow: &FunctionalFlow, project: &TestProject) -> Result<()> {
    validate_flow(flow, &project.requests)?;
    let flows_by_id: HashMap<&str, &FunctionalFlow> =
        project.flows.iter().map(|f| (f.id.as_str(), f)).collect();
    fn dfs_cycle<'a>(
        current_id: &'a str,
        current_flow: &'a FunctionalFlow,
        flows_by_id: &HashMap<&'a str, &'a FunctionalFlow>,
        stack: &mut Vec<&'a str>,
        visited: &mut HashSet<&'a str>,
    ) -> Result<()> {
        stack.push(current_id);
        for node in &current_flow.nodes {
            if node.kind == "sub_flow" {
                let target_id = node
                    .sub_flow
                    .as_ref()
                    .map(|c| c.flow_id.trim())
                    .unwrap_or("");
                if target_id.is_empty() {
                    continue;
                }
                if stack.contains(&target_id) {
                    bail!("子流程引用存在循环依赖: {} -> {}", current_flow.name, target_id);
                }
                if let Some(target_flow) = flows_by_id.get(target_id) {
                    if !visited.contains(target_id) {
                        dfs_cycle(target_flow.id.as_str(), target_flow, flows_by_id, stack, visited)?;
                    }
                }
            }
        }
        stack.pop();
        visited.insert(current_id);
        Ok(())
    }
    let mut stack = Vec::new();
    let mut visited = HashSet::new();
    dfs_cycle(flow.id.as_str(), flow, &flows_by_id, &mut stack, &mut visited)?;
    Ok(())
}

pub fn validate_flow(flow: &FunctionalFlow, saved_requests: &[ApiRequestSpec]) -> Result<()> {
    let mut keys = HashSet::new();
    for node in &flow.nodes {
        let key = node.key.trim();
        if key.is_empty() {
            bail!("节点 {} 的标识 key 不能为空", node.title);
        }
        if matches!(key, "env" | "nodes" | "js") {
            bail!("节点 key 不能使用保留关键字: {}", key);
        }
        if !keys.insert(key.to_string()) {
            bail!("画布中存在重复的节点 key: {}", key);
        }
    }

    let top_ids: HashSet<&str> = flow
        .nodes
        .iter()
        .filter(|n| n.parent_id.is_none())
        .map(|n| n.id.as_str())
        .collect();
    let mut indeg: HashMap<&str, usize> = top_ids.iter().map(|id| (*id, 0)).collect();
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in &flow.edges {
        if top_ids.contains(edge.source.as_str()) && top_ids.contains(edge.target.as_str()) {
            *indeg.entry(edge.target.as_str()).or_insert(0) += 1;
            adj.entry(edge.source.as_str()).or_default().push(edge.target.as_str());
        }
    }
    let mut q: VecDeque<&str> = indeg
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| *id)
        .collect();
    let mut visited = 0usize;
    while let Some(u) = q.pop_front() {
        visited += 1;
        if let Some(neighbors) = adj.get(u) {
            for &v in neighbors {
                if let Some(d) = indeg.get_mut(v) {
                    *d -= 1;
                    if *d == 0 {
                        q.push_back(v);
                    }
                }
            }
        }
    }
    if visited != top_ids.len() {
        bail!("功能编排图中存在循环依赖，请移除环路并改用节点内置「定时轮询」策略");
    }

    for node in &flow.nodes {
        if node.kind == "webhook_notify" {
            if let Some(cfg) = &node.notify {
                let allowed = compute_allowed_upstream_keys(flow, &node.id);
                let texts = [
                    cfg.title_template.as_str(),
                    cfg.body_template.as_str(),
                    cfg.inline_url.as_str(),
                ];
                for ref_key in extract_referenced_node_keys_from_texts(&texts) {
                    if !allowed.contains(&ref_key) {
                        bail!(
                            "通知节点「{}」引用了非上游祖先节点「{}」（仅允许引用 DAG 上游父节点及其祖先）",
                            node.title,
                            ref_key
                        );
                    }
                }
            }
            continue;
        }
        if node.kind == "ssh_exec" {
            if let Some(cfg) = &node.ssh {
                let allowed = compute_allowed_upstream_keys(flow, &node.id);
                for ref_key in extract_referenced_node_keys_from_texts(&[cfg.command.as_str()]) {
                    if !allowed.contains(&ref_key) {
                        bail!(
                            "SSH 节点「{}」引用了非上游祖先节点「{}」（仅允许引用 DAG 上游父节点及其祖先）",
                            node.title,
                            ref_key
                        );
                    }
                }
            }
            continue;
        }
        if node.kind == "db_query" {
            if let Some(cfg) = &node.db {
                let allowed = compute_allowed_upstream_keys(flow, &node.id);
                for ref_key in extract_referenced_node_keys_from_texts(&[cfg.sql.as_str()]) {
                    if !allowed.contains(&ref_key) {
                        bail!(
                            "数据库节点「{}」引用了非上游祖先节点「{}」（仅允许引用 DAG 上游父节点及其祖先）",
                            node.title,
                            ref_key
                        );
                    }
                }
            }
            continue;
        }
        if node.kind == "delay" {
            if let Some(cfg) = &node.delay {
                let allowed = compute_allowed_upstream_keys(flow, &node.id);
                for ref_key in extract_referenced_node_keys_from_texts(&[cfg.delay_ms.as_str()]) {
                    if !allowed.contains(&ref_key) {
                        bail!(
                            "延时节点「{}」引用了非上游祖先节点「{}」（仅允许引用 DAG 上游父节点及其祖先）",
                            node.title,
                            ref_key
                        );
                    }
                }
            }
            continue;
        }
        if node.kind != "api_step" {
            continue;
        }
        if let Some(ref_id) = &node.ref_request_id {
            if node.request.is_none() && !saved_requests.iter().any(|r| &r.id == ref_id) {
                bail!("节点 {} 引用的接口 {} 不属于当前项目或已删除", node.key, ref_id);
            }
        }
        if let Ok(spec) = resolve_node_request(node, saved_requests) {
            let allowed = compute_allowed_upstream_keys(flow, &node.id);
            for ref_key in extract_referenced_node_keys(&spec) {
                if !allowed.contains(&ref_key) {
                    bail!(
                        "节点「{}」引用了非上游祖先节点「{}」（仅允许引用 DAG 上游父节点及其祖先）",
                        node.title,
                        ref_key
                    );
                }
            }
        }
        if node.for_each.enabled {
            if node.for_each.items_expr.trim().is_empty() {
                bail!("节点「{}」启用了 For-Each，但未配置列表表达式 itemsExpr", node.title);
            }
            let item_var = node.for_each.item_var.trim();
            if matches!(item_var, "env" | "nodes" | "js" | "run" | "failure") {
                bail!("节点「{}」的 For-Each 元素变量名不能使用保留关键字: {}", node.title, item_var);
            }
            let allowed = compute_allowed_upstream_keys(flow, &node.id);
            for ref_key in extract_referenced_node_keys_any(&node.for_each.items_expr) {
                if !allowed.contains(&ref_key) {
                    bail!(
                        "节点「{}」的 For-Each 表达式引用了非上游祖先节点「{}」（仅允许引用 DAG 上游父节点及其祖先）",
                        node.title,
                        ref_key
                    );
                }
            }
        }
    }
    Ok(())
}

pub fn collect_downstream_ids(flow: &FunctionalFlow, start_id: &str) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut q = VecDeque::new();
    q.push_back(start_id.to_string());
    while let Some(cur) = q.pop_front() {
        if !visited.insert(cur.clone()) {
            continue;
        }
        for child in flow.nodes.iter().filter(|n| n.parent_id.as_deref() == Some(cur.as_str())) {
            visited.insert(child.id.clone());
        }
        for edge in flow.edges.iter().filter(|e| e.source == cur) {
            q.push_back(edge.target.clone());
        }
    }
    visited
}

const MAX_POLL_ATTEMPTS: u32 = 1000;
const MAX_RETAINED_ATTEMPTS: usize = 50;

fn clamp_poll_max_attempts(raw: u32) -> u32 {
    raw.clamp(1, MAX_POLL_ATTEMPTS)
}

fn push_bounded_attempt(attempts: &mut Vec<AttemptSnapshot>, item: AttemptSnapshot) {
    attempts.push(item);
    if attempts.len() > MAX_RETAINED_ATTEMPTS {
        let excess = attempts.len() - MAX_RETAINED_ATTEMPTS;
        attempts.drain(0..excess);
    }
}

pub fn resolve_resume_start_node_id<'a>(
    flow: &'a FunctionalFlow,
    start_node_id: &'a str,
) -> Result<&'a str> {
    let mut cur = flow
        .nodes
        .iter()
        .find(|n| n.id == start_node_id)
        .ok_or_else(|| anyhow!("找不到节点: {}", start_node_id))?;
    let mut seen = HashSet::new();
    seen.insert(cur.id.as_str());
    while let Some(pid) = cur.parent_id.as_deref().filter(|s| !s.trim().is_empty()) {
        if !seen.insert(pid) {
            bail!("断点续跑节点 {} 的父容器存在循环引用", start_node_id);
        }
        cur = flow
            .nodes
            .iter()
            .find(|n| n.id == pid)
            .ok_or_else(|| anyhow!("断点续跑节点 {} 的父容器 {} 不存在", start_node_id, pid))?;
    }
    Ok(cur.id.as_str())
}

pub fn prepare_initial_snapshot(
    run_id: String,
    flow: &FunctionalFlow,
    mode: &str,
    start_node_id: Option<&str>,
    base_ctx: FlowContext,
    previous: Option<&FlowRunSnapshot>,
) -> Result<(FlowRunSnapshot, HashSet<String>)> {
    let mut ctx = base_ctx;
    if matches!(mode, "single" | "resume") {
        if let Some(prev) = previous {
            for (k, v) in &prev.context.steps {
                ctx.insert_node_output(k.clone(), v.clone());
            }
            for (k, v) in &prev.context.nodes {
                ctx.insert_node_output(k.clone(), v.clone());
            }
            for (k, v) in &prev.context.js {
                ctx.js.insert(k.clone(), v.clone());
            }
        }
    }
    let hex = uuid::Uuid::new_v4().simple().to_string();
    let generated_ids = [
        ("runTag", hex[..6].to_string()),
        ("vp1NodeId", format!("node-v1{}", &hex[..4])),
        ("vp2NodeId", format!("node-v2{}", &hex[..4])),
        ("vp3NodeId", format!("node-v3{}", &hex[..4])),
        ("vp4NodeId", format!("node-v4{}", &hex[..4])),
        ("nvp1NodeId", format!("node-n1{}", &hex[..4])),
    ];
    for (k, gen_val) in generated_ids {
        if matches!(mode, "single" | "resume") {
            if let Some(prev_val) = previous.and_then(|p| p.context.inputs.get(k)) {
                ctx.inputs.entry(k.to_string()).or_insert_with(|| prev_val.clone());
                continue;
            }
        }
        ctx.inputs
            .entry(k.to_string())
            .or_insert_with(|| serde_json::Value::String(gen_val));
    }

    let mut node_states: HashMap<String, NodeRunState> = HashMap::new();
    let mut edge_states: HashMap<String, String> = HashMap::new();
    let scope_ids: HashSet<String>;

    if mode == "single" {
        let target_id = start_node_id.ok_or_else(|| anyhow!("单跑模式缺少 startNodeId"))?;
        let target = flow
            .nodes
            .iter()
            .find(|n| n.id == target_id)
            .ok_or_else(|| anyhow!("找不到节点: {}", target_id))?;
        let mut set = HashSet::new();
        set.insert(target.id.clone());
        for child in flow.nodes.iter().filter(|n| n.parent_id.as_deref() == Some(target.id.as_str())) {
            set.insert(child.id.clone());
        }
        scope_ids = set;
        if let Some(prev) = previous {
            node_states = prev.node_states.clone();
            edge_states = prev.edge_states.clone();
        }
        for node in &flow.nodes {
            if scope_ids.contains(&node.id) {
                let max_att = if node.polling.enabled { clamp_poll_max_attempts(node.polling.max_attempts) } else { 1 };
                node_states.insert(node.id.clone(), NodeRunState::pending(max_att));
            } else {
                node_states.entry(node.id.clone()).or_insert_with(|| NodeRunState::pending(1));
            }
        }
        for edge in &flow.edges {
            edge_states.entry(edge.id.clone()).or_insert_with(|| "pending".to_string());
        }
    } else if mode == "resume" {
        let target_id = start_node_id.ok_or_else(|| anyhow!("断点续跑模式缺少 startNodeId"))?;
        let effective_id = resolve_resume_start_node_id(flow, target_id)?;
        scope_ids = collect_downstream_ids(flow, effective_id);
        if let Some(prev) = previous {
            node_states = prev.node_states.clone();
            edge_states = prev.edge_states.clone();
        }
        for node in &flow.nodes {
            if scope_ids.contains(&node.id) {
                let max_att = if node.polling.enabled { clamp_poll_max_attempts(node.polling.max_attempts) } else { 1 };
                node_states.insert(node.id.clone(), NodeRunState::pending(max_att));
                ctx.remove_node_output(&node.key);
            } else {
                node_states.entry(node.id.clone()).or_insert_with(|| NodeRunState::pending(1));
            }
        }
        for edge in &flow.edges {
            if scope_ids.contains(&edge.source) {
                edge_states.insert(edge.id.clone(), "pending".to_string());
            } else if edge.target == effective_id {
                edge_states.insert(edge.id.clone(), "activated".to_string());
            } else {
                edge_states.entry(edge.id.clone()).or_insert_with(|| "pending".to_string());
            }
        }
    } else {
        scope_ids = flow.nodes.iter().map(|n| n.id.clone()).collect();
        for node in &flow.nodes {
            let max_att = if node.polling.enabled { clamp_poll_max_attempts(node.polling.max_attempts) } else { 1 };
            node_states.insert(node.id.clone(), NodeRunState::pending(max_att));
        }
        for edge in &flow.edges {
            edge_states.insert(edge.id.clone(), "pending".to_string());
        }
    }

    let snapshot = FlowRunSnapshot {
        run_id,
        flow_id: flow.id.clone(),
        mode: mode.to_string(),
        status: "running".to_string(),
        started_at: Utc::now().to_rfc3339(),
        finished_at: None,
        error: None,
        context: ctx,
        node_states,
        edge_states,
        notifications: vec![],
        trigger: "manual".to_string(),
        env_name: String::new(),
        iterations: vec![],
    };
    Ok((snapshot, scope_ids))
}

fn collect_failures_from_snapshot(
    flow: &FunctionalFlow,
    snap: &FlowRunSnapshot,
    filter_sources: Option<&HashSet<String>>,
) -> Vec<FailureDetail> {
    let mut allowed_ids: Option<HashSet<String>> = None;
    if let Some(sources) = filter_sources {
        let mut expanded = HashSet::new();
        for sid in sources {
            expanded.insert(sid.clone());
            for child in flow
                .nodes
                .iter()
                .filter(|c| c.parent_id.as_deref() == Some(sid.as_str()))
            {
                expanded.insert(child.id.clone());
            }
        }
        allowed_ids = Some(expanded);
    }
    let mut failures = Vec::new();
    for node in &flow.nodes {
        if node.kind == "parallel_group" {
            continue;
        }
        if let Some(set) = &allowed_ids {
            if !set.contains(&node.id) {
                continue;
            }
        }
        if let Some(st) = snap.node_states.get(&node.id) {
            if st.status == "failed" {
                let err_msg = st
                    .error
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        st.attempts
                            .last()
                            .and_then(|att| att.assertions.iter().find(|a| !a.passed))
                            .map(|a| a.message.clone())
                    })
                    .unwrap_or_else(|| "执行失败".to_string());
                failures.push(FailureDetail {
                    node_id: node.id.clone(),
                    node_key: node.key.clone(),
                    node_title: node.title.clone(),
                    http_status: st.http_status,
                    duration_ms: st.duration_ms,
                    error: redact_urls_in_text(&err_msg, &snap.context.secrets),
                });
            }
        }
    }
    failures
}

fn count_leaf_node_outcomes(flow: &FunctionalFlow, snap: &FlowRunSnapshot) -> (usize, usize) {
    let mut passed = 0usize;
    let mut failed = 0usize;
    for node in &flow.nodes {
        if node.kind == "parallel_group" {
            continue;
        }
        if let Some(st) = snap.node_states.get(&node.id) {
            if st.status == "passed" {
                passed += 1;
            } else if st.status == "failed" {
                failed += 1;
            }
        }
    }
    (passed, failed)
}

fn inject_runtime_meta_into_ctx(
    ctx: &mut FlowContext,
    meta: &FlowMeta,
    flow: &FunctionalFlow,
    snap: &FlowRunSnapshot,
    failures: &[FailureDetail],
    duration_ms: u64,
    status_override: &str,
) {
    let (passed_count, failed_count) = count_leaf_node_outcomes(flow, snap);
    ctx.inputs.insert(
        "run".to_string(),
        json!({
            "projectId": meta.project_id,
            "projectName": meta.project_name,
            "envName": meta.env_name,
            "flowId": flow.id,
            "flowName": flow.name,
            "runId": snap.run_id,
            "mode": snap.mode,
            "status": status_override,
            "durationMs": duration_ms,
            "passedCount": passed_count,
            "failedCount": failed_count,
        }),
    );
    let failure_obj = if let Some(first) = failures.first() {
        let summary = failures
            .iter()
            .map(|f| {
                let st_txt = f
                    .http_status
                    .map(|c| format!("HTTP {}", c))
                    .unwrap_or_else(|| "无响应".to_string());
                format!("- **[{}] {}** ({})：{}", f.node_key, f.node_title, st_txt, f.error)
            })
            .collect::<Vec<_>>()
            .join("\n");
        json!({
            "nodeId": first.node_id,
            "nodeKey": first.node_key,
            "nodeTitle": first.node_title,
            "httpStatus": first.http_status.map(|c| c.to_string()).unwrap_or_default(),
            "durationMs": first.duration_ms,
            "error": first.error,
            "summary": summary,
            "count": failures.len(),
        })
    } else if snap.mode == "single" {
        json!({
            "nodeId": "debug_node",
            "nodeKey": "debug_node",
            "nodeTitle": "单节点调试通知",
            "httpStatus": "200",
            "durationMs": 0,
            "error": "单跑通知节点连通性验证",
            "summary": "- **[debug_node] 单节点调试通知** (HTTP 200)：单跑通知节点连通性验证",
            "count": 0,
        })
    } else {
        json!({
            "nodeId": "",
            "nodeKey": "",
            "nodeTitle": "",
            "httpStatus": "",
            "durationMs": 0,
            "error": "",
            "summary": "",
            "count": 0,
        })
    };
    ctx.inputs.insert("failure".to_string(), failure_obj);
}

fn run_flow_task_boxed(
    flow: FunctionalFlow,
    meta: FlowMeta,
    saved_requests: Vec<ApiRequestSpec>,
    project_scripts: Vec<JsScriptSpec>,
    global_scripts: Vec<JsScriptSpec>,
    webhook_channels: Vec<WebhookChannel>,
    tunnel_ports: HashMap<String, u16>,
    mode: String,
    start_node_id: Option<String>,
    scope_ids: HashSet<String>,
    state: Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: watch::Receiver<bool>,
    persist: Option<Arc<dyn Fn(&FlowRunSnapshot) + Send + Sync>>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(run_flow_task(
        flow,
        meta,
        saved_requests,
        project_scripts,
        global_scripts,
        webhook_channels,
        tunnel_ports,
        mode,
        start_node_id,
        scope_ids,
        state,
        cancel_rx,
        move |snap| {
            if let Some(cb) = &persist {
                cb(snap);
            }
        },
    ))
}

#[allow(clippy::too_many_arguments)]
pub async fn run_flow_task(
    flow: FunctionalFlow,
    meta: FlowMeta,
    saved_requests: Vec<ApiRequestSpec>,
    project_scripts: Vec<JsScriptSpec>,
    global_scripts: Vec<JsScriptSpec>,
    webhook_channels: Vec<WebhookChannel>,
    tunnel_ports: HashMap<String, u16>,
    mode: String,
    start_node_id: Option<String>,
    scope_ids: HashSet<String>,
    state: Arc<Mutex<FlowRunSnapshot>>,
    mut cancel_rx: watch::Receiver<bool>,
    persist: impl Fn(&FlowRunSnapshot) + Send + Sync + 'static,
) {
    let mut meta = meta;
    {
        let mut snap = state.lock().unwrap();
        if mode == "resume" {
            let scope_keys: Vec<String> = flow
                .nodes
                .iter()
                .filter(|n| scope_ids.contains(&n.id))
                .map(|n| n.key.clone())
                .collect();
            for script in project_scripts.iter().chain(global_scripts.iter()) {
                let stale = script_reads_all_nodes(&script.code)
                    || scope_keys
                        .iter()
                        .any(|k| script.code.contains(&format!("nodes.{}", k)));
                if stale {
                    snap.context.js.remove(&script.key);
                }
            }
        }
        meta.js_singleflight = JsSingleflight::from_existing(&snap.context.js);
    }
    let run_started = Instant::now();
    let cookie_jar = if flow.cookie_jar_enabled {
        Some(SessionCookieJar::default())
    } else {
        None
    };
    {
        let mut snap = state.lock().unwrap();
        if !meta.env_name.is_empty() {
            snap.env_name = meta.env_name.clone();
        }
        if !meta.trigger.is_empty() {
            snap.trigger = meta.trigger.clone();
        }
    }
    let nodes_by_id: HashMap<String, FlowNode> = flow
        .nodes
        .iter()
        .cloned()
        .map(|n| (n.id.clone(), n))
        .collect();
    let default_egress = flow.default_egress_server_id.clone();

    if mode == "single" {
        if let Some(target_id) = start_node_id.as_deref() {
            if let Some(node) = nodes_by_id.get(target_id) {
                let ok = execute_top_or_child_node(
                    node,
                    &flow,
                    &meta,
                    &saved_requests,
                    &project_scripts,
                    &global_scripts,
                    &webhook_channels,
                    &tunnel_ports,
                    default_egress.as_deref(),
                    &state,
                    &mut cancel_rx,
                    run_started,
                    cookie_jar.as_ref(),
                )
                .await;
                let mut snap = state.lock().unwrap();
                snap.status = if *cancel_rx.borrow() {
                    "cancelled".to_string()
                } else if ok {
                    "passed".to_string()
                } else {
                    "failed".to_string()
                };
                snap.finished_at = Some(Utc::now().to_rfc3339());
                persist(&snap);
                return;
            }
        }
    }

    if mode != "single" && !meta.dataset_rows.is_empty() {
        let base_env = { state.lock().unwrap().context.env.clone() };
        let base_inputs = { state.lock().unwrap().context.inputs.clone() };
        let mut all_ok = true;
        let mut iterations = Vec::new();
        for (idx, row) in meta.dataset_rows.iter().enumerate() {
            if *cancel_rx.borrow() {
                break;
            }
            let iter_start = Instant::now();
            let iter_ctx = {
                let mut c = FlowContext {
                    env: base_env.clone(),
                    inputs: base_inputs.clone(),
                    secrets: state.lock().unwrap().context.secrets.clone(),
                    nodes: HashMap::new(),
                    js: HashMap::new(),
                    steps: HashMap::new(),
                };
                for (k, v) in row {
                    c.env.insert(k.clone(), v.clone());
                }
                c.inputs.insert(
                    "data".to_string(),
                    serde_json::to_value(row).unwrap_or(Value::Null),
                );
                c
            };
            let mut single_meta = meta.clone();
            single_meta.dataset_rows = vec![];
            let (iter_init, iter_scope) = match prepare_initial_snapshot(
                format!("{}-d{}", state.lock().unwrap().run_id, idx + 1),
                &flow,
                "full",
                None,
                iter_ctx,
                None,
            ) {
                Ok(pair) => pair,
                Err(e) => {
                    all_ok = false;
                    iterations.push(DatasetIterationResult {
                        index: idx + 1,
                        row: row.clone(),
                        status: "failed".to_string(),
                        duration_ms: iter_start.elapsed().as_millis() as u64,
                        passed_count: 0,
                        failed_count: 1,
                        error: Some(e.to_string()),
                    });
                    continue;
                }
            };
            let iter_state = Arc::new(Mutex::new(iter_init));
            run_flow_task_boxed(
                flow.clone(),
                single_meta,
                saved_requests.clone(),
                project_scripts.clone(),
                global_scripts.clone(),
                webhook_channels.clone(),
                tunnel_ports.clone(),
                "full".to_string(),
                None,
                iter_scope,
                iter_state.clone(),
                cancel_rx.clone(),
                None,
            )
            .await;
            let iter_done = iter_state.lock().unwrap().clone();
            let (p_cnt, f_cnt) = count_leaf_node_outcomes(&flow, &iter_done);
            let iter_err = if iter_done.status != "passed" {
                all_ok = false;
                collect_failures_from_snapshot(&flow, &iter_done, None)
                    .first()
                    .map(|f| format!("[{}] {}", f.node_key, f.error))
                    .or_else(|| iter_done.error.clone())
            } else {
                None
            };
            iterations.push(DatasetIterationResult {
                index: idx + 1,
                row: row.clone(),
                status: iter_done.status.clone(),
                duration_ms: iter_start.elapsed().as_millis() as u64,
                passed_count: p_cnt,
                failed_count: f_cnt,
                error: iter_err,
            });
            let mut outer = state.lock().unwrap();
            outer.node_states = iter_done.node_states;
            outer.edge_states = iter_done.edge_states;
            outer.context = iter_done.context;
            outer.notifications.extend(iter_done.notifications);
            outer.iterations = iterations.clone();
        }
        let mut snap = state.lock().unwrap();
        snap.iterations = iterations;
        snap.status = if *cancel_rx.borrow() {
            "cancelled".to_string()
        } else if all_ok {
            "passed".to_string()
        } else {
            "failed".to_string()
        };
        snap.finished_at = Some(Utc::now().to_rfc3339());
        persist(&snap);
        return;
    }

    let mut top_nodes: Vec<FlowNode> = flow
        .nodes
        .iter()
        .filter(|n| n.parent_id.is_none())
        .cloned()
        .collect();
    top_nodes.sort_by(|a, b| a.position.x.partial_cmp(&b.position.x).unwrap_or(std::cmp::Ordering::Equal));
    let top_id_set: HashSet<String> = top_nodes.iter().map(|n| n.id.clone()).collect();

    let effective_resume_start = if mode == "resume" {
        start_node_id
            .as_deref()
            .and_then(|id| resolve_resume_start_node_id(&flow, id).ok())
            .map(str::to_string)
    } else {
        None
    };

    let mut completed: HashSet<String> = HashSet::new();
    let mut any_failed = false;

    loop {
        if *cancel_rx.borrow() {
            break;
        }
        let pending_top: Vec<FlowNode> = top_nodes
            .iter()
            .filter(|n| scope_ids.contains(&n.id) && !completed.contains(&n.id))
            .cloned()
            .collect();
        if pending_top.is_empty() {
            break;
        }

        let mut progressed = false;
        let mut ready_to_run: Vec<FlowNode> = vec![];
        let mut to_skip: Vec<FlowNode> = vec![];

        {
            let snap = state.lock().unwrap();
            for node in &pending_top {
                if mode == "resume" && effective_resume_start.as_deref() == Some(node.id.as_str()) {
                    ready_to_run.push(node.clone());
                    continue;
                }
                let incoming: Vec<&FlowEdge> = flow
                    .edges
                    .iter()
                    .filter(|e| e.target == node.id && top_id_set.contains(&e.source))
                    .collect();
                if incoming.is_empty() {
                    ready_to_run.push(node.clone());
                    continue;
                }
                let all_resolved = incoming.iter().all(|e| {
                    let st = snap.edge_states.get(&e.id).map(String::as_str).unwrap_or("pending");
                    st != "pending"
                });
                if !all_resolved {
                    continue;
                }
                let pass_edges: Vec<&&FlowEdge> = incoming.iter().filter(|e| e.source_handle != "fail").collect();
                let fail_edges: Vec<&&FlowEdge> = incoming.iter().filter(|e| e.source_handle == "fail").collect();
                let pass_ok = !pass_edges.is_empty()
                    && pass_edges
                        .iter()
                        .all(|e| snap.edge_states.get(&e.id).map(String::as_str) == Some("activated"));
                let fail_ok = !fail_edges.is_empty()
                    && fail_edges
                        .iter()
                        .any(|e| snap.edge_states.get(&e.id).map(String::as_str) == Some("activated"));
                if pass_ok || fail_ok {
                    ready_to_run.push(node.clone());
                } else {
                    to_skip.push(node.clone());
                }
            }
        }

        for skip_node in to_skip {
            progressed = true;
            completed.insert(skip_node.id.clone());
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&skip_node.id) {
                st.status = "skipped".to_string();
            }
            for child in flow.nodes.iter().filter(|n| n.parent_id.as_deref() == Some(skip_node.id.as_str())) {
                if let Some(st) = snap.node_states.get_mut(&child.id) {
                    st.status = "skipped".to_string();
                }
            }
            for edge in flow.edges.iter().filter(|e| e.source == skip_node.id) {
                snap.edge_states.insert(edge.id.clone(), "skipped".to_string());
            }
        }

        if !ready_to_run.is_empty() {
            progressed = true;
            let mut handles = vec![];
            for node in ready_to_run {
                let flow_c = flow.clone();
                let meta_c = meta.clone();
                let reqs_c = saved_requests.clone();
                let p_scripts_c = project_scripts.clone();
                let g_scripts_c = global_scripts.clone();
                let wh_c = webhook_channels.clone();
                let ports_c = tunnel_ports.clone();
                let egress_c = default_egress.clone();
                let state_c = state.clone();
                let mut rx_c = cancel_rx.clone();
                let jar_c = cookie_jar.clone();
                let node_id = node.id.clone();
                handles.push((
                    node_id,
                    tokio::spawn(async move {
                        execute_top_or_child_node(
                            &node,
                            &flow_c,
                            &meta_c,
                            &reqs_c,
                            &p_scripts_c,
                            &g_scripts_c,
                            &wh_c,
                            &ports_c,
                            egress_c.as_deref(),
                            &state_c,
                            &mut rx_c,
                            run_started,
                            jar_c.as_ref(),
                        )
                        .await
                    }),
                ));
            }
            for (node_id, handle) in handles {
                let (ok, join_err) = match handle.await {
                    Ok(ok) => (ok, None),
                    Err(err) => (false, Some(format!("节点任务异常中止: {}", err))),
                };
                completed.insert(node_id.clone());
                let mut snap = state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(err_msg) = join_err {
                    if let Some(st) = snap.node_states.get_mut(&node_id) {
                        st.status = "failed".to_string();
                        st.error = Some(err_msg);
                    }
                }
                let has_recovery_fail_branch = flow.edges.iter().any(|e| {
                    e.source == node_id
                        && e.source_handle == "fail"
                        && nodes_by_id
                            .get(&e.target)
                            .map(|n| n.kind != "webhook_notify")
                            .unwrap_or(false)
                });
                if !ok && !has_recovery_fail_branch {
                    any_failed = true;
                }
                let wanted_handle = if ok { "pass" } else { "fail" };
                for edge in flow.edges.iter().filter(|e| e.source == node_id) {
                    let next_state = if edge.source_handle == wanted_handle {
                        "activated"
                    } else {
                        "skipped"
                    };
                    snap.edge_states.insert(edge.id.clone(), next_state.to_string());
                }
            }
        }

        if !progressed {
            break;
        }
    }

    if mode == "resume" && completed.is_empty() && !*cancel_rx.borrow() {
        any_failed = true;
        let mut snap = state.lock().unwrap_or_else(|e| e.into_inner());
        if snap.error.is_none() {
            snap.error = Some("断点续跑未匹配到可执行的顶层节点".to_string());
        }
    }

    let cancelled = *cancel_rx.borrow();
    let final_status = if cancelled {
        "cancelled".to_string()
    } else if any_failed {
        "failed".to_string()
    } else {
        "passed".to_string()
    };
    let finished_at = Utc::now().to_rfc3339();
    let duration_ms = run_started.elapsed().as_millis() as u64;

    {
        let mut snap = state.lock().unwrap();
        snap.status = final_status.clone();
        snap.finished_at = Some(finished_at.clone());
        persist(&snap);
    }

    if mode != "single" && !cancelled {
        let should_notify = (final_status == "failed" && flow.notify_policy.on_failure)
            || (final_status == "passed" && flow.notify_policy.on_success);
        if should_notify && !flow.notify_policy.channel_ids.is_empty() {
            let mut should_skip = false;
            let (base_ctx, failures, passed_count, failed_count, run_id, started_at) = {
                let snap = state.lock().unwrap();
                let failures = collect_failures_from_snapshot(&flow, &snap, None);
                if final_status == "failed" && flow.notify_policy.skip_if_node_notified {
                    let failed_top_ids: Vec<String> = top_nodes
                        .iter()
                        .filter(|n| {
                            n.kind != "webhook_notify"
                                && snap
                                    .node_states
                                    .get(&n.id)
                                    .map(|s| s.status == "failed")
                                    .unwrap_or(false)
                        })
                        .map(|n| n.id.clone())
                        .collect();
                    if !failed_top_ids.is_empty() {
                        let all_notified = failed_top_ids.iter().all(|fid| {
                            flow.edges.iter().any(|e| {
                                e.source == *fid
                                    && e.source_handle == "fail"
                                    && snap.edge_states.get(&e.id).map(String::as_str)
                                        == Some("activated")
                                    && nodes_by_id
                                        .get(&e.target)
                                        .map(|t| t.kind == "webhook_notify")
                                        .unwrap_or(false)
                                    && snap
                                        .node_states
                                        .get(&e.target)
                                        .map(|s| s.status == "passed")
                                        .unwrap_or(false)
                            })
                        });
                        if all_notified {
                            should_skip = true;
                        }
                    }
                }
                let mut ctx = snap.context.clone();
                inject_runtime_meta_into_ctx(
                    &mut ctx,
                    &meta,
                    &flow,
                    &snap,
                    &failures,
                    duration_ms,
                    &final_status,
                );
                let (p, f) = count_leaf_node_outcomes(&flow, &snap);
                (
                    ctx,
                    failures,
                    p,
                    f,
                    snap.run_id.clone(),
                    snap.started_at.clone(),
                )
            };

            if !should_skip {
                let event = if final_status == "failed" {
                    "flow.failed"
                } else {
                    "flow.passed"
                };
                let level = if final_status == "failed" {
                    "error"
                } else {
                    "success"
                };
                let title = if flow.notify_policy.title_template.trim().is_empty() {
                    String::new()
                } else {
                    render_string(&flow.notify_policy.title_template, &base_ctx)
                };
                let content = if flow.notify_policy.body_template.trim().is_empty() {
                    String::new()
                } else {
                    render_string(&flow.notify_policy.body_template, &base_ctx)
                };
                let dispatch = WebhookDispatchInput {
                    event: event.to_string(),
                    level: level.to_string(),
                    message_format: "markdown".to_string(),
                    title,
                    content,
                    at_all: final_status == "failed" && flow.notify_policy.at_all_on_failure,
                    at_mobiles: flow.notify_policy.at_mobiles.clone(),
                    project_id: meta.project_id.clone(),
                    project_name: meta.project_name.clone(),
                    env_name: meta.env_name.clone(),
                    flow_id: flow.id.clone(),
                    flow_name: flow.name.clone(),
                    run_id,
                    run_mode: mode.clone(),
                    run_status: final_status.clone(),
                    started_at,
                    finished_at,
                    duration_ms,
                    passed_count,
                    failed_count,
                    failures,
                };
                let mut deliveries = Vec::new();
                for cid in &flow.notify_policy.channel_ids {
                    let Some(ch) = webhook_channels.iter().find(|c| &c.id == cid) else {
                        deliveries.push(NotificationDeliveryResult {
                            channel_id: cid.clone(),
                            channel_name: cid.clone(),
                            provider: "custom".to_string(),
                            event: event.to_string(),
                            ok: false,
                            http_status: None,
                            duration_ms: 0,
                            error: Some("未找到配置的通知渠道".to_string()),
                            timestamp: Utc::now().to_rfc3339(),
                        });
                        continue;
                    };
                    let socks_port =
                        match resolve_required_tunnel_port(ch.egress_server_id.as_deref(), &tunnel_ports) {
                            Ok(p) => p,
                            Err(err) => {
                                deliveries.push(NotificationDeliveryResult {
                                    channel_id: ch.id.clone(),
                                    channel_name: ch.name.clone(),
                                    provider: ch.provider.clone(),
                                    event: event.to_string(),
                                    ok: false,
                                    http_status: None,
                                    duration_ms: 0,
                                    error: Some(redact_urls_in_text(&err.to_string(), &base_ctx.secrets)),
                                    timestamp: Utc::now().to_rfc3339(),
                                });
                                continue;
                            }
                        };
                    match send_webhook(ch, &dispatch, &base_ctx, socks_port).await {
                        Ok(out) => deliveries.push(NotificationDeliveryResult {
                            channel_id: ch.id.clone(),
                            channel_name: ch.name.clone(),
                            provider: ch.provider.clone(),
                            event: event.to_string(),
                            ok: true,
                            http_status: Some(out.status),
                            duration_ms: out.duration_ms,
                            error: None,
                            timestamp: Utc::now().to_rfc3339(),
                        }),
                        Err(err) => deliveries.push(NotificationDeliveryResult {
                            channel_id: ch.id.clone(),
                            channel_name: ch.name.clone(),
                            provider: ch.provider.clone(),
                            event: event.to_string(),
                            ok: false,
                            http_status: None,
                            duration_ms: 0,
                            error: Some(redact_urls_in_text(&err.to_string(), &base_ctx.secrets)),
                            timestamp: Utc::now().to_rfc3339(),
                        }),
                    }
                }
                let mut snap = state.lock().unwrap();
                snap.notifications.extend(deliveries);
                persist(&snap);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_top_or_child_node(
    node: &FlowNode,
    flow: &FunctionalFlow,
    meta: &FlowMeta,
    saved_requests: &[ApiRequestSpec],
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    webhook_channels: &[WebhookChannel],
    tunnel_ports: &HashMap<String, u16>,
    default_egress: Option<&str>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
    run_started: Instant,
    cookie_jar: Option<&SessionCookieJar>,
) -> bool {
    #[cfg(test)]
    if node.kind == "__test_panic" {
        panic!("simulated node panic");
    }
    if node.kind == "parallel_group" {
        return execute_parallel_group(
            node,
            flow,
            meta,
            saved_requests,
            project_scripts,
            global_scripts,
            tunnel_ports,
            default_egress,
            state,
            cancel_rx,
            cookie_jar,
        )
        .await;
    }
    if node.kind == "webhook_notify" {
        return execute_webhook_notify_node(
            node,
            flow,
            meta,
            project_scripts,
            global_scripts,
            webhook_channels,
            tunnel_ports,
            default_egress,
            state,
            run_started,
        )
        .await;
    }
    if node.kind == "delay" {
        return execute_delay_node(node, flow, state, cancel_rx).await;
    }
    if node.kind == "sub_flow" {
        return Box::pin(execute_sub_flow_node(
            node,
            flow,
            meta,
            saved_requests,
            project_scripts,
            global_scripts,
            webhook_channels,
            tunnel_ports,
            state,
            cancel_rx,
            cookie_jar,
        ))
        .await;
    }
    if node.kind == "ssh_exec" {
        return execute_ssh_exec_node(node, flow, meta, default_egress, state, cancel_rx).await;
    }
    if node.kind == "db_query" {
        return execute_db_query_node(node, flow, meta, tunnel_ports, state, cancel_rx).await;
    }
    execute_api_step(
        node,
        flow,
        meta,
        saved_requests,
        project_scripts,
        global_scripts,
        tunnel_ports,
        default_egress,
        state,
        cancel_rx,
        cookie_jar,
    )
    .await
}

async fn execute_delay_node(
    node: &FlowNode,
    flow: &FunctionalFlow,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> bool {
    let started = Instant::now();
    let allowed = compute_allowed_upstream_keys(flow, &node.id);
    let raw_expr = node
        .delay
        .as_ref()
        .map(|d| d.delay_ms.as_str())
        .unwrap_or("1000");
    let rendered = {
        let mut ctx = state.lock().unwrap().context.clone();
        ctx.nodes.retain(|k, _| allowed.contains(k));
        ctx.steps.retain(|k, _| allowed.contains(k));
        render_string(raw_expr.trim(), &ctx)
    };
    let delay_ms = rendered.trim().parse::<u64>().unwrap_or(1_000).clamp(10, 300_000);
    {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "running".to_string();
            st.attempt = 1;
            st.max_attempts = 1;
            st.error = None;
        }
    }
    let cancelled = tokio::select! {
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => false,
        _ = cancel_rx.changed() => true,
    };
    let elapsed = started.elapsed().as_millis() as u64;
    let mut snap = state.lock().unwrap();
    if cancelled {
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "failed".to_string();
            st.duration_ms = elapsed;
            st.error = Some("延时等待已取消".to_string());
        }
        return false;
    }
    let msg = format!("延时等待 {} ms 完成", delay_ms);
    let body = json!({ "delayMs": delay_ms });
    snap.context.insert_node_output(
        node.key.clone(),
        StepOutput {
            status: 200,
            duration_ms: elapsed,
            size_bytes: msg.len(),
            egress: "local".to_string(),
            body,
            body_text: msg.clone(),
            ..Default::default()
        },
    );
    if let Some(st) = snap.node_states.get_mut(&node.id) {
        st.status = "passed".to_string();
        st.http_status = Some(200);
        st.duration_ms = elapsed;
        st.error = None;
        push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
            attempt: 1,
            timestamp: Utc::now().to_rfc3339(),
            status: Some(200),
            duration_ms: elapsed,
            passed: true,
            fail_fast_hit: false,
            error: None,
            body_preview: msg.clone(),
            assertions: vec![],
            sent_request: None,
            response_headers: HashMap::new(),
            response_body: msg,
        });
    }
    true
}

#[allow(clippy::too_many_arguments)]
async fn execute_sub_flow_node(
    node: &FlowNode,
    _flow: &FunctionalFlow,
    meta: &FlowMeta,
    saved_requests: &[ApiRequestSpec],
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    webhook_channels: &[WebhookChannel],
    tunnel_ports: &HashMap<String, u16>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
    _cookie_jar: Option<&SessionCookieJar>,
) -> bool {
    let started = Instant::now();
    {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "running".to_string();
            st.attempt = 1;
            st.max_attempts = 1;
            st.error = None;
        }
    }
    if meta.sub_flow_depth >= 5 {
        let msg = "子流程嵌套深度超过上限 (5 层)".to_string();
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "failed".to_string();
            st.error = Some(msg);
        }
        return false;
    }
    let target_flow_id = node
        .sub_flow
        .as_ref()
        .map(|s| s.flow_id.trim())
        .unwrap_or("");
    let Some(sub_flow) = meta.all_flows.iter().find(|f| f.id == target_flow_id).cloned() else {
        let msg = format!("未找到引用的子流程: {}", target_flow_id);
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "failed".to_string();
            st.error = Some(msg);
        }
        return false;
    };
    let mut sub_ctx = {
        let outer = state.lock().unwrap();
        FlowContext {
            env: outer.context.env.clone(),
            inputs: HashMap::new(),
            secrets: outer.context.secrets.clone(),
            nodes: HashMap::new(),
            js: outer.context.js.clone(),
            steps: HashMap::new(),
        }
    };
    for kv in &sub_flow.inputs {
        if kv.enabled && !kv.key.trim().is_empty() {
            sub_ctx
                .inputs
                .insert(kv.key.trim().to_string(), Value::String(kv.value.clone()));
        }
    }
    let (mut sub_init, sub_scope) = match prepare_initial_snapshot(
        format!("sub-{}", uuid::Uuid::new_v4()),
        &sub_flow,
        "full",
        None,
        sub_ctx,
        None,
    ) {
        Ok(pair) => pair,
        Err(e) => {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(e.to_string());
            }
            return false;
        }
    };
    sub_init.trigger = "subflow".to_string();
    sub_init.env_name = meta.env_name.clone();
    let sub_run_id = sub_init.run_id.clone();
    let sub_state = Arc::new(Mutex::new(sub_init));
    if let Some(obs) = &meta.sub_flow_observer {
        if let Ok(mut events) = obs.events.lock() {
            events.push_back(SubFlowSyncEvent::Started {
                flow_id: sub_flow.id.clone(),
                run_id: sub_run_id,
                shared: sub_state.clone(),
                cancel_tx: obs.cancel_tx.clone(),
            });
        }
    }
    let mut sub_meta = meta.clone();
    sub_meta.dataset_rows = vec![];
    sub_meta.trigger = "subflow".to_string();
    sub_meta.sub_flow_depth = meta.sub_flow_depth + 1;
    let sub_persist = meta.sub_flow_observer.as_ref().map(|obs| obs.persist.clone());
    run_flow_task_boxed(
        sub_flow.clone(),
        sub_meta,
        saved_requests.to_vec(),
        project_scripts.to_vec(),
        global_scripts.to_vec(),
        webhook_channels.to_vec(),
        tunnel_ports.clone(),
        "full".to_string(),
        None,
        sub_scope,
        sub_state.clone(),
        cancel_rx.clone(),
        sub_persist,
    )
    .await;
    let sub_done = sub_state.lock().unwrap().clone();
    if let Some(obs) = &meta.sub_flow_observer {
        if let Ok(mut events) = obs.events.lock() {
            events.push_back(SubFlowSyncEvent::Finished {
                flow_id: sub_flow.id.clone(),
                snapshot: sub_done.clone(),
            });
        }
    }
    let passed = sub_done.status == "passed";
    let elapsed = started.elapsed().as_millis() as u64;
    let mut combined = serde_json::Map::new();
    for (k, out) in &sub_done.context.nodes {
        let entry = if !out.body.is_null() {
            out.body.clone()
        } else {
            serde_json::to_value(&out.extracted).unwrap_or(Value::Null)
        };
        combined.insert(k.clone(), entry);
    }
    let body = Value::Object(combined);
    let body_text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string());
    let preview = if body_text.len() > 280 {
        format!("{}...", &body_text[..body_text.floor_char_boundary(280)])
    } else {
        body_text.clone()
    };
    let err_msg = if passed {
        None
    } else {
        collect_failures_from_snapshot(&sub_flow, &sub_done, None)
            .first()
            .map(|f| format!("子流程「{}」失败: [{}] {}", sub_flow.name, f.node_key, f.error))
            .or_else(|| Some(format!("子流程「{}」执行失败", sub_flow.name)))
            .map(|msg| redact_urls_in_text(&msg, &sub_done.context.secrets))
    };

    let mut snap = state.lock().unwrap();
    for (ek, ev) in sub_done.context.env {
        snap.context.env.insert(ek, ev);
    }
    for (jk, jv) in sub_done.context.js {
        snap.context.js.insert(jk, jv);
    }
    for (nk, nout) in sub_done.context.nodes {
        if !snap.context.nodes.contains_key(&nk) {
            snap.context.insert_node_output(nk, nout);
        }
    }
    snap.context.insert_node_output(
        node.key.clone(),
        StepOutput {
            status: if passed { 200 } else { 500 },
            duration_ms: elapsed,
            size_bytes: body_text.len(),
            egress: "sub_flow".to_string(),
            body,
            body_text: body_text.clone(),
            ..Default::default()
        },
    );
    snap.notifications.extend(sub_done.notifications);
    if let Some(st) = snap.node_states.get_mut(&node.id) {
        st.status = if passed { "passed" } else { "failed" }.to_string();
        st.http_status = Some(if passed { 200 } else { 500 });
        st.duration_ms = elapsed;
        st.error = err_msg.clone();
        push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
            attempt: 1,
            timestamp: Utc::now().to_rfc3339(),
            status: Some(if passed { 200 } else { 500 }),
            duration_ms: elapsed,
            passed,
            fail_fast_hit: false,
            error: err_msg,
            body_preview: preview,
            assertions: vec![],
            sent_request: None,
            response_headers: HashMap::new(),
            response_body: body_text,
        });
    }
    passed
}

async fn execute_ssh_exec_node(
    node: &FlowNode,
    flow: &FunctionalFlow,
    meta: &FlowMeta,
    default_egress: Option<&str>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> bool {
    let allowed = compute_allowed_upstream_keys(flow, &node.id);
    let cfg = node.ssh.clone().unwrap_or_default();
    let server_id = cfg
        .server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| default_egress.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_string();
    let polling_enabled = node.polling.enabled;
    let max_attempts = if polling_enabled {
        clamp_poll_max_attempts(node.polling.max_attempts)
    } else {
        1
    };
    let interval = Duration::from_millis(node.polling.interval_ms.clamp(100, 60_000));
    let max_duration = Duration::from_millis(node.polling.max_duration_ms.clamp(1_000, 3_600_000));
    let step_start = Instant::now();

    if server_id.is_empty() {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "failed".to_string();
            st.error = Some("SSH 节点未选择目标主机".to_string());
        }
        return false;
    }

    for attempt in 1..=max_attempts {
        if *cancel_rx.borrow() {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some("已取消".to_string());
            }
            return false;
        }
        let ctx = {
            let mut c = state.lock().unwrap().context.clone();
            c.nodes.retain(|k, _| allowed.contains(k));
            c.steps.retain(|k, _| allowed.contains(k));
            c
        };
        let rendered_cmd = crate::template::render_string_shell_quoted(cfg.command.trim(), &ctx);
        let unreplaced = detect_unreplaced_vars(&[&rendered_cmd]);
        let curl_cmd = format!("ssh {} {}", server_id, shell_single_quote(&rendered_cmd));
        let safe_cmd = replace_secrets(&rendered_cmd, &ctx.secrets);
        let curl_redacted = format!("ssh {} {}", server_id, shell_single_quote(&safe_cmd));
        let sent_req = SentRequestSnapshot {
            method: "SSH".to_string(),
            url: format!("ssh://{}", server_id),
            headers: vec![],
            body_mode: "raw".to_string(),
            body_text: rendered_cmd.clone(),
            egress: format!("ssh:{}", server_id),
            curl: curl_cmd,
            curl_redacted,
            unreplaced_vars: unreplaced,
        };
        {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = if polling_enabled { "polling" } else { "running" }.to_string();
                st.attempt = attempt;
                st.max_attempts = max_attempts;
                st.error = None;
            }
        }
        let Some(invoker) = meta.host_invoker.clone() else {
            let msg = "当前运行环境不支持 Hostwren SSH 宿主执行通道（请在 Hostwren 应用内执行此 SSH 节点）".to_string();
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(msg.clone());
                push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                    attempt,
                    timestamp: Utc::now().to_rfc3339(),
                    status: None,
                    duration_ms: 0,
                    passed: false,
                    fail_fast_hit: false,
                    error: Some(msg),
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: Some(sent_req),
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                });
            }
            return false;
        };
        let sid_c = server_id.clone();
        let cmd_c = rendered_cmd.clone();
        let tmo = cfg.timeout_ms.clamp(1_000, 60_000);
        let started = Instant::now();
        let res = tokio::task::spawn_blocking(move || {
            (invoker.0)(
                "host.ssh.exec",
                json!({ "serverId": sid_c, "command": cmd_c, "timeoutMs": tmo }),
            )
        })
        .await
        .map_err(|e| anyhow!("SSH 任务调度失败: {}", e))
        .and_then(|r| r);

        match res {
            Ok(val) => {
                let exit_code = val.get("exitCode").and_then(Value::as_i64).unwrap_or(0) as i32;
                let stdout = val.get("stdout").and_then(Value::as_str).unwrap_or("").trim_end().to_string();
                let stderr = val.get("stderr").and_then(Value::as_str).unwrap_or("").trim_end().to_string();
                let parsed_json = serde_json::from_str::<Value>(stdout.trim()).unwrap_or(Value::Null);
                let body = json!({
                    "exitCode": exit_code,
                    "stdout": stdout,
                    "stderr": stderr,
                    "json": parsed_json,
                });
                let body_text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string());
                let elapsed = started.elapsed().as_millis() as u64;
                let mut output = StepOutput {
                    status: if exit_code == 0 { 200 } else { 500 },
                    duration_ms: elapsed,
                    size_bytes: body_text.len(),
                    egress: format!("ssh:{}", server_id),
                    headers: HashMap::new(),
                    body,
                    body_text: body_text.clone(),
                    body_is_base64: false,
                    extracted: HashMap::new(),
                    assertions: vec![],
                    sent_request: Some(sent_req.clone()),
                    script_logs: vec![],
                    env_updates: HashMap::new(),
                    cookies_saved: vec![],
                };
                let (passed, fail_fast_hit, fail_fast_msg, check_results) =
                    evaluate_step_polling_and_assertions(
                        &node.polling,
                        &cfg.assertions,
                        &output,
                        exit_code == 0,
                        format!("SSH 退出码 {}", exit_code),
                    );
                output.assertions = check_results.clone();
                let preview = if body_text.len() > 280 {
                    format!("{}...", &body_text[..body_text.floor_char_boundary(280)])
                } else {
                    body_text.clone()
                };
                let mut snap = state.lock().unwrap();
                snap.context.insert_node_output(node.key.clone(), output.clone());
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.http_status = Some(output.status);
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.attempt = attempt;
                    push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                        attempt,
                        timestamp: Utc::now().to_rfc3339(),
                        status: Some(output.status),
                        duration_ms: elapsed,
                        passed,
                        fail_fast_hit,
                        error: fail_fast_msg.clone(),
                        body_preview: preview,
                        assertions: check_results,
                        sent_request: Some(sent_req),
                        response_headers: HashMap::new(),
                        response_body: body_text,
                    });
                    if fail_fast_hit {
                        st.status = "failed".to_string();
                        st.error = fail_fast_msg;
                    } else if passed {
                        st.status = "passed".to_string();
                        st.error = None;
                    } else if !polling_enabled {
                        st.status = "failed".to_string();
                        st.error = output.assertions.iter().find(|a| !a.passed).map(|a| a.message.clone());
                    }
                }
                if fail_fast_hit {
                    return false;
                }
                if passed {
                    return true;
                }
                if !polling_enabled {
                    return false;
                }
            }
            Err(err) => {
                let err_txt = redact_urls_in_text(&err.to_string(), &ctx.secrets);
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.attempt = attempt;
                    st.error = Some(err_txt.clone());
                    push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                        attempt,
                        timestamp: Utc::now().to_rfc3339(),
                        status: None,
                        duration_ms: 0,
                        passed: false,
                        fail_fast_hit: false,
                        error: Some(err_txt),
                        body_preview: String::new(),
                        assertions: vec![],
                        sent_request: Some(sent_req),
                        response_headers: HashMap::new(),
                        response_body: String::new(),
                    });
                    if !polling_enabled {
                        st.status = "failed".to_string();
                    }
                }
                if !polling_enabled {
                    return false;
                }
            }
        }
        if attempt == max_attempts || step_start.elapsed() >= max_duration {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(format!("轮询超时未满足就绪条件（已尝试 {}/{} 次）", attempt, max_attempts));
            }
            return false;
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = cancel_rx.changed() => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.error = Some("已取消".to_string());
                }
                return false;
            }
        }
    }
    false
}

async fn execute_db_query_node(
    node: &FlowNode,
    flow: &FunctionalFlow,
    meta: &FlowMeta,
    tunnel_ports: &HashMap<String, u16>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
) -> bool {
    let allowed = compute_allowed_upstream_keys(flow, &node.id);
    let cfg = node.db.clone().unwrap_or_default();
    let conn_id = cfg.connection_id.as_deref().map(str::trim).unwrap_or("");
    let conn = meta
        .project_defaults
        .as_ref()
        .and_then(|p| p.db_connections.iter().find(|c| c.id == conn_id))
        .cloned();
    let Some(conn) = conn else {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "failed".to_string();
            st.error = Some(format!("未找到引用的数据库连接: {}", conn_id));
        }
        return false;
    };
    let socks_port = match resolve_required_tunnel_port(conn.egress_server_id.as_deref(), tunnel_ports) {
        Ok(p) => p,
        Err(err) => {
            let err_txt = err.to_string();
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(err_txt.clone());
                push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                    attempt: 1,
                    timestamp: Utc::now().to_rfc3339(),
                    status: None,
                    duration_ms: 0,
                    passed: false,
                    fail_fast_hit: false,
                    error: Some(err_txt),
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: None,
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                });
            }
            return false;
        }
    };
    let polling_enabled = node.polling.enabled;
    let max_attempts = if polling_enabled {
        clamp_poll_max_attempts(node.polling.max_attempts)
    } else {
        1
    };
    let interval = Duration::from_millis(node.polling.interval_ms.clamp(100, 60_000));
    let max_duration = Duration::from_millis(node.polling.max_duration_ms.clamp(1_000, 3_600_000));
    let step_start = Instant::now();

    for attempt in 1..=max_attempts {
        if *cancel_rx.borrow() {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some("已取消".to_string());
            }
            return false;
        }
        let ctx = {
            let mut c = state.lock().unwrap().context.clone();
            c.nodes.retain(|k, _| allowed.contains(k));
            c.steps.retain(|k, _| allowed.contains(k));
            c
        };
        {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = if polling_enabled { "polling" } else { "running" }.to_string();
                st.attempt = attempt;
                st.max_attempts = max_attempts;
                st.error = None;
            }
        }
        let exec_res = tokio::select! {
            r = execute_db_node(&cfg, &conn, &ctx, socks_port) => r,
            _ = cancel_rx.changed() => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.error = Some("已取消".to_string());
                }
                return false;
            }
        };
        match exec_res {
            Ok(mut output) => {
                let (passed, fail_fast_hit, fail_fast_msg, check_results) =
                    evaluate_step_polling_and_assertions(
                        &node.polling,
                        &cfg.assertions,
                        &output,
                        true,
                        "SQL 执行成功".to_string(),
                    );
                output.assertions = check_results.clone();
                let preview = if output.body_text.len() > 280 {
                    format!("{}...", &output.body_text[..output.body_text.floor_char_boundary(280)])
                } else {
                    output.body_text.clone()
                };
                let mut snap = state.lock().unwrap();
                snap.context.insert_node_output(node.key.clone(), output.clone());
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.http_status = Some(output.status);
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.attempt = attempt;
                    push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                        attempt,
                        timestamp: Utc::now().to_rfc3339(),
                        status: Some(output.status),
                        duration_ms: output.duration_ms,
                        passed,
                        fail_fast_hit,
                        error: fail_fast_msg.clone(),
                        body_preview: preview,
                        assertions: check_results,
                        sent_request: output.sent_request.clone(),
                        response_headers: HashMap::new(),
                        response_body: output.body_text.clone(),
                    });
                    if fail_fast_hit {
                        st.status = "failed".to_string();
                        st.error = fail_fast_msg;
                    } else if passed {
                        st.status = "passed".to_string();
                        st.error = None;
                    } else if !polling_enabled {
                        st.status = "failed".to_string();
                        st.error = output.assertions.iter().find(|a| !a.passed).map(|a| a.message.clone());
                    }
                }
                if fail_fast_hit {
                    return false;
                }
                if passed {
                    return true;
                }
                if !polling_enabled {
                    return false;
                }
            }
            Err(err) => {
                let err_txt = redact_urls_in_text(&err.error.to_string(), &ctx.secrets);
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.attempt = attempt;
                    st.error = Some(err_txt.clone());
                    push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                        attempt,
                        timestamp: Utc::now().to_rfc3339(),
                        status: None,
                        duration_ms: 0,
                        passed: false,
                        fail_fast_hit: false,
                        error: Some(err_txt),
                        body_preview: String::new(),
                        assertions: vec![],
                        sent_request: err.sent_request,
                        response_headers: HashMap::new(),
                        response_body: String::new(),
                    });
                    if !polling_enabled {
                        st.status = "failed".to_string();
                    }
                }
                if !polling_enabled {
                    return false;
                }
            }
        }
        if attempt == max_attempts || step_start.elapsed() >= max_duration {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(format!("轮询超时未满足就绪条件（已尝试 {}/{} 次）", attempt, max_attempts));
            }
            return false;
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = cancel_rx.changed() => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.error = Some("已取消".to_string());
                }
                return false;
            }
        }
    }
    false
}

fn evaluate_step_polling_and_assertions(
    polling: &crate::models::PollingPolicy,
    rules: &[crate::models::AssertionRule],
    output: &StepOutput,
    default_ok: bool,
    default_msg: String,
) -> (bool, bool, Option<String>, Vec<AssertionResult>) {
    let mut fail_fast_hit = false;
    let mut fail_fast_msg = None;
    if polling.enabled && polling.fail_fast_assertions.iter().any(|r| r.enabled) {
        let ff_res = evaluate_assertions(&polling.fail_fast_assertions, output);
        if let Some(hit) = ff_res.iter().find(|r| r.passed) {
            fail_fast_hit = true;
            fail_fast_msg = Some(format!("命中失败立停条件: {}", hit.message));
        }
    }
    let active_rules = if polling.enabled && polling.until_assertions.iter().any(|r| r.enabled) {
        &polling.until_assertions
    } else {
        rules
    };
    if active_rules.iter().any(|r| r.enabled) {
        let check_results = evaluate_assertions(active_rules, output);
        let passed = !fail_fast_hit && check_results.iter().all(|r| r.passed);
        (passed, fail_fast_hit, fail_fast_msg, check_results)
    } else {
        let res = vec![AssertionResult {
            rule_id: "default-ok".to_string(),
            passed: default_ok,
            source: "status".to_string(),
            path: String::new(),
            operator: "ok".to_string(),
            expected: "ok".to_string(),
            actual: output.status.to_string(),
            message: default_msg,
        }];
        (!fail_fast_hit && default_ok, fail_fast_hit, fail_fast_msg, res)
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_webhook_notify_node(
    node: &FlowNode,
    flow: &FunctionalFlow,
    meta: &FlowMeta,
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    webhook_channels: &[WebhookChannel],
    tunnel_ports: &HashMap<String, u16>,
    default_egress: Option<&str>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    run_started: Instant,
) -> bool {
    let step_start = Instant::now();
    {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "running".to_string();
            st.attempt = 1;
            st.max_attempts = 1;
            st.error = None;
        }
    }

    let cfg = node.notify.clone().unwrap_or_default();
    let resolved_channel = if let Some(cid) = cfg
        .channel_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        match webhook_channels.iter().find(|c| c.id == cid) {
            Some(found) => found.clone(),
            None => {
                let msg = format!("未找到引用的通知渠道: {}", cid);
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.error = Some(msg);
                }
                return false;
            }
        }
    } else {
        WebhookChannel {
            id: node.id.clone(),
            name: node.title.clone(),
            provider: cfg.inline_provider.clone(),
            url: cfg.inline_url.clone(),
            secret: cfg.inline_secret.clone(),
            custom_headers: vec![],
            egress_server_id: default_egress.map(str::to_string),
            default_at_all: false,
            default_at_mobiles: vec![],
        }
    };

    let allowed_upstream = compute_allowed_upstream_keys(flow, &node.id);
    let duration_ms = run_started.elapsed().as_millis() as u64;
    let (mut scoped_ctx, has_fail_incoming, failures, passed_count, failed_count, run_id, run_mode, started_at) = {
        let snap = state.lock().unwrap();
        let incoming_fail_sources: HashSet<String> = flow
            .edges
            .iter()
            .filter(|e| {
                e.target == node.id
                    && e.source_handle == "fail"
                    && snap.edge_states.get(&e.id).map(String::as_str) == Some("activated")
            })
            .map(|e| e.source.clone())
            .collect();
        let fail_hit = !incoming_fail_sources.is_empty();
        let failures = if fail_hit {
            collect_failures_from_snapshot(flow, &snap, Some(&incoming_fail_sources))
        } else {
            collect_failures_from_snapshot(flow, &snap, None)
        };
        let mut ctx = snap.context.clone();
        ctx.nodes.retain(|k, _| allowed_upstream.contains(k));
        ctx.steps.retain(|k, _| allowed_upstream.contains(k));
        let status_hint = if fail_hit || !failures.is_empty() {
            "failed"
        } else {
            "running"
        };
        inject_runtime_meta_into_ctx(
            &mut ctx,
            meta,
            flow,
            &snap,
            &failures,
            duration_ms,
            status_hint,
        );
        let (p, f) = count_leaf_node_outcomes(flow, &snap);
        (
            ctx,
            fail_hit,
            failures,
            p,
            f,
            snap.run_id.clone(),
            snap.mode.clone(),
            snap.started_at.clone(),
        )
    };

    let texts = [
        cfg.title_template.as_str(),
        cfg.body_template.as_str(),
        resolved_channel.url.as_str(),
    ];
    let catalog = ScriptCatalog {
        project_scripts,
        global_scripts,
        singleflight: Some(&meta.js_singleflight),
    };
    let mut evaluated_js = HashMap::new();
    for js_key in extract_referenced_js_keys_from_texts(&texts) {
        match catalog.eval_or_get(&js_key, &mut scoped_ctx).await {
            Ok(val) => {
                evaluated_js.insert(js_key, val);
            }
            Err(err) => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.error = Some(err.to_string());
                }
                return false;
            }
        }
    }

    let level = if cfg.level == "auto" {
        if has_fail_incoming || !failures.is_empty() {
            "error"
        } else {
            "success"
        }
    } else {
        cfg.level.as_str()
    };

    let mut dispatch = WebhookDispatchInput {
        event: "node.notify".to_string(),
        level: level.to_string(),
        message_format: cfg.message_format.clone(),
        title: if cfg.title_template.trim().is_empty() {
            String::new()
        } else {
            render_string(&cfg.title_template, &scoped_ctx)
        },
        content: if cfg.body_template.trim().is_empty() {
            String::new()
        } else {
            render_string(&cfg.body_template, &scoped_ctx)
        },
        at_all: cfg.at_all,
        at_mobiles: cfg.at_mobiles.clone(),
        project_id: meta.project_id.clone(),
        project_name: meta.project_name.clone(),
        env_name: meta.env_name.clone(),
        flow_id: flow.id.clone(),
        flow_name: flow.name.clone(),
        run_id,
        run_mode,
        run_status: if has_fail_incoming || !failures.is_empty() {
            "failed".to_string()
        } else {
            "running".to_string()
        },
        started_at,
        finished_at: Utc::now().to_rfc3339(),
        duration_ms,
        passed_count,
        failed_count,
        failures,
    };
    if dispatch.title.trim().is_empty() {
        dispatch.title = build_default_title(&dispatch, &resolved_channel.name);
    }
    if dispatch.content.trim().is_empty() {
        dispatch.content = build_default_markdown(&dispatch, &resolved_channel);
    }

    let socks_port =
        match resolve_required_tunnel_port(resolved_channel.egress_server_id.as_deref(), tunnel_ports) {
            Ok(p) => p,
            Err(err) => {
                let err_txt = redact_urls_in_text(&err.to_string(), &scoped_ctx.secrets);
                let mut snap = state.lock().unwrap();
                snap.notifications.push(NotificationDeliveryResult {
                    channel_id: resolved_channel.id.clone(),
                    channel_name: resolved_channel.name.clone(),
                    provider: resolved_channel.provider.clone(),
                    event: "node.notify".to_string(),
                    ok: false,
                    http_status: None,
                    duration_ms: step_start.elapsed().as_millis() as u64,
                    error: Some(err_txt.clone()),
                    timestamp: Utc::now().to_rfc3339(),
                });
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.error = Some(err_txt.clone());
                    push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                        attempt: 1,
                        timestamp: Utc::now().to_rfc3339(),
                        status: None,
                        duration_ms: step_start.elapsed().as_millis() as u64,
                        passed: false,
                        fail_fast_hit: false,
                        error: Some(err_txt),
                        body_preview: String::new(),
                        assertions: vec![],
                        sent_request: None,
                        response_headers: HashMap::new(),
                        response_body: String::new(),
                    });
                }
                return false;
            }
        };

    match send_webhook(&resolved_channel, &dispatch, &scoped_ctx, socks_port).await {
        Ok(output) => {
            let preview = if output.body_text.len() > 280 {
                format!(
                    "{}...",
                    &output.body_text[..output.body_text.floor_char_boundary(280)]
                )
            } else {
                output.body_text.clone()
            };
            let full_resp = if output.body_text.len() > 65_536 {
                format!(
                    "{}...(已截断)",
                    &output.body_text[..output.body_text.floor_char_boundary(65_536)]
                )
            } else {
                output.body_text.clone()
            };
            let mut snap = state.lock().unwrap();
            for (jk, jv) in evaluated_js {
                snap.context.js.insert(jk, jv);
            }
            snap.context.insert_node_output(node.key.clone(), output.clone());
            snap.notifications.push(NotificationDeliveryResult {
                channel_id: resolved_channel.id.clone(),
                channel_name: resolved_channel.name.clone(),
                provider: resolved_channel.provider.clone(),
                event: "node.notify".to_string(),
                ok: true,
                http_status: Some(output.status),
                duration_ms: output.duration_ms,
                error: None,
                timestamp: Utc::now().to_rfc3339(),
            });
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "passed".to_string();
                st.http_status = Some(output.status);
                st.duration_ms = step_start.elapsed().as_millis() as u64;
                st.error = None;
                st.attempts.push(AttemptSnapshot {
                    attempt: 1,
                    timestamp: Utc::now().to_rfc3339(),
                    status: Some(output.status),
                    duration_ms: output.duration_ms,
                    passed: true,
                    fail_fast_hit: false,
                    error: None,
                    body_preview: preview,
                    assertions: vec![],
                    sent_request: output.sent_request.clone(),
                    response_headers: output.headers.clone(),
                    response_body: full_resp,
                });
            }
            true
        }
        Err(err) => {
            let err_txt = redact_urls_in_text(&err.to_string(), &scoped_ctx.secrets);
            let mut snap = state.lock().unwrap();
            snap.notifications.push(NotificationDeliveryResult {
                channel_id: resolved_channel.id.clone(),
                channel_name: resolved_channel.name.clone(),
                provider: resolved_channel.provider.clone(),
                event: "node.notify".to_string(),
                ok: false,
                http_status: None,
                duration_ms: step_start.elapsed().as_millis() as u64,
                error: Some(err_txt.clone()),
                timestamp: Utc::now().to_rfc3339(),
            });
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.duration_ms = step_start.elapsed().as_millis() as u64;
                st.error = Some(err_txt.clone());
                st.attempts.push(AttemptSnapshot {
                    attempt: 1,
                    timestamp: Utc::now().to_rfc3339(),
                    status: None,
                    duration_ms: step_start.elapsed().as_millis() as u64,
                    passed: false,
                    fail_fast_hit: false,
                    error: Some(err_txt),
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: None,
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                });
            }
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_parallel_group(
    group: &FlowNode,
    flow: &FunctionalFlow,
    meta: &FlowMeta,
    saved_requests: &[ApiRequestSpec],
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    tunnel_ports: &HashMap<String, u16>,
    default_egress: Option<&str>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
    cookie_jar: Option<&SessionCookieJar>,
) -> bool {
    let children: Vec<FlowNode> = flow
        .nodes
        .iter()
        .filter(|n| n.parent_id.as_deref() == Some(group.id.as_str()))
        .cloned()
        .collect();
    let started = Instant::now();
    {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&group.id) {
            st.status = "running".to_string();
            st.error = None;
        }
    }
    if children.is_empty() {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&group.id) {
            st.status = "passed".to_string();
            st.duration_ms = started.elapsed().as_millis() as u64;
        }
        return true;
    }

    let limit = group.max_concurrency.unwrap_or(5).clamp(1, 64);
    let fail_fast = group.failure_policy.as_deref().unwrap_or("fail_fast") == "fail_fast";
    let sem = Arc::new(Semaphore::new(limit));
    let (group_cancel_tx, group_cancel_rx) = watch::channel(false);

    let mut handles = vec![];
    for child in children {
        let child_id = child.id.clone();
        let sem_c = sem.clone();
        let flow_c = flow.clone();
        let meta_c = meta.clone();
        let reqs_c = saved_requests.to_vec();
        let p_scripts_c = project_scripts.to_vec();
        let g_scripts_c = global_scripts.to_vec();
        let ports_c = tunnel_ports.clone();
        let egress_c = default_egress.map(str::to_string);
        let state_c = state.clone();
        let jar_c = cookie_jar.cloned();
        let mut outer_rx = cancel_rx.clone();
        let mut inner_rx = group_cancel_rx.clone();
        let g_tx = group_cancel_tx.clone();
        handles.push((
            child_id,
            tokio::spawn(async move {
                let _permit = sem_c.acquire().await.ok();
                if *outer_rx.borrow() || *inner_rx.borrow() {
                    return false;
                }
                let (local_tx, mut local_rx) = watch::channel(false);
                let relay = tokio::spawn(async move {
                    tokio::select! {
                        _ = outer_rx.changed() => { let _ = local_tx.send(true); }
                        _ = inner_rx.changed() => { let _ = local_tx.send(true); }
                    }
                });
                let ok = execute_api_step(
                    &child,
                    &flow_c,
                    &meta_c,
                    &reqs_c,
                    &p_scripts_c,
                    &g_scripts_c,
                    &ports_c,
                    egress_c.as_deref(),
                    &state_c,
                    &mut local_rx,
                    jar_c.as_ref(),
                )
                .await;
                relay.abort();
                if !ok && fail_fast {
                    let _ = g_tx.send(true);
                }
                ok
            }),
        ));
    }

    let mut all_ok = true;
    for (child_id, handle) in handles {
        match handle.await {
            Ok(true) => {}
            Ok(false) => all_ok = false,
            Err(err) => {
                all_ok = false;
                let mut snap = state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(st) = snap.node_states.get_mut(&child_id) {
                    st.status = "failed".to_string();
                    st.error = Some(format!("并行子节点任务异常中止: {}", err));
                }
            }
        }
    }

    let mut snap = state.lock().unwrap();
    if let Some(st) = snap.node_states.get_mut(&group.id) {
        st.status = if all_ok { "passed".to_string() } else { "failed".to_string() };
        st.duration_ms = started.elapsed().as_millis() as u64;
        if !all_ok {
            st.error = Some("并行组内有接口执行失败".to_string());
        }
    }
    all_ok
}

#[allow(clippy::too_many_arguments)]
async fn execute_api_step(
    node: &FlowNode,
    flow: &FunctionalFlow,
    meta: &FlowMeta,
    saved_requests: &[ApiRequestSpec],
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    tunnel_ports: &HashMap<String, u16>,
    default_egress: Option<&str>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
    cookie_jar: Option<&SessionCookieJar>,
) -> bool {
    let allowed_upstream = compute_allowed_upstream_keys(flow, &node.id);
    let catalog = ScriptCatalog {
        project_scripts,
        global_scripts,
        singleflight: Some(&meta.js_singleflight),
    };
    let raw_spec = match resolve_node_request(node, saved_requests) {
        Ok(s) => s,
        Err(err) => {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(err.to_string());
            }
            return false;
        }
    };
    let fallback_folder = node
        .ref_request_id
        .as_deref()
        .and_then(|rid| saved_requests.iter().find(|r| r.id == rid))
        .map(|r| r.folder.as_str());
    let (spec, pre_scripts, post_scripts) = if let Some(proj) = &meta.project_defaults {
        resolve_inherited_request(&raw_spec, fallback_folder, proj)
    } else {
        let pre = if raw_spec.pre_script.trim().is_empty() { vec![] } else { vec![raw_spec.pre_script.clone()] };
        let post = if raw_spec.post_script.trim().is_empty() { vec![] } else { vec![raw_spec.post_script.clone()] };
        (raw_spec, pre, post)
    };

    if node.for_each.enabled {
        return execute_foreach_api_step(
            node,
            &spec,
            &pre_scripts,
            &post_scripts,
            &allowed_upstream,
            meta,
            project_scripts,
            global_scripts,
            tunnel_ports,
            default_egress,
            state,
            cancel_rx,
            cookie_jar,
        )
        .await;
    }

    let polling_enabled = node.polling.enabled;
    let max_attempts = if polling_enabled {
        clamp_poll_max_attempts(node.polling.max_attempts)
    } else {
        1
    };
    let interval = Duration::from_millis(node.polling.interval_ms.clamp(100, 60_000));
    let max_duration = Duration::from_millis(node.polling.max_duration_ms.clamp(1_000, 3_600_000));
    let step_start = Instant::now();

    for attempt in 1..=max_attempts {
        if *cancel_rx.borrow() {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some("已取消".to_string());
            }
            return false;
        }
        let ctx = { state.lock().unwrap().context.clone() };
        {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = if polling_enabled { "polling" } else { "running" }.to_string();
                st.attempt = attempt;
                st.max_attempts = max_attempts;
                st.error = None;
            }
        }

        let exec_res = tokio::select! {
            res = execute_request_with_hooks(&spec, &ctx, tunnel_ports, default_egress, catalog, Some(&allowed_upstream), &pre_scripts, &post_scripts, cookie_jar, &meta.allowed_upload_dirs) => res,
            _ = cancel_rx.changed() => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.error = Some("已取消".to_string());
                }
                return false;
            }
        };

        match exec_res {
            Ok((mut output, evaluated_js)) => {
                let mut fail_fast_hit = false;
                let mut fail_fast_msg: Option<String> = None;
                let check_results: Vec<AssertionResult>;
                let passed: bool;

                if polling_enabled {
                    let ff_rules = &node.polling.fail_fast_assertions;
                    if ff_rules.iter().any(|r| r.enabled) {
                        let ff_res = evaluate_assertions(ff_rules, &output);
                        if let Some(hit) = ff_res.iter().find(|r| r.passed) {
                            fail_fast_hit = true;
                            fail_fast_msg = Some(format!("命中失败立停条件: {}", hit.message));
                        }
                    }
                    let until_rules = if node.polling.until_assertions.iter().any(|r| r.enabled) {
                        &node.polling.until_assertions
                    } else {
                        &spec.assertions
                    };
                    if until_rules.iter().any(|r| r.enabled) {
                        check_results = evaluate_assertions(until_rules, &output);
                        passed = !fail_fast_hit && check_results.iter().all(|r| r.passed);
                    } else {
                        let ok_http = (200..300).contains(&output.status);
                        check_results = vec![AssertionResult {
                            rule_id: "default-2xx".to_string(),
                            passed: ok_http,
                            source: "status".to_string(),
                            path: String::new(),
                            operator: "range".to_string(),
                            expected: "2xx".to_string(),
                            actual: output.status.to_string(),
                            message: if ok_http {
                                format!("HTTP {}", output.status)
                            } else {
                                format!("HTTP 状态码 {} 不在 2xx 范围", output.status)
                            },
                        }];
                        passed = !fail_fast_hit && ok_http;
                    }
                } else {
                    if spec.assertions.iter().any(|r| r.enabled) {
                        check_results = output.assertions.clone();
                        passed = check_results.iter().all(|r| r.passed);
                    } else {
                        let ok_http = (200..300).contains(&output.status);
                        check_results = vec![AssertionResult {
                            rule_id: "default-2xx".to_string(),
                            passed: ok_http,
                            source: "status".to_string(),
                            path: String::new(),
                            operator: "range".to_string(),
                            expected: "2xx".to_string(),
                            actual: output.status.to_string(),
                            message: if ok_http {
                                format!("HTTP {}", output.status)
                            } else {
                                format!("HTTP 状态码 {} 不在 2xx 范围", output.status)
                            },
                        }];
                        passed = ok_http;
                    }
                }
                output.assertions = check_results.clone();
                let preview = if output.body_text.len() > 280 {
                    format!("{}...", &output.body_text[..output.body_text.floor_char_boundary(280)])
                } else {
                    output.body_text.clone()
                };
                let full_resp = if output.body_text.len() > 65_536 {
                    format!(
                        "{}...(已截断)",
                        &output.body_text[..output.body_text.floor_char_boundary(65_536)]
                    )
                } else {
                    output.body_text.clone()
                };
                let attempt_snap = AttemptSnapshot {
                    attempt,
                    timestamp: Utc::now().to_rfc3339(),
                    status: Some(output.status),
                    duration_ms: output.duration_ms,
                    passed,
                    fail_fast_hit,
                    error: fail_fast_msg.clone(),
                    body_preview: preview,
                    assertions: check_results,
                    sent_request: output.sent_request.clone(),
                    response_headers: output.headers.clone(),
                    response_body: full_resp,
                };

                {
                    let mut snap = state.lock().unwrap();
                    invalidate_dependent_js_scripts(
                        &mut snap,
                        &meta.js_singleflight,
                        &node.key,
                        project_scripts,
                        global_scripts,
                        &evaluated_js,
                    );
                    for (jk, jv) in evaluated_js {
                        snap.context.js.insert(jk, jv);
                    }
                    for (ek, ev) in &output.env_updates {
                        if let Some(val) = ev {
                            snap.context.env.insert(ek.clone(), val.clone());
                        } else {
                            snap.context.env.remove(ek);
                        }
                    }
                    snap.context.insert_node_output(node.key.clone(), output.clone());
                    if let Some(st) = snap.node_states.get_mut(&node.id) {
                        st.http_status = Some(output.status);
                        st.duration_ms = step_start.elapsed().as_millis() as u64;
                        st.attempt = attempt;
                        push_bounded_attempt(&mut st.attempts, attempt_snap);
                        if fail_fast_hit {
                            st.status = "failed".to_string();
                            st.error = fail_fast_msg;
                        } else if passed {
                            st.status = "passed".to_string();
                            st.error = None;
                        } else if !polling_enabled {
                            st.status = "failed".to_string();
                            st.error = output
                                .assertions
                                .iter()
                                .find(|a| !a.passed)
                                .map(|a| a.message.clone());
                        }
                    }
                }

                if fail_fast_hit {
                    return false;
                }
                if passed {
                    return true;
                }
                if !polling_enabled {
                    return false;
                }
            }
            Err(err) => {
                let err_text = redact_urls_in_text(&err.to_string(), &ctx.secrets);
                let sent_req = err.sent_request;
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.attempt = attempt;
                    st.error = Some(err_text.clone());
                    push_bounded_attempt(&mut st.attempts, AttemptSnapshot {
                        attempt,
                        timestamp: Utc::now().to_rfc3339(),
                        status: None,
                        duration_ms: 0,
                        passed: false,
                        fail_fast_hit: false,
                        error: Some(err_text.clone()),
                        body_preview: String::new(),
                        assertions: vec![],
                        sent_request: sent_req,
                        response_headers: HashMap::new(),
                        response_body: String::new(),
                    });
                    if !polling_enabled {
                        st.status = "failed".to_string();
                    }
                }
                if !polling_enabled {
                    return false;
                }
            }
        }

        if attempt == max_attempts || step_start.elapsed() >= max_duration {
            let mut snap = state.lock().unwrap();
            if let Some(st) = snap.node_states.get_mut(&node.id) {
                st.status = "failed".to_string();
                st.error = Some(format!("轮询超时未满足就绪条件（已尝试 {}/{} 次）", attempt, max_attempts));
            }
            return false;
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = cancel_rx.changed() => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.error = Some("已取消".to_string());
                }
                return false;
            }
        }
    }
    false
}

pub async fn resolve_foreach_items(
    items_expr: &str,
    ctx: &mut FlowContext,
    catalog: ScriptCatalog<'_>,
) -> Result<(Vec<Value>, HashMap<String, Value>)> {
    let raw = items_expr.trim();
    if raw.is_empty() {
        bail!("For-Each 列表表达式不能为空");
    }
    let mut evaluated_js = HashMap::new();
    for js_key in extract_referenced_js_keys_any(raw) {
        let val = catalog.eval_or_get(&js_key, ctx).await?;
        evaluated_js.insert(js_key, val);
    }
    let candidate = if let Some(inner) = raw
        .strip_prefix("{{json:")
        .and_then(|r| r.strip_suffix("}}"))
    {
        resolve_expr(inner.trim(), ctx)
    } else if let Some(inner) = raw
        .strip_prefix("{{")
        .and_then(|r| r.strip_suffix("}}"))
    {
        let expr = inner.trim();
        let expr = expr.strip_prefix("json:").map(str::trim).unwrap_or(expr);
        resolve_expr(expr, ctx)
    } else if raw.starts_with('[') {
        serde_json::from_str::<Value>(raw).ok()
    } else {
        let expr = raw.strip_prefix("json:").map(str::trim).unwrap_or(raw);
        resolve_expr(expr, ctx)
            .or_else(|| serde_json::from_str::<Value>(&render_string(raw, ctx)).ok())
    };
    let Some(mut resolved) = candidate else {
        bail!("For-Each 列表表达式未解析出值: {}", raw);
    };
    if let Value::String(s) = &resolved {
        if let Ok(parsed) = serde_json::from_str::<Value>(s.trim()) {
            resolved = parsed;
        }
    }
    match resolved {
        Value::Array(arr) => {
            if arr.len() > 500 {
                bail!("For-Each 列表项数量 {} 超过上限 (500)", arr.len());
            }
            Ok((arr, evaluated_js))
        }
        other => bail!(
            "For-Each 列表表达式结果必须是 JSON 数组，当前为: {}",
            match other {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Object(_) => "object",
                Value::Array(_) => "array",
            }
        ),
    }
}

fn truncate_text(raw: &str, max_bytes: usize) -> String {
    if raw.len() > max_bytes {
        format!("{}...", &raw[..raw.floor_char_boundary(max_bytes)])
    } else {
        raw.to_string()
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_foreach_api_step(
    node: &FlowNode,
    spec: &ApiRequestSpec,
    pre_scripts: &[String],
    post_scripts: &[String],
    allowed_upstream: &HashSet<String>,
    meta: &FlowMeta,
    project_scripts: &[JsScriptSpec],
    global_scripts: &[JsScriptSpec],
    tunnel_ports: &HashMap<String, u16>,
    default_egress: Option<&str>,
    state: &Arc<Mutex<FlowRunSnapshot>>,
    cancel_rx: &mut watch::Receiver<bool>,
    cookie_jar: Option<&SessionCookieJar>,
) -> bool {
    let step_start = Instant::now();
    let catalog = ScriptCatalog {
        project_scripts,
        global_scripts,
        singleflight: Some(&meta.js_singleflight),
    };
    let mut scoped_ctx = {
        let mut c = state.lock().unwrap().context.clone();
        c.nodes.retain(|k, _| allowed_upstream.contains(k));
        c.steps.retain(|k, _| allowed_upstream.contains(k));
        c
    };
    let (items, mut all_evaluated_js) =
        match resolve_foreach_items(&node.for_each.items_expr, &mut scoped_ctx, catalog).await {
            Ok(pair) => pair,
            Err(err) => {
                let mut snap = state.lock().unwrap();
                if let Some(st) = snap.node_states.get_mut(&node.id) {
                    st.status = "failed".to_string();
                    st.duration_ms = step_start.elapsed().as_millis() as u64;
                    st.error = Some(err.to_string());
                }
                return false;
            }
        };

    let item_var = {
        let trimmed = node.for_each.item_var.trim();
        if trimmed.is_empty() {
            "item".to_string()
        } else {
            trimmed.to_string()
        }
    };
    let total = items.len();
    {
        let mut snap = state.lock().unwrap();
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = "running".to_string();
            st.attempt = 0;
            st.max_attempts = total.max(1) as u32;
            st.attempts.clear();
            st.error = None;
        }
    }

    if items.is_empty() {
        let body = json!({
            "count": 0,
            "passedCount": 0,
            "failedCount": 0,
            "items": []
        });
        let body_text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string());
        let elapsed = step_start.elapsed().as_millis() as u64;
        let mut out = StepOutput {
            status: 200,
            duration_ms: elapsed,
            size_bytes: body_text.len(),
            egress: "foreach".to_string(),
            body,
            body_text,
            ..Default::default()
        };
        let check_results = if spec.assertions.iter().any(|r| r.enabled) {
            evaluate_assertions(&spec.assertions, &out)
        } else {
            vec![]
        };
        let passed = check_results.iter().all(|r| r.passed);
        out.assertions = check_results;
        let mut snap = state.lock().unwrap();
        invalidate_dependent_js_scripts(
            &mut snap,
            &meta.js_singleflight,
            &node.key,
            project_scripts,
            global_scripts,
            &all_evaluated_js,
        );
        for (jk, jv) in all_evaluated_js {
            snap.context.js.insert(jk, jv);
        }
        snap.context.insert_node_output(node.key.clone(), out);
        if let Some(st) = snap.node_states.get_mut(&node.id) {
            st.status = if passed { "passed" } else { "failed" }.to_string();
            st.http_status = Some(200);
            st.duration_ms = elapsed;
            if !passed {
                st.error = Some("For-Each 空列表断言未通过".to_string());
            }
        }
        return passed;
    }

    let max_conc = node.for_each.max_concurrency.clamp(1, 32);
    let fail_fast = node.for_each.failure_policy.as_str() != "wait_all";
    let sem = Arc::new(Semaphore::new(max_conc));
    let (group_cancel_tx, group_cancel_rx) = watch::channel(false);
    let base_ctx = {
        let mut c = state.lock().unwrap().context.clone();
        for (jk, jv) in &all_evaluated_js {
            c.js.insert(jk.clone(), jv.clone());
        }
        c
    };

    let mut handles = Vec::with_capacity(total);
    for (idx, item_val) in items.into_iter().enumerate() {
        let sem_c = sem.clone();
        let spec_c = spec.clone();
        let pre_c = pre_scripts.to_vec();
        let post_c = post_scripts.to_vec();
        let allowed_c = allowed_upstream.clone();
        let p_scripts_c = project_scripts.to_vec();
        let g_scripts_c = global_scripts.to_vec();
        let sf_c = meta.js_singleflight.clone();
        let ports_c = tunnel_ports.clone();
        let egress_c = default_egress.map(str::to_string);
        let jar_c = cookie_jar.cloned();
        let upload_dirs_c = meta.allowed_upload_dirs.clone();
        let polling_c = node.polling.clone();
        let item_var_c = item_var.clone();
        let state_c = state.clone();
        let node_id_c = node.id.clone();
        let mut outer_rx = cancel_rx.clone();
        let mut inner_rx = group_cancel_rx.clone();
        let g_tx = group_cancel_tx.clone();
        let mut iter_ctx = base_ctx.clone();
        iter_ctx.inputs.insert(item_var_c.clone(), item_val.clone());
        iter_ctx.inputs.insert("item".to_string(), item_val.clone());
        iter_ctx.inputs.insert("itemIndex".to_string(), json!(idx));
        if item_var_c != "item" {
            iter_ctx
                .inputs
                .insert(format!("{}Index", item_var_c), json!(idx));
        }
        iter_ctx.env.insert("itemIndex".to_string(), idx.to_string());

        handles.push(tokio::spawn(async move {
            let _permit = sem_c.acquire().await.ok();
            if *outer_rx.borrow() || *inner_rx.borrow() {
                let att = AttemptSnapshot {
                    attempt: (idx + 1) as u32,
                    timestamp: Utc::now().to_rfc3339(),
                    status: None,
                    duration_ms: 0,
                    passed: false,
                    fail_fast_hit: false,
                    error: Some("已因快停或取消跳过".to_string()),
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: None,
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                };
                return (idx, item_val, false, None, att, HashMap::new(), Some("已因快停或取消跳过".to_string()));
            }
            let (local_tx, mut local_rx) = watch::channel(false);
            let relay = tokio::spawn(async move {
                tokio::select! {
                    _ = outer_rx.changed() => { let _ = local_tx.send(true); }
                    _ = inner_rx.changed() => { let _ = local_tx.send(true); }
                }
            });
            let iter_catalog = ScriptCatalog {
                project_scripts: &p_scripts_c,
                global_scripts: &g_scripts_c,
                singleflight: Some(&sf_c),
            };
            let polling_enabled = polling_c.enabled;
            let max_att = if polling_enabled { clamp_poll_max_attempts(polling_c.max_attempts) } else { 1 };
            let interval = Duration::from_millis(polling_c.interval_ms.clamp(100, 60_000));
            let max_dur = Duration::from_millis(polling_c.max_duration_ms.clamp(1_000, 3_600_000));
            let iter_start = Instant::now();
            let mut last_out: Option<StepOutput> = None;
            let mut last_att: Option<AttemptSnapshot> = None;
            let mut eval_js_acc: HashMap<String, Value> = HashMap::new();
            let mut iter_passed = false;
            let mut iter_err: Option<String> = None;

            for poll_i in 1..=max_att {
                if *local_rx.borrow() {
                    iter_err = Some("已取消".to_string());
                    break;
                }
                let exec_res = tokio::select! {
                    res = execute_request_with_hooks(
                        &spec_c,
                        &iter_ctx,
                        &ports_c,
                        egress_c.as_deref(),
                        iter_catalog,
                        Some(&allowed_c),
                        &pre_c,
                        &post_c,
                        jar_c.as_ref(),
                        &upload_dirs_c,
                    ) => res,
                    _ = local_rx.changed() => {
                        iter_err = Some("已取消".to_string());
                        break;
                    }
                };
                match exec_res {
                    Ok((mut output, eval_js)) => {
                        for (jk, jv) in eval_js {
                            iter_ctx.js.insert(jk.clone(), jv.clone());
                            eval_js_acc.insert(jk, jv);
                        }
                        let mut fail_fast_hit = false;
                        let mut fail_fast_msg: Option<String> = None;
                        let check_results = if polling_enabled {
                            if polling_c.fail_fast_assertions.iter().any(|r| r.enabled) {
                                let ff_res = evaluate_assertions(&polling_c.fail_fast_assertions, &output);
                                if let Some(hit) = ff_res.iter().find(|r| r.passed) {
                                    fail_fast_hit = true;
                                    fail_fast_msg = Some(format!("命中失败立停条件: {}", hit.message));
                                }
                            }
                            let until_rules = if polling_c.until_assertions.iter().any(|r| r.enabled) {
                                &polling_c.until_assertions
                            } else {
                                &spec_c.assertions
                            };
                            if until_rules.iter().any(|r| r.enabled) {
                                evaluate_assertions(until_rules, &output)
                            } else {
                                let ok_http = (200..300).contains(&output.status);
                                vec![AssertionResult {
                                    rule_id: "default-2xx".to_string(),
                                    passed: ok_http,
                                    source: "status".to_string(),
                                    path: String::new(),
                                    operator: "range".to_string(),
                                    expected: "2xx".to_string(),
                                    actual: output.status.to_string(),
                                    message: if ok_http {
                                        format!("HTTP {}", output.status)
                                    } else {
                                        format!("HTTP 状态码 {} 不在 2xx 范围", output.status)
                                    },
                                }]
                            }
                        } else if spec_c.assertions.iter().any(|r| r.enabled) {
                            output.assertions.clone()
                        } else {
                            let ok_http = (200..300).contains(&output.status);
                            vec![AssertionResult {
                                rule_id: "default-2xx".to_string(),
                                passed: ok_http,
                                source: "status".to_string(),
                                path: String::new(),
                                operator: "range".to_string(),
                                expected: "2xx".to_string(),
                                actual: output.status.to_string(),
                                message: if ok_http {
                                    format!("HTTP {}", output.status)
                                } else {
                                    format!("HTTP 状态码 {} 不在 2xx 范围", output.status)
                                },
                            }]
                        };
                        let ok = !fail_fast_hit && check_results.iter().all(|r| r.passed);
                        output.assertions = check_results.clone();
                        iter_err = if fail_fast_hit {
                            fail_fast_msg.clone()
                        } else if ok {
                            None
                        } else {
                            check_results.iter().find(|a| !a.passed).map(|a| a.message.clone())
                        };
                        let att = AttemptSnapshot {
                            attempt: (idx + 1) as u32,
                            timestamp: Utc::now().to_rfc3339(),
                            status: Some(output.status),
                            duration_ms: output.duration_ms,
                            passed: ok,
                            fail_fast_hit,
                            error: iter_err.clone(),
                            body_preview: truncate_text(&output.body_text, 280),
                            assertions: check_results,
                            sent_request: output.sent_request.clone(),
                            response_headers: output.headers.clone(),
                            response_body: truncate_text(&output.body_text, 65_536),
                        };
                        last_out = Some(output);
                        last_att = Some(att);
                        iter_passed = ok;
                        if fail_fast_hit || ok || !polling_enabled {
                            break;
                        }
                    }
                    Err(err) => {
                        let err_txt = redact_urls_in_text(&err.to_string(), &iter_ctx.secrets);
                        iter_err = Some(err_txt.clone());
                        last_att = Some(AttemptSnapshot {
                            attempt: (idx + 1) as u32,
                            timestamp: Utc::now().to_rfc3339(),
                            status: None,
                            duration_ms: iter_start.elapsed().as_millis() as u64,
                            passed: false,
                            fail_fast_hit: false,
                            error: Some(err_txt),
                            body_preview: String::new(),
                            assertions: vec![],
                            sent_request: err.sent_request,
                            response_headers: HashMap::new(),
                            response_body: String::new(),
                        });
                        if !polling_enabled {
                            break;
                        }
                    }
                }
                if poll_i == max_att || iter_start.elapsed() >= max_dur {
                    iter_err = Some(format!("轮询超时未满足就绪条件（已尝试 {}/{} 次）", poll_i, max_att));
                    break;
                }
                tokio::select! {
                    _ = tokio::time::sleep(interval) => {}
                    _ = local_rx.changed() => {
                        iter_err = Some("已取消".to_string());
                        break;
                    }
                }
            }
            relay.abort();
            if !iter_passed && fail_fast {
                let _ = g_tx.send(true);
            }
            if let Ok(mut snap) = state_c.lock() {
                if let Some(st) = snap.node_states.get_mut(&node_id_c) {
                    st.attempt = st.attempt.saturating_add(1);
                }
            }
            let final_att = last_att.unwrap_or_else(|| AttemptSnapshot {
                attempt: (idx + 1) as u32,
                timestamp: Utc::now().to_rfc3339(),
                status: None,
                duration_ms: iter_start.elapsed().as_millis() as u64,
                passed: false,
                fail_fast_hit: false,
                error: iter_err.clone(),
                body_preview: String::new(),
                assertions: vec![],
                sent_request: None,
                response_headers: HashMap::new(),
                response_body: String::new(),
            });
            (idx, item_val, iter_passed, last_out, final_att, eval_js_acc, iter_err)
        }));
    }

    let mut results = Vec::with_capacity(total);
    for handle in handles {
        if let Ok(res) = handle.await {
            results.push(res);
        }
    }
    results.sort_by_key(|r| r.0);

    let mut passed_count = 0usize;
    let mut failed_count = 0usize;
    let mut agg_items = Vec::with_capacity(results.len());
    let mut attempts = Vec::with_capacity(results.len());
    let mut agg_assertions = Vec::new();
    let mut agg_env_updates: HashMap<String, Option<String>> = HashMap::new();
    let mut agg_logs: Vec<String> = Vec::new();
    let mut first_err: Option<String> = None;
    let mut last_http_status: Option<u16> = None;
    let mut last_sent_req: Option<SentRequestSnapshot> = None;

    for (idx, item_val, ok, out_opt, mut att, eval_js, err_opt) in results {
        att.attempt = (idx + 1) as u32;
        if let Some(sr) = &att.sent_request {
            last_sent_req = Some(sr.clone());
        }
        if let Some(code) = att.status {
            last_http_status = Some(code);
        }
        if ok {
            passed_count += 1;
        } else {
            failed_count += 1;
            if first_err.is_none() {
                first_err = Some(format!(
                    "第 {}/{} 项失败: {}",
                    idx + 1,
                    total,
                    err_opt.unwrap_or_else(|| "执行失败".to_string())
                ));
            }
        }
        for (jk, jv) in eval_js {
            all_evaluated_js.insert(jk, jv);
        }
        if let Some(out) = out_opt {
            let data_field = out
                .body
                .get("data")
                .cloned()
                .unwrap_or_else(|| Value::Null);
            agg_items.push(json!({
                "index": idx,
                "item": item_val,
                "status": out.status,
                "passed": ok,
                "durationMs": out.duration_ms,
                "body": out.body,
                "data": data_field,
                "extracted": out.extracted,
            }));
            for (ek, ev) in out.env_updates {
                agg_env_updates.insert(ek, ev);
            }
            for log in out.script_logs {
                agg_logs.push(format!("[#{}/{}] {}", idx + 1, total, log));
            }
            agg_assertions.push(AssertionResult {
                rule_id: format!("foreach-{}", idx),
                passed: ok,
                source: "foreach".to_string(),
                path: format!("items[{}]", idx),
                operator: "passed".to_string(),
                expected: "true".to_string(),
                actual: ok.to_string(),
                message: if ok {
                    format!("第 {}/{} 项通过 (HTTP {})", idx + 1, total, out.status)
                } else {
                    format!(
                        "第 {}/{} 项失败 (HTTP {})",
                        idx + 1,
                        total,
                        out.status
                    )
                },
            });
        } else {
            agg_items.push(json!({
                "index": idx,
                "item": item_val,
                "status": Value::Null,
                "passed": false,
                "durationMs": att.duration_ms,
                "body": Value::Null,
                "data": Value::Null,
                "extracted": {},
            }));
            agg_assertions.push(AssertionResult {
                rule_id: format!("foreach-{}", idx),
                passed: false,
                source: "foreach".to_string(),
                path: format!("items[{}]", idx),
                operator: "passed".to_string(),
                expected: "true".to_string(),
                actual: "false".to_string(),
                message: format!("第 {}/{} 项失败", idx + 1, total),
            });
        }
        attempts.push(att);
    }

    let cancelled = *cancel_rx.borrow();
    let all_ok = !cancelled && failed_count == 0 && passed_count == total;
    let agg_body = json!({
        "count": total,
        "passedCount": passed_count,
        "failedCount": failed_count,
        "items": agg_items,
    });
    let agg_text = serde_json::to_string_pretty(&agg_body).unwrap_or_else(|_| agg_body.to_string());
    let elapsed = step_start.elapsed().as_millis() as u64;
    let agg_output = StepOutput {
        status: last_http_status.unwrap_or(if all_ok { 200 } else { 500 }),
        duration_ms: elapsed,
        size_bytes: agg_text.len(),
        egress: "foreach".to_string(),
        headers: HashMap::new(),
        body: agg_body,
        body_text: agg_text,
        body_is_base64: false,
        extracted: HashMap::new(),
        assertions: agg_assertions,
        sent_request: last_sent_req,
        script_logs: agg_logs,
        env_updates: agg_env_updates.clone(),
        cookies_saved: vec![],
    };

    let mut snap = state.lock().unwrap();
    invalidate_dependent_js_scripts(
        &mut snap,
        &meta.js_singleflight,
        &node.key,
        project_scripts,
        global_scripts,
        &all_evaluated_js,
    );
    for (jk, jv) in all_evaluated_js {
        snap.context.js.insert(jk, jv);
    }
    for (ek, ev) in agg_env_updates {
        if let Some(val) = ev {
            snap.context.env.insert(ek, val);
        } else {
            snap.context.env.remove(&ek);
        }
    }
    snap.context.insert_node_output(node.key.clone(), agg_output);
    if let Some(st) = snap.node_states.get_mut(&node.id) {
        st.status = if all_ok { "passed" } else { "failed" }.to_string();
        st.http_status = last_http_status;
        st.duration_ms = elapsed;
        st.attempt = total as u32;
        st.max_attempts = total as u32;
        st.attempts = attempts;
        st.error = if all_ok {
            None
        } else if cancelled {
            Some("已取消".to_string())
        } else {
            first_err
        };
    }
    all_ok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        AssertionRule, DbConnectionSpec, DbNodeConfig, DelayNodeConfig, NodePos, SubFlowNodeConfig,
    };

    #[tokio::test]
    async fn delay_subflow_db_and_dataset_nodes_execute_and_detect_cycles() {
        let db_path = std::env::temp_dir().join(format!("hw-flow-db-{}.sqlite", uuid::Uuid::new_v4()));
        let db_conn = DbConnectionSpec {
            id: "db-local".to_string(),
            name: "sqlite".to_string(),
            engine: "sqlite".to_string(),
            sqlite_path: db_path.to_string_lossy().to_string(),
            ..Default::default()
        };

        let sub_flow = FunctionalFlow {
            id: "flow-sub".to_string(),
            name: "子流程".to_string(),
            nodes: vec![
                FlowNode {
                    id: "sub-delay".to_string(),
                    key: "wait_brief".to_string(),
                    kind: "delay".to_string(),
                    title: "短暂等待".to_string(),
                    position: NodePos { x: 0.0, y: 0.0 },
                    delay: Some(DelayNodeConfig {
                        delay_ms: "20".to_string(),
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "sub-db-init".to_string(),
                    key: "db_init".to_string(),
                    kind: "db_query".to_string(),
                    title: "建表写入".to_string(),
                    position: NodePos { x: 200.0, y: 0.0 },
                    db: Some(DbNodeConfig {
                        connection_id: Some("db-local".to_string()),
                        sql: "CREATE TABLE IF NOT EXISTS logs (name TEXT); INSERT INTO logs (name) VALUES ('{{inputs.env.item}}')".to_string(),
                        read_only: false,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            edges: vec![FlowEdge {
                id: "se1".to_string(),
                source: "sub-delay".to_string(),
                source_handle: "pass".to_string(),
                target: "sub-db-init".to_string(),
            }],
            ..Default::default()
        };

        let parent_flow = FunctionalFlow {
            id: "flow-main".to_string(),
            name: "主流程".to_string(),
            nodes: vec![
                FlowNode {
                    id: "m-sub".to_string(),
                    key: "call_sub".to_string(),
                    kind: "sub_flow".to_string(),
                    title: "调用子流程".to_string(),
                    position: NodePos { x: 0.0, y: 0.0 },
                    sub_flow: Some(SubFlowNodeConfig {
                        flow_id: "flow-sub".to_string(),
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "m-check".to_string(),
                    key: "check_db".to_string(),
                    kind: "db_query".to_string(),
                    title: "查库断言".to_string(),
                    position: NodePos { x: 260.0, y: 0.0 },
                    db: Some(DbNodeConfig {
                        connection_id: Some("db-local".to_string()),
                        sql: "SELECT COUNT(*) AS cnt FROM logs WHERE name = '{{inputs.data.item}}'".to_string(),
                        read_only: true,
                        assertions: vec![AssertionRule {
                            id: "a-cnt".to_string(),
                            enabled: true,
                            source: "json".to_string(),
                            path: "firstRow.cnt".to_string(),
                            operator: "eq".to_string(),
                            expected: "1".to_string(),
                        }],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            edges: vec![FlowEdge {
                id: "me1".to_string(),
                source: "m-sub".to_string(),
                source_handle: "pass".to_string(),
                target: "m-check".to_string(),
            }],
            ..Default::default()
        };

        let proj = TestProject {
            id: "p1".to_string(),
            name: "测试".to_string(),
            db_connections: vec![db_conn],
            flows: vec![sub_flow.clone(), parent_flow.clone()],
            ..Default::default()
        };
        validate_flow_with_project(&parent_flow, &proj).unwrap();

        let cyc_a = FunctionalFlow {
            id: "cyc-a".to_string(),
            name: "A".to_string(),
            nodes: vec![FlowNode {
                id: "ca".to_string(),
                key: "sa".to_string(),
                kind: "sub_flow".to_string(),
                title: "to B".to_string(),
                sub_flow: Some(SubFlowNodeConfig { flow_id: "cyc-b".to_string() }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let cyc_b = FunctionalFlow {
            id: "cyc-b".to_string(),
            name: "B".to_string(),
            nodes: vec![FlowNode {
                id: "cb".to_string(),
                key: "sb".to_string(),
                kind: "sub_flow".to_string(),
                title: "to A".to_string(),
                sub_flow: Some(SubFlowNodeConfig { flow_id: "cyc-a".to_string() }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let cyc_proj = TestProject {
            flows: vec![cyc_a.clone(), cyc_b],
            ..Default::default()
        };
        assert!(validate_flow_with_project(&cyc_a, &cyc_proj).is_err());

        let mut r1 = HashMap::new();
        r1.insert("item".to_string(), "alpha".to_string());
        let mut r2 = HashMap::new();
        r2.insert("item".to_string(), "beta".to_string());

        let (init, scope) = prepare_initial_snapshot(
            "ds-run-1".to_string(),
            &parent_flow,
            "dataset",
            None,
            FlowContext::default(),
            None,
        )
        .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            parent_flow,
            FlowMeta {
                project_id: "p1".to_string(),
                project_name: "测试".to_string(),
                env_name: "sqlite".to_string(),
                trigger: "dataset".to_string(),
                project_defaults: Some(proj.clone()),
                all_flows: proj.flows.clone(),
                dataset_rows: vec![r1, r2],
                host_invoker: None,
                sub_flow_depth: 0,
                js_singleflight: JsSingleflight::default(),
                sub_flow_observer: None,
                allowed_upload_dirs: vec![],
            },
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "dataset".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;
        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "passed", "iterations={:?} nodes={:?}", done.iterations, done.node_states);
        assert_eq!(done.iterations.len(), 2);
        assert!(done.iterations.iter().all(|it| it.status == "passed"));
        let _ = std::fs::remove_file(&db_path);
    }

    #[tokio::test]
    async fn scheme1_random_k8s_nodes_plan_stays_identical_across_check_and_deploy_and_invalidates_on_rerun() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured_bodies: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let cap_c = captured_bodies.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let cap = cap_c.clone();
                tokio::spawn(async move {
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
                            let content_len = s[..pos]
                                .lines()
                                .find_map(|l| {
                                    l.to_lowercase()
                                        .strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                            if total >= pos + 4 + content_len {
                                break;
                            }
                        }
                    }
                    let req = String::from_utf8_lossy(&buf[..total]).to_string();
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let raw_body = req.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
                    let resp_json = if path.starts_with("/api/v1/host/list") {
                        json!({
                            "success": true,
                            "errorCode": 0,
                            "data": {
                                "list": [{
                                    "hostId": "host-c4b18622",
                                    "k8sNamespace": "baas",
                                    "k8sClusterInfo": { "storageClasses": ["nfs-client-delete (default)"] }
                                }]
                            }
                        })
                    } else if path.starts_with("/api/v1/host/k8s-nodes") {
                        let list: Vec<Value> = (1..=8)
                            .map(|i| {
                                json!({
                                    "hostId": format!("host-n{}", i),
                                    "nodename": format!("k8s-node{}", i),
                                    "nodeUid": format!("uid-{}", i),
                                    "deployable": true
                                })
                            })
                            .collect();
                        json!({ "success": true, "errorCode": 0, "data": { "list": list } })
                    } else if path.starts_with("/api/v1/host/licenses") {
                        json!({
                            "success": true,
                            "errorCode": 0,
                            "data": {
                                "licenses": [
                                    { "id": 1, "verificationType": "none" },
                                    { "id": 2, "verificationType": "none" },
                                    { "id": 3, "verificationType": "none" },
                                    { "id": 4, "verificationType": "none" }
                                ]
                            }
                        })
                    } else if path.starts_with("/api/v1/chain/deploy/check") {
                        if let Ok(v) = serde_json::from_str::<Value>(raw_body) {
                            cap.lock().unwrap().push(("check".to_string(), v));
                        }
                        json!({ "success": true, "errorCode": 0, "data": { "status": 1 } })
                    } else if path.starts_with("/api/v1/chain/deploy") {
                        if let Ok(v) = serde_json::from_str::<Value>(raw_body) {
                            cap.lock().unwrap().push(("deploy".to_string(), v));
                        }
                        json!({ "success": true, "errorCode": 0, "data": { "deployId": "chain-1", "chainId": "chain-1" } })
                    } else {
                        json!({ "success": true, "errorCode": 0, "data": {} })
                    };
                    let body = serde_json::to_string(&resp_json).unwrap();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let base = format!("http://127.0.0.1:{}", addr.port());
        let post_pick = r#"
const list = (hw.response.json()?.data?.list || []).filter(n => n && n.deployable !== false);
if (list.length === 0) throw new Error('empty');
const pool = [...list];
for (let i = pool.length - 1; i > 0; i--) {
  const j = Math.floor(Math.random() * (i + 1));
  [pool[i], pool[j]] = [pool[j], pool[i]];
}
const picked = [0, 1, 2, 3].map(i => pool[i % pool.length]);
hw.extract('pick', { n0: picked[0], n1: picked[1], n2: picked[2], n3: picked[3], list: picked });
"#;
        let plan_script = crate::models::JsScriptSpec {
            id: "pjs-baas-k8s-plan".to_string(),
            key: "baas_k8s_plan".to_string(),
            name: "plan".to_string(),
            category: "建链参数生成".to_string(),
            description: String::new(),
            cache_policy: "per_run".to_string(),
            code: r#"
const cluster = inputs.nodes.step_5?.data?.list?.[0];
const picked = inputs.nodes.step_6?.pick?.list || [];
const licNodes = [inputs.nodes.lic_1, inputs.nodes.lic_2, inputs.nodes.lic_3, inputs.nodes.lic_4];
const usedAllIds = new Set();
const usedExclusiveIds = new Set();
function pickLicense(licResp) {
  const candidates = licResp?.data?.licenses || [];
  let hit = candidates.find(l => !usedAllIds.has(l.id) && !usedExclusiveIds.has(l.id));
  if (!hit) hit = candidates.find(l => l.verificationType === 'none');
  usedAllIds.add(hit.id);
  if (hit.verificationType !== 'none') usedExclusiveIds.add(hit.id);
  return Number(hit.id);
}
const tag = uuid().replace(/-/g, '').slice(0, 6);
const short = tag.slice(0, 4);
const nodeConfigs = picked.slice(0, 4).map((pNode, idx) => ({
  name: `node-v${idx + 1}${short}`,
  nickname: `node${idx + 1}`,
  type: 'VP',
  hostId: cluster.hostId,
  licenseResourceId: pickLicense(licNodes[idx]),
  bandWidth: '100Mb',
  k8sOptions: {
    physicalNodeName: pNode.nodename,
    physicalNodeUid: pNode.nodeUid,
    cpuRequest: 1,
    cpuLimit: 2,
    memRequest: 2,
    memLimit: 4,
    storageClass: 'nfs-client-delete',
    storageSize: '20Gi',
    k8sNamespace: cluster.k8sNamespace,
  },
}));
return { chainName: `hwk8s${tag}`, nodes: nodeConfigs };
"#.to_string(),
        };

        let deploy_body = serde_json::to_string_pretty(&json!({
            "packageSource": "2",
            "chainVersion": "v2.0.0",
            "chainName": "{{inputs.js.baas_k8s_plan.chainName}}",
            "namespace": "global",
            "consensusType": "RBFT",
            "certType": "Center",
            "enableTLS": true,
            "chainDeployType": "k8s",
            "nodes": "{{json:inputs.js.baas_k8s_plan.nodes}}"
        }))
        .unwrap();

        let make_api_node = |id: &str, key: &str, parent: Option<&str>, method: &str, url: String, body_mode: &str, body_text: String, post_script: &str| FlowNode {
            id: id.to_string(),
            key: key.to_string(),
            parent_id: parent.map(str::to_string),
            kind: "api_step".to_string(),
            title: key.to_string(),
            position: NodePos::default(),
            request: Some(ApiRequestSpec {
                id: format!("r-{}", id),
                name: key.to_string(),
                method: method.to_string(),
                url,
                body_mode: body_mode.to_string(),
                body_text,
                post_script: post_script.to_string(),
                ..ApiRequestSpec::default_with_id(format!("r-{}", id), key)
            }),
            ..Default::default()
        };

        let flow = FunctionalFlow {
            id: "f-s1".to_string(),
            name: "s1".to_string(),
            nodes: vec![
                make_api_node("n5", "step_5", None, "GET", format!("{}/api/v1/host/list", base), "none", String::new(), ""),
                make_api_node("n6", "step_6", None, "GET", format!("{}/api/v1/host/k8s-nodes", base), "none", String::new(), post_pick),
                FlowNode {
                    id: "grp".to_string(),
                    key: "lic_group".to_string(),
                    kind: "parallel_group".to_string(),
                    title: "lic".to_string(),
                    max_concurrency: Some(4),
                    ..Default::default()
                },
                make_api_node("l1", "lic_1", Some("grp"), "GET", format!("{}/api/v1/host/licenses?hostId={{{{inputs.nodes.step_6.pick.n0.hostId}}}}", base), "none", String::new(), ""),
                make_api_node("l2", "lic_2", Some("grp"), "GET", format!("{}/api/v1/host/licenses?hostId={{{{inputs.nodes.step_6.pick.n1.hostId}}}}", base), "none", String::new(), ""),
                make_api_node("l3", "lic_3", Some("grp"), "GET", format!("{}/api/v1/host/licenses?hostId={{{{inputs.nodes.step_6.pick.n2.hostId}}}}", base), "none", String::new(), ""),
                make_api_node("l4", "lic_4", Some("grp"), "GET", format!("{}/api/v1/host/licenses?hostId={{{{inputs.nodes.step_6.pick.n3.hostId}}}}", base), "none", String::new(), ""),
                make_api_node("n7", "step_7", None, "POST", format!("{}/api/v1/chain/deploy/check", base), "json", deploy_body.clone(), ""),
                make_api_node("n8", "step_8", None, "POST", format!("{}/api/v1/chain/deploy", base), "json", deploy_body, ""),
            ],
            edges: vec![
                FlowEdge { id: "e1".to_string(), source: "n5".to_string(), source_handle: "pass".to_string(), target: "n6".to_string() },
                FlowEdge { id: "e2".to_string(), source: "n6".to_string(), source_handle: "pass".to_string(), target: "grp".to_string() },
                FlowEdge { id: "e3".to_string(), source: "grp".to_string(), source_handle: "pass".to_string(), target: "n7".to_string() },
                FlowEdge { id: "e4".to_string(), source: "n7".to_string(), source_handle: "pass".to_string(), target: "n8".to_string() },
            ],
            ..Default::default()
        };
        validate_flow(&flow, &[]).unwrap();

        let (init, scope) = prepare_initial_snapshot("run-s1".to_string(), &flow, "full", None, FlowContext::default(), None).unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            flow.clone(),
            FlowMeta::default(),
            vec![],
            vec![plan_script.clone()],
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;

        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "passed", "node_states={:?}", done.node_states);
        assert!(done.context.js.contains_key("baas_k8s_plan"));
        {
            let cap = captured_bodies.lock().unwrap();
            assert_eq!(cap.len(), 2);
            let check_body = &cap[0].1;
            let deploy_body_val = &cap[1].1;
            assert_eq!(cap[0].0, "check");
            assert_eq!(cap[1].0, "deploy");
            let nodes_arr = check_body["nodes"].as_array().expect("nodes should be json array");
            assert_eq!(nodes_arr.len(), 4);
            for item in nodes_arr {
                assert!(item["licenseResourceId"].is_i64() || item["licenseResourceId"].is_u64());
                assert_eq!(item["hostId"], json!("host-c4b18622"));
            }
            assert_eq!(check_body["chainName"], deploy_body_val["chainName"]);
            assert_eq!(check_body["nodes"], deploy_body_val["nodes"]);
        }

        let (rerun_init, rerun_scope) = prepare_initial_snapshot(
            "run-s1-single".to_string(),
            &flow,
            "single",
            Some("n6"),
            FlowContext::default(),
            Some(&done),
        )
        .unwrap();
        assert!(rerun_init.context.js.contains_key("baas_k8s_plan"));
        let rerun_state = Arc::new(Mutex::new(rerun_init));
        let (_tx2, rx2) = watch::channel(false);
        run_flow_task(
            flow,
            FlowMeta::default(),
            vec![],
            vec![plan_script],
            vec![],
            vec![],
            HashMap::new(),
            "single".to_string(),
            Some("n6".to_string()),
            rerun_scope,
            rerun_state.clone(),
            rx2,
            |_| {},
        )
        .await;
        let rerun_done = rerun_state.lock().unwrap().clone();
        assert_eq!(rerun_done.status, "passed");
        assert!(!rerun_done.context.js.contains_key("baas_k8s_plan"));
    }

    #[tokio::test]
    async fn for_each_iterates_random_k8s_hosts_with_singleflight_js_and_assembles_node_configs() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured_bodies: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_lic_hosts: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let cap_c = captured_bodies.clone();
        let lic_c = captured_lic_hosts.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let cap = cap_c.clone();
                let lics = lic_c.clone();
                tokio::spawn(async move {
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
                            let content_len = s[..pos]
                                .lines()
                                .find_map(|l| {
                                    l.to_lowercase()
                                        .strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                            if total >= pos + 4 + content_len {
                                break;
                            }
                        }
                    }
                    let req = String::from_utf8_lossy(&buf[..total]).to_string();
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let raw_body = req.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("");
                    let resp_json = if path.starts_with("/api/v1/host/list") {
                        json!({
                            "success": true,
                            "errorCode": 0,
                            "data": {
                                "list": [{
                                    "hostId": "host-c4b18622",
                                    "k8sNamespace": "baas",
                                    "k8sClusterInfo": { "storageClasses": ["nfs-client-delete (default)"] }
                                }]
                            }
                        })
                    } else if path.starts_with("/api/v1/host/k8s-nodes") {
                        let list: Vec<Value> = (1..=6)
                            .map(|i| {
                                json!({
                                    "hostId": format!("host-n{}", i),
                                    "nodename": format!("k8s-node{}", i),
                                    "nodeUid": format!("uid-{}", i),
                                    "deployable": true
                                })
                            })
                            .collect();
                        json!({ "success": true, "errorCode": 0, "data": { "list": list } })
                    } else if path.starts_with("/api/v1/host/licenses") {
                        if let Some(q) = path.split_once('?').map(|(_, q)| q) {
                            let host_id = q
                                .split('&')
                                .find_map(|kv| kv.strip_prefix("hostId="))
                                .unwrap_or("");
                            lics.lock().unwrap().push(host_id.to_string());
                        }
                        json!({
                            "success": true,
                            "errorCode": 0,
                            "data": {
                                "licenses": [
                                    { "id": 11, "verificationType": "machine" },
                                    { "id": 12, "verificationType": "machine" },
                                    { "id": 13, "verificationType": "none" }
                                ]
                            }
                        })
                    } else if path.starts_with("/api/v1/chain/deploy/check") {
                        if let Ok(v) = serde_json::from_str::<Value>(raw_body) {
                            cap.lock().unwrap().push(("check".to_string(), v));
                        }
                        json!({ "success": true, "errorCode": 0, "data": { "status": 1 } })
                    } else if path.starts_with("/api/v1/chain/deploy") {
                        if let Ok(v) = serde_json::from_str::<Value>(raw_body) {
                            cap.lock().unwrap().push(("deploy".to_string(), v));
                        }
                        json!({ "success": true, "errorCode": 0, "data": { "deployId": "chain-fe", "chainId": "chain-fe" } })
                    } else {
                        json!({ "success": true, "errorCode": 0, "data": {} })
                    };
                    let body = serde_json::to_string(&resp_json).unwrap();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let base = format!("http://127.0.0.1:{}", addr.port());
        let project_scripts = crate::baas_suite::build_baas_project_scripts();
        let deploy_body = serde_json::to_string_pretty(&json!({
            "packageSource": "2",
            "chainVersion": "v2.0.0",
            "chainName": "{{inputs.js.baas_foreach_nodes_plan.chainName}}",
            "namespace": "global",
            "consensusType": "RBFT",
            "certType": "Center",
            "enableTLS": true,
            "chainDeployType": "k8s",
            "nodes": "{{json:inputs.js.baas_foreach_nodes_plan.nodes}}"
        }))
        .unwrap();

        let make_api_node = |id: &str, key: &str, method: &str, url: String, body_mode: &str, body_text: String| FlowNode {
            id: id.to_string(),
            key: key.to_string(),
            kind: "api_step".to_string(),
            title: key.to_string(),
            position: NodePos::default(),
            request: Some(ApiRequestSpec {
                id: format!("r-{}", id),
                name: key.to_string(),
                method: method.to_string(),
                url,
                body_mode: body_mode.to_string(),
                body_text,
                ..ApiRequestSpec::default_with_id(format!("r-{}", id), key)
            }),
            ..Default::default()
        };

        let mut lic_node = make_api_node(
            "n_lic",
            "lic_foreach",
            "GET",
            format!("{}/api/v1/host/licenses?mode=deploy&nodeType={{{{inputs.item.role}}}}&hostId={{{{inputs.item.hostId}}}}", base),
            "none",
            String::new(),
        );
        lic_node.for_each = crate::models::ForEachPolicy {
            enabled: true,
            items_expr: "{{json:inputs.js.baas_random_k8s_hosts.items}}".to_string(),
            item_var: "item".to_string(),
            max_concurrency: 4,
            failure_policy: "fail_fast".to_string(),
        };

        let flow = FunctionalFlow {
            id: "f-s2".to_string(),
            name: "s2".to_string(),
            nodes: vec![
                make_api_node("n5", "step_5", "GET", format!("{}/api/v1/host/list", base), "none", String::new()),
                make_api_node("n6", "step_6", "GET", format!("{}/api/v1/host/k8s-nodes", base), "none", String::new()),
                lic_node,
                make_api_node("n7", "step_7", "POST", format!("{}/api/v1/chain/deploy/check", base), "json", deploy_body.clone()),
                make_api_node("n8", "step_8", "POST", format!("{}/api/v1/chain/deploy", base), "json", deploy_body),
            ],
            edges: vec![
                FlowEdge { id: "e1".to_string(), source: "n5".to_string(), source_handle: "pass".to_string(), target: "n6".to_string() },
                FlowEdge { id: "e2".to_string(), source: "n6".to_string(), source_handle: "pass".to_string(), target: "n_lic".to_string() },
                FlowEdge { id: "e3".to_string(), source: "n_lic".to_string(), source_handle: "pass".to_string(), target: "n7".to_string() },
                FlowEdge { id: "e4".to_string(), source: "n7".to_string(), source_handle: "pass".to_string(), target: "n8".to_string() },
            ],
            ..Default::default()
        };
        validate_flow(&flow, &[]).unwrap();

        let (init, scope) = prepare_initial_snapshot("run-s2".to_string(), &flow, "full", None, FlowContext::default(), None).unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            flow,
            FlowMeta::default(),
            vec![],
            project_scripts.clone(),
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;

        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "passed", "node_states={:?}", done.node_states);
        let lic_state = &done.node_states["n_lic"];
        assert_eq!(lic_state.attempts.len(), 4);
        assert_eq!(lic_state.attempts[0].attempt, 1);
        assert_eq!(lic_state.attempts[3].attempt, 4);
        let curls: HashSet<String> = lic_state
            .attempts
            .iter()
            .filter_map(|a| a.sent_request.as_ref().map(|s| s.curl.clone()))
            .collect();
        assert_eq!(curls.len(), 4);
        assert_eq!(captured_lic_hosts.lock().unwrap().len(), 4);

        let cap = captured_bodies.lock().unwrap();
        assert_eq!(cap.len(), 2);
        let check_nodes = cap[0].1["nodes"].as_array().unwrap();
        assert_eq!(check_nodes.len(), 4);
        assert_eq!(cap[0].1["chainName"], cap[1].1["chainName"]);
        assert_eq!(cap[0].1["nodes"], cap[1].1["nodes"]);
        let used_lic_ids: Vec<i64> = check_nodes
            .iter()
            .map(|n| n["licenseResourceId"].as_i64().unwrap())
            .collect();
        assert_eq!(used_lic_ids.iter().filter(|&&id| id == 11).count(), 1);
        assert_eq!(used_lic_ids.iter().filter(|&&id| id == 12).count(), 1);
        assert_eq!(used_lic_ids.iter().filter(|&&id| id == 13).count(), 2);
        for item in check_nodes {
            assert_eq!(item["hostId"], json!("host-c4b18622"));
            assert_eq!(item["k8sOptions"]["storageClass"], json!("nfs-client-delete"));
        }

        let sf = JsSingleflight::default();
        let rand_scripts = vec![crate::models::JsScriptSpec {
            id: "sf-rand".to_string(),
            key: "once_rand".to_string(),
            name: "once".to_string(),
            category: "test".to_string(),
            description: String::new(),
            cache_policy: "per_run".to_string(),
            code: "return { id: uuid() };".to_string(),
        }];
        let mut futs = Vec::new();
        for _ in 0..8 {
            let sf_c = sf.clone();
            let rs_c = rand_scripts.clone();
            futs.push(tokio::spawn(async move {
                let mut c = FlowContext::default();
                let cat = ScriptCatalog {
                    project_scripts: &rs_c,
                    global_scripts: &[],
                    singleflight: Some(&sf_c),
                };
                cat.eval_or_get("once_rand", &mut c).await.unwrap()
            }));
        }
        let mut seen_ids = HashSet::new();
        for fut in futs {
            let v = fut.await.unwrap();
            seen_ids.insert(v["id"].as_str().unwrap().to_string());
        }
        assert_eq!(seen_ids.len(), 1);
    }

    #[tokio::test]
    async fn for_each_rejects_non_upstream_items_expr_and_fails_cleanly_on_non_array() {
        let mut bad_flow = FunctionalFlow {
            id: "f-bad-fe".to_string(),
            name: "bad-fe".to_string(),
            nodes: vec![
                FlowNode {
                    id: "n1".to_string(),
                    key: "fe_step".to_string(),
                    kind: "api_step".to_string(),
                    title: "fe".to_string(),
                    request: Some(ApiRequestSpec {
                        url: "http://127.0.0.1:9/x".to_string(),
                        ..ApiRequestSpec::default_with_id("r1".to_string(), "x")
                    }),
                    for_each: crate::models::ForEachPolicy {
                        enabled: true,
                        items_expr: "{{json:inputs.nodes.later.data.list}}".to_string(),
                        item_var: "item".to_string(),
                        max_concurrency: 2,
                        failure_policy: "fail_fast".to_string(),
                    },
                    ..Default::default()
                },
                FlowNode {
                    id: "n2".to_string(),
                    key: "later".to_string(),
                    kind: "api_step".to_string(),
                    title: "later".to_string(),
                    request: Some(ApiRequestSpec::default_with_id("r2".to_string(), "l")),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        assert!(validate_flow(&bad_flow, &[]).is_err());

        bad_flow.nodes.pop();
        bad_flow.nodes[0].for_each.items_expr = "{{inputs.env.notAnArray}}".to_string();
        let mut ctx = FlowContext::default();
        ctx.env.insert("notAnArray".to_string(), "hello-world".to_string());
        let (init, scope) = prepare_initial_snapshot("run-fe-bad".to_string(), &bad_flow, "full", None, ctx, None).unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            bad_flow,
            FlowMeta::default(),
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;
        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "failed");
        assert!(done.node_states["n1"].error.as_deref().unwrap_or("").contains("必须是 JSON 数组"));
    }

    #[tokio::test]
    async fn ssh_exec_node_shell_quotes_interpolated_upstream_values() {
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let cap_c = captured.clone();
        let invoker = SharedHostInvoker(Arc::new(move |method: &str, params: Value| {
            assert_eq!(method, "host.ssh.exec");
            let cmd = params["command"].as_str().unwrap_or("").to_string();
            cap_c.lock().unwrap().push(cmd);
            Ok(json!({ "exitCode": 0, "stdout": "ok", "stderr": "" }))
        }));

        let flow = FunctionalFlow {
            id: "f-ssh-q".to_string(),
            name: "ssh quote".to_string(),
            nodes: vec![FlowNode {
                id: "n-ssh".to_string(),
                key: "ssh1".to_string(),
                kind: "ssh_exec".to_string(),
                title: "ssh".to_string(),
                ssh: Some(crate::models::SshNodeConfig {
                    server_id: Some("srv-1".to_string()),
                    command: "echo {{inputs.nodes.up.arg}}".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            edges: vec![FlowEdge {
                id: "e-up".to_string(),
                source: "n-up".to_string(),
                source_handle: "pass".to_string(),
                target: "n-ssh".to_string(),
            }],
            ..Default::default()
        };
        let mut full_flow = flow.clone();
        full_flow.nodes.push(FlowNode {
            id: "n-up".to_string(),
            key: "up".to_string(),
            kind: "delay".to_string(),
            title: "up".to_string(),
            ..Default::default()
        });
        let mut base_ctx = FlowContext::default();
        base_ctx.insert_node_output(
            "up".to_string(),
            StepOutput {
                status: 200,
                body: json!({ "arg": "a;id" }),
                ..Default::default()
            },
        );
        let (init, scope) = prepare_initial_snapshot(
            "ssh-run".to_string(),
            &full_flow,
            "single",
            Some("n-ssh"),
            base_ctx,
            None,
        )
        .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            full_flow,
            FlowMeta {
                host_invoker: Some(invoker),
                ..Default::default()
            },
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "single".to_string(),
            Some("n-ssh".to_string()),
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;
        assert_eq!(state.lock().unwrap().status, "passed");
        let cmds = captured.lock().unwrap().clone();
        assert_eq!(cmds, vec!["echo 'a;id'"]);
        assert_eq!(shell_words::split(&cmds[0]).unwrap(), vec!["echo", "a;id"]);
    }

    #[test]
    fn collect_needed_egress_server_ids_covers_all_node_types_and_subflows() {
        let mut proj = TestProject::default();
        proj.db_connections.push(DbConnectionSpec {
            id: "db-1".to_string(),
            egress_server_id: Some("srv-db".to_string()),
            ..Default::default()
        });
        let channels = vec![
            WebhookChannel {
                id: "ch-node".to_string(),
                egress_server_id: Some("srv-wh".to_string()),
                ..Default::default()
            },
            WebhookChannel {
                id: "ch-policy".to_string(),
                egress_server_id: Some("srv-pol".to_string()),
                ..Default::default()
            },
        ];
        let sub_flow = FunctionalFlow {
            id: "sub-1".to_string(),
            name: "sub".to_string(),
            default_egress_server_id: Some("srv-sub".to_string()),
            nodes: vec![FlowNode {
                id: "sn1".to_string(),
                key: "sk1".to_string(),
                kind: "api_step".to_string(),
                title: "sub-api".to_string(),
                request: Some(ApiRequestSpec {
                    settings: crate::models::RequestSettings {
                        egress_server_id: Some("srv-sub-api".to_string()),
                        ..Default::default()
                    },
                    ..ApiRequestSpec::default_with_id("sr1".to_string(), "sr1")
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let main_flow = FunctionalFlow {
            id: "main-1".to_string(),
            name: "main".to_string(),
            default_egress_server_id: Some("srv-main".to_string()),
            nodes: vec![
                FlowNode {
                    id: "n-api".to_string(),
                    key: "api".to_string(),
                    kind: "api_step".to_string(),
                    title: "api".to_string(),
                    request: Some(ApiRequestSpec {
                        settings: crate::models::RequestSettings {
                            egress_server_id: Some("srv-api".to_string()),
                            ..Default::default()
                        },
                        ..ApiRequestSpec::default_with_id("r1".to_string(), "r1")
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-db".to_string(),
                    key: "db".to_string(),
                    kind: "db_query".to_string(),
                    title: "db".to_string(),
                    db: Some(DbNodeConfig {
                        connection_id: Some("db-1".to_string()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-wh".to_string(),
                    key: "wh".to_string(),
                    kind: "webhook_notify".to_string(),
                    title: "wh".to_string(),
                    notify: Some(crate::models::NotifyNodeConfig {
                        channel_id: Some("ch-node".to_string()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-sub".to_string(),
                    key: "sub".to_string(),
                    kind: "sub_flow".to_string(),
                    title: "sub".to_string(),
                    sub_flow: Some(SubFlowNodeConfig {
                        flow_id: "sub-1".to_string(),
                    }),
                    ..Default::default()
                },
            ],
            notify_policy: crate::models::FlowNotifyPolicy {
                on_failure: true,
                channel_ids: vec!["ch-policy".to_string()],
                ..Default::default()
            },
            ..Default::default()
        };
        proj.flows = vec![main_flow.clone(), sub_flow];
        let needed = collect_needed_egress_server_ids(&main_flow, &proj, &channels);
        let expected: HashSet<String> = [
            "srv-main",
            "srv-api",
            "srv-db",
            "srv-wh",
            "srv-pol",
            "srv-sub",
            "srv-sub-api",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(needed, expected);
    }

    #[tokio::test]
    async fn db_and_webhook_nodes_fail_closed_when_egress_port_missing() {
        let proj = TestProject {
            db_connections: vec![DbConnectionSpec {
                id: "db-e".to_string(),
                engine: "postgres".to_string(),
                host: "127.0.0.1".to_string(),
                port: 5432,
                egress_server_id: Some("srv-missing".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let channels = vec![WebhookChannel {
            id: "ch-e".to_string(),
            provider: "dingtalk".to_string(),
            url: "http://127.0.0.1:9/hook".to_string(),
            egress_server_id: Some("srv-missing".to_string()),
            ..Default::default()
        }];
        let flow = FunctionalFlow {
            id: "f-egress-fail".to_string(),
            name: "egress fail".to_string(),
            nodes: vec![
                FlowNode {
                    id: "n-db".to_string(),
                    key: "db1".to_string(),
                    kind: "db_query".to_string(),
                    title: "db1".to_string(),
                    db: Some(DbNodeConfig {
                        connection_id: Some("db-e".to_string()),
                        sql: "SELECT 1".to_string(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-wh".to_string(),
                    key: "wh1".to_string(),
                    kind: "webhook_notify".to_string(),
                    title: "wh1".to_string(),
                    notify: Some(crate::models::NotifyNodeConfig {
                        channel_id: Some("ch-e".to_string()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let (init, scope) =
            prepare_initial_snapshot("egress-run".to_string(), &flow, "full", None, FlowContext::default(), None)
                .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            flow,
            FlowMeta {
                project_defaults: Some(proj),
                ..Default::default()
            },
            vec![],
            vec![],
            vec![],
            channels,
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;
        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "failed");
        assert!(done.node_states["n-db"]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("未找到服务器 srv-missing 对应的 SSH 隧道端口"));
        assert!(done.node_states["n-wh"]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("未找到服务器 srv-missing 对应的 SSH 隧道端口"));
    }

    #[tokio::test]
    async fn unreachable_webhook_with_secret_token_never_leaks_to_snapshot_reports_or_fallback_notify() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let closed_port = closed.local_addr().unwrap().port();
        drop(closed);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cap_addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let cap_c = captured.clone();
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
                        let cl = s[..pos]
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if total >= pos + 4 + cl {
                            break;
                        }
                    }
                }
                cap_c
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..total]).to_string());
                let body = r#"{"errcode":0,"errmsg":"ok"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });

        let channels = vec![
            WebhookChannel {
                id: "ch-bad".to_string(),
                name: "不可达".to_string(),
                provider: "dingtalk".to_string(),
                url: format!("http://127.0.0.1:{}/hook?access_token=SECRET", closed_port),
                ..Default::default()
            },
            WebhookChannel {
                id: "ch-cap".to_string(),
                name: "兜底接收".to_string(),
                provider: "dingtalk".to_string(),
                url: format!("http://127.0.0.1:{}/fb", cap_addr.port()),
                ..Default::default()
            },
            WebhookChannel {
                id: "ch-fb-bad".to_string(),
                name: "兜底不可达".to_string(),
                provider: "dingtalk".to_string(),
                url: format!("http://127.0.0.1:{}/fb?access_token=SECRET", closed_port),
                ..Default::default()
            },
        ];
        let flow = FunctionalFlow {
            id: "f-wh-redact".to_string(),
            name: "脱敏测试".to_string(),
            nodes: vec![FlowNode {
                id: "n-wh".to_string(),
                key: "wh_bad".to_string(),
                kind: "webhook_notify".to_string(),
                title: "不可达通知".to_string(),
                notify: Some(crate::models::NotifyNodeConfig {
                    channel_id: Some("ch-bad".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            notify_policy: crate::models::FlowNotifyPolicy {
                on_failure: true,
                skip_if_node_notified: false,
                channel_ids: vec!["ch-cap".to_string(), "ch-fb-bad".to_string()],
                ..Default::default()
            },
            ..Default::default()
        };

        let (init, scope) =
            prepare_initial_snapshot("wh-sec-run".to_string(), &flow, "full", None, FlowContext::default(), None)
                .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            flow.clone(),
            FlowMeta {
                project_id: "p1".to_string(),
                project_name: "测试".to_string(),
                env_name: "local".to_string(),
                ..Default::default()
            },
            vec![],
            vec![],
            vec![],
            channels,
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;

        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "failed");
        let node_err = done.node_states["n-wh"].error.as_deref().unwrap_or("");
        assert!(!node_err.contains("SECRET"), "node error leaked SECRET: {}", node_err);
        for n in &done.notifications {
            if let Some(e) = &n.error {
                assert!(!e.contains("SECRET"), "notification error leaked SECRET: {}", e);
            }
        }
        let redacted_json = serde_json::to_string(&done.redacted_clone()).unwrap();
        assert!(!redacted_json.contains("SECRET"));
        assert!(!crate::report::build_markdown_report("测试", &flow, &done).contains("SECRET"));
        assert!(!crate::report::build_html_report("测试", &flow, &done).contains("SECRET"));
        assert!(!crate::report::build_junit_xml("测试", &flow, &done).contains("SECRET"));

        let reqs = captured.lock().unwrap().clone();
        assert_eq!(reqs.len(), 1);
        assert!(!reqs[0].contains("SECRET"), "fallback webhook leaked SECRET: {}", reqs[0]);
    }

    #[tokio::test]
    async fn random_int_extreme_bounds_url_fails_within_timeout() {
        let flow = FunctionalFlow {
            id: "f-rand-int".to_string(),
            name: "randomInt 边界测试".to_string(),
            nodes: vec![FlowNode {
                id: "n-rand".to_string(),
                key: "rand_node".to_string(),
                kind: "api_step".to_string(),
                title: "极值随机 URL".to_string(),
                request: Some(ApiRequestSpec {
                    method: "GET".to_string(),
                    url: format!("{{{{$randomInt:{},{}}}}}", i64::MIN, i64::MAX),
                    ..ApiRequestSpec::default_with_id("r-rand".to_string(), "rand")
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (init, scope) =
            prepare_initial_snapshot("run-rand".to_string(), &flow, "full", None, FlowContext::default(), None)
                .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        tokio::time::timeout(
            Duration::from_secs(5),
            run_flow_task(
                flow,
                FlowMeta::default(),
                vec![],
                vec![],
                vec![],
                vec![],
                HashMap::new(),
                "full".to_string(),
                None,
                scope,
                state.clone(),
                rx,
                |_| {},
            ),
        )
        .await
        .expect("flow should complete within 5s timeout");

        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "failed");
        assert_eq!(done.node_states["n-rand"].status, "failed");
    }

    #[tokio::test]
    async fn panicking_node_task_is_marked_failed_and_routes_fail_edges() {
        let flow = FunctionalFlow {
            id: "f-panic".to_string(),
            name: "panic 恢复测试".to_string(),
            nodes: vec![
                FlowNode {
                    id: "n-a".to_string(),
                    key: "node_a".to_string(),
                    kind: "__test_panic".to_string(),
                    title: "A".to_string(),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-b".to_string(),
                    key: "node_b".to_string(),
                    kind: "delay".to_string(),
                    title: "B".to_string(),
                    delay: Some(DelayNodeConfig {
                        delay_ms: "10".to_string(),
                    }),
                    ..Default::default()
                },
                FlowNode {
                    id: "n-c".to_string(),
                    key: "node_c".to_string(),
                    kind: "delay".to_string(),
                    title: "C".to_string(),
                    delay: Some(DelayNodeConfig {
                        delay_ms: "10".to_string(),
                    }),
                    ..Default::default()
                },
            ],
            edges: vec![
                FlowEdge {
                    id: "e-pass".to_string(),
                    source: "n-a".to_string(),
                    target: "n-b".to_string(),
                    source_handle: "pass".to_string(),
                },
                FlowEdge {
                    id: "e-fail".to_string(),
                    source: "n-a".to_string(),
                    target: "n-c".to_string(),
                    source_handle: "fail".to_string(),
                },
            ],
            ..Default::default()
        };
        let (init, scope) =
            prepare_initial_snapshot("run-panic".to_string(), &flow, "full", None, FlowContext::default(), None)
                .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        tokio::time::timeout(
            Duration::from_secs(5),
            run_flow_task(
                flow,
                FlowMeta::default(),
                vec![],
                vec![],
                vec![],
                vec![],
                HashMap::new(),
                "full".to_string(),
                None,
                scope,
                state.clone(),
                rx,
                |_| {},
            ),
        )
        .await
        .expect("panic flow should complete within 5s timeout");

        let done = state.lock().unwrap().clone();
        assert_eq!(done.node_states["n-a"].status, "failed");
        assert!(done.node_states["n-a"]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("异常中止"));
        assert_eq!(done.edge_states["e-pass"], "skipped");
        assert_eq!(done.edge_states["e-fail"], "activated");
        assert_eq!(done.node_states["n-b"].status, "skipped");
        assert_eq!(done.node_states["n-c"].status, "passed");

        let solo_flow = FunctionalFlow {
            id: "f-panic-solo".to_string(),
            name: "solo panic".to_string(),
            nodes: vec![FlowNode {
                id: "n-solo".to_string(),
                key: "solo".to_string(),
                kind: "__test_panic".to_string(),
                title: "Solo".to_string(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let (solo_init, solo_scope) = prepare_initial_snapshot(
            "run-panic-solo".to_string(),
            &solo_flow,
            "full",
            None,
            FlowContext::default(),
            None,
        )
        .unwrap();
        let solo_state = Arc::new(Mutex::new(solo_init));
        let (_tx2, rx2) = watch::channel(false);
        run_flow_task(
            solo_flow,
            FlowMeta::default(),
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            solo_scope,
            solo_state.clone(),
            rx2,
            |_| {},
        )
        .await;
        let solo_done = solo_state.lock().unwrap().clone();
        assert_eq!(solo_done.status, "failed");
        assert_eq!(solo_done.node_states["n-solo"].status, "failed");
    }

    #[tokio::test]
    async fn parallel_group_clamps_extreme_max_concurrency() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf).await;
                    let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{\"ok\":true}".replace("9", "11");
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        for max_conc in [Some(usize::MAX), Some(0)] {
            let flow = FunctionalFlow {
                id: "f-conc".to_string(),
                name: "concurrency clamp".to_string(),
                nodes: vec![
                    FlowNode {
                        id: "g1".to_string(),
                        key: "grp".to_string(),
                        kind: "parallel_group".to_string(),
                        title: "grp".to_string(),
                        max_concurrency: max_conc,
                        ..Default::default()
                    },
                    FlowNode {
                        id: "c1".to_string(),
                        key: "c1".to_string(),
                        parent_id: Some("g1".to_string()),
                        kind: "api_step".to_string(),
                        title: "c1".to_string(),
                        request: Some(ApiRequestSpec {
                            method: "GET".to_string(),
                            url: format!("http://127.0.0.1:{}/ok", addr.port()),
                            ..ApiRequestSpec::default_with_id("rc1".to_string(), "rc1")
                        }),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            };
            let (init, scope) =
                prepare_initial_snapshot("run-conc".to_string(), &flow, "full", None, FlowContext::default(), None)
                    .unwrap();
            let state = Arc::new(Mutex::new(init));
            let (_tx, rx) = watch::channel(false);
            run_flow_task(
                flow,
                FlowMeta::default(),
                vec![],
                vec![],
                vec![],
                vec![],
                HashMap::new(),
                "full".to_string(),
                None,
                scope,
                state.clone(),
                rx,
                |_| {},
            )
            .await;
            assert_eq!(state.lock().unwrap().status, "passed");
        }
    }

    #[tokio::test]
    async fn resume_from_parallel_group_child_promotes_to_parent_group_and_runs_downstream() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hit_up = Arc::new(AtomicUsize::new(0));
        let hit_a = Arc::new(AtomicUsize::new(0));
        let hit_b = Arc::new(AtomicUsize::new(0));
        let hit_down = Arc::new(AtomicUsize::new(0));
        let (hu, ha, hb, hd) = (hit_up.clone(), hit_a.clone(), hit_b.clone(), hit_down.clone());
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let (hu, ha, hb, hd) = (hu.clone(), ha.clone(), hb.clone(), hd.clone());
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .split_whitespace()
                        .nth(1)
                        .map(|p| p.split('?').next().unwrap_or(p))
                        .unwrap_or("");
                    match path {
                        "/up" => { hu.fetch_add(1, Ordering::SeqCst); }
                        "/a" => { ha.fetch_add(1, Ordering::SeqCst); }
                        "/b" => { hb.fetch_add(1, Ordering::SeqCst); }
                        "/down" => { hd.fetch_add(1, Ordering::SeqCst); }
                        _ => {}
                    }
                    let body = r#"{"ok":true}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let make_api = |id: &str, parent: Option<&str>, path: &str| FlowNode {
            id: id.to_string(),
            key: id.to_string(),
            parent_id: parent.map(str::to_string),
            kind: "api_step".to_string(),
            title: id.to_string(),
            request: Some(ApiRequestSpec {
                method: "GET".to_string(),
                url: format!("http://127.0.0.1:{}{}", addr.port(), path),
                ..ApiRequestSpec::default_with_id(format!("r-{}", id), id)
            }),
            ..Default::default()
        };

        let flow = FunctionalFlow {
            id: "f-resume-grp".to_string(),
            name: "resume group".to_string(),
            nodes: vec![
                make_api("up", None, "/up"),
                FlowNode {
                    id: "grp".to_string(),
                    key: "grp".to_string(),
                    kind: "parallel_group".to_string(),
                    title: "grp".to_string(),
                    ..Default::default()
                },
                make_api("child_a", Some("grp"), "/a"),
                make_api("child_b", Some("grp"), "/b"),
                make_api("down", None, "/down"),
            ],
            edges: vec![
                FlowEdge {
                    id: "e-up-grp".to_string(),
                    source: "up".to_string(),
                    target: "grp".to_string(),
                    source_handle: "pass".to_string(),
                },
                FlowEdge {
                    id: "e-grp-down".to_string(),
                    source: "grp".to_string(),
                    target: "down".to_string(),
                    source_handle: "pass".to_string(),
                },
            ],
            ..Default::default()
        };

        let mut prev_nodes = HashMap::new();
        prev_nodes.insert("up".to_string(), NodeRunState { status: "passed".to_string(), attempt: 1, max_attempts: 1, duration_ms: 1, http_status: Some(200), error: None, attempts: vec![] });
        prev_nodes.insert("grp".to_string(), NodeRunState { status: "failed".to_string(), attempt: 1, max_attempts: 1, duration_ms: 1, http_status: None, error: Some("child failed".to_string()), attempts: vec![] });
        prev_nodes.insert("child_a".to_string(), NodeRunState { status: "passed".to_string(), attempt: 1, max_attempts: 1, duration_ms: 1, http_status: Some(200), error: None, attempts: vec![] });
        prev_nodes.insert("child_b".to_string(), NodeRunState { status: "failed".to_string(), attempt: 1, max_attempts: 1, duration_ms: 1, http_status: Some(500), error: Some("boom".to_string()), attempts: vec![] });
        prev_nodes.insert("down".to_string(), NodeRunState { status: "skipped".to_string(), attempt: 0, max_attempts: 1, duration_ms: 0, http_status: None, error: None, attempts: vec![] });
        let prev = FlowRunSnapshot {
            run_id: "prev-1".to_string(),
            flow_id: flow.id.clone(),
            mode: "full".to_string(),
            status: "failed".to_string(),
            started_at: Utc::now().to_rfc3339(),
            finished_at: Some(Utc::now().to_rfc3339()),
            error: None,
            context: FlowContext::default(),
            node_states: prev_nodes,
            edge_states: HashMap::new(),
            notifications: vec![],
            trigger: "manual".to_string(),
            env_name: "local".to_string(),
            iterations: vec![],
        };

        let (init, scope) = prepare_initial_snapshot(
            "resume-1".to_string(),
            &flow,
            "resume",
            Some("child_b"),
            FlowContext::default(),
            Some(&prev),
        )
        .unwrap();
        assert!(!scope.contains("up"));
        assert!(scope.contains("grp"));
        assert!(scope.contains("child_a"));
        assert!(scope.contains("child_b"));
        assert!(scope.contains("down"));

        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            flow,
            FlowMeta::default(),
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "resume".to_string(),
            Some("child_b".to_string()),
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;
        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "passed", "node_states={:?}, edge_states={:?}", done.node_states, done.edge_states);
        let counts = (
            hit_up.load(Ordering::SeqCst),
            hit_a.load(Ordering::SeqCst),
            hit_b.load(Ordering::SeqCst),
            hit_down.load(Ordering::SeqCst),
        );
        assert_eq!(counts, (0, 1, 1, 1), "node_states={:?}, edge_states={:?}", done.node_states, done.edge_states);

        let orphan_flow = FunctionalFlow {
            id: "f-orphan".to_string(),
            name: "orphan".to_string(),
            nodes: vec![make_api("orphan", Some("missing-parent"), "/a")],
            ..Default::default()
        };
        assert!(prepare_initial_snapshot(
            "resume-orphan".to_string(),
            &orphan_flow,
            "resume",
            Some("orphan"),
            FlowContext::default(),
            None,
        )
        .is_err());
    }

    #[tokio::test]
    async fn polling_clamps_max_attempts_and_caps_retained_attempts() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        assert_eq!(clamp_poll_max_attempts(0), 1);
        assert_eq!(clamp_poll_max_attempts(5000), 1000);
        let mut bounded = Vec::new();
        for i in 1..=80u32 {
            push_bounded_attempt(
                &mut bounded,
                AttemptSnapshot {
                    attempt: i,
                    timestamp: String::new(),
                    status: Some(200),
                    duration_ms: 1,
                    passed: true,
                    fail_fast_hit: false,
                    error: None,
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: None,
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                },
            );
        }
        assert_eq!(bounded.len(), 50);
        assert_eq!(bounded.first().unwrap().attempt, 31);
        assert_eq!(bounded.last().unwrap().attempt, 80);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_c = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let hits_c = hits_c.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf).await;
                    let n = hits_c.fetch_add(1, Ordering::SeqCst) + 1;
                    let (status, body) = if n >= 52 {
                        ("200 OK", r#"{"ready":true}"#)
                    } else {
                        ("500 Internal Server Error", r#"{"ready":false}"#)
                    };
                    let resp = format!(
                        "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        status,
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let flow = FunctionalFlow {
            id: "f-poll-cap".to_string(),
            name: "poll cap".to_string(),
            nodes: vec![FlowNode {
                id: "n-poll".to_string(),
                key: "poller".to_string(),
                kind: "api_step".to_string(),
                title: "poller".to_string(),
                request: Some(ApiRequestSpec {
                    method: "GET".to_string(),
                    url: format!("http://127.0.0.1:{}/ready", addr.port()),
                    ..ApiRequestSpec::default_with_id("r-poll".to_string(), "poll")
                }),
                polling: crate::models::PollingPolicy {
                    enabled: true,
                    interval_ms: 100,
                    max_attempts: 5000,
                    max_duration_ms: 30_000,
                    until_assertions: vec![],
                    fail_fast_assertions: vec![],
                },
                ..Default::default()
            }],
            ..Default::default()
        };
        let (init, scope) =
            prepare_initial_snapshot("run-poll".to_string(), &flow, "full", None, FlowContext::default(), None)
                .unwrap();
        let state = Arc::new(Mutex::new(init));
        let (_tx, rx) = watch::channel(false);
        run_flow_task(
            flow,
            FlowMeta::default(),
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            state.clone(),
            rx,
            |_| {},
        )
        .await;
        let done = state.lock().unwrap().clone();
        assert_eq!(done.status, "passed");
        let st = &done.node_states["n-poll"];
        assert_eq!(st.max_attempts, 1000);
        assert_eq!(st.attempt, 52);
        assert_eq!(st.attempts.len(), 50);
        assert_eq!(st.attempts.first().unwrap().attempt, 3);
        assert_eq!(st.attempts.last().unwrap().attempt, 52);
    }
}
