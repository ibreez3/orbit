use crate::flow_runner;
use crate::models::{FlowContext, FunctionalFlow, TestProject, WorkspaceState};
use crate::report;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use uuid::Uuid;

fn default_data_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("ORBIT_PLUGIN_DATA_DIR") {
        if !env_dir.trim().is_empty() {
            return PathBuf::from(env_dir);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(candidate) = exe
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .map(|plugins_dir| plugins_dir.join(".data").join("com.orbit.testing"))
        {
            if candidate.exists() {
                return candidate;
            }
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("orbit")
        .join("plugins")
        .join(".data")
        .join("com.orbit.testing")
}

fn print_usage() {
    println!(
        "Hostwren Testing Engine CLI\n\n\
         用法:\n\
           orbit-testing-engine list [--data-dir <dir>]\n\
           orbit-testing-engine run --flow <id_or_name> [--project <id_or_name>] [--env <id_or_name>] [--dataset <file.csv|file.json>] [--var KEY=VAL ...] [--report-md <path>] [--report-html <path>] [--junit <path>] [--data-dir <dir>]\n\
           orbit-testing-engine help"
    );
}

fn load_ws(data_dir: &Path) -> WorkspaceState {
    let path = data_dir.join("workspace.json");
    let mut ws = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<WorkspaceState>(&b).ok())
        .unwrap_or_else(WorkspaceState::seed_default);
    ws.normalize_and_migrate();
    ws
}

fn find_project<'a>(ws: &'a WorkspaceState, query: Option<&str>) -> Option<&'a TestProject> {
    if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        return ws
            .projects
            .iter()
            .find(|p| p.id == q || p.name == q)
            .or_else(|| ws.projects.iter().find(|p| p.name.contains(q)));
    }
    ws.active_project()
}

fn find_flow<'a>(proj: &'a TestProject, query: &str) -> Option<&'a FunctionalFlow> {
    let q = query.trim();
    proj.flows
        .iter()
        .find(|f| f.id == q || f.name == q)
        .or_else(|| proj.flows.iter().find(|f| f.name.contains(q)))
}

fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        i += 1;
    }
    None
}

fn parse_vars(args: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--var" {
            if let Some(pair) = args.get(i + 1) {
                if let Some((k, v)) = pair.split_once('=') {
                    out.push((k.trim().to_string(), v.to_string()));
                }
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    out
}

pub fn maybe_run_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first()?.as_str();
    match cmd {
        "help" | "--help" | "-h" => {
            print_usage();
            Some(0)
        }
        "list" => Some(cmd_list(&args[1..])),
        "run" => Some(cmd_run(&args[1..])),
        _ => {
            eprintln!("未知子命令: {}", cmd);
            print_usage();
            Some(2)
        }
    }
}

fn cmd_list(args: &[String]) -> i32 {
    let data_dir = parse_flag_value(args, "--data-dir")
        .map(PathBuf::from)
        .unwrap_or_else(default_data_dir);
    let ws = load_ws(&data_dir);
    println!("数据目录: {}", data_dir.display());
    for proj in &ws.projects {
        println!("\n项目: {} (id={})", proj.name, proj.id);
        println!("  环境 ({}):", proj.environments.len());
        for env in &proj.environments {
            println!("    - {} (id={})", env.name, env.id);
        }
        println!("  编排 ({}):", proj.flows.len());
        for flow in &proj.flows {
            println!("    - {} (id={}, 节点={})", flow.name, flow.id, flow.nodes.len());
        }
    }
    0
}

fn validate_cli_egress(
    flow: &FunctionalFlow,
    project: &TestProject,
    webhook_channels: &[crate::models::WebhookChannel],
) -> anyhow::Result<()> {
    let needed = flow_runner::collect_needed_egress_server_ids(flow, project, webhook_channels);
    if !needed.is_empty() {
        let mut ids: Vec<String> = needed.into_iter().collect();
        ids.sort();
        anyhow::bail!(
            "CLI 模式无法建立 Hostwren SSH 出口隧道，以下服务器不可达: {}",
            ids.join(", ")
        );
    }
    Ok(())
}

fn build_cli_allowed_upload_dirs(data_dir: &Path, ws: &WorkspaceState) -> Vec<PathBuf> {
    let mut dirs = vec![data_dir.to_path_buf()];
    for raw in &ws.allowed_upload_dirs {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            dirs.push(PathBuf::from(trimmed));
        }
    }
    dirs
}

fn cmd_run(args: &[String]) -> i32 {
    let Some(flow_query) = parse_flag_value(args, "--flow") else {
        eprintln!("缺少必填参数 --flow <id_or_name>");
        print_usage();
        return 2;
    };
    let project_query = parse_flag_value(args, "--project");
    let env_query = parse_flag_value(args, "--env");
    let dataset_path = parse_flag_value(args, "--dataset");
    let report_md = parse_flag_value(args, "--report-md");
    let report_html = parse_flag_value(args, "--report-html");
    let junit_path = parse_flag_value(args, "--junit");
    let var_overrides = parse_vars(args);
    let data_dir = parse_flag_value(args, "--data-dir")
        .map(PathBuf::from)
        .unwrap_or_else(default_data_dir);

    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("初始化异步运行时失败: {}", e);
            return 1;
        }
    };
    let ws = load_ws(&data_dir);
    let (project, flow) = if let Some(pq) = project_query.as_deref() {
        let Some(p) = find_project(&ws, Some(pq)) else {
            eprintln!("未找到项目: {}", pq);
            return 1;
        };
        let Some(f) = find_flow(p, &flow_query) else {
            eprintln!("项目「{}」中未找到编排: {}", p.name, flow_query);
            return 1;
        };
        (p.clone(), f.clone())
    } else {
        let found = ws
            .projects
            .iter()
            .find_map(|p| find_flow(p, &flow_query).map(|f| (p.clone(), f.clone())));
        let Some(pair) = found else {
            eprintln!("未找到编排: {}", flow_query);
            return 1;
        };
        pair
    };

    if let Err(e) = flow_runner::validate_flow_with_project(&flow, &project) {
        eprintln!("编排校验失败: {}", e);
        return 1;
    }
    if let Err(e) = validate_cli_egress(&flow, &project, &ws.webhook_channels) {
        eprintln!("出口隧道校验失败: {}", e);
        return 1;
    }

    let selected_env = env_query
        .as_deref()
        .and_then(|eq| {
            project
                .environments
                .iter()
                .find(|e| e.id == eq || e.name == eq || e.name.contains(eq))
        })
        .or_else(|| {
            project
                .active_environment_id
                .as_deref()
                .and_then(|id| project.environments.iter().find(|e| e.id == id))
        })
        .or_else(|| project.environments.first());
    let env_name = selected_env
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
    for (k, v) in var_overrides {
        env_map.insert(k, v);
    }

    let mut inputs_map = HashMap::new();
    for kv in &flow.inputs {
        if kv.enabled && !kv.key.trim().is_empty() {
            inputs_map.insert(kv.key.trim().to_string(), serde_json::Value::String(kv.value.clone()));
        }
    }

    let dataset_rows = if let Some(ds_path) = dataset_path {
        let raw = match std::fs::read_to_string(&ds_path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("读取数据集文件失败 ({}): {}", ds_path, e);
                return 1;
            }
        };
        let fmt = if ds_path.to_ascii_lowercase().ends_with(".json") {
            "json"
        } else {
            "csv"
        };
        match report::parse_dataset_rows(fmt, &raw) {
            Ok(rows) => rows,
            Err(e) => {
                eprintln!("解析数据集失败: {}", e);
                return 1;
            }
        }
    } else {
        vec![]
    };
    let mode = if dataset_rows.is_empty() {
        "full".to_string()
    } else {
        "dataset".to_string()
    };

    let base_ctx = FlowContext {
        env: env_map,
        inputs: inputs_map,
        ..Default::default()
    };
    let run_id = format!("cli-{}", Uuid::new_v4());
    let (initial, scope_ids) = match flow_runner::prepare_initial_snapshot(
        run_id,
        &flow,
        &mode,
        None,
        base_ctx,
        None,
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("初始化运行快照失败: {}", e);
            return 1;
        }
    };
    let state = Arc::new(Mutex::new(initial));
    let (_tx, rx) = watch::channel(false);
    let meta = flow_runner::FlowMeta {
        project_id: project.id.clone(),
        project_name: project.name.clone(),
        env_name: env_name.clone(),
        trigger: "cli".to_string(),
        project_defaults: Some(project.clone()),
        all_flows: project.flows.clone(),
        dataset_rows,
        host_invoker: None,
        sub_flow_depth: 0,
        js_singleflight: crate::http_exec::JsSingleflight::default(),
        sub_flow_observer: None,
        allowed_upload_dirs: build_cli_allowed_upload_dirs(&data_dir, &ws),
    };
    let data_dir_c = data_dir.clone();
    println!("开始执行: 项目={} / 编排={} / 环境={} / 模式={}", project.name, flow.name, env_name, mode);
    rt.block_on(flow_runner::run_flow_task(
        flow.clone(),
        meta,
        project.requests.clone(),
        project.scripts.clone(),
        ws.global_scripts.clone(),
        ws.webhook_channels.clone(),
        HashMap::new(),
        mode,
        None,
        scope_ids,
        state.clone(),
        rx,
        move |snap| {
            if snap.status != "running" {
                let _ = report::archive_flow_run(&data_dir_c, snap, 30);
            }
        },
    ));

    let final_snap = state.lock().unwrap().clone();
    let mut passed = 0usize;
    let mut failed = 0usize;
    for node in &flow.nodes {
        if node.kind == "parallel_group" {
            continue;
        }
        if let Some(st) = final_snap.node_states.get(&node.id) {
            if st.status == "passed" {
                passed += 1;
            } else if st.status == "failed" {
                failed += 1;
            }
            let err_suffix = st
                .error
                .as_deref()
                .map(|e| format!(" | {}", e))
                .unwrap_or_default();
            println!(
                "  [{}] {} ({}) - {} ms{}",
                st.status.to_uppercase(),
                node.key,
                node.title,
                st.duration_ms,
                err_suffix
            );
        }
    }
    println!(
        "执行完成: status={} (通过 {} / 失败 {})",
        final_snap.status, passed, failed
    );

    if let Some(p) = report_md {
        let md = report::build_markdown_report(&project.name, &flow, &final_snap);
        if let Err(e) = std::fs::write(&p, md) {
            eprintln!("写入 Markdown 报告失败 ({}): {}", p, e);
        } else {
            println!("Markdown 报告已保存: {}", p);
        }
    }
    if let Some(p) = report_html {
        let html = report::build_html_report(&project.name, &flow, &final_snap);
        if let Err(e) = std::fs::write(&p, html) {
            eprintln!("写入 HTML 报告失败 ({}): {}", p, e);
        } else {
            println!("HTML 报告已保存: {}", p);
        }
    }
    if let Some(p) = junit_path {
        let xml = report::build_junit_xml(&project.name, &flow, &final_snap);
        if let Err(e) = std::fs::write(&p, xml) {
            eprintln!("写入 JUnit XML 报告失败 ({}): {}", p, e);
        } else {
            println!("JUnit XML 报告已保存: {}", p);
        }
    }

    if final_snap.status == "passed" {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{
        ApiRequestSpec, DbConnectionSpec, DbNodeConfig, FlowNode, NotifyNodeConfig,
        RequestSettings, WebhookChannel,
    };

    #[test]
    fn validate_cli_egress_rejects_any_tunnel_dependency() {
        let empty_flow = FunctionalFlow {
            id: "f0".to_string(),
            name: "local".to_string(),
            ..Default::default()
        };
        let mut proj = TestProject::default();
        assert!(validate_cli_egress(&empty_flow, &proj, &[]).is_ok());

        let mut def_flow = empty_flow.clone();
        def_flow.default_egress_server_id = Some("srv-def".to_string());
        assert!(validate_cli_egress(&def_flow, &proj, &[])
            .unwrap_err()
            .to_string()
            .contains("srv-def"));

        let api_flow = FunctionalFlow {
            id: "f-api".to_string(),
            name: "api".to_string(),
            nodes: vec![FlowNode {
                id: "n1".to_string(),
                key: "k1".to_string(),
                kind: "api_step".to_string(),
                title: "api".to_string(),
                request: Some(ApiRequestSpec {
                    settings: RequestSettings {
                        egress_server_id: Some("srv-api".to_string()),
                        ..Default::default()
                    },
                    ..ApiRequestSpec::default_with_id("r1".to_string(), "r1")
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_cli_egress(&api_flow, &proj, &[])
            .unwrap_err()
            .to_string()
            .contains("srv-api"));

        proj.db_connections.push(DbConnectionSpec {
            id: "db1".to_string(),
            egress_server_id: Some("srv-db".to_string()),
            ..Default::default()
        });
        let db_flow = FunctionalFlow {
            id: "f-db".to_string(),
            name: "db".to_string(),
            nodes: vec![FlowNode {
                id: "n2".to_string(),
                key: "k2".to_string(),
                kind: "db_query".to_string(),
                title: "db".to_string(),
                db: Some(DbNodeConfig {
                    connection_id: Some("db1".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_cli_egress(&db_flow, &proj, &[])
            .unwrap_err()
            .to_string()
            .contains("srv-db"));

        let channels = vec![WebhookChannel {
            id: "ch1".to_string(),
            egress_server_id: Some("srv-wh".to_string()),
            ..Default::default()
        }];
        let wh_flow = FunctionalFlow {
            id: "f-wh".to_string(),
            name: "wh".to_string(),
            nodes: vec![FlowNode {
                id: "n3".to_string(),
                key: "k3".to_string(),
                kind: "webhook_notify".to_string(),
                title: "wh".to_string(),
                notify: Some(NotifyNodeConfig {
                    channel_id: Some("ch1".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(validate_cli_egress(&wh_flow, &proj, &channels)
            .unwrap_err()
            .to_string()
            .contains("srv-wh"));
    }
}
