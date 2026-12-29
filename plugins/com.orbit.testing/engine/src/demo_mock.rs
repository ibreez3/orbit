use crate::models::{
    ApiRequestSpec, AssertionRule, AuthConfig, FlowEdge, FlowNode, FunctionalFlow, KeyValueItem,
    NodePos, PollingPolicy, RequestSettings,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use uuid::Uuid;

#[derive(Default)]
pub struct DemoCounters {
    pub org_hits: HashMap<String, u32>,
    pub precheck_hits: u32,
    pub deploy_hits: u32,
    pub status_polls: HashMap<String, u32>,
    pub init_hits: u32,
    pub fail_fast_deploys: HashMap<String, bool>,
}

pub struct DemoServer {
    pub base_url: String,
    #[cfg_attr(not(test), allow(dead_code))]
    pub counters: Arc<Mutex<DemoCounters>>,
}

impl DemoServer {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let counters = Arc::new(Mutex::new(DemoCounters::default()));
        let counters_bg = counters.clone();
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let c = counters_bg.clone();
                        tokio::spawn(async move {
                            let _ = handle_conn(stream, c).await;
                        });
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            base_url: format!("http://127.0.0.1:{}", port),
            counters,
        })
    }
}

async fn handle_conn(mut stream: TcpStream, counters: Arc<Mutex<DemoCounters>>) -> anyhow::Result<()> {
    let mut buf = vec![0u8; 65_536];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let raw = String::from_utf8_lossy(&buf[..n]);
    let (head, initial_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let mut lines = head.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body_bytes = initial_body.as_bytes().to_vec();
    while body_bytes.len() < content_len {
        let mut extra = vec![0u8; 4096];
        let m = stream.read(&mut extra).await?;
        if m == 0 {
            break;
        }
        body_bytes.extend_from_slice(&extra[..m]);
    }
    let body_str = String::from_utf8_lossy(&body_bytes);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    let (status, payload) = match (method, path) {
        ("GET", p) if p.starts_with("/api/org/") => {
            let part = p.trim_start_matches("/api/org/").to_string();
            let delay_ms = match part.as_str() {
                "a" => 40,
                "b" => 70,
                "c" => 55,
                "d" => 95,
                "e" => 60,
                _ => 30,
            };
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            let mut c = counters.lock().unwrap();
            *c.org_hits.entry(part.clone()).or_insert(0) += 1;
            (
                200,
                json!({
                    "code": 0,
                    "data": {
                        "part": part,
                        "cert": format!("cert-{}", part),
                        "peerPort": 7050 + part.bytes().next().unwrap_or(97) as u16 - 96
                    }
                }),
            )
        }
        ("POST", "/api/precheck") => {
            let parsed: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);
            let mut c = counters.lock().unwrap();
            c.precheck_hits += 1;
            let certs = ["a", "b", "c", "d", "e"]
                .iter()
                .all(|k| parsed.get(*k).and_then(Value::as_str).map(|s| !s.is_empty()).unwrap_or(false));
            if certs {
                (200, json!({ "code": 0, "data": { "ready": true, "precheckToken": "chk-ok" } }))
            } else {
                (400, json!({ "code": 400, "message": "缺少前置组织证书参数" }))
            }
        }
        ("POST", "/api/chain/deploy") => {
            let parsed: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);
            let mut c = counters.lock().unwrap();
            c.deploy_hits += 1;
            let token = parsed.get("precheckToken").and_then(Value::as_str).unwrap_or("");
            let chain_name = parsed.get("chainName").and_then(Value::as_str).unwrap_or("");
            let fail_fast = parsed.get("simulateFailFast").and_then(Value::as_str).unwrap_or("false") == "true"
                || parsed.get("simulateFailFast").and_then(Value::as_bool).unwrap_or(false);
            if token != "chk-ok" || chain_name.is_empty() {
                (400, json!({ "code": 400, "message": "前置校验未通过或缺少 chainName" }))
            } else {
                let deploy_id = format!("dep-{}", &Uuid::new_v4().to_string()[..8]);
                c.fail_fast_deploys.insert(deploy_id.clone(), fail_fast);
                (200, json!({ "code": 0, "data": { "deployId": deploy_id, "chainName": chain_name, "status": "DEPLOYING" } }))
            }
        }
        ("GET", "/api/chain/status") => {
            let deploy_id = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("deployId="))
                .unwrap_or("")
                .to_string();
            let mut c = counters.lock().unwrap();
            let count = {
                let entry = c.status_polls.entry(deploy_id.clone()).or_insert(0);
                *entry += 1;
                *entry
            };
            let hit_fail = c.fail_fast_deploys.get(&deploy_id).copied().unwrap_or(false);
            if hit_fail {
                (200, json!({ "code": 0, "data": { "deployId": deploy_id, "status": "FAILED", "reason": "模拟节点镜像拉取失败" } }))
            } else if count < 3 {
                (200, json!({ "code": 0, "data": { "deployId": deploy_id, "status": "DEPLOYING", "attempt": count } }))
            } else {
                (200, json!({ "code": 0, "data": { "deployId": deploy_id, "status": "RUNNING", "rpcEndpoint": format!("http://rpc.{}.local:8545", deploy_id), "attempt": count } }))
            }
        }
        ("POST", "/api/chain/init-channel") => {
            let parsed: Value = serde_json::from_str(&body_str).unwrap_or(Value::Null);
            let mut c = counters.lock().unwrap();
            c.init_hits += 1;
            let rpc = parsed.get("rpcEndpoint").and_then(Value::as_str).unwrap_or("");
            let chain_name = parsed.get("chainName").and_then(Value::as_str).unwrap_or("");
            if rpc.is_empty() || chain_name.is_empty() {
                (400, json!({ "code": 400, "message": "缺少 rpcEndpoint 或 chainName" }))
            } else {
                (200, json!({ "code": 0, "data": { "channel": "biz-main", "chainName": chain_name, "rpcEndpoint": rpc, "ready": true } }))
            }
        }
        _ => (404, json!({ "code": 404, "message": "not found" })),
    };

    let body = serde_json::to_string(&payload)?;
    let status_text = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let response = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status,
        status_text,
        body.len(),
        body
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

pub fn build_consortium_flow(base_url: &str, poll_interval_ms: u64) -> FunctionalFlow {
    let flow_id = format!("flow-consortium-{}", &Uuid::new_v4().to_string()[..8]);
    let group_id = format!("grp-{}", &Uuid::new_v4().to_string()[..8]);
    let f_id = format!("node-f-{}", &Uuid::new_v4().to_string()[..6]);
    let g_id = format!("node-g-{}", &Uuid::new_v4().to_string()[..6]);
    let h_id = format!("node-h-{}", &Uuid::new_v4().to_string()[..6]);
    let i_id = format!("node-i-{}", &Uuid::new_v4().to_string()[..6]);

    let mut nodes = vec![FlowNode {
        id: group_id.clone(),
        key: "prep_group".to_string(),
        parent_id: None,
        kind: "parallel_group".to_string(),
        title: "并行准备组 (a..e)".to_string(),
        position: NodePos { x: 40.0, y: 60.0 },
        width: Some(280.0),
        height: Some(500.0),
        max_concurrency: Some(5),
        failure_policy: Some("fail_fast".to_string()),
        ref_request_id: None,
        request: None,
        notify: None,
        delay: None,
        sub_flow: None,
        ssh: None,
        db: None,
        polling: PollingPolicy::default(),
        for_each: crate::models::ForEachPolicy::default(),
    }];

    for (idx, part) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        nodes.push(FlowNode {
            id: format!("node-{}-{}", part, &Uuid::new_v4().to_string()[..6]),
            key: (*part).to_string(),
            parent_id: Some(group_id.clone()),
            kind: "api_step".to_string(),
            title: format!("获取组织 {} 证书", part.to_uppercase()),
            position: NodePos {
                x: 18.0,
                y: 56.0 + (idx as f64) * 86.0,
            },
            width: Some(244.0),
            height: Some(74.0),
            max_concurrency: None,
            failure_policy: None,
            ref_request_id: None,
            request: Some(ApiRequestSpec {
                id: format!("inline-{}-{}", part, Uuid::new_v4()),
                name: format!("接口 {}", part),
                folder: String::new(),
                method: "GET".to_string(),
                url: format!("{}/api/org/{}", base_url, part),
                params: vec![],
                headers: vec![],
                body_mode: "none".to_string(),
                body_text: String::new(),
                body_form: vec![],
                auth: AuthConfig::default(),
                assertions: vec![AssertionRule {
                    id: format!("as-{}-1", part),
                    enabled: true,
                    source: "json".to_string(),
                    path: "code".to_string(),
                    operator: "eq".to_string(),
                    expected: "0".to_string(),
                }],
                extractors: vec![],
                pre_script: String::new(),
                post_script: String::new(),
                source_key: None,
                settings: RequestSettings::default(),
            }),
            notify: None,
            delay: None,
            sub_flow: None,
            ssh: None,
            db: None,
            polling: PollingPolicy::default(),
            for_each: crate::models::ForEachPolicy::default(),
        });
    }

    nodes.push(FlowNode {
        id: f_id.clone(),
        key: "f".to_string(),
        parent_id: None,
        kind: "api_step".to_string(),
        title: "前置校验门禁".to_string(),
        position: NodePos { x: 390.0, y: 230.0 },
        width: Some(250.0),
        height: Some(112.0),
        max_concurrency: None,
        failure_policy: None,
        ref_request_id: None,
        request: Some(ApiRequestSpec {
            id: format!("inline-f-{}", Uuid::new_v4()),
            name: "接口 f".to_string(),
            folder: String::new(),
            method: "POST".to_string(),
            url: format!("{}/api/precheck", base_url),
            params: vec![],
            headers: vec![],
            body_mode: "json".to_string(),
            body_text: serde_json::to_string_pretty(&json!({
                "a": "{{steps.a.body.data.cert}}",
                "b": "{{steps.b.body.data.cert}}",
                "c": "{{steps.c.body.data.cert}}",
                "d": "{{steps.d.body.data.cert}}",
                "e": "{{steps.e.body.data.cert}}"
            }))
            .unwrap(),
            body_form: vec![],
            auth: AuthConfig::default(),
            assertions: vec![AssertionRule {
                id: "as-f-ready".to_string(),
                enabled: true,
                source: "json".to_string(),
                path: "data.ready".to_string(),
                operator: "eq".to_string(),
                expected: "true".to_string(),
            }],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: RequestSettings::default(),
        }),
        notify: None,
        delay: None,
        sub_flow: None,
        ssh: None,
        db: None,
        polling: PollingPolicy::default(),
        for_each: crate::models::ForEachPolicy::default(),
    });

    nodes.push(FlowNode {
        id: g_id.clone(),
        key: "g".to_string(),
        parent_id: None,
        kind: "api_step".to_string(),
        title: "部署联盟链".to_string(),
        position: NodePos { x: 700.0, y: 230.0 },
        width: Some(250.0),
        height: Some(112.0),
        max_concurrency: None,
        failure_policy: None,
        ref_request_id: None,
        request: Some(ApiRequestSpec {
            id: format!("inline-g-{}", Uuid::new_v4()),
            name: "接口 g".to_string(),
            folder: String::new(),
            method: "POST".to_string(),
            url: format!("{}/api/chain/deploy", base_url),
            params: vec![],
            headers: vec![],
            body_mode: "json".to_string(),
            body_text: serde_json::to_string_pretty(&json!({
                "chainName": "{{inputs.chainName}}",
                "simulateFailFast": "{{inputs.simulateFailFast}}",
                "precheckToken": "{{steps.f.body.data.precheckToken}}",
                "certs": [
                    "{{steps.a.body.data.cert}}",
                    "{{steps.b.body.data.cert}}",
                    "{{steps.c.body.data.cert}}",
                    "{{steps.d.body.data.cert}}",
                    "{{steps.e.body.data.cert}}"
                ]
            }))
            .unwrap(),
            body_form: vec![],
            auth: AuthConfig::default(),
            assertions: vec![AssertionRule {
                id: "as-g-id".to_string(),
                enabled: true,
                source: "json".to_string(),
                path: "data.deployId".to_string(),
                operator: "not_empty".to_string(),
                expected: String::new(),
            }],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: RequestSettings::default(),
        }),
        notify: None,
        delay: None,
        sub_flow: None,
        ssh: None,
        db: None,
        polling: PollingPolicy::default(),
        for_each: crate::models::ForEachPolicy::default(),
    });

    nodes.push(FlowNode {
        id: h_id.clone(),
        key: "h".to_string(),
        parent_id: None,
        kind: "api_step".to_string(),
        title: "定时探测链状态".to_string(),
        position: NodePos { x: 1010.0, y: 222.0 },
        width: Some(260.0),
        height: Some(128.0),
        max_concurrency: None,
        failure_policy: None,
        ref_request_id: None,
        request: Some(ApiRequestSpec {
            id: format!("inline-h-{}", Uuid::new_v4()),
            name: "接口 h".to_string(),
            folder: String::new(),
            method: "GET".to_string(),
            url: format!("{}/api/chain/status", base_url),
            params: vec![KeyValueItem {
                id: "kv-h-dep".to_string(),
                enabled: true,
                key: "deployId".to_string(),
                value: "{{steps.g.body.data.deployId}}".to_string(),
                description: "来自部署接口 g".to_string(),
            }],
            headers: vec![],
            body_mode: "none".to_string(),
            body_text: String::new(),
            body_form: vec![],
            auth: AuthConfig::default(),
            assertions: vec![],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: RequestSettings::default(),
        }),
        notify: None,
        delay: None,
        sub_flow: None,
        ssh: None,
        db: None,
        polling: PollingPolicy {
            enabled: true,
            interval_ms: poll_interval_ms,
            max_attempts: 10,
            max_duration_ms: 60_000,
            until_assertions: vec![AssertionRule {
                id: "until-h-run".to_string(),
                enabled: true,
                source: "json".to_string(),
                path: "data.status".to_string(),
                operator: "eq".to_string(),
                expected: "RUNNING".to_string(),
            }],
            fail_fast_assertions: vec![AssertionRule {
                id: "ff-h-fail".to_string(),
                enabled: true,
                source: "json".to_string(),
                path: "data.status".to_string(),
                operator: "eq".to_string(),
                expected: "FAILED".to_string(),
            }],
        },
        for_each: crate::models::ForEachPolicy::default(),
    });

    nodes.push(FlowNode {
        id: i_id.clone(),
        key: "i".to_string(),
        parent_id: None,
        kind: "api_step".to_string(),
        title: "初始化业务通道".to_string(),
        position: NodePos { x: 1330.0, y: 230.0 },
        width: Some(250.0),
        height: Some(112.0),
        max_concurrency: None,
        failure_policy: None,
        ref_request_id: None,
        request: Some(ApiRequestSpec {
            id: format!("inline-i-{}", Uuid::new_v4()),
            name: "接口 i".to_string(),
            folder: String::new(),
            method: "POST".to_string(),
            url: format!("{}/api/chain/init-channel", base_url),
            params: vec![],
            headers: vec![],
            body_mode: "json".to_string(),
            body_text: serde_json::to_string_pretty(&json!({
                "chainName": "{{inputs.chainName}}",
                "rpcEndpoint": "{{steps.h.body.data.rpcEndpoint}}"
            }))
            .unwrap(),
            body_form: vec![],
            auth: AuthConfig::default(),
            assertions: vec![AssertionRule {
                id: "as-i-ready".to_string(),
                enabled: true,
                source: "json".to_string(),
                path: "data.ready".to_string(),
                operator: "eq".to_string(),
                expected: "true".to_string(),
            }],
            extractors: vec![],
            pre_script: String::new(),
            post_script: String::new(),
            source_key: None,
            settings: RequestSettings::default(),
        }),
        notify: None,
        delay: None,
        sub_flow: None,
        ssh: None,
        db: None,
        polling: PollingPolicy::default(),
        for_each: crate::models::ForEachPolicy::default(),
    });

    let edges = vec![
        FlowEdge {
            id: format!("e-p-f-{}", &Uuid::new_v4().to_string()[..6]),
            source: group_id,
            source_handle: "pass".to_string(),
            target: f_id.clone(),
        },
        FlowEdge {
            id: format!("e-f-g-{}", &Uuid::new_v4().to_string()[..6]),
            source: f_id,
            source_handle: "pass".to_string(),
            target: g_id.clone(),
        },
        FlowEdge {
            id: format!("e-g-h-{}", &Uuid::new_v4().to_string()[..6]),
            source: g_id,
            source_handle: "pass".to_string(),
            target: h_id.clone(),
        },
        FlowEdge {
            id: format!("e-h-i-{}", &Uuid::new_v4().to_string()[..6]),
            source: h_id,
            source_handle: "pass".to_string(),
            target: i_id,
        },
    ];

    FunctionalFlow {
        id: flow_id,
        name: "联盟链部署示例 [a..e]→f→g→h(轮询)→i".to_string(),
        folder: String::new(),
        description: "内置本地模拟服务，演示并行准备组、跨节点取值、条件门禁、定时轮询探测与断点续跑".to_string(),
        default_egress_server_id: None,
        inputs: vec![
            KeyValueItem {
                id: "in-chain-name".to_string(),
                enabled: true,
                key: "chainName".to_string(),
                value: "hostwren-alliance-01".to_string(),
                description: "自定义联盟链名称".to_string(),
            },
            KeyValueItem {
                id: "in-fail-fast".to_string(),
                enabled: true,
                key: "simulateFailFast".to_string(),
                value: "false".to_string(),
                description: "设为 true 可验证接口 h 命中 FAILED 立即中止".to_string(),
            },
        ],
        nodes,
        edges,
        notify_policy: Default::default(),
        cookie_jar_enabled: true,
        dataset_format: "csv".to_string(),
        dataset_text: String::new(),
    }
}
