#[cfg(test)]
mod baas_mock;
#[cfg(test)]
mod baas_suite;
mod cli;
mod curl;
mod db_exec;
#[cfg(test)]
mod demo_mock;
mod flow_runner;
mod http_exec;
mod js_engine;
mod models;
mod openapi_import;
mod report;
mod scheduler;
mod socks5_bridge;
mod template;
mod webhook;

use anyhow::{anyhow, Result};
use chrono::Utc;
use models::{
    ApiRequestSpec, ApiRunSnapshot, DbConnectionSpec, FlowContext, FlowRunSnapshot,
    FunctionalFlow, OpenApiSyncSource, StepOutput, TestProject, WebhookChannel, WorkspaceState,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use uuid::Uuid;

struct PendingHostCall {
    method: String,
    params: Value,
    reply_tx: std::sync::mpsc::Sender<Result<Value>>,
}

#[derive(Clone, Default)]
struct HostCallbackBroker {
    queue: Arc<Mutex<VecDeque<PendingHostCall>>>,
}

impl HostCallbackBroker {
    fn invoker(&self) -> flow_runner::SharedHostInvoker {
        let queue = self.queue.clone();
        flow_runner::SharedHostInvoker(Arc::new(move |method: &str, params: Value| {
            let (tx, rx) = std::sync::mpsc::channel();
            {
                let mut g = queue.lock().map_err(|_| anyhow!("宿主回调队列锁定失败"))?;
                g.push_back(PendingHostCall {
                    method: method.to_string(),
                    params,
                    reply_tx: tx,
                });
            }
            rx.recv_timeout(std::time::Duration::from_secs(45))
                .map_err(|_| anyhow!("等待宿主执行 {} 超时", method))?
        }))
    }

    fn drain_all<R: BufRead>(
        &self,
        state: &mut EngineState,
        lines: &mut std::io::Lines<R>,
        stdout: &mut impl Write,
    ) {
        loop {
            let next = self.queue.lock().ok().and_then(|mut q| q.pop_front());
            let Some(item) = next else {
                break;
            };
            let res = call_host(state, lines, stdout, &item.method, item.params);
            let _ = item.reply_tx.send(res);
        }
    }
}

struct ScheduleCompletion {
    project_id: String,
    schedule_id: String,
    flow_id: String,
    run_id: String,
    status: String,
    finished_at: String,
    error: Option<String>,
    snapshot: FlowRunSnapshot,
}

const MAX_COMPLETED_RUNS: usize = 50;

struct EngineState {
    data_dir: PathBuf,
    workspace: WorkspaceState,
    api_runs: HashMap<String, (Arc<Mutex<ApiRunSnapshot>>, watch::Sender<bool>)>,
    api_runs_last_used: HashMap<String, u64>,
    api_cookie_jars: HashMap<String, http_exec::SessionCookieJar>,
    flow_runs: HashMap<String, (Arc<Mutex<FlowRunSnapshot>>, watch::Sender<bool>)>,
    flow_runs_last_used: HashMap<String, u64>,
    latest_flow_runs: HashMap<String, FlowRunSnapshot>,
    lru_seq: u64,
    host_seq: u64,
    host_broker: HostCallbackBroker,
    fired_schedule_minutes: HashSet<(String, String)>,
    running_schedules: Arc<Mutex<HashSet<String>>>,
    schedule_completions: Arc<Mutex<VecDeque<ScheduleCompletion>>>,
    subflow_events: Arc<Mutex<VecDeque<flow_runner::SubFlowSyncEvent>>>,
    workspace_mtime: Option<std::time::SystemTime>,
    needs_client_push: bool,
}

fn workspace_file_mtime(data_dir: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(data_dir.join("workspace.json"))
        .and_then(|m| m.modified())
        .ok()
}

fn write_file_atomic_0600(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("workspace.json");
    let tmp_path = parent.join(format!(".{}.{}.tmp", file_name, Uuid::new_v4()));
    let write_res = (|| -> Result<()> {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
}

fn build_allowed_upload_dirs(data_dir: &Path, ws: &WorkspaceState) -> Vec<PathBuf> {
    let mut dirs = vec![data_dir.to_path_buf()];
    for raw in &ws.allowed_upload_dirs {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
                let home = std::env::var("HOME").unwrap_or_default();
                PathBuf::from(format!("{}/{}", home, rest))
            } else {
                PathBuf::from(trimmed)
            };
            dirs.push(expanded);
        }
    }
    dirs
}

fn collect_secret_keys_from_value(val: &Value, out: &mut std::collections::BTreeSet<String>) {
    match val {
        Value::String(s) => template::extract_secret_keys_from_text(s, out),
        Value::Array(arr) => {
            for item in arr {
                collect_secret_keys_from_value(item, out);
            }
        }
        Value::Object(map) => {
            for v in map.values() {
                collect_secret_keys_from_value(v, out);
            }
        }
        _ => {}
    }
}

fn collect_referenced_secret_keys(
    ws: &WorkspaceState,
    extra: Option<&Value>,
) -> std::collections::BTreeSet<String> {
    let mut keys = std::collections::BTreeSet::new();
    if let Ok(val) = serde_json::to_value(ws) {
        collect_secret_keys_from_value(&val, &mut keys);
    }
    if let Some(ex) = extra {
        collect_secret_keys_from_value(ex, &mut keys);
    }
    keys
}

impl EngineState {
    fn new(data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(data_dir.join("runs"));
        let workspace = load_workspace(&data_dir);
        let latest_flow_runs = load_latest_runs(&data_dir);
        let mut state = Self {
            data_dir,
            workspace,
            api_runs: HashMap::new(),
            api_runs_last_used: HashMap::new(),
            api_cookie_jars: HashMap::new(),
            flow_runs: HashMap::new(),
            flow_runs_last_used: HashMap::new(),
            latest_flow_runs,
            lru_seq: 0,
            host_seq: 0,
            host_broker: HostCallbackBroker::default(),
            fired_schedule_minutes: HashSet::new(),
            running_schedules: Arc::new(Mutex::new(HashSet::new())),
            schedule_completions: Arc::new(Mutex::new(VecDeque::new())),
            subflow_events: Arc::new(Mutex::new(VecDeque::new())),
            workspace_mtime: None,
            needs_client_push: true,
        };
        if !state.data_dir.join("workspace.json").exists() {
            let _ = state.save_workspace();
        } else {
            state.workspace_mtime = workspace_file_mtime(&state.data_dir);
        }
        state
    }

    fn next_lru_seq(&mut self) -> u64 {
        self.lru_seq += 1;
        self.lru_seq
    }

    fn touch_api_run(&mut self, run_id: &str) {
        let seq = self.next_lru_seq();
        self.api_runs_last_used.insert(run_id.to_string(), seq);
    }

    fn touch_flow_run(&mut self, run_id: &str) {
        let seq = self.next_lru_seq();
        self.flow_runs_last_used.insert(run_id.to_string(), seq);
    }

    fn prune_completed_api_runs(&mut self, max_completed: usize) {
        let mut completed: Vec<(u64, String)> = self
            .api_runs
            .iter()
            .filter_map(|(rid, (shared, _))| {
                let status = shared.lock().ok().map(|g| g.status.clone())?;
                if status == "running" {
                    None
                } else {
                    let seq = self.api_runs_last_used.get(rid).copied().unwrap_or(0);
                    Some((seq, rid.clone()))
                }
            })
            .collect();
        if completed.len() <= max_completed {
            return;
        }
        completed.sort();
        let excess = completed.len() - max_completed;
        for (_, rid) in completed.into_iter().take(excess) {
            self.api_runs.remove(&rid);
            self.api_runs_last_used.remove(&rid);
        }
    }

    fn prune_completed_flow_runs(&mut self, max_completed: usize) {
        let mut completed: Vec<(u64, String, Option<FlowRunSnapshot>)> = self
            .flow_runs
            .iter()
            .filter_map(|(rid, (shared, _))| {
                let snap = shared.lock().ok()?.clone();
                if snap.status == "running" {
                    None
                } else {
                    let seq = self.flow_runs_last_used.get(rid).copied().unwrap_or(0);
                    Some((seq, rid.clone(), Some(snap)))
                }
            })
            .collect();
        if completed.len() <= max_completed {
            return;
        }
        completed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let excess = completed.len() - max_completed;
        for (_, rid, snap_opt) in completed.into_iter().take(excess) {
            if let Some(snap) = snap_opt {
                let needs_update = self
                    .latest_flow_runs
                    .get(&snap.flow_id)
                    .map(|cur| cur.run_id == rid && cur.status == "running")
                    .unwrap_or(false);
                if needs_update {
                    self.latest_flow_runs.insert(snap.flow_id.clone(), snap);
                }
            }
            self.flow_runs.remove(&rid);
            self.flow_runs_last_used.remove(&rid);
        }
    }

    fn next_host_id(&mut self) -> String {
        self.host_seq += 1;
        format!("eng-{}", self.host_seq)
    }

    fn save_workspace(&mut self) -> Result<()> {
        let path = self.data_dir.join("workspace.json");
        let bytes = serde_json::to_vec_pretty(&self.workspace)?;
        write_file_atomic_0600(&path, &bytes)?;
        self.workspace_mtime = workspace_file_mtime(&self.data_dir);
        Ok(())
    }

    fn apply_subflow_events(&mut self) -> bool {
        let mut drained = Vec::new();
        if let Ok(mut q) = self.subflow_events.lock() {
            while let Some(evt) = q.pop_front() {
                drained.push(evt);
            }
        }
        let mut changed = false;
        for evt in drained {
            match evt {
                flow_runner::SubFlowSyncEvent::Started {
                    flow_id,
                    run_id,
                    shared,
                    cancel_tx,
                } => {
                    let snap = shared.lock().ok().map(|g| g.clone());
                    let tx = cancel_tx.unwrap_or_else(|| watch::channel(false).0);
                    self.flow_runs.insert(run_id.clone(), (shared, tx));
                    self.touch_flow_run(&run_id);
                    self.prune_completed_flow_runs(MAX_COMPLETED_RUNS);
                    if let Some(s) = snap {
                        self.latest_flow_runs.insert(flow_id, s);
                    }
                    changed = true;
                }
                flow_runner::SubFlowSyncEvent::Finished { flow_id, snapshot } => {
                    let should_replace = self
                        .latest_flow_runs
                        .get(&flow_id)
                        .map(|cur| cur.run_id == snapshot.run_id || cur.status != "running")
                        .unwrap_or(true);
                    if should_replace {
                        self.latest_flow_runs.insert(flow_id, snapshot);
                    }
                    changed = true;
                }
            }
        }
        changed
    }

    fn sync_latest_flow_runs(&mut self) -> bool {
        let sub_changed = self.apply_subflow_events();
        let snapshot_keys: Vec<(String, String, String, Option<String>)> = self
            .latest_flow_runs
            .iter()
            .map(|(fid, snap)| {
                (
                    fid.clone(),
                    snap.run_id.clone(),
                    snap.status.clone(),
                    snap.finished_at.clone(),
                )
            })
            .collect();
        let mut changed = false;
        for (fid, run_id, prev_status, prev_finished) in snapshot_keys {
            let live_opt = self
                .flow_runs
                .get(&run_id)
                .and_then(|(shared, _)| {
                    shared.lock().ok().and_then(|guard| {
                        if guard.status != prev_status || guard.finished_at != prev_finished {
                            Some(guard.clone())
                        } else {
                            None
                        }
                    })
                });
            if let Some(live) = live_opt {
                self.latest_flow_runs.insert(fid, live);
                changed = true;
            }
        }
        sub_changed || changed
    }

    fn redacted_latest_runs(&self) -> HashMap<String, FlowRunSnapshot> {
        self.latest_flow_runs
            .iter()
            .map(|(fid, snap)| {
                let c = self
                    .flow_runs
                    .get(&snap.run_id)
                    .and_then(|(shared, _)| shared.lock().ok().map(|g| g.clone()))
                    .unwrap_or_else(|| snap.clone())
                    .redacted_clone();
                (fid.clone(), c)
            })
            .collect()
    }

    fn apply_schedule_completions(&mut self) -> (bool, bool) {
        let mut completions = Vec::new();
        if let Ok(mut q) = self.schedule_completions.lock() {
            while let Some(c) = q.pop_front() {
                completions.push(c);
            }
        }
        let mut workspace_updated = false;
        let mut runs_updated = false;
        for c in completions {
            let should_replace = self
                .latest_flow_runs
                .get(&c.flow_id)
                .map(|cur| cur.run_id == c.run_id || cur.status != "running")
                .unwrap_or(true);
            if should_replace {
                self.latest_flow_runs.insert(c.flow_id.clone(), c.snapshot);
                runs_updated = true;
            }
            if let Some(proj) = self.workspace.projects.iter_mut().find(|p| p.id == c.project_id) {
                if let Some(sched) = proj.schedules.iter_mut().find(|s| s.id == c.schedule_id) {
                    sched.last_run_at = Some(c.finished_at);
                    sched.last_status = Some(c.status);
                    sched.last_run_id = Some(c.run_id);
                    sched.last_error = c.error;
                    workspace_updated = true;
                }
            }
        }
        (workspace_updated, runs_updated)
    }

    fn resolve_flow_run_snapshot(
        &mut self,
        run_id: Option<&str>,
        flow_id: Option<&str>,
    ) -> Option<FlowRunSnapshot> {
        self.apply_subflow_events();
        if let Some(rid) = run_id {
            if let Some((shared, _)) = self.flow_runs.get(rid) {
                let snap = shared.lock().unwrap().clone();
                self.touch_flow_run(rid);
                if snap.status != "running" {
                    self.latest_flow_runs.insert(snap.flow_id.clone(), snap.clone());
                }
                return Some(snap);
            }
            let target_fid = flow_id.map(str::to_string).or_else(|| {
                self.latest_flow_runs
                    .iter()
                    .find(|(_, s)| s.run_id == rid)
                    .map(|(k, _)| k.clone())
            });
            if let Some(fid) = target_fid {
                if let Some(disk_snap) = load_latest_runs(&self.data_dir).remove(&fid) {
                    if disk_snap.status != "running" && disk_snap.run_id == rid {
                        self.latest_flow_runs.insert(fid, disk_snap.clone());
                        return Some(disk_snap);
                    }
                }
                if let Some(existing) = self.latest_flow_runs.get_mut(&fid) {
                    if existing.status == "running" && existing.run_id == rid {
                        existing.status = "cancelled".to_string();
                        existing.finished_at = Some(Utc::now().to_rfc3339());
                        if existing.error.is_none() {
                            existing.error = Some("运行实例已不存在，已自动终止".to_string());
                        }
                    }
                    return Some(existing.clone());
                }
            }
            return None;
        }
        if let Some(fid) = flow_id {
            self.sync_latest_flow_runs();
            let orphan_run_id = self.latest_flow_runs.get(fid).and_then(|s| {
                if s.status == "running" && !self.flow_runs.contains_key(&s.run_id) {
                    Some(s.run_id.clone())
                } else {
                    None
                }
            });
            if let Some(rid) = orphan_run_id {
                return self.resolve_flow_run_snapshot(Some(&rid), Some(fid));
            }
            let snap = self.latest_flow_runs.get(fid)?;
            let live = self
                .flow_runs
                .get(&snap.run_id)
                .and_then(|(shared, _)| shared.lock().ok().map(|g| g.clone()));
            return Some(live.unwrap_or_else(|| snap.clone()));
        }
        None
    }
}

fn load_workspace(data_dir: &Path) -> WorkspaceState {
    let path = data_dir.join("workspace.json");
    let mut ws = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<WorkspaceState>(&b).ok())
        .unwrap_or_else(WorkspaceState::seed_default);
    ws.normalize_and_migrate();
    ws
}

fn load_latest_runs(data_dir: &Path) -> HashMap<String, FlowRunSnapshot> {
    let mut map = HashMap::new();
    let runs_dir = data_dir.join("runs");
    if let Ok(entries) = std::fs::read_dir(runs_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(snap) = serde_json::from_slice::<FlowRunSnapshot>(&bytes) {
                    map.insert(snap.flow_id.clone(), snap);
                }
            }
        }
    }
    map
}

fn persist_flow_snapshot(data_dir: &Path, snap: &FlowRunSnapshot) {
    let runs_dir = data_dir.join("runs");
    let _ = std::fs::create_dir_all(&runs_dir);
    let safe_id: String = snap
        .flow_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' })
        .collect();
    let clean = snap.redacted_clone();
    if let Ok(bytes) = serde_json::to_vec_pretty(&clean) {
        let _ = std::fs::write(runs_dir.join(format!("{}_latest.json", safe_id)), bytes);
    }
    if snap.status != "running" && snap.mode != "single" {
        let _ = report::archive_flow_run(data_dir, &clean, 30);
    }
}

fn send_json(stdout: &mut impl Write, val: &Value) {
    if let Ok(line) = serde_json::to_string(val) {
        let _ = stdout.write_all(line.as_bytes());
        let _ = stdout.write_all(b"\n");
        let _ = stdout.flush();
    }
}

fn call_host<R: BufRead>(
    state: &mut EngineState,
    lines: &mut std::io::Lines<R>,
    stdout: &mut impl Write,
    method: &str,
    params: Value,
) -> Result<Value> {
    let id = state.next_host_id();
    send_json(
        stdout,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }),
    );
    while let Some(Ok(line)) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if msg.get("id").and_then(Value::as_str) == Some(id.as_str()) {
            if let Some(err) = msg.get("error") {
                return Err(anyhow!(
                    "{}",
                    err.get("message").and_then(Value::as_str).unwrap_or("宿主回调失败")
                ));
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
    }
    Err(anyhow!("宿主连接已关闭"))
}

fn build_env_map(project: &TestProject) -> HashMap<String, String> {
    let mut env = HashMap::new();
    let active = project
        .active_environment_id
        .as_deref()
        .and_then(|id| project.environments.iter().find(|e| e.id == id))
        .or_else(|| project.environments.first());
    if let Some(e) = active {
        for kv in &e.variables {
            if kv.enabled && !kv.key.trim().is_empty() {
                env.insert(kv.key.trim().to_string(), kv.value.clone());
            }
        }
    }
    env
}

fn build_inputs_map(flow: &FunctionalFlow) -> HashMap<String, Value> {
    let mut inputs = HashMap::new();
    for kv in &flow.inputs {
        if kv.enabled && !kv.key.trim().is_empty() {
            inputs.insert(kv.key.trim().to_string(), Value::String(kv.value.clone()));
        }
    }
    inputs
}

fn fetch_secrets<R: BufRead>(
    state: &mut EngineState,
    lines: &mut std::io::Lines<R>,
    stdout: &mut impl Write,
    extra: Option<&Value>,
) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let keys = collect_referenced_secret_keys(&state.workspace, extra);
    for key in keys {
        if let Ok(res) = call_host(state, lines, stdout, "host.secrets.get", json!({ "key": key })) {
            if let Some(val) = res.get("value").and_then(Value::as_str) {
                if !val.is_empty() {
                    map.insert(key, val.to_string());
                }
            }
        }
    }
    map
}

fn resolve_tunnels<R: BufRead>(
    server_ids: HashSet<String>,
    state: &mut EngineState,
    lines: &mut std::io::Lines<R>,
    stdout: &mut impl Write,
) -> Result<HashMap<String, u16>> {
    let mut ports = HashMap::new();
    for sid in server_ids {
        let trimmed = sid.trim();
        if trimmed.is_empty() {
            continue;
        }
        let res = call_host(state, lines, stdout, "host.tunnel.socks5", json!({ "serverId": trimmed }))?;
        let port = res
            .get("port")
            .and_then(Value::as_u64)
            .ok_or_else(|| anyhow!("宿主未返回有效的 SOCKS5 端口"))? as u16;
        ports.insert(trimmed.to_string(), port);
    }
    Ok(ports)
}

fn main() {
    if let Some(code) = cli::maybe_run_cli() {
        std::process::exit(code);
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let initial_dir = std::env::var("ORBIT_PLUGIN_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("orbit-testing-data"));
    let mut state = EngineState::new(initial_dir);

    let stdin = std::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = std::io::stdout();

    while let Some(Ok(line)) = lines.next() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        if method == "shutdown" {
            break;
        }

        let res = handle_rpc(&rt, &mut state, &mut lines, &mut stdout, method, params);
        if let Some(id_val) = id {
            let reply = match res {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id_val, "result": result }),
                Err(err) => json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "error": { "code": -32000, "message": err.to_string() }
                }),
            };
            send_json(&mut stdout, &reply);
        }
    }
}

fn handle_rpc<R: BufRead>(
    rt: &tokio::runtime::Runtime,
    state: &mut EngineState,
    lines: &mut std::io::Lines<R>,
    stdout: &mut impl Write,
    method: &str,
    params: Value,
) -> Result<Value> {
    if method != "initialize" {
        state.host_broker.clone().drain_all(state, lines, stdout);
    }
    match method {
        "initialize" => {
            if let Some(dd) = params.get("dataDir").and_then(Value::as_str) {
                if !dd.trim().is_empty() {
                    state.data_dir = PathBuf::from(dd);
                    let _ = std::fs::create_dir_all(state.data_dir.join("runs"));
                    state.workspace = load_workspace(&state.data_dir);
                    if !state.data_dir.join("workspace.json").exists() {
                        let _ = state.save_workspace();
                    } else {
                        state.workspace_mtime = workspace_file_mtime(&state.data_dir);
                    }
                    state.latest_flow_runs = load_latest_runs(&state.data_dir);
                    state.needs_client_push = true;
                }
            }
            Ok(json!({ "ok": true, "engine": "orbit-testing-engine", "version": env!("CARGO_PKG_VERSION") }))
        }
        "workspace.get" => {
            let disk_mtime = workspace_file_mtime(&state.data_dir);
            if disk_mtime.is_some() && disk_mtime != state.workspace_mtime {
                state.workspace = load_workspace(&state.data_dir);
                state.workspace_mtime = disk_mtime;
                state.latest_flow_runs = load_latest_runs(&state.data_dir);
            }
            state.needs_client_push = false;
            let servers = call_host(state, lines, stdout, "host.servers.list", json!({}))
                .ok()
                .and_then(|v| v.get("servers").cloned())
                .unwrap_or_else(|| json!([]));
            state.sync_latest_flow_runs();
            let latest_redacted = state.redacted_latest_runs();
            Ok(json!({
                "workspace": state.workspace.masked_for_client(),
                "servers": servers,
                "latestRuns": latest_redacted,
            }))
        }
        "workspace.save" => {
            let mut ws: WorkspaceState = serde_json::from_value(
                params.get("workspace").cloned().ok_or_else(|| anyhow!("缺少 workspace"))?,
            )?;
            ws.normalize_and_migrate();
            ws.restore_masked_secrets_from(&state.workspace);
            state.workspace = ws;
            state.save_workspace()?;
            state.needs_client_push = false;
            Ok(json!({ "ok": true }))
        }
        "js.preview" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let code = params.get("code").and_then(Value::as_str).unwrap_or("");
            let project = state
                .workspace
                .project_by_id(project_id)
                .ok_or_else(|| anyhow!("未找到项目"))?;
            let env_map = build_env_map(project);
            let mut nodes_map: HashMap<String, StepOutput> = HashMap::new();
            if let Some(fid) = project.active_flow_id.as_deref() {
                if let Some(snap) = state.latest_flow_runs.get(fid) {
                    for (k, v) in &snap.context.steps {
                        nodes_map.insert(k.clone(), v.clone());
                    }
                    for (k, v) in &snap.context.nodes {
                        nodes_map.insert(k.clone(), v.clone());
                    }
                }
            }
            if let Some(mock_nodes) = params.get("mockNodes").and_then(Value::as_object) {
                for (k, v) in mock_nodes {
                    nodes_map.insert(
                        k.clone(),
                        StepOutput {
                            status: 200,
                            body: v.clone(),
                            body_text: serde_json::to_string(v).unwrap_or_default(),
                            ..Default::default()
                        },
                    );
                }
            }
            let outcome = js_engine::eval_js_script(code, &env_map, &nodes_map)?;
            Ok(json!({
                "value": outcome.value,
                "logs": outcome.logs,
                "durationMs": outcome.duration_ms,
            }))
        }
        "servers.refresh" => {
            let res = call_host(state, lines, stdout, "host.servers.list", json!({}))?;
            Ok(res)
        }
        "secrets.set" => {
            let key = params.get("key").and_then(Value::as_str).ok_or_else(|| anyhow!("缺少 key"))?;
            let value = params.get("value").and_then(Value::as_str).unwrap_or("");
            call_host(state, lines, stdout, "host.secrets.set", json!({ "key": key, "value": value }))?;
            Ok(json!({ "ok": true }))
        }
        "api.parseCurl" => {
            let raw = params.get("curl").and_then(Value::as_str).unwrap_or("");
            let spec = curl::parse_curl(raw)?;
            Ok(serde_json::to_value(spec)?)
        }
        "api.previewCurl" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let project = state
                .workspace
                .project_by_id(project_id)
                .cloned()
                .ok_or_else(|| anyhow!("未找到所属项目"))?;
            let mut spec: ApiRequestSpec = serde_json::from_value(
                params.get("request").cloned().ok_or_else(|| anyhow!("缺少 request"))?,
            )?;
            if spec.auth.password == models::WORKSPACE_SECRET_MASK {
                let prev_pw = project
                    .requests
                    .iter()
                    .find(|r| r.id == spec.id)
                    .map(|r| r.auth.password.as_str())
                    .or_else(|| {
                        let fid = params.get("flowId").and_then(Value::as_str)?;
                        let nid = params.get("nodeId").and_then(Value::as_str)?;
                        project
                            .flows
                            .iter()
                            .find(|f| f.id == fid)?
                            .nodes
                            .iter()
                            .find(|n| n.id == nid)?
                            .request
                            .as_ref()
                            .map(|r| r.auth.password.as_str())
                    });
                if let Some(orig) = prev_pw {
                    spec.auth.password = orig.to_string();
                } else {
                    spec.auth.password.clear();
                }
            }
            let mut ctx = FlowContext {
                env: build_env_map(&project),
                inputs: HashMap::new(),
                secrets: fetch_secrets(state, lines, stdout, params.get("request")),
                nodes: HashMap::new(),
                js: HashMap::new(),
                steps: HashMap::new(),
            };
            let mut allowed_upstream: Option<HashSet<String>> = None;
            let mut default_egress: Option<String> = None;
            if let Some(fid) = params.get("flowId").and_then(Value::as_str) {
                if let Some(flow) = project.flows.iter().find(|f| f.id == fid) {
                    default_egress = flow.default_egress_server_id.clone();
                    ctx.inputs = build_inputs_map(flow);
                    if let Some(nid) = params.get("nodeId").and_then(Value::as_str) {
                        allowed_upstream = Some(flow_runner::compute_allowed_upstream_keys(flow, nid));
                    }
                }
                if let Some(prev) = state.latest_flow_runs.get(fid) {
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
            let global_scripts = state.workspace.global_scripts.clone();
            let (effective_spec, pre_scripts, _) =
                http_exec::resolve_inherited_request(&spec, None, &project);
            let jar = state
                .api_cookie_jars
                .get(&project.id)
                .cloned();
            let catalog = http_exec::ScriptCatalog {
                project_scripts: &project.scripts,
                global_scripts: &global_scripts,
                singleflight: None,
            };
            if let (Some(fid), Some(nid)) = (
                params.get("flowId").and_then(Value::as_str),
                params.get("nodeId").and_then(Value::as_str),
            ) {
                if let Some(node) = project
                    .flows
                    .iter()
                    .find(|f| f.id == fid)
                    .and_then(|f| f.nodes.iter().find(|n| n.id == nid))
                {
                    if node.for_each.enabled && !node.for_each.items_expr.trim().is_empty() {
                        let mut fe_ctx = ctx.clone();
                        if let Some(allowed) = &allowed_upstream {
                            fe_ctx.nodes.retain(|k, _| allowed.contains(k));
                            fe_ctx.steps.retain(|k, _| allowed.contains(k));
                        }
                        if let Ok((items, eval_js)) = rt.block_on(
                            flow_runner::resolve_foreach_items(
                                &node.for_each.items_expr,
                                &mut fe_ctx,
                                catalog,
                            ),
                        ) {
                            for (jk, jv) in eval_js {
                                ctx.js.insert(jk, jv);
                            }
                            if let Some(first) = items.first() {
                                let item_var = {
                                    let t = node.for_each.item_var.trim();
                                    if t.is_empty() { "item" } else { t }
                                };
                                ctx.inputs.insert(item_var.to_string(), first.clone());
                                ctx.inputs.insert("item".to_string(), first.clone());
                                ctx.inputs.insert("itemIndex".to_string(), json!(0));
                                if item_var != "item" {
                                    ctx.inputs.insert(format!("{}Index", item_var), json!(0));
                                }
                                ctx.env.insert("itemIndex".to_string(), "0".to_string());
                            }
                        }
                    }
                }
            }
            let (resolved, _) = rt.block_on(http_exec::prepare_resolved_request_with_hooks(
                &effective_spec,
                &ctx,
                default_egress.as_deref(),
                catalog,
                allowed_upstream.as_ref(),
                &pre_scripts,
                jar.as_ref(),
            ))?;
            Ok(serde_json::to_value(resolved.sent_request)?)
        }
        "api.clearCookies" => {
            let project_id = params
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if let Some(jar) = state.api_cookie_jars.get(project_id) {
                jar.clear();
            }
            Ok(json!({ "ok": true }))
        }
        "api.start" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let project = state
                .workspace
                .project_by_id(project_id)
                .cloned()
                .ok_or_else(|| anyhow!("未找到所属项目"))?;
            let global_scripts = state.workspace.global_scripts.clone();
            let mut raw_spec: ApiRequestSpec = serde_json::from_value(
                params.get("request").cloned().ok_or_else(|| anyhow!("缺少 request"))?,
            )?;
            if raw_spec.auth.password == models::WORKSPACE_SECRET_MASK {
                let prev_pw = project
                    .requests
                    .iter()
                    .find(|r| r.id == raw_spec.id)
                    .map(|r| r.auth.password.as_str())
                    .or_else(|| {
                        let fid = params.get("flowId").and_then(Value::as_str)?;
                        let nid = params.get("nodeId").and_then(Value::as_str)?;
                        project
                            .flows
                            .iter()
                            .find(|f| f.id == fid)?
                            .nodes
                            .iter()
                            .find(|n| n.id == nid)?
                            .request
                            .as_ref()
                            .map(|r| r.auth.password.as_str())
                    });
                if let Some(orig) = prev_pw {
                    raw_spec.auth.password = orig.to_string();
                } else {
                    raw_spec.auth.password.clear();
                }
            }
            let (spec, pre_scripts, post_scripts) =
                http_exec::resolve_inherited_request(&raw_spec, None, &project);
            let allowed_upload_dirs = build_allowed_upload_dirs(&state.data_dir, &state.workspace);
            let jar = state
                .api_cookie_jars
                .entry(project.id.clone())
                .or_default()
                .clone();
            let mut needed = HashSet::new();
            if let Some(sid) = &spec.settings.egress_server_id {
                if !sid.trim().is_empty() {
                    needed.insert(sid.trim().to_string());
                }
            }
            let tunnel_ports = resolve_tunnels(needed, state, lines, stdout)?;
            let ctx = FlowContext {
                env: build_env_map(&project),
                inputs: HashMap::new(),
                secrets: fetch_secrets(state, lines, stdout, params.get("request")),
                nodes: HashMap::new(),
                js: HashMap::new(),
                steps: HashMap::new(),
            };
            let run_id = format!("arun-{}", Uuid::new_v4());
            let snap = ApiRunSnapshot {
                run_id: run_id.clone(),
                status: "running".to_string(),
                started_at: Utc::now().to_rfc3339(),
                finished_at: None,
                error: None,
                output: None,
                sent_request: None,
            };
            let shared = Arc::new(Mutex::new(snap.clone()));
            let (cancel_tx, mut cancel_rx) = watch::channel(false);
            state.api_runs.insert(run_id.clone(), (shared.clone(), cancel_tx));
            state.touch_api_run(&run_id);
            state.prune_completed_api_runs(MAX_COMPLETED_RUNS);

            rt.spawn(async move {
                let catalog = http_exec::ScriptCatalog {
                    project_scripts: &project.scripts,
                    global_scripts: &global_scripts,
                    singleflight: None,
                };
                let res = tokio::select! {
                    r = http_exec::execute_request_with_hooks(&spec, &ctx, &tunnel_ports, None, catalog, None, &pre_scripts, &post_scripts, Some(&jar), &allowed_upload_dirs) => r,
                    _ = cancel_rx.changed() => Err(http_exec::HttpExecFailure::plain(anyhow!("请求已取消"))),
                };
                let mut s = shared.lock().unwrap();
                match res {
                    Ok((out, _)) => {
                        s.status = "completed".to_string();
                        s.sent_request = out.sent_request.clone();
                        s.output = Some(out);
                    }
                    Err(err) => {
                        s.status = if *cancel_rx.borrow() { "cancelled" } else { "failed" }.to_string();
                        s.sent_request = err.sent_request;
                        s.error = Some(curl::redact_urls_in_text(&err.error.to_string(), &ctx.secrets));
                    }
                }
                s.finished_at = Some(Utc::now().to_rfc3339());
            });
            Ok(json!({ "runId": run_id, "snapshot": snap }))
        }
        "api.getRun" => {
            let run_id = params.get("runId").and_then(Value::as_str).ok_or_else(|| anyhow!("缺少 runId"))?;
            let (shared, _) = state
                .api_runs
                .get(run_id)
                .ok_or_else(|| anyhow!("未找到请求运行记录: {}", run_id))?;
            let snap = shared.lock().unwrap().clone();
            state.touch_api_run(run_id);
            state.prune_completed_api_runs(MAX_COMPLETED_RUNS);
            Ok(serde_json::to_value(snap)?)
        }
        "api.cancel" => {
            let run_id = params.get("runId").and_then(Value::as_str).ok_or_else(|| anyhow!("缺少 runId"))?;
            if let Some((_, tx)) = state.api_runs.get(run_id) {
                let _ = tx.send(true);
            }
            Ok(json!({ "ok": true }))
        }
        "flow.start" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let project = state
                .workspace
                .project_by_id(project_id)
                .cloned()
                .ok_or_else(|| anyhow!("未找到所属项目"))?;
            let global_scripts = state.workspace.global_scripts.clone();
            let mut flow: FunctionalFlow = if let Some(ov) = params.get("flowOverride") {
                serde_json::from_value(ov.clone())?
            } else {
                let fid = params.get("flowId").and_then(Value::as_str).ok_or_else(|| anyhow!("缺少 flowId"))?;
                project
                    .flows
                    .iter()
                    .find(|f| f.id == fid)
                    .cloned()
                    .ok_or_else(|| anyhow!("当前项目下未找到功能编排: {}", fid))?
            };
            if params.get("flowOverride").is_some() {
                if let Some(prev_flow) = project.flows.iter().find(|f| f.id == flow.id) {
                    for node in &mut flow.nodes {
                        if let Some(prev_node) = prev_flow.nodes.iter().find(|n| n.id == node.id) {
                            if let Some(req) = &mut node.request {
                                if req.auth.password == models::WORKSPACE_SECRET_MASK {
                                    req.auth.password = prev_node
                                        .request
                                        .as_ref()
                                        .map(|r| r.auth.password.clone())
                                        .unwrap_or_default();
                                }
                            }
                            if let Some(notify) = &mut node.notify {
                                if notify.inline_secret == models::WORKSPACE_SECRET_MASK {
                                    notify.inline_secret = prev_node
                                        .notify
                                        .as_ref()
                                        .map(|n| n.inline_secret.clone())
                                        .unwrap_or_default();
                                }
                            }
                        }
                    }
                }
            }
            let saved_requests = project.requests.clone();
            flow_runner::validate_flow_with_project(&flow, &project)?;
            let mode = params.get("mode").and_then(Value::as_str).unwrap_or("full").to_string();
            let start_node_id = params
                .get("startNodeId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let dataset_rows = if mode == "dataset" {
                report::parse_dataset_rows(&flow.dataset_format, &flow.dataset_text)?
            } else {
                vec![]
            };

            let webhook_channels = state.workspace.webhook_channels.clone();
            let needed =
                flow_runner::collect_needed_egress_server_ids(&flow, &project, &webhook_channels);
            let tunnel_ports = resolve_tunnels(needed, state, lines, stdout)?;
            let selected_env = params
                .get("environmentId")
                .and_then(Value::as_str)
                .and_then(|eid| project.environments.iter().find(|e| e.id == eid))
                .or_else(|| {
                    project
                        .active_environment_id
                        .as_deref()
                        .and_then(|id| project.environments.iter().find(|e| e.id == id))
                })
                .or_else(|| project.environments.first());
            let active_env_name = selected_env
                .map(|e| e.name.clone())
                .unwrap_or_else(|| "未配置".to_string());
            let mut env_map = HashMap::new();
            if let Some(env) = selected_env {
                for kv in &env.variables {
                    if kv.enabled && !kv.key.trim().is_empty() {
                        env_map.insert(kv.key.trim().to_string(), kv.value.clone());
                    }
                }
            }
            let (cancel_tx, cancel_rx) = watch::channel(false);
            let data_dir_sub = state.data_dir.clone();
            let sub_observer = flow_runner::SubFlowObserver {
                events: state.subflow_events.clone(),
                persist: Arc::new(move |snap: &FlowRunSnapshot| {
                    persist_flow_snapshot(&data_dir_sub, snap);
                }),
                cancel_tx: Some(cancel_tx.clone()),
            };
            let flow_meta = flow_runner::FlowMeta {
                project_id: project.id.clone(),
                project_name: project.name.clone(),
                env_name: active_env_name,
                trigger: if mode == "dataset" { "dataset" } else { "manual" }.to_string(),
                project_defaults: Some(project.clone()),
                all_flows: project.flows.clone(),
                dataset_rows,
                host_invoker: Some(state.host_broker.invoker()),
                sub_flow_depth: 0,
                js_singleflight: http_exec::JsSingleflight::default(),
                sub_flow_observer: Some(sub_observer),
                allowed_upload_dirs: build_allowed_upload_dirs(&state.data_dir, &state.workspace),
            };

            let base_ctx = FlowContext {
                env: env_map,
                inputs: build_inputs_map(&flow),
                secrets: fetch_secrets(state, lines, stdout, params.get("flowOverride")),
                nodes: HashMap::new(),
                js: HashMap::new(),
                steps: HashMap::new(),
            };
            state.sync_latest_flow_runs();
            let prev = state.latest_flow_runs.get(&flow.id);
            let run_id = format!("frun-{}", Uuid::new_v4());
            let (snapshot, scope_ids) = flow_runner::prepare_initial_snapshot(
                run_id.clone(),
                &flow,
                &mode,
                start_node_id.as_deref(),
                base_ctx,
                prev,
            )?;

            let shared = Arc::new(Mutex::new(snapshot.clone()));
            state.flow_runs.insert(run_id.clone(), (shared.clone(), cancel_tx));
            state.touch_flow_run(&run_id);
            state.prune_completed_flow_runs(MAX_COMPLETED_RUNS);
            state.latest_flow_runs.insert(flow.id.clone(), snapshot.clone());

            let data_dir = state.data_dir.clone();
            rt.spawn(async move {
                flow_runner::run_flow_task(
                    flow,
                    flow_meta,
                    saved_requests,
                    project.scripts,
                    global_scripts,
                    webhook_channels,
                    tunnel_ports,
                    mode,
                    start_node_id,
                    scope_ids,
                    shared,
                    cancel_rx,
                    move |final_snap| persist_flow_snapshot(&data_dir, final_snap),
                )
                .await;
            });

            let redacted = snapshot.redacted_clone();
            Ok(json!({ "runId": run_id, "snapshot": redacted }))
        }
        "flow.getRun" => {
            std::thread::sleep(std::time::Duration::from_millis(12));
            state.host_broker.clone().drain_all(state, lines, stdout);
            let run_id = params.get("runId").and_then(Value::as_str);
            let flow_id = params.get("flowId").and_then(Value::as_str);
            if run_id.is_some() {
                let snap = state
                    .resolve_flow_run_snapshot(run_id, flow_id)
                    .ok_or_else(|| anyhow!("未找到运行实例: {}", run_id.unwrap()))?
                    .redacted_clone();
                return Ok(serde_json::to_value(snap)?);
            }
            if flow_id.is_some() {
                if let Some(snap) = state.resolve_flow_run_snapshot(None, flow_id) {
                    return Ok(serde_json::to_value(snap.redacted_clone())?);
                }
            }
            Ok(Value::Null)
        }
        "flow.latestRuns" => {
            state.sync_latest_flow_runs();
            let latest_redacted = state.redacted_latest_runs();
            Ok(json!({ "latestRuns": latest_redacted }))
        }
        "flow.cancel" => {
            let run_id = params.get("runId").and_then(Value::as_str).ok_or_else(|| anyhow!("缺少 runId"))?;
            let flow_id = params.get("flowId").and_then(Value::as_str);
            state.host_broker.clone().drain_all(state, lines, stdout);
            state.apply_subflow_events();
            if let Some((_, tx)) = state.flow_runs.get(run_id) {
                let _ = tx.send(true);
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            let snapshot = state
                .resolve_flow_run_snapshot(Some(run_id), flow_id)
                .map(|s| s.redacted_clone());
            Ok(json!({ "ok": true, "snapshot": snapshot }))
        }
        "api.importSpec" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let mode = params
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("incremental")
                .to_string();
            let update_base_url = params
                .get("updateBaseUrl")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let save_source_url = params
                .get("saveSourceUrl")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let raw_content = params
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let raw_url = params
                .get("url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            let egress_server_id = params
                .get("egressServerId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let spec_text = if !raw_content.is_empty() {
                raw_content
            } else if !raw_url.is_empty() {
                let mut needed = HashSet::new();
                if let Some(sid) = &egress_server_id {
                    needed.insert(sid.clone());
                }
                let tunnel_ports = resolve_tunnels(needed, state, lines, stdout)?;
                let socks_port = match egress_server_id.as_deref() {
                    Some(sid) => Some(
                        *tunnel_ports
                            .get(sid)
                            .ok_or_else(|| anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid))?,
                    ),
                    None => None,
                };
                let client = http_exec::build_client(false, true, 30_000, socks_port)?;
                let fetch_url = raw_url.clone();
                rt.block_on(async move {
                    let resp = client
                        .get(&fetch_url)
                        .send()
                        .await
                        .map_err(|e| anyhow!("拉取接口规范 URL 失败: {}", e.without_url()))?;
                    if !resp.status().is_success() {
                        return Err(anyhow!("拉取接口规范返回 HTTP {}", resp.status().as_u16()));
                    }
                    resp.text()
                        .await
                        .map_err(|e| anyhow!("读取接口规范响应体失败: {}", e.without_url()))
                })?
            } else {
                return Err(anyhow!("请提供 OpenAPI / Swagger 文件内容或在线 URL"));
            };
            let imported = openapi_import::parse_imported_collection(&spec_text)?;
            let summary = {
                let proj = state
                    .workspace
                    .project_by_id_mut(project_id)
                    .ok_or_else(|| anyhow!("未找到所属项目"))?;
                let sum = openapi_import::merge_imported_spec(proj, imported, &mode, update_base_url);
                if save_source_url && !raw_url.is_empty() {
                    proj.openapi_source = Some(OpenApiSyncSource {
                        url: raw_url,
                        egress_server_id,
                        merge_mode: mode,
                        last_synced_at: Some(Utc::now().to_rfc3339()),
                    });
                }
                sum
            };
            state.save_workspace()?;
            Ok(json!({ "workspace": state.workspace.masked_for_client(), "summary": summary }))
        }
        "flow.listHistory" => {
            let flow_id = params
                .get("flowId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 flowId"))?;
            let flow = state
                .workspace
                .projects
                .iter()
                .flat_map(|p| p.flows.iter())
                .find(|f| f.id == flow_id)
                .ok_or_else(|| anyhow!("未找到编排: {}", flow_id))?;
            let history = report::list_flow_history(&state.data_dir, flow);
            Ok(json!({ "history": history }))
        }
        "flow.getHistoryRun" => {
            let flow_id = params
                .get("flowId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 flowId"))?;
            let run_id = params
                .get("runId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 runId"))?;
            let snap = if let Some((shared, _)) = state.flow_runs.get(run_id) {
                let s = shared.lock().unwrap().clone();
                state.touch_flow_run(run_id);
                s
            } else if let Some(latest) = state
                .latest_flow_runs
                .get(flow_id)
                .filter(|s| s.run_id == run_id)
            {
                latest.clone()
            } else {
                report::load_flow_history_run(&state.data_dir, flow_id, run_id)?
            };
            let clean = snap.redacted_clone();
            Ok(json!({ "snapshot": clean }))
        }
        "flow.deleteHistoryRun" => {
            let flow_id = params
                .get("flowId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 flowId"))?;
            let run_id = params
                .get("runId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 runId"))?;
            let deleted = report::delete_flow_history_run(&state.data_dir, flow_id, run_id)?;
            Ok(json!({ "ok": true, "deleted": deleted }))
        }
        "flow.exportReport" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let flow_id = params
                .get("flowId")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("缺少 flowId"))?;
            let run_id = params.get("runId").and_then(Value::as_str);
            let format = params
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("html");
            let dry_run = params
                .get("dryRun")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let (proj_name, flow) = {
                let proj = state
                    .workspace
                    .project_by_id(project_id)
                    .or_else(|| {
                        state
                            .workspace
                            .projects
                            .iter()
                            .find(|p| p.flows.iter().any(|f| f.id == flow_id))
                    })
                    .ok_or_else(|| anyhow!("未找到所属项目"))?;
                let flow = proj
                    .flows
                    .iter()
                    .find(|f| f.id == flow_id)
                    .cloned()
                    .ok_or_else(|| anyhow!("未找到编排: {}", flow_id))?;
                (proj.name.clone(), flow)
            };
            let snap = if let Some(rid) = run_id.filter(|s| !s.trim().is_empty()) {
                if let Some((shared, _)) = state.flow_runs.get(rid) {
                    let s = shared.lock().unwrap().clone();
                    state.touch_flow_run(rid);
                    s
                } else if let Some(latest) = state
                    .latest_flow_runs
                    .get(flow_id)
                    .filter(|s| s.run_id == rid)
                {
                    latest.clone()
                } else {
                    report::load_flow_history_run(&state.data_dir, flow_id, rid)?
                }
            } else {
                state
                    .latest_flow_runs
                    .get(flow_id)
                    .cloned()
                    .ok_or_else(|| anyhow!("该编排尚无运行记录，无法导出报告"))?
            };
            if dry_run {
                let content = match format.to_ascii_lowercase().as_str() {
                    "html" => report::build_html_report(&proj_name, &flow, &snap),
                    "junit" | "xml" => report::build_junit_xml(&proj_name, &flow, &snap),
                    _ => report::build_markdown_report(&proj_name, &flow, &snap),
                };
                return Ok(json!({ "content": content }));
            }
            let (path, content) =
                report::export_report_to_data_dir(&state.data_dir, &proj_name, &flow, &snap, format)?;
            let path_str = path.to_string_lossy().to_string();
            Ok(json!({
                "savedPath": path_str,
                "openPath": path_str,
                "content": content,
            }))
        }
        "db.testConnection" => {
            let project_id = params.get("projectId").and_then(Value::as_str);
            let mut conn: DbConnectionSpec = serde_json::from_value(
                params
                    .get("connection")
                    .cloned()
                    .ok_or_else(|| anyhow!("缺少 connection"))?,
            )?;
            if conn.password == models::WORKSPACE_SECRET_MASK {
                if let Some(prev_pw) = state
                    .workspace
                    .project_by_id(project_id)
                    .and_then(|p| p.db_connections.iter().find(|c| c.id == conn.id))
                    .map(|c| c.password.clone())
                {
                    conn.password = prev_pw;
                } else {
                    conn.password.clear();
                }
            }
            let mut needed = HashSet::new();
            if let Some(sid) = conn
                .egress_server_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                needed.insert(sid.to_string());
            }
            let tunnel_ports = resolve_tunnels(needed, state, lines, stdout)?;
            let socks_port = match conn
                .egress_server_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(sid) => Some(
                    *tunnel_ports
                        .get(sid)
                        .ok_or_else(|| anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid))?,
                ),
                None => None,
            };
            let env_map = state
                .workspace
                .project_by_id(project_id)
                .map(build_env_map)
                .unwrap_or_default();
            let ctx = FlowContext {
                env: env_map,
                secrets: fetch_secrets(state, lines, stdout, params.get("connection")),
                ..Default::default()
            };
            match rt.block_on(db_exec::test_db_connection(&conn, &ctx, socks_port)) {
                Ok((ms, msg)) => Ok(json!({ "ok": true, "durationMs": ms, "message": msg })),
                Err(err) => Ok(json!({ "ok": false, "durationMs": 0, "message": err.to_string() })),
            }
        }
        "schedule.preview" => {
            let cron_expr = params
                .get("cronExpr")
                .and_then(Value::as_str)
                .unwrap_or("");
            let next_runs = scheduler::preview_next_runs(cron_expr, 3)?;
            Ok(json!({ "nextRuns": next_runs }))
        }
        "engine.tick" => {
            state.host_broker.clone().drain_all(state, lines, stdout);
            let disk_mtime = workspace_file_mtime(&state.data_dir);
            let mut external_reloaded = false;
            if disk_mtime.is_some() && disk_mtime != state.workspace_mtime {
                state.workspace = load_workspace(&state.data_dir);
                state.workspace_mtime = disk_mtime;
                state.latest_flow_runs = load_latest_runs(&state.data_dir);
                external_reloaded = true;
            }
            let (mut updated, mut runs_updated) = state.apply_schedule_completions();
            if state.sync_latest_flow_runs() {
                runs_updated = true;
            }
            state.prune_completed_api_runs(MAX_COMPLETED_RUNS);
            state.prune_completed_flow_runs(MAX_COMPLETED_RUNS);
            let now = chrono::Local::now();
            let min_key = scheduler::minute_key(&now);
            let mut due_runs: Vec<(String, String, String, Option<String>)> = Vec::new();
            for proj in &state.workspace.projects {
                for sched in &proj.schedules {
                    if !sched.enabled || sched.flow_id.trim().is_empty() {
                        continue;
                    }
                    let dedup_key = (sched.id.clone(), min_key.clone());
                    if state.fired_schedule_minutes.contains(&dedup_key) {
                        continue;
                    }
                    if let Ok(expr) = scheduler::CronExpr::parse(&sched.cron_expr) {
                        if expr.matches_local(&now) {
                            let is_running = state
                                .running_schedules
                                .lock()
                                .map(|g| g.contains(&sched.id))
                                .unwrap_or(false);
                            if !is_running {
                                state.fired_schedule_minutes.insert(dedup_key);
                                due_runs.push((
                                    proj.id.clone(),
                                    sched.id.clone(),
                                    sched.flow_id.clone(),
                                    sched.environment_id.clone(),
                                ));
                            }
                        }
                    }
                }
            }
            if state.fired_schedule_minutes.len() > 2_000 {
                state.fired_schedule_minutes.retain(|(_, mk)| mk == &min_key);
            }
            for (proj_id, sched_id, flow_id, env_id) in due_runs {
                let Some(project) = state.workspace.projects.iter().find(|p| p.id == proj_id).cloned() else {
                    continue;
                };
                let Some(flow) = project.flows.iter().find(|f| f.id == flow_id).cloned() else {
                    continue;
                };
                let webhook_channels = state.workspace.webhook_channels.clone();
                let needed = flow_runner::collect_needed_egress_server_ids(
                    &flow,
                    &project,
                    &webhook_channels,
                );
                let run_id = format!("cron-{}", Uuid::new_v4());
                let env_obj = env_id
                    .as_deref()
                    .and_then(|eid| project.environments.iter().find(|e| e.id == eid))
                    .or_else(|| {
                        project
                            .active_environment_id
                            .as_deref()
                            .and_then(|eid| project.environments.iter().find(|e| e.id == eid))
                    })
                    .or_else(|| project.environments.first());
                let env_name = env_obj
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "未配置".to_string());
                let tunnel_ports = match resolve_tunnels(needed, state, lines, stdout) {
                    Ok(ports) => ports,
                    Err(err) => {
                        let now_rfc = Utc::now().to_rfc3339();
                        let err_msg = format!("解析 SSH 出口隧道失败: {}", err);
                        let failed_snap = FlowRunSnapshot {
                            run_id: run_id.clone(),
                            flow_id: flow.id.clone(),
                            mode: "full".to_string(),
                            status: "failed".to_string(),
                            started_at: now_rfc.clone(),
                            finished_at: Some(now_rfc.clone()),
                            error: Some(err_msg.clone()),
                            context: FlowContext::default(),
                            node_states: HashMap::new(),
                            edge_states: HashMap::new(),
                            notifications: vec![],
                            trigger: "schedule".to_string(),
                            env_name,
                            iterations: vec![],
                        };
                        persist_flow_snapshot(&state.data_dir, &failed_snap);
                        state.latest_flow_runs.insert(flow.id.clone(), failed_snap);
                        if let Some(p) = state.workspace.projects.iter_mut().find(|p| p.id == proj_id) {
                            if let Some(s) = p.schedules.iter_mut().find(|s| s.id == sched_id) {
                                s.last_run_at = Some(now_rfc);
                                s.last_status = Some("failed".to_string());
                                s.last_run_id = Some(run_id);
                                s.last_error = Some(err_msg);
                                updated = true;
                                runs_updated = true;
                            }
                        }
                        continue;
                    }
                };
                let mut env_map = HashMap::new();
                if let Some(e) = env_obj {
                    for kv in &e.variables {
                        if kv.enabled && !kv.key.trim().is_empty() {
                            env_map.insert(kv.key.trim().to_string(), kv.value.clone());
                        }
                    }
                }
                let base_ctx = FlowContext {
                    env: env_map,
                    inputs: build_inputs_map(&flow),
                    secrets: fetch_secrets(state, lines, stdout, None),
                    ..Default::default()
                };
                let Ok((snapshot, scope_ids)) = flow_runner::prepare_initial_snapshot(
                    run_id.clone(),
                    &flow,
                    "full",
                    None,
                    base_ctx,
                    None,
                ) else {
                    continue;
                };
                let shared = Arc::new(Mutex::new(snapshot.clone()));
                let (cancel_tx, cancel_rx) = watch::channel(false);
                let data_dir_sub = state.data_dir.clone();
                let sub_observer = flow_runner::SubFlowObserver {
                    events: state.subflow_events.clone(),
                    persist: Arc::new(move |snap: &FlowRunSnapshot| {
                        persist_flow_snapshot(&data_dir_sub, snap);
                    }),
                    cancel_tx: Some(cancel_tx.clone()),
                };
                state.flow_runs.insert(run_id.clone(), (shared.clone(), cancel_tx));
                state.touch_flow_run(&run_id);
                state.prune_completed_flow_runs(MAX_COMPLETED_RUNS);
                state.latest_flow_runs.insert(flow.id.clone(), snapshot);
                if let Ok(mut rs) = state.running_schedules.lock() {
                    rs.insert(sched_id.clone());
                }
                let meta = flow_runner::FlowMeta {
                    project_id: project.id.clone(),
                    project_name: project.name.clone(),
                    env_name,
                    trigger: "schedule".to_string(),
                    project_defaults: Some(project.clone()),
                    all_flows: project.flows.clone(),
                    dataset_rows: vec![],
                    host_invoker: Some(state.host_broker.invoker()),
                    sub_flow_depth: 0,
                    js_singleflight: http_exec::JsSingleflight::default(),
                    sub_flow_observer: Some(sub_observer),
                    allowed_upload_dirs: build_allowed_upload_dirs(&state.data_dir, &state.workspace),
                };
                let global_scripts = state.workspace.global_scripts.clone();
                let data_dir = state.data_dir.clone();
                let running_set = state.running_schedules.clone();
                let completions_q = state.schedule_completions.clone();
                let sched_id_c = sched_id.clone();
                let proj_id_c = proj_id.clone();
                rt.spawn(async move {
                    flow_runner::run_flow_task(
                        flow,
                        meta,
                        project.requests,
                        project.scripts,
                        global_scripts,
                        webhook_channels,
                        tunnel_ports,
                        "full".to_string(),
                        None,
                        scope_ids,
                        shared.clone(),
                        cancel_rx,
                        move |final_snap| persist_flow_snapshot(&data_dir, final_snap),
                    )
                    .await;
                    let done = shared.lock().unwrap().clone();
                    if let Ok(mut rs) = running_set.lock() {
                        rs.remove(&sched_id_c);
                    }
                    if let Ok(mut q) = completions_q.lock() {
                        let flow_id = done.flow_id.clone();
                        let run_id = done.run_id.clone();
                        let status = done.status.clone();
                        let finished_at = done.finished_at.clone().unwrap_or_else(|| Utc::now().to_rfc3339());
                        let error = done.error.clone();
                        q.push_back(ScheduleCompletion {
                            project_id: proj_id_c,
                            schedule_id: sched_id_c,
                            flow_id,
                            run_id,
                            status,
                            finished_at,
                            error,
                            snapshot: done,
                        });
                    }
                });
                if let Some(p) = state.workspace.projects.iter_mut().find(|p| p.id == proj_id) {
                    if let Some(s) = p.schedules.iter_mut().find(|s| s.id == sched_id) {
                        s.last_run_at = Some(Utc::now().to_rfc3339());
                        s.last_status = Some("running".to_string());
                        s.last_run_id = Some(run_id);
                        s.last_error = None;
                        updated = true;
                    }
                }
            }
            if updated {
                let _ = state.save_workspace();
            }
            if updated || external_reloaded || state.needs_client_push {
                state.needs_client_push = false;
                let latest_redacted = state.redacted_latest_runs();
                return Ok(json!({
                    "schedulesUpdated": true,
                    "workspace": state.workspace.masked_for_client(),
                    "latestRuns": latest_redacted,
                }));
            }
            if runs_updated {
                let latest_redacted = state.redacted_latest_runs();
                return Ok(json!({
                    "schedulesUpdated": true,
                    "latestRuns": latest_redacted,
                }));
            }
            Ok(json!({ "schedulesUpdated": false }))
        }
        "webhook.test" => {
            let mut channel: WebhookChannel = serde_json::from_value(
                params.get("channel").cloned().ok_or_else(|| anyhow!("缺少 channel"))?,
            )?;
            if channel.secret == models::WORKSPACE_SECRET_MASK {
                if let Some(prev_sec) = state
                    .workspace
                    .webhook_channels
                    .iter()
                    .find(|c| c.id == channel.id)
                    .map(|c| c.secret.clone())
                {
                    channel.secret = prev_sec;
                } else {
                    channel.secret.clear();
                }
            }
            let project_id = params.get("projectId").and_then(Value::as_str);
            let project = state.workspace.project_by_id(project_id).cloned();
            let mut needed = HashSet::new();
            if let Some(sid) = channel.egress_server_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                needed.insert(sid.to_string());
            }
            let tunnel_ports = resolve_tunnels(needed, state, lines, stdout)?;
            let socks_port = match channel
                .egress_server_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(sid) => Some(
                    *tunnel_ports
                        .get(sid)
                        .ok_or_else(|| anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid))?,
                ),
                None => None,
            };
            let (env_map, project_id_str, project_name, env_name) = if let Some(proj) = &project {
                let ename = proj
                    .active_environment_id
                    .as_deref()
                    .and_then(|id| proj.environments.iter().find(|e| e.id == id))
                    .or_else(|| proj.environments.first())
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "未配置".to_string());
                (build_env_map(proj), proj.id.clone(), proj.name.clone(), ename)
            } else {
                (HashMap::new(), String::new(), "测试工作台".to_string(), "未配置".to_string())
            };
            let ctx = FlowContext {
                env: env_map,
                inputs: HashMap::new(),
                secrets: fetch_secrets(state, lines, stdout, params.get("channel")),
                nodes: HashMap::new(),
                js: HashMap::new(),
                steps: HashMap::new(),
            };
            let now = Utc::now().to_rfc3339();
            let input = webhook::WebhookDispatchInput {
                event: "channel.test".to_string(),
                level: "info".to_string(),
                message_format: "markdown".to_string(),
                title: String::new(),
                content: String::new(),
                at_all: false,
                at_mobiles: vec![],
                project_id: project_id_str,
                project_name,
                env_name,
                flow_id: String::new(),
                flow_name: "渠道连通性测试".to_string(),
                run_id: format!("wtest-{}", Uuid::new_v4()),
                run_mode: "test".to_string(),
                run_status: "passed".to_string(),
                started_at: now.clone(),
                finished_at: now,
                duration_ms: 0,
                passed_count: 1,
                failed_count: 0,
                failures: vec![],
            };
            let out = rt.block_on(webhook::send_webhook(&channel, &input, &ctx, socks_port))?;
            Ok(json!({
                "ok": true,
                "status": out.status,
                "durationMs": out.duration_ms,
                "bodyText": out.body_text,
            }))
        }
        other => Err(anyhow!("不支持的方法: {}", other)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_curl_extracts_method_headers_auth_query_and_json_body() {
        let cmd = r#"curl -X POST 'https://api.example.com/v1/deploy?env=prod&dry=1' \
          -H 'Authorization: Bearer tok-123' \
          -H 'X-Trace: abc' \
          -d '{"name":"chain-a","nodes":4}' -k"#;
        let spec = curl::parse_curl(cmd).unwrap();
        assert_eq!(spec.method, "POST");
        assert_eq!(spec.url, "https://api.example.com/v1/deploy");
        assert_eq!(spec.auth.kind, "bearer");
        assert_eq!(spec.auth.token, "tok-123");
        assert!(!spec.settings.verify_tls);
        assert_eq!(spec.params.len(), 2);
        assert_eq!(spec.params[0].key, "env");
        assert_eq!(spec.params[0].value, "prod");
        assert_eq!(spec.body_mode, "json");
        assert!(spec.body_text.contains("\"chain-a\""));
    }

    #[test]
    fn legacy_workspace_migrates_to_project_and_rejects_cross_project_or_non_upstream_refs() {
        let legacy_json = json!({
            "environments": [{ "id": "env-baas-141", "name": "141", "variables": [] }],
            "activeEnvironmentId": "env-baas-141",
            "requests": [{ "id": "baas-req-01", "name": "pub", "method": "GET", "url": "http://x" }],
            "openRequestIds": ["baas-req-01"],
            "activeRequestId": "baas-req-01",
            "flows": [{ "id": "flow-custom", "name": "联盟链部署-141环境", "nodes": [], "edges": [] }],
            "activeFlowId": "flow-custom"
        });
        let mut ws: WorkspaceState = serde_json::from_value(legacy_json).unwrap();
        ws.normalize_and_migrate();
        assert_eq!(ws.projects.len(), 1);
        assert_eq!(ws.projects[0].id, baas_suite::BAAS_PROJECT_ID);
        assert_eq!(ws.projects[0].flows[0].name, "联盟链部署-141环境");
        assert_eq!(ws.projects[0].active_environment_id.as_deref(), Some("env-baas-141"));

        let mut bad_flow = FunctionalFlow {
            id: "f-bad".to_string(),
            name: "bad".to_string(),
            nodes: vec![models::FlowNode {
                id: "n1".to_string(),
                key: "step_a".to_string(),
                parent_id: None,
                kind: "api_step".to_string(),
                title: "A".to_string(),
                position: models::NodePos::default(),
                width: None,
                height: None,
                max_concurrency: None,
                failure_policy: None,
                ref_request_id: Some("req-from-other-project".to_string()),
                request: None,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(flow_runner::validate_flow(&bad_flow, &[]).is_err());

        bad_flow.nodes[0].ref_request_id = None;
        bad_flow.nodes[0].request = Some(models::ApiRequestSpec {
            id: "inline-a".to_string(),
            name: "a".to_string(),
            folder: String::new(),
            method: "GET".to_string(),
            url: "http://example.com/{{inputs.nodes.step_b.id}}".to_string(),
            params: vec![],
            headers: vec![],
            body_mode: "none".to_string(),
            body_text: String::new(),
            body_form: vec![],
            auth: models::AuthConfig::default(),
            assertions: vec![],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: models::RequestSettings::default(),
        });
        bad_flow.nodes.push(models::FlowNode {
            id: "n2".to_string(),
            key: "step_b".to_string(),
            parent_id: None,
            kind: "api_step".to_string(),
            title: "B".to_string(),
            position: models::NodePos::default(),
            request: Some(models::ApiRequestSpec::default_with_id("inline-b".to_string(), "b")),
            ..Default::default()
        });
        assert!(flow_runner::validate_flow(&bad_flow, &[]).is_err());
    }

    #[test]
    fn template_resolves_cross_hop_and_json_typed_values() {
        let mut ctx = FlowContext::default();
        ctx.env.insert("baseUrl".to_string(), "http://127.0.0.1:8888".to_string());
        ctx.inputs.insert("chainName".to_string(), json!("alliance-x"));
        ctx.js.insert("gen".to_string(), json!({ "name": "hw-js", "count": 4 }));
        ctx.insert_node_output(
            "a".to_string(),
            models::StepOutput {
                status: 201,
                body: json!({ "data": { "tags": ["org1", "org2"], "port": 7051 } }),
                ..Default::default()
            },
        );
        let rendered = template::render_json_body(
            r#"{"url":"{{inputs.env.baseUrl}}","jsName":"{{inputs.js.gen.name}}","jsCount":"{{json:inputs.js.gen.count}}","status":"{{json:inputs.nodes.a.$status}}","name":"{{inputs.chainName}}","tags":"{{json:inputs.nodes.a.data.tags}}","port":"{{json:steps.a.body.data.port}}"}"#,
            &ctx,
        );
        let val: Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(val["url"], "http://127.0.0.1:8888");
        assert_eq!(val["jsName"], "hw-js");
        assert_eq!(val["jsCount"], json!(4));
        assert_eq!(val["status"], json!(201));
        assert_eq!(val["name"], "alliance-x");
        assert_eq!(val["tags"], json!(["org1", "org2"]));
        assert_eq!(val["port"], json!(7051));
    }

    #[tokio::test]
    async fn consortium_flow_parallel_gate_polling_fail_fast_and_resume() {
        let demo = demo_mock::DemoServer::start().await.unwrap();
        let flow = demo_mock::build_consortium_flow(&demo.base_url, 100);
        flow_runner::validate_flow(&flow, &[]).unwrap();

        let base_ctx = FlowContext {
            inputs: build_inputs_map(&flow),
            ..Default::default()
        };
        let (initial, scope) = flow_runner::prepare_initial_snapshot(
            "run-1".to_string(),
            &flow,
            "full",
            None,
            base_ctx,
            None,
        )
        .unwrap();
        let state = Arc::new(Mutex::new(initial));
        let (_tx, rx) = watch::channel(false);
        flow_runner::run_flow_task(
            flow.clone(),
            flow_runner::FlowMeta::default(),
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

        let after_full = state.lock().unwrap().clone();
        assert_eq!(after_full.status, "passed");
        let h_node = flow.nodes.iter().find(|n| n.key == "h").unwrap();
        assert_eq!(after_full.node_states[&h_node.id].attempts.len(), 3);
        let i_node = flow.nodes.iter().find(|n| n.key == "i").unwrap();
        assert_eq!(after_full.node_states[&i_node.id].status, "passed");
        {
            let c = demo.counters.lock().unwrap();
            assert_eq!(c.precheck_hits, 1);
            assert_eq!(c.deploy_hits, 1);
            assert_eq!(c.init_hits, 1);
            assert_eq!(c.org_hits.len(), 5);
        }

        let g_node = flow.nodes.iter().find(|n| n.key == "g").unwrap();
        let resume_ctx = FlowContext {
            inputs: build_inputs_map(&flow),
            ..Default::default()
        };
        let (resume_init, resume_scope) = flow_runner::prepare_initial_snapshot(
            "run-2".to_string(),
            &flow,
            "resume",
            Some(&g_node.id),
            resume_ctx,
            Some(&after_full),
        )
        .unwrap();
        let resume_state = Arc::new(Mutex::new(resume_init));
        let (_tx2, rx2) = watch::channel(false);
        flow_runner::run_flow_task(
            flow.clone(),
            flow_runner::FlowMeta::default(),
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "resume".to_string(),
            Some(g_node.id.clone()),
            resume_scope,
            resume_state.clone(),
            rx2,
            |_| {},
        )
        .await;
        assert_eq!(resume_state.lock().unwrap().status, "passed");
        {
            let c = demo.counters.lock().unwrap();
            assert_eq!(c.precheck_hits, 1);
            assert_eq!(c.deploy_hits, 2);
            assert_eq!(c.init_hits, 2);
            assert_eq!(*c.org_hits.get("a").unwrap(), 1);
        }

        let mut fail_flow = demo_mock::build_consortium_flow(&demo.base_url, 100);
        if let Some(in_ff) = fail_flow.inputs.iter_mut().find(|k| k.key == "simulateFailFast") {
            in_ff.value = "true".to_string();
        }
        let ff_ctx = FlowContext {
            inputs: build_inputs_map(&fail_flow),
            ..Default::default()
        };
        let (ff_init, ff_scope) = flow_runner::prepare_initial_snapshot(
            "run-3".to_string(),
            &fail_flow,
            "full",
            None,
            ff_ctx,
            None,
        )
        .unwrap();
        let ff_state = Arc::new(Mutex::new(ff_init));
        let (_tx3, rx3) = watch::channel(false);
        flow_runner::run_flow_task(
            fail_flow.clone(),
            flow_runner::FlowMeta::default(),
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            ff_scope,
            ff_state.clone(),
            rx3,
            |_| {},
        )
        .await;
        let ff_done = ff_state.lock().unwrap().clone();
        assert_eq!(ff_done.status, "failed");
        let fh_node = fail_flow.nodes.iter().find(|n| n.key == "h").unwrap();
        let fi_node = fail_flow.nodes.iter().find(|n| n.key == "i").unwrap();
        assert_eq!(ff_done.node_states[&fh_node.id].attempts.len(), 1);
        assert!(ff_done.node_states[&fh_node.id].attempts[0].fail_fast_hit);
        assert_eq!(ff_done.node_states[&fi_node.id].status, "skipped");
    }

    #[test]
    fn aes128_cbc_matches_baas_backend_vector() {
        let encrypted = template::aes128_cbc_pkcs7_hex("admin123", "87b9ddee32d99330");
        assert_eq!(encrypted, "4400dc8447f9a4306faf1e6c740847fc");
        let mut ctx = FlowContext::default();
        ctx.env.insert("adminPassword".to_string(), "admin123".to_string());
        ctx.env.insert("publicKey".to_string(), "87b9ddee32d99330".to_string());
        let resolved = template::resolve_expr("aes128cbc_hex:env.adminPassword,env.publicKey", &ctx)
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap();
        assert_eq!(resolved, "4400dc8447f9a4306faf1e6c740847fc");
        let short_key_enc = template::aes128_cbc_pkcs7_hex("admin123", "12345");
        assert_eq!(short_key_enc, "d3c2d363f7c3327e3bf924aa8b394305");
    }

    #[tokio::test]
    async fn js_override_priority_and_cache_policy() {
        let server = baas_mock::BaasMockServer::start().await.unwrap();
        let global_scripts = vec![models::JsScriptSpec {
            id: "g1".to_string(),
            key: "shared_val".to_string(),
            name: "global".to_string(),
            category: "通用".to_string(),
            description: String::new(),
            cache_policy: "per_run".to_string(),
            code: "return 'from-global';".to_string(),
        }];
        let project_scripts = vec![
            models::JsScriptSpec {
                id: "p1".to_string(),
                key: "shared_val".to_string(),
                name: "project".to_string(),
                category: "通用".to_string(),
                description: String::new(),
                cache_policy: "per_run".to_string(),
                code: "return 'from-project';".to_string(),
            },
            models::JsScriptSpec {
                id: "p2".to_string(),
                key: "rand_each".to_string(),
                name: "rand".to_string(),
                category: "随机".to_string(),
                description: String::new(),
                cache_policy: "per_request".to_string(),
                code: "return uuid();".to_string(),
            },
        ];
        let req = models::ApiRequestSpec {
            id: "js-test-req".to_string(),
            name: "js test".to_string(),
            folder: String::new(),
            method: "GET".to_string(),
            url: format!("{}/api/v1/user/public-key", server.base_url),
            params: vec![
                models::KeyValueItem {
                    id: "k1".to_string(),
                    enabled: true,
                    key: "src".to_string(),
                    value: "{{inputs.js.shared_val}}".to_string(),
                    description: String::new(),
                },
                models::KeyValueItem {
                    id: "k2".to_string(),
                    enabled: true,
                    key: "r".to_string(),
                    value: "{{inputs.js.rand_each}}".to_string(),
                    description: String::new(),
                },
            ],
            headers: vec![],
            body_mode: "none".to_string(),
            body_text: String::new(),
            body_form: vec![],
            auth: models::AuthConfig::default(),
            assertions: vec![],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: models::RequestSettings::default(),
        };
        let catalog = http_exec::ScriptCatalog {
            project_scripts: &project_scripts,
            global_scripts: &global_scripts,
            singleflight: None,
        };
        let mut ctx = FlowContext::default();
        let (_, eval1) = http_exec::execute_request(&req, &ctx, &HashMap::new(), None, catalog, None, &[])
            .await
            .unwrap();
        assert_eq!(eval1["shared_val"], json!("from-project"));
        ctx.js.extend(eval1.clone());
        let (_, eval2) = http_exec::execute_request(&req, &ctx, &HashMap::new(), None, catalog, None, &[])
            .await
            .unwrap();
        assert_eq!(eval2["shared_val"], json!("from-project"));
        assert_ne!(eval1["rand_each"], eval2["rand_each"]);
    }

    #[tokio::test]
    async fn baas_k8s_and_bare_metal_flows_early_fail_and_multipart_upload() {
        let server = baas_mock::BaasMockServer::start().await.unwrap();
        let envs = baas_suite::build_baas_environments(&server.base_url);
        let sandbox_env = envs.iter().find(|e| e.id == "env-baas-sandbox").unwrap();
        let mut env_map = HashMap::new();
        for kv in &sandbox_env.variables {
            if kv.enabled {
                env_map.insert(kv.key.clone(), kv.value.clone());
            }
        }
        env_map.insert("adminPassword".to_string(), "admin123".to_string());
        let global_scripts = baas_suite::build_global_scripts();
        let project_scripts = baas_suite::build_baas_project_scripts();

        let upload_dir = std::env::temp_dir().join(format!("baas-upload-dir-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&upload_dir).unwrap();
        let tmp_file = upload_dir.join(format!("baas-upload-{}.txt", Uuid::new_v4()));
        std::fs::write(&tmp_file, b"kubeconfig-mock-content").unwrap();
        let upload_req = models::ApiRequestSpec {
            id: "test-upload".to_string(),
            name: "upload".to_string(),
            folder: String::new(),
            method: "POST".to_string(),
            url: format!("{}/api/v1/common/upload-file", server.base_url),
            params: vec![],
            headers: vec![],
            body_mode: "formdata".to_string(),
            body_text: String::new(),
            body_form: vec![models::KeyValueItem {
                id: "f1".to_string(),
                enabled: true,
                key: "file".to_string(),
                value: format!("@{}", tmp_file.display()),
                description: String::new(),
            }],
            auth: models::AuthConfig {
                kind: "bearer".to_string(),
                token: "baas-jwt-mock-token-2026".to_string(),
                ..Default::default()
            },
            assertions: vec![],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: models::RequestSettings::default(),
        };
        let (upload_out, _) = http_exec::execute_request(
            &upload_req,
            &FlowContext { env: env_map.clone(), ..Default::default() },
            &HashMap::new(),
            None,
            http_exec::ScriptCatalog {
                project_scripts: &project_scripts,
                global_scripts: &global_scripts,
                singleflight: None,
            },
            None,
            &[upload_dir.clone()],
        )
        .await
        .unwrap();
        let _ = std::fs::remove_dir_all(&upload_dir);
        assert_eq!(upload_out.body["success"], json!(true));
        assert_eq!(upload_out.body["data"]["uri"], json!("local://uploads/mock-file-01"));

        let k8s_flow = baas_suite::build_baas_k8s_flow(100);
        flow_runner::validate_flow(&k8s_flow, &[]).unwrap();
        let k8s_ctx = FlowContext {
            env: env_map.clone(),
            inputs: build_inputs_map(&k8s_flow),
            ..Default::default()
        };
        let (k8s_init, k8s_scope) = flow_runner::prepare_initial_snapshot(
            "baas-k8s-run-1".to_string(),
            &k8s_flow,
            "full",
            None,
            k8s_ctx,
            None,
        )
        .unwrap();
        let k8s_state = Arc::new(Mutex::new(k8s_init));
        let (_tx1, rx1) = watch::channel(false);
        flow_runner::run_flow_task(
            k8s_flow.clone(),
            flow_runner::FlowMeta::default(),
            vec![],
            project_scripts.clone(),
            global_scripts.clone(),
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            k8s_scope,
            k8s_state.clone(),
            rx1,
            |_| {},
        )
        .await;
        let k8s_done = k8s_state.lock().unwrap().clone();
        assert_eq!(k8s_done.status, "passed", "node states: {:?}", k8s_done.node_states);
        assert!(k8s_done.context.nodes.contains_key("ns_detail"));
        assert!(k8s_done.context.nodes.contains_key("ns_nodes"));
        assert!(k8s_done.context.js.contains_key("baas_chain_gen"));

        let bm_flow = baas_suite::build_baas_bare_metal_flow(100);
        flow_runner::validate_flow(&bm_flow, &[]).unwrap();
        let bm_ctx = FlowContext {
            env: env_map.clone(),
            inputs: build_inputs_map(&bm_flow),
            ..Default::default()
        };
        let (bm_init, bm_scope) = flow_runner::prepare_initial_snapshot(
            "baas-bm-run-1".to_string(),
            &bm_flow,
            "full",
            None,
            bm_ctx,
            None,
        )
        .unwrap();
        let bm_state = Arc::new(Mutex::new(bm_init));
        let (_tx2, rx2) = watch::channel(false);
        flow_runner::run_flow_task(
            bm_flow.clone(),
            flow_runner::FlowMeta::default(),
            vec![],
            project_scripts.clone(),
            global_scripts.clone(),
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            bm_scope,
            bm_state.clone(),
            rx2,
            |_| {},
        )
        .await;
        let bm_done = bm_state.lock().unwrap().clone();
        assert_eq!(bm_done.status, "passed", "node states: {:?}", bm_done.node_states);

        let mut fail_flow = baas_suite::build_baas_k8s_flow(100);
        if let Some(rm) = fail_flow.inputs.iter_mut().find(|k| k.key == "remark") {
            rm.value = "SIMULATE_EARLY_FAIL".to_string();
        }
        let f_ctx = FlowContext {
            env: env_map,
            inputs: build_inputs_map(&fail_flow),
            ..Default::default()
        };
        let (f_init, f_scope) = flow_runner::prepare_initial_snapshot(
            "baas-k8s-early-fail".to_string(),
            &fail_flow,
            "full",
            None,
            f_ctx,
            None,
        )
        .unwrap();
        let f_state = Arc::new(Mutex::new(f_init));
        let (_tx3, rx3) = watch::channel(false);
        flow_runner::run_flow_task(
            fail_flow.clone(),
            flow_runner::FlowMeta::default(),
            vec![],
            project_scripts,
            global_scripts,
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            f_scope,
            f_state.clone(),
            rx3,
            |_| {},
        )
        .await;
        let f_done = f_state.lock().unwrap().clone();
        assert_eq!(f_done.status, "failed");
        assert_eq!(f_done.node_states["bk8s-pc"].attempts.len(), 1);
        assert!(f_done.node_states["bk8s-pc"].attempts[0].fail_fast_hit);
        assert_eq!(f_done.node_states["bk8s-nslist"].status, "skipped");
        assert_eq!(baas_suite::build_baas_requests().len(), 33);
    }

    #[test]
    fn baas_folders_migrate_and_deleted_envs_do_not_resurrect() {
        let mut ws = WorkspaceState::seed_default();
        baas_suite::ensure_baas_suite(&mut ws, "http://127.0.0.1:19999", false);
        let proj = ws.projects.iter().find(|p| p.id == "proj-baas").unwrap();
        assert!(proj.baas_seeded);
        assert!(proj.baas_folders_migrated);
        let r01 = proj.requests.iter().find(|r| r.id == "baas-req-01").unwrap();
        assert_eq!(r01.folder, "01 鉴权与基础/登录鉴权");
        let r28 = proj.requests.iter().find(|r| r.id == "baas-req-28").unwrap();
        assert_eq!(r28.folder, "05 部署状态与验收/节点与分区验收");
        assert!(proj.api_folders.contains(&"01 鉴权与基础".to_string()));
        assert!(proj.api_folders.contains(&"01 鉴权与基础/登录鉴权".to_string()));
        assert!(proj.api_folders.contains(&"03 建链联动查询".to_string()));
        assert!(proj.api_folders.contains(&"04 联盟链部署/正式部署".to_string()));

        let initial_env_count = proj.environments.len();
        assert!(initial_env_count >= 3);

        let proj_mut = ws.projects.iter_mut().find(|p| p.id == "proj-baas").unwrap();
        proj_mut
            .environments
            .retain(|e| e.id != "env-baas-sandbox" && e.id != "env-baas-local");
        let expected_after_delete = proj_mut.environments.len();

        baas_suite::ensure_baas_suite(&mut ws, "http://127.0.0.1:19999", false);
        let proj_after = ws.projects.iter().find(|p| p.id == "proj-baas").unwrap();
        assert_eq!(proj_after.environments.len(), expected_after_delete);
        assert!(!proj_after.environments.iter().any(|e| e.id == "env-baas-sandbox"));
        assert!(!proj_after.environments.iter().any(|e| e.id == "env-baas-local"));

        baas_suite::ensure_baas_suite(&mut ws, "http://127.0.0.1:19999", true);
        let proj_reset = ws.projects.iter().find(|p| p.id == "proj-baas").unwrap();
        assert_eq!(proj_reset.environments.len(), initial_env_count);
    }

    #[tokio::test]
    async fn webhook_notify_node_and_unattended_flow_policy_fire_on_assertion_failure() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let captured = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured_c = captured.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let cap = captured_c.clone();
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
                    let body = if req.starts_with("GET /bad") {
                        r#"{"success":true,"data":{}}"#
                    } else {
                        r#"{"errcode":0,"errmsg":"ok"}"#
                    };
                    if req.starts_with("POST /hook") {
                        cap.lock().unwrap().push(req);
                    }
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let channel = WebhookChannel {
            id: "ch-dt".to_string(),
            name: "测试群".to_string(),
            provider: "dingtalk".to_string(),
            url: format!("http://127.0.0.1:{}/hook", addr.port()),
            secret: "SECtest123".to_string(),
            ..Default::default()
        };

        let flow_with_node = FunctionalFlow {
            id: "f-wh-node".to_string(),
            name: "节点告警测试".to_string(),
            nodes: vec![
                models::FlowNode {
                    id: "s1".to_string(),
                    key: "step_bad".to_string(),
                    kind: "api_step".to_string(),
                    title: "失败接口".to_string(),
                    position: models::NodePos { x: 0.0, y: 0.0 },
                    request: Some(models::ApiRequestSpec {
                        id: "r1".to_string(),
                        name: "bad".to_string(),
                        method: "GET".to_string(),
                        url: format!("http://127.0.0.1:{}/bad", addr.port()),
                        assertions: vec![models::AssertionRule {
                            id: "a1".to_string(),
                            enabled: true,
                            source: "json".to_string(),
                            path: "source".to_string(),
                            operator: "eq".to_string(),
                            expected: "0".to_string(),
                        }],
                        ..models::ApiRequestSpec::default_with_id("r1".to_string(), "bad")
                    }),
                    ..Default::default()
                },
                models::FlowNode {
                    id: "n1".to_string(),
                    key: "notify_fail".to_string(),
                    kind: "webhook_notify".to_string(),
                    title: "钉钉失败通知".to_string(),
                    position: models::NodePos { x: 300.0, y: 0.0 },
                    notify: Some(models::NotifyNodeConfig {
                        channel_id: Some("ch-dt".to_string()),
                        body_template: "原因: {{inputs.failure.error}}".to_string(),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            ],
            edges: vec![models::FlowEdge {
                id: "e1".to_string(),
                source: "s1".to_string(),
                source_handle: "fail".to_string(),
                target: "n1".to_string(),
            }],
            notify_policy: models::FlowNotifyPolicy {
                on_failure: true,
                skip_if_node_notified: true,
                channel_ids: vec!["ch-dt".to_string()],
                ..Default::default()
            },
            ..Default::default()
        };

        flow_runner::validate_flow(&flow_with_node, &[]).unwrap();
        let (init1, scope1) = flow_runner::prepare_initial_snapshot(
            "wh-run-1".to_string(),
            &flow_with_node,
            "full",
            None,
            FlowContext::default(),
            None,
        )
        .unwrap();
        let st1 = Arc::new(Mutex::new(init1));
        let (_tx1, rx1) = watch::channel(false);
        flow_runner::run_flow_task(
            flow_with_node,
            flow_runner::FlowMeta {
                project_id: "p1".to_string(),
                project_name: "测试项目".to_string(),
                env_name: "141".to_string(),
                ..Default::default()
            },
            vec![],
            vec![],
            vec![],
            vec![channel.clone()],
            HashMap::new(),
            "full".to_string(),
            None,
            scope1,
            st1.clone(),
            rx1,
            |_| {},
        )
        .await;
        let done1 = st1.lock().unwrap().clone();
        assert_eq!(done1.status, "failed");
        let err1 = done1.node_states["s1"].error.as_deref().unwrap_or("");
        assert!(err1.contains("断言失败: json.source eq 0"), "unexpected error: {}", err1);
        assert_eq!(done1.node_states["n1"].status, "passed");
        assert_eq!(done1.notifications.len(), 1);
        let reqs1 = captured.lock().unwrap().clone();
        assert_eq!(reqs1.len(), 1);
        assert!(reqs1[0].contains("断言失败: json.source eq 0"));

        captured.lock().unwrap().clear();
        let flow_policy_only = FunctionalFlow {
            id: "f-wh-policy".to_string(),
            name: "全局兜底测试".to_string(),
            nodes: vec![models::FlowNode {
                id: "s2".to_string(),
                key: "step_bad".to_string(),
                kind: "api_step".to_string(),
                title: "失败接口2".to_string(),
                position: models::NodePos { x: 0.0, y: 0.0 },
                request: Some(models::ApiRequestSpec {
                    id: "r2".to_string(),
                    name: "bad2".to_string(),
                    method: "GET".to_string(),
                    url: format!("http://127.0.0.1:{}/bad", addr.port()),
                    assertions: vec![models::AssertionRule {
                        id: "a2".to_string(),
                        enabled: true,
                        source: "json".to_string(),
                        path: "source".to_string(),
                        operator: "eq".to_string(),
                        expected: "0".to_string(),
                    }],
                    ..models::ApiRequestSpec::default_with_id("r2".to_string(), "bad2")
                }),
                ..Default::default()
            }],
            notify_policy: models::FlowNotifyPolicy {
                on_failure: true,
                channel_ids: vec!["ch-dt".to_string()],
                at_all_on_failure: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let (init2, scope2) = flow_runner::prepare_initial_snapshot(
            "wh-run-2".to_string(),
            &flow_policy_only,
            "full",
            None,
            FlowContext::default(),
            None,
        )
        .unwrap();
        let st2 = Arc::new(Mutex::new(init2));
        let (_tx2, rx2) = watch::channel(false);
        flow_runner::run_flow_task(
            flow_policy_only,
            flow_runner::FlowMeta {
                project_id: "p1".to_string(),
                project_name: "测试项目".to_string(),
                env_name: "141".to_string(),
                ..Default::default()
            },
            vec![],
            vec![],
            vec![],
            vec![channel],
            HashMap::new(),
            "full".to_string(),
            None,
            scope2,
            st2.clone(),
            rx2,
            |_| {},
        )
        .await;
        let done2 = st2.lock().unwrap().clone();
        assert_eq!(done2.status, "failed");
        assert_eq!(done2.notifications.len(), 1);
        assert!(done2.notifications[0].ok);
        let reqs2 = captured.lock().unwrap().clone();
        assert_eq!(reqs2.len(), 1);
        assert!(reqs2[0].contains("\"isAtAll\":true"));
        assert!(reqs2[0].contains("step_bad"));
    }

    #[test]
    fn fresh_engine_starts_with_clean_default_project_without_baas_seed() {
        let data_dir = std::env::temp_dir().join(format!("orbit-test-clean-{}", Uuid::new_v4()));
        let state = EngineState::new(data_dir.clone());
        assert_eq!(state.workspace.projects.len(), 1);
        assert_eq!(state.workspace.projects[0].id, "proj-default");
        assert_eq!(state.workspace.projects[0].name, "默认项目");
        assert_eq!(state.workspace.global_scripts.len(), 3);
        assert!(state
            .workspace
            .projects
            .iter()
            .all(|p| p.id != baas_suite::BAAS_PROJECT_ID));
        assert!(state.workspace.projects[0]
            .requests
            .iter()
            .all(|r| !r.id.starts_with("baas-")));
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[tokio::test]
    async fn schedule_completion_sync_and_cancel_snapshot_recovery() {
        let data_dir = std::env::temp_dir().join(format!("orbit-test-sync-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        let proj = &mut state.workspace.projects[0];
        let proj_id = proj.id.clone();
        let flow_id = "flow-sync-test".to_string();
        proj.schedules.push(models::FlowScheduleSpec {
            id: "sched-1".to_string(),
            name: "test".to_string(),
            enabled: true,
            flow_id: flow_id.clone(),
            environment_id: None,
            cron_expr: "0 * * * *".to_string(),
            last_run_at: None,
            last_status: None,
            last_run_id: None,
            last_error: None,
        });

        let cron_running = FlowRunSnapshot {
            run_id: "cron-1".to_string(),
            flow_id: flow_id.clone(),
            mode: "full".to_string(),
            status: "running".to_string(),
            started_at: Utc::now().to_rfc3339(),
            finished_at: None,
            error: None,
            context: FlowContext::default(),
            node_states: HashMap::new(),
            edge_states: HashMap::new(),
            notifications: vec![],
            env_name: String::new(),
            trigger: "schedule".to_string(),
            iterations: vec![],
        };
        let mut cron_done = cron_running.clone();
        cron_done.status = "failed".to_string();
        cron_done.finished_at = Some(Utc::now().to_rfc3339());
        cron_done.error = Some("boom".to_string());

        state.latest_flow_runs.insert(flow_id.clone(), cron_running);
        state.schedule_completions.lock().unwrap().push_back(ScheduleCompletion {
            project_id: proj_id.clone(),
            schedule_id: "sched-1".to_string(),
            flow_id: flow_id.clone(),
            run_id: cron_done.run_id.clone(),
            status: cron_done.status.clone(),
            finished_at: cron_done.finished_at.clone().unwrap(),
            error: cron_done.error.clone(),
            snapshot: cron_done.clone(),
        });
        let (ws_updated, runs_updated) = state.apply_schedule_completions();
        assert!(ws_updated);
        assert!(runs_updated);
        assert_eq!(state.latest_flow_runs[&flow_id].status, "failed");
        assert_eq!(state.workspace.projects[0].schedules[0].last_status.as_deref(), Some("failed"));

        let mut manual_running = cron_done.clone();
        manual_running.run_id = "frun-new".to_string();
        manual_running.status = "running".to_string();
        manual_running.finished_at = None;
        manual_running.error = None;
        state.latest_flow_runs.insert(flow_id.clone(), manual_running.clone());
        state.schedule_completions.lock().unwrap().push_back(ScheduleCompletion {
            project_id: proj_id.clone(),
            schedule_id: "sched-1".to_string(),
            flow_id: flow_id.clone(),
            run_id: "cron-old".to_string(),
            status: "passed".to_string(),
            finished_at: Utc::now().to_rfc3339(),
            error: None,
            snapshot: cron_done.clone(),
        });
        let (_, runs_updated_stale) = state.apply_schedule_completions();
        assert!(!runs_updated_stale);
        assert_eq!(state.latest_flow_runs[&flow_id].run_id, "frun-new");
        assert_eq!(state.latest_flow_runs[&flow_id].status, "running");

        state.workspace.projects[0].schedules.clear();
        let mut manual_done = manual_running.clone();
        manual_done.status = "cancelled".to_string();
        manual_done.finished_at = Some(Utc::now().to_rfc3339());
        state.schedule_completions.lock().unwrap().push_back(ScheduleCompletion {
            project_id: proj_id,
            schedule_id: "sched-deleted".to_string(),
            flow_id: flow_id.clone(),
            run_id: manual_done.run_id.clone(),
            status: manual_done.status.clone(),
            finished_at: manual_done.finished_at.clone().unwrap(),
            error: None,
            snapshot: manual_done.clone(),
        });
        let (ws_updated_del, runs_updated_del) = state.apply_schedule_completions();
        assert!(!ws_updated_del);
        assert!(runs_updated_del);
        assert_eq!(state.latest_flow_runs[&flow_id].status, "cancelled");

        let mut live_snap = manual_running.clone();
        live_snap.run_id = "frun-live".to_string();
        state.latest_flow_runs.insert(flow_id.clone(), live_snap.clone());
        let shared = Arc::new(Mutex::new(live_snap.clone()));
        let (tx, _rx) = watch::channel(false);
        state.flow_runs.insert("frun-live".to_string(), (shared.clone(), tx));
        {
            let mut g = shared.lock().unwrap();
            g.status = "passed".to_string();
            g.finished_at = Some(Utc::now().to_rfc3339());
        }
        assert!(state.sync_latest_flow_runs());
        assert_eq!(state.latest_flow_runs[&flow_id].status, "passed");

        let resolved_live = state
            .resolve_flow_run_snapshot(Some("frun-live"), Some(&flow_id))
            .unwrap();
        assert_eq!(resolved_live.status, "passed");

        let mut disk_snap = manual_running.clone();
        disk_snap.run_id = "cron-disk".to_string();
        disk_snap.status = "running".to_string();
        state.latest_flow_runs.insert(flow_id.clone(), disk_snap.clone());
        let mut disk_done = disk_snap.clone();
        disk_done.status = "failed".to_string();
        disk_done.finished_at = Some(Utc::now().to_rfc3339());
        persist_flow_snapshot(&data_dir, &disk_done);
        let recovered = state
            .resolve_flow_run_snapshot(Some("cron-disk"), Some(&flow_id))
            .unwrap();
        assert_eq!(recovered.status, "failed");
        assert_eq!(state.latest_flow_runs[&flow_id].status, "failed");

        let mut ghost_snap = manual_running;
        ghost_snap.run_id = "cron-ghost".to_string();
        ghost_snap.status = "running".to_string();
        state.latest_flow_runs.insert(flow_id.clone(), ghost_snap);
        let cancelled = state
            .resolve_flow_run_snapshot(Some("cron-ghost"), Some(&flow_id))
            .unwrap();
        assert_eq!(cancelled.status, "cancelled");
        assert!(cancelled.finished_at.is_some());
        assert_eq!(state.latest_flow_runs[&flow_id].status, "cancelled");

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn flow_folders_normalize_and_preserve_explicit_empty_folders() {
        let mut ws = WorkspaceState::seed_default();
        let proj = &mut ws.projects[0];
        proj.flow_folders = vec!["归档 / 旧版".to_string()];
        proj.flows = vec![
            FunctionalFlow {
                id: "f-root".to_string(),
                name: "根编排".to_string(),
                ..Default::default()
            },
            FunctionalFlow {
                id: "f-nested".to_string(),
                name: "嵌套编排".to_string(),
                folder: " /一级 / 二级/ ".to_string(),
                ..Default::default()
            },
        ];
        ws.normalize_and_migrate();
        let proj = &ws.projects[0];
        assert_eq!(proj.flows[0].folder, "");
        assert_eq!(proj.flows[1].folder, "一级/二级");
        assert_eq!(
            proj.flow_folders,
            vec!["归档", "归档/旧版", "一级", "一级/二级"]
        );
    }

    #[tokio::test]
    async fn subflow_execution_syncs_live_and_persists_latest_and_history() {
        let data_dir = std::env::temp_dir().join(format!("orbit-subflow-sync-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        let sub_flow = FunctionalFlow {
            id: "sub-07".to_string(),
            name: "子流程07".to_string(),
            nodes: vec![models::FlowNode {
                id: "sd-1".to_string(),
                key: "wait_1".to_string(),
                kind: "delay".to_string(),
                title: "等待".to_string(),
                delay: Some(models::DelayNodeConfig {
                    delay_ms: "10".to_string(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let unreached_sub = FunctionalFlow {
            id: "sub-unreached".to_string(),
            name: "未执行子流程".to_string(),
            ..Default::default()
        };
        let parent_flow = FunctionalFlow {
            id: "parent-main".to_string(),
            name: "主流程".to_string(),
            nodes: vec![models::FlowNode {
                id: "p-sub".to_string(),
                key: "call_sub".to_string(),
                kind: "sub_flow".to_string(),
                title: "调用07".to_string(),
                sub_flow: Some(models::SubFlowNodeConfig {
                    flow_id: sub_flow.id.clone(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        state.workspace.projects[0].flows = vec![
            sub_flow.clone(),
            unreached_sub.clone(),
            parent_flow.clone(),
        ];

        for stale_fid in [&sub_flow.id, &unreached_sub.id] {
            let stale = FlowRunSnapshot {
                run_id: format!("stale-{}", stale_fid),
                flow_id: stale_fid.clone(),
                mode: "full".to_string(),
                status: "failed".to_string(),
                started_at: Utc::now().to_rfc3339(),
                finished_at: Some(Utc::now().to_rfc3339()),
                error: Some("old failure".to_string()),
                context: FlowContext::default(),
                node_states: HashMap::new(),
                edge_states: HashMap::new(),
                notifications: vec![],
                trigger: "manual".to_string(),
                env_name: "测试环境".to_string(),
                iterations: vec![],
            };
            state.latest_flow_runs.insert(stale_fid.clone(), stale);
        }

        let mut base_ctx = FlowContext::default();
        base_ctx
            .secrets
            .insert("apiToken".to_string(), "super-secret-val".to_string());
        let (init, scope) = flow_runner::prepare_initial_snapshot(
            "frun-parent".to_string(),
            &parent_flow,
            "full",
            None,
            base_ctx,
            None,
        )
        .unwrap();
        let shared = Arc::new(Mutex::new(init));
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let data_dir_sub = data_dir.clone();
        let observer = flow_runner::SubFlowObserver {
            events: state.subflow_events.clone(),
            persist: Arc::new(move |snap: &FlowRunSnapshot| {
                persist_flow_snapshot(&data_dir_sub, snap);
            }),
            cancel_tx: Some(cancel_tx.clone()),
        };
        let meta = flow_runner::FlowMeta {
            project_id: state.workspace.projects[0].id.clone(),
            project_name: state.workspace.projects[0].name.clone(),
            env_name: "测试环境".to_string(),
            trigger: "manual".to_string(),
            all_flows: state.workspace.projects[0].flows.clone(),
            sub_flow_observer: Some(observer),
            ..Default::default()
        };
        let data_dir_parent = data_dir.clone();
        flow_runner::run_flow_task(
            parent_flow,
            meta,
            vec![],
            vec![],
            vec![],
            vec![],
            HashMap::new(),
            "full".to_string(),
            None,
            scope,
            shared.clone(),
            cancel_rx,
            move |snap| persist_flow_snapshot(&data_dir_parent, snap),
        )
        .await;

        assert!(state.sync_latest_flow_runs());
        assert_eq!(state.latest_flow_runs[&sub_flow.id].status, "passed");
        assert_eq!(state.latest_flow_runs[&sub_flow.id].trigger, "subflow");
        assert_eq!(state.latest_flow_runs[&unreached_sub.id].status, "failed");

        let latest_path = data_dir.join("runs").join("sub-07_latest.json");
        let raw_latest = std::fs::read_to_string(&latest_path).unwrap();
        assert!(!raw_latest.contains("super-secret-val"));
        let disk_snap: FlowRunSnapshot = serde_json::from_str(&raw_latest).unwrap();
        assert_eq!(disk_snap.status, "passed");
        assert_eq!(disk_snap.trigger, "subflow");

        let history = report::list_flow_history(&data_dir, &sub_flow);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].status, "passed");
        assert_eq!(history[0].trigger, "subflow");

        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn persist_flow_snapshot_redacts_webhook_secret_token_from_latest_and_history() {
        let data_dir = std::env::temp_dir().join(format!("orbit-persist-redact-{}", Uuid::new_v4()));
        let mut node_states = HashMap::new();
        node_states.insert(
            "n1".to_string(),
            models::NodeRunState {
                status: "failed".to_string(),
                attempt: 1,
                max_attempts: 1,
                duration_ms: 5,
                http_status: None,
                error: Some("Webhook 发送失败: http://127.0.0.1:9/hook?access_token=SECRET".to_string()),
                attempts: vec![],
            },
        );
        let snap = FlowRunSnapshot {
            run_id: "r-redact-1".to_string(),
            flow_id: "f-redact-1".to_string(),
            mode: "full".to_string(),
            status: "failed".to_string(),
            started_at: Utc::now().to_rfc3339(),
            finished_at: Some(Utc::now().to_rfc3339()),
            error: Some("http://127.0.0.1:9/hook?access_token=SECRET".to_string()),
            context: FlowContext::default(),
            node_states,
            edge_states: HashMap::new(),
            notifications: vec![models::NotificationDeliveryResult {
                error: Some("http://127.0.0.1:9/fb?access_token=SECRET".to_string()),
                ..Default::default()
            }],
            trigger: "manual".to_string(),
            env_name: "local".to_string(),
            iterations: vec![],
        };
        persist_flow_snapshot(&data_dir, &snap);

        let latest_raw = std::fs::read_to_string(data_dir.join("runs").join("f-redact-1_latest.json")).unwrap();
        assert!(!latest_raw.contains("SECRET"), "latest snapshot leaked SECRET: {}", latest_raw);
        let hist_dir = data_dir.join("runs").join("history").join("f-redact-1");
        let hist_file = std::fs::read_dir(&hist_dir).unwrap().next().unwrap().unwrap().path();
        let hist_raw = std::fs::read_to_string(hist_file).unwrap();
        assert!(!hist_raw.contains("SECRET"), "history snapshot leaked SECRET: {}", hist_raw);
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn fetch_secrets_scans_workspace_secret_refs_and_queries_host() {
        let data_dir = std::env::temp_dir().join(format!("orbit-fetch-sec-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        state.workspace.projects[0].requests[0].auth.token = "{{secret.apiToken}}".to_string();
        state.workspace.webhook_channels.push(WebhookChannel {
            id: "wh1".to_string(),
            secret: "{{secret.webhookSign}}".to_string(),
            ..Default::default()
        });
        let extra = json!({ "url": "http://example.com?k={{secret.extraKey}}" });
        let expected_keys = vec!["apiToken", "extraKey", "webhookSign"];
        let mock_replies = expected_keys
            .iter()
            .enumerate()
            .map(|(idx, k)| {
                format!(
                    "{{\"jsonrpc\":\"2.0\",\"id\":\"eng-{}\",\"result\":{{\"value\":\"val-{}\"}}}}\n",
                    idx + 1,
                    k
                )
            })
            .collect::<String>();
        let mut lines = BufReader::new(std::io::Cursor::new(mock_replies)).lines();
        let mut out_buf = Vec::new();

        let fetched = fetch_secrets(&mut state, &mut lines, &mut out_buf, Some(&extra));
        assert_eq!(fetched.get("apiToken").map(String::as_str), Some("val-apiToken"));
        assert_eq!(fetched.get("extraKey").map(String::as_str), Some("val-extraKey"));
        assert_eq!(fetched.get("webhookSign").map(String::as_str), Some("val-webhookSign"));

        let sent_text = String::from_utf8(out_buf).unwrap();
        let sent_keys: Vec<String> = sent_text
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap()["params"]["key"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(sent_keys, expected_keys);
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn save_workspace_writes_atomically_with_0600_permissions() {
        let data_dir = std::env::temp_dir().join(format!("orbit-ws-perm-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        state.workspace.projects[0].name = "原子写测试".to_string();
        state.save_workspace().unwrap();

        let ws_path = data_dir.join("workspace.json");
        let loaded: WorkspaceState =
            serde_json::from_slice(&std::fs::read(&ws_path).unwrap()).unwrap();
        assert_eq!(loaded.projects[0].name, "原子写测试");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&ws_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "workspace.json must have 0600 mode, got {:o}", mode);
        }

        let leftovers: Vec<_> = std::fs::read_dir(&data_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {:?}", leftovers);
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn workspace_get_masks_credentials_and_save_preserves_them() {
        let data_dir = std::env::temp_dir().join(format!("orbit-ws-mask-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        state.workspace.webhook_channels.push(WebhookChannel {
            id: "wh-1".to_string(),
            secret: "wh-secret-plain".to_string(),
            ..Default::default()
        });
        state.workspace.webhook_channels.push(WebhookChannel {
            id: "wh-2".to_string(),
            secret: "{{secret.whRef}}".to_string(),
            ..Default::default()
        });
        state.workspace.projects[0].db_connections.push(DbConnectionSpec {
            id: "db-1".to_string(),
            password: "db-pass-plain".to_string(),
            ..Default::default()
        });
        state.workspace.projects[0].flows.push(FunctionalFlow {
            id: "f-1".to_string(),
            name: "f1".to_string(),
            nodes: vec![models::FlowNode {
                id: "n-1".to_string(),
                key: "k1".to_string(),
                kind: "webhook_notify".to_string(),
                title: "notify".to_string(),
                notify: Some(models::NotifyNodeConfig {
                    inline_secret: "inline-plain".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        });
        state.save_workspace().unwrap();

        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mock_host = "{\"jsonrpc\":\"2.0\",\"id\":\"eng-1\",\"result\":{\"servers\":[]}}\n";
        let mut lines = BufReader::new(std::io::Cursor::new(mock_host)).lines();
        let mut out = Vec::new();
        let res = handle_rpc(&rt, &mut state, &mut lines, &mut out, "workspace.get", json!({})).unwrap();
        let ws_val = res["workspace"].clone();
        assert_eq!(ws_val["webhookChannels"][0]["secret"], json!(models::WORKSPACE_SECRET_MASK));
        assert_eq!(ws_val["webhookChannels"][1]["secret"], json!("{{secret.whRef}}"));
        assert_eq!(
            ws_val["projects"][0]["dbConnections"][0]["password"],
            json!(models::WORKSPACE_SECRET_MASK)
        );
        assert_eq!(
            ws_val["projects"][0]["flows"][0]["nodes"][0]["notify"]["inlineSecret"],
            json!(models::WORKSPACE_SECRET_MASK)
        );

        let mut empty_lines = BufReader::new(std::io::Cursor::new("")).lines();
        let mut out2 = Vec::new();
        handle_rpc(
            &rt,
            &mut state,
            &mut empty_lines,
            &mut out2,
            "workspace.save",
            json!({ "workspace": ws_val }),
        )
        .unwrap();
        assert_eq!(state.workspace.webhook_channels[0].secret, "wh-secret-plain");
        assert_eq!(state.workspace.projects[0].db_connections[0].password, "db-pass-plain");
        assert_eq!(
            state.workspace.projects[0].flows[0].nodes[0]
                .notify
                .as_ref()
                .unwrap()
                .inline_secret,
            "inline-plain"
        );
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn engine_tick_marks_schedule_failed_when_tunnel_resolution_fails() {
        let data_dir = std::env::temp_dir().join(format!("orbit-tick-egress-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        let flow = FunctionalFlow {
            id: "flow-cron-e".to_string(),
            name: "cron egress".to_string(),
            default_egress_server_id: Some("srv-down".to_string()),
            nodes: vec![models::FlowNode {
                id: "n1".to_string(),
                key: "wait".to_string(),
                kind: "delay".to_string(),
                title: "wait".to_string(),
                delay: Some(models::DelayNodeConfig {
                    delay_ms: "10".to_string(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        state.workspace.projects[0].flows.push(flow);
        state.workspace.projects[0].schedules.push(models::FlowScheduleSpec {
            id: "sched-e".to_string(),
            name: "every min".to_string(),
            enabled: true,
            flow_id: "flow-cron-e".to_string(),
            environment_id: None,
            cron_expr: "* * * * *".to_string(),
            ..Default::default()
        });
        state.save_workspace().unwrap();

        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mock_err = "{\"jsonrpc\":\"2.0\",\"id\":\"eng-1\",\"error\":{\"code\":-1,\"message\":\"tunnel unavailable\"}}\n";
        let mut lines = BufReader::new(std::io::Cursor::new(mock_err)).lines();
        let mut out = Vec::new();
        let res = handle_rpc(&rt, &mut state, &mut lines, &mut out, "engine.tick", json!({})).unwrap();
        assert_eq!(res["schedulesUpdated"], json!(true));
        let sched = &state.workspace.projects[0].schedules[0];
        assert_eq!(sched.last_status.as_deref(), Some("failed"));
        assert!(sched
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("tunnel unavailable"));
        assert_eq!(state.latest_flow_runs["flow-cron-e"].status, "failed");
        assert!(state.flow_runs.is_empty());
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn api_runs_and_flow_runs_prune_lru_completed_keeping_running() {
        let data_dir = std::env::temp_dir().join(format!("orbit-lru-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());

        for i in 0..55 {
            let rid = format!("arun-{}", i);
            let (tx, _rx) = watch::channel(false);
            state.api_runs.insert(
                rid.clone(),
                (
                    Arc::new(Mutex::new(ApiRunSnapshot {
                        run_id: rid.clone(),
                        status: "completed".to_string(),
                        started_at: Utc::now().to_rfc3339(),
                        finished_at: Some(Utc::now().to_rfc3339()),
                        error: None,
                        output: None,
                        sent_request: None,
                    })),
                    tx,
                ),
            );
            state.touch_api_run(&rid);
        }
        for i in 0..2 {
            let rid = format!("arun-live-{}", i);
            let (tx, _rx) = watch::channel(false);
            state.api_runs.insert(
                rid.clone(),
                (
                    Arc::new(Mutex::new(ApiRunSnapshot {
                        run_id: rid.clone(),
                        status: "running".to_string(),
                        started_at: Utc::now().to_rfc3339(),
                        finished_at: None,
                        error: None,
                        output: None,
                        sent_request: None,
                    })),
                    tx,
                ),
            );
            state.touch_api_run(&rid);
        }
        state.touch_api_run("arun-0");
        state.prune_completed_api_runs(MAX_COMPLETED_RUNS);
        assert_eq!(state.api_runs.len(), MAX_COMPLETED_RUNS + 2);
        assert!(state.api_runs.contains_key("arun-0"));
        assert!(state.api_runs.contains_key("arun-live-0"));
        assert!(state.api_runs.contains_key("arun-live-1"));
        for evicted in 1..=5 {
            assert!(!state.api_runs.contains_key(&format!("arun-{}", evicted)));
        }

        for i in 0..55 {
            let rid = format!("frun-{}", i);
            let (tx, _rx) = watch::channel(false);
            state.flow_runs.insert(
                rid.clone(),
                (
                    Arc::new(Mutex::new(FlowRunSnapshot {
                        run_id: rid.clone(),
                        flow_id: format!("f-{}", i),
                        mode: "full".to_string(),
                        status: "passed".to_string(),
                        started_at: Utc::now().to_rfc3339(),
                        finished_at: Some(Utc::now().to_rfc3339()),
                        error: None,
                        context: FlowContext::default(),
                        node_states: HashMap::new(),
                        edge_states: HashMap::new(),
                        notifications: vec![],
                        trigger: "manual".to_string(),
                        env_name: "local".to_string(),
                        iterations: vec![],
                    })),
                    tx,
                ),
            );
            state.touch_flow_run(&rid);
        }
        for i in 0..2 {
            let rid = format!("frun-live-{}", i);
            let (tx, _rx) = watch::channel(false);
            state.flow_runs.insert(
                rid.clone(),
                (
                    Arc::new(Mutex::new(FlowRunSnapshot {
                        run_id: rid.clone(),
                        flow_id: format!("f-live-{}", i),
                        mode: "full".to_string(),
                        status: "running".to_string(),
                        started_at: Utc::now().to_rfc3339(),
                        finished_at: None,
                        error: None,
                        context: FlowContext::default(),
                        node_states: HashMap::new(),
                        edge_states: HashMap::new(),
                        notifications: vec![],
                        trigger: "manual".to_string(),
                        env_name: "local".to_string(),
                        iterations: vec![],
                    })),
                    tx,
                ),
            );
            state.touch_flow_run(&rid);
        }
        state.touch_flow_run("frun-0");
        state.prune_completed_flow_runs(MAX_COMPLETED_RUNS);
        assert_eq!(state.flow_runs.len(), MAX_COMPLETED_RUNS + 2);
        assert!(state.flow_runs.contains_key("frun-0"));
        assert!(state.flow_runs.contains_key("frun-live-0"));
        assert!(state.flow_runs.contains_key("frun-live-1"));
        for evicted in 1..=5 {
            assert!(!state.flow_runs.contains_key(&format!("frun-{}", evicted)));
        }
        let _ = std::fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn flow_export_report_writes_to_data_dir_reports_and_returns_open_path() {
        let data_dir = std::env::temp_dir().join(format!("orbit-rpc-export-{}", Uuid::new_v4()));
        let mut state = EngineState::new(data_dir.clone());
        let flow = FunctionalFlow {
            id: "f-exp".to_string(),
            name: "export-flow".to_string(),
            nodes: vec![],
            edges: vec![],
            ..Default::default()
        };
        state.workspace.projects[0].flows.push(flow.clone());
        state.latest_flow_runs.insert(
            flow.id.clone(),
            FlowRunSnapshot {
                run_id: "r-exp-1".to_string(),
                flow_id: flow.id.clone(),
                mode: "full".to_string(),
                status: "passed".to_string(),
                started_at: Utc::now().to_rfc3339(),
                finished_at: Some(Utc::now().to_rfc3339()),
                error: None,
                context: FlowContext::default(),
                node_states: HashMap::new(),
                edge_states: HashMap::new(),
                notifications: vec![],
                trigger: "manual".to_string(),
                env_name: "local".to_string(),
                iterations: vec![],
            },
        );
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let mut lines = BufReader::new(std::io::Cursor::new("")).lines();
        let mut out = Vec::new();
        let project_id = state.workspace.projects[0].id.clone();
        let res = handle_rpc(
            &rt,
            &mut state,
            &mut lines,
            &mut out,
            "flow.exportReport",
            json!({
                "projectId": project_id,
                "flowId": flow.id,
                "runId": "r-exp-1",
                "format": "html"
            }),
        )
        .unwrap();
        let saved = res["savedPath"].as_str().unwrap();
        let open_path = res["openPath"].as_str().unwrap();
        assert_eq!(saved, open_path);
        let canon_reports = std::fs::canonicalize(data_dir.join("reports")).unwrap();
        assert!(Path::new(open_path).starts_with(&canon_reports));
        assert!(Path::new(open_path).is_file());
        let _ = std::fs::remove_dir_all(&data_dir);
    }
}
