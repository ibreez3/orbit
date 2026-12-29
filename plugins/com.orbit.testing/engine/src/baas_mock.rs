use crate::template::aes128_cbc_pkcs7_hex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

const MOCK_PUBLIC_KEY: &str = "87b9ddee32d99330";
const MOCK_TOKEN: &str = "baas-jwt-mock-token-2026";
const CLUSTER_HOST_ID: &str = "host-k8s-cluster01";

#[derive(Default)]
struct MockChainRecord {
    chain_id: String,
    chain_name: String,
    namespace_id: String,
    namespace_name: String,
    chain_version: String,
    consensus_type: String,
    enable_tls: bool,
    deploy_type: String,
    remark: String,
    nodes: Vec<Value>,
    custom_configs: Value,
    node_custom_configs: Value,
    early_fail: bool,
    polls: u32,
    created_at_ms: i64,
}

#[derive(Default)]
pub struct BaasMockState {
    chains: HashMap<String, MockChainRecord>,
    used_node_ids: HashSet<String>,
    seq: u32,
}

pub struct BaasMockServer {
    pub base_url: String,
    #[allow(dead_code)]
    pub state: Arc<Mutex<BaasMockState>>,
}

impl BaasMockServer {
    pub async fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let state = Arc::new(Mutex::new(BaasMockState::default()));
        let bg = state.clone();
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let st = bg.clone();
                        tokio::spawn(async move {
                            let _ = handle_conn(stream, st).await;
                        });
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            base_url: format!("http://127.0.0.1:{}", port),
            state,
        })
    }
}

fn envelope_ok(data: Value) -> Value {
    json!({
        "success": true,
        "data": data,
        "errorCode": 0,
        "errorMessage": ""
    })
}

fn envelope_err(code: i64, msg: impl Into<String>) -> Value {
    json!({
        "success": false,
        "data": Value::Null,
        "errorCode": code,
        "errorMessage": msg.into()
    })
}

fn is_valid_node_id(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 11
        && bytes.starts_with(b"node-")
        && bytes[5..].iter().all(|b| b.is_ascii_alphanumeric())
}

fn is_hex(s: &str) -> bool {
    !s.is_empty() && s.len() >= 32 && s.len() % 2 == 0 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn physical_nodes_fixture() -> Vec<Value> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    vec![
        json!({
            "hostId": "host-k8s-node01",
            "nodename": "k8s-node1",
            "nodeUid": "88bd1af8-f359-4d37-836c-53ca83eabadd",
            "presentInCluster": true,
            "arch": "amd64",
            "isControlPlane": false,
            "schedulable": true,
            "deployable": true,
            "disabledReasons": [],
            "checkedAt": now_ms,
            "ip": "10.0.1.11",
            "machineCode": "mc-k8s-01",
            "collectStatus": "collected",
            "message": "采集成功",
            "collectImage": "harbor.bcds.org.cn/library/bcds/baas/agent:latest",
            "collectedAt": now_ms
        }),
        json!({
            "hostId": "host-k8s-node02",
            "nodename": "k8s-node2",
            "nodeUid": "11ac2be9-a418-4c11-941a-72da10fbc112",
            "presentInCluster": true,
            "arch": "amd64",
            "isControlPlane": false,
            "schedulable": true,
            "deployable": true,
            "disabledReasons": [],
            "checkedAt": now_ms,
            "ip": "10.0.1.12",
            "machineCode": "mc-k8s-02",
            "collectStatus": "collected",
            "message": "采集成功",
            "collectImage": "harbor.bcds.org.cn/library/bcds/baas/agent:latest",
            "collectedAt": now_ms
        }),
        json!({
            "hostId": "host-k8s-node03",
            "nodename": "k8s-node3",
            "nodeUid": "22df3cf0-b529-4d22-852b-83eb21ecd223",
            "presentInCluster": true,
            "arch": "amd64",
            "isControlPlane": false,
            "schedulable": true,
            "deployable": true,
            "disabledReasons": [],
            "checkedAt": now_ms,
            "ip": "10.0.1.13",
            "machineCode": "mc-k8s-03",
            "collectStatus": "collected",
            "message": "采集成功",
            "collectImage": "harbor.bcds.org.cn/library/bcds/baas/agent:latest",
            "collectedAt": now_ms
        }),
        json!({
            "hostId": "host-k8s-node04",
            "nodename": "k8s-node4",
            "nodeUid": "33ef4df1-c630-4e33-963c-94fc32fde334",
            "presentInCluster": true,
            "arch": "amd64",
            "isControlPlane": false,
            "schedulable": true,
            "deployable": true,
            "disabledReasons": [],
            "checkedAt": now_ms,
            "ip": "10.0.1.14",
            "machineCode": "mc-k8s-04",
            "collectStatus": "collected",
            "message": "采集成功",
            "collectImage": "harbor.bcds.org.cn/library/bcds/baas/agent:latest",
            "collectedAt": now_ms
        }),
    ]
}

fn k8s_cluster_host() -> Value {
    json!({
        "id": 1,
        "hostId": CLUSTER_HOST_ID,
        "name": "sandbox-k8s-cluster",
        "username": "",
        "ip": "10.0.1.10",
        "port": 6443,
        "password": "",
        "baseDir": "",
        "status": "normal",
        "message": "集群连接正常",
        "accessTime": "2026-12-23T06:00:00Z",
        "createdAt": 1766469600,
        "updatedAt": 1766469600,
        "arch": "amd64,arm64",
        "system": "centos7",
        "resource": "{}",
        "createdBy": "admin",
        "isFreeze": false,
        "deployMode": "k8s",
        "specifyPhysicalNode": true,
        "remark": "协议仿真 K8s 集群",
        "kubeConfigName": "kubeconfig",
        "kubeConfigUri": "local://uploads/mock-kubeconfig",
        "kubeConfigDownloadUrl": "",
        "k8sClusterInfo": {
            "k8sVersion": "v1.29.6",
            "nodeCount": 4,
            "cpuTotal": "32",
            "memoryTotal": "64Gi",
            "storageClasses": ["nfs-client", "nfs-client-delete"],
            "apiServer": "https://10.0.1.10:6443"
        },
        "k8sNamespace": "baas-chain-dev",
        "imageRegistry": "harbor.bcds.org.cn/library/bcds/baas/agent:latest",
        "imagePullSecret": "harbor-regcred",
        "machineCode": "",
        "licenses": []
    })
}

fn bare_metal_hosts() -> Vec<Value> {
    (1..=4)
        .map(|idx| {
            json!({
                "id": 10 + idx,
                "hostId": format!("host-10000{}", idx),
                "name": format!("sandbox-bm-0{}", idx),
                "username": "root",
                "ip": format!("10.0.2.1{}", idx),
                "port": 22,
                "password": "******",
                "baseDir": "/data/baas",
                "status": "normal",
                "message": "Agent 在线",
                "accessTime": "2026-12-23T06:00:00Z",
                "createdAt": 1766469600,
                "updatedAt": 1766469600,
                "arch": "amd64",
                "system": "centos7",
                "resource": "{}",
                "createdBy": "admin",
                "isFreeze": false,
                "deployMode": "auto",
                "specifyPhysicalNode": false,
                "remark": "协议仿真裸金属主机",
                "machineCode": format!("mc-bm-0{}", idx),
                "licenses": []
            })
        })
        .collect()
}

fn licenses_for_host(host_id: &str) -> Vec<Value> {
    let base_id = match host_id {
        "host-k8s-node01" => 201i64,
        "host-k8s-node02" => 202,
        "host-k8s-node03" => 203,
        "host-k8s-node04" => 204,
        "host-100001" => 101,
        "host-100002" => 102,
        "host-100003" => 103,
        "host-100004" => 104,
        _ => 301,
    };
    let mut list = vec![json!({
        "id": base_id,
        "licenseId": format!("LIC-{}", base_id),
        "fileName": format!("license-{}.lic", base_id),
        "licenseType": "universal",
        "verificationType": "offline",
        "isUsed": false,
        "expireAt": 1924905600000i64
    })];
    if host_id == "host-100004" {
        list.push(json!({
            "id": 105,
            "licenseId": "LIC-105",
            "fileName": "license-105-nvp.lic",
            "licenseType": "nvp",
            "verificationType": "offline",
            "isUsed": false,
            "expireAt": 1924905600000i64
        }));
    }
    list.push(json!({
        "id": 999,
        "licenseId": "LIC-TEST-NONE",
        "fileName": "test-none.lic",
        "licenseType": "universal",
        "verificationType": "none",
        "isUsed": false,
        "expireAt": 1924905600000i64
    }));
    list
}

fn validate_deploy_request(body: &Value, state: &BaasMockState) -> Vec<String> {
    let mut errs = Vec::new();
    let pkg_source = body.get("packageSource").and_then(Value::as_str).unwrap_or("");
    if !pkg_source.is_empty() && pkg_source != "2" {
        errs.push(format!("packageSource 仅允许空或 \"2\"，实际为 {}", pkg_source));
    }
    if let Some(remote) = body.get("remoteUrl").and_then(Value::as_str) {
        if !remote.trim().is_empty() {
            errs.push("remoteUrl 已停用，请先登记安装包".to_string());
        }
    }
    if body.get("chainVersion").and_then(Value::as_str).unwrap_or("").trim().is_empty() {
        errs.push("chainVersion 不能为空".to_string());
    }
    let chain_name = body.get("chainName").and_then(Value::as_str).unwrap_or("").trim();
    if chain_name.is_empty() {
        errs.push("chainName 不能为空".to_string());
    } else if state.chains.values().any(|c| c.chain_name == chain_name) {
        errs.push(format!("链名称已存在: {}", chain_name));
    }
    if body.get("certType").and_then(Value::as_str).unwrap_or("") != "Center" {
        errs.push("建链 certType 当前应固定传 \"Center\"".to_string());
    }
    let deploy_type = body.get("chainDeployType").and_then(Value::as_str).unwrap_or("");
    let nodes = match body.get("nodes").and_then(Value::as_array) {
        Some(arr) if !arr.is_empty() => arr,
        _ => {
            errs.push("nodes 不能为空".to_string());
            return errs;
        }
    };
    let mut seen_names = HashSet::new();
    let mut seen_licenses = HashSet::new();
    let all_names: HashSet<&str> = nodes
        .iter()
        .filter_map(|n| n.get("name").and_then(Value::as_str))
        .collect();
    let mut k8s_host_ref: Option<&str> = None;
    for node in nodes {
        let name = node.get("name").and_then(Value::as_str).unwrap_or("");
        if !is_valid_node_id(name) {
            errs.push(format!("节点标识不符合 ^node-[a-zA-Z0-9]{{6}}$: {}", name));
        }
        if !seen_names.insert(name.to_string()) {
            errs.push(format!("请求内存在重复节点标识: {}", name));
        }
        if state.used_node_ids.contains(name) {
            errs.push(format!("节点标识已被其他链占用: {}", name));
        }
        let bw = node.get("bandWidth").and_then(Value::as_str).unwrap_or("");
        if !bw.is_empty() && bw != "none" && !bw.ends_with('b') {
            errs.push(format!("节点 {} bandWidth 单位末尾必须为小写 b: {}", name, bw));
        }
        let lic = node.get("licenseResourceId").and_then(Value::as_i64).unwrap_or(0);
        if lic <= 0 {
            errs.push(format!("节点 {} 缺少有效的 licenseResourceId", name));
        } else if lic != 999 && !seen_licenses.insert(lic) {
            errs.push(format!("非 none License 不可跨节点重复占用: {}", lic));
        }
        let ntype = node.get("type").and_then(Value::as_str).unwrap_or("");
        if ntype == "NVP" {
            let direct = node
                .get("directConnectTo")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .unwrap_or("");
            if direct.is_empty() || !all_names.contains(direct) {
                errs.push(format!("NVP 节点 {} 的 directConnectTo[0] 必须存在于本次 nodes 中", name));
            }
        }
        let host_id = node.get("hostId").and_then(Value::as_str).unwrap_or("");
        if deploy_type == "k8s" {
            if let Some(prev_h) = k8s_host_ref {
                if prev_h != host_id {
                    errs.push("K8s 模式所有节点 hostId 必须指向同一父集群".to_string());
                }
            } else {
                k8s_host_ref = Some(host_id);
            }
            if node.get("k8sOptions").is_none() {
                errs.push(format!("K8s 节点 {} 缺少 k8sOptions", name));
            } else if let Some(opts) = node.get("k8sOptions") {
                let cpu_req = opts.get("cpuRequest").and_then(Value::as_f64).unwrap_or(0.0);
                let cpu_lim = opts.get("cpuLimit").and_then(Value::as_f64).unwrap_or(0.0);
                let mem_req = opts.get("memRequest").and_then(Value::as_f64).unwrap_or(0.0);
                let mem_lim = opts.get("memLimit").and_then(Value::as_f64).unwrap_or(0.0);
                if cpu_req <= 0.0 || cpu_lim < cpu_req || mem_req <= 0.0 || mem_lim < mem_req {
                    errs.push(format!("K8s 节点 {} CPU/内存资源限制不合法", name));
                }
                if opts.get("storageClass").and_then(Value::as_str).unwrap_or("").is_empty() {
                    errs.push(format!("K8s 节点 {} 缺少 storageClass", name));
                }
            }
        } else {
            for port_key in ["jsonRpcPort", "grpcPort", "grpcApiPort", "metricPort"] {
                if node.get(port_key).and_then(Value::as_i64).unwrap_or(0) <= 0 {
                    errs.push(format!("裸金属节点 {} 缺少端口 {}", name, port_key));
                }
            }
        }
    }
    errs
}

fn chain_detail_json(rec: &MockChainRecord) -> Value {
    let failed = rec.early_fail && rec.polls >= 1;
    let ready = !rec.early_fail && rec.polls >= 3;
    let chain_status = if ready { 0 } else { 2 };
    let action_status = if failed {
        json!({
            "actionType": "chain-deploy",
            "status": 3,
            "message": "Pod 镜像拉取失败 (ImagePullBackOff)",
            "lastTime": chrono::Utc::now().timestamp_millis()
        })
    } else if ready {
        json!({
            "actionType": "chain-deploy",
            "status": 2,
            "message": "部署成功",
            "lastTime": chrono::Utc::now().timestamp_millis()
        })
    } else {
        json!({
            "actionType": "chain-deploy",
            "status": 1,
            "message": "等待 Pod 就绪 / 启动节点",
            "lastTime": chrono::Utc::now().timestamp_millis()
        })
    };
    json!({
        "id": 1,
        "createdAt": rec.created_at_ms,
        "updatedAt": chrono::Utc::now().timestamp_millis(),
        "name": rec.chain_name,
        "chainId": rec.chain_id,
        "version": rec.chain_version,
        "namespace": rec.namespace_id,
        "status": chain_status,
        "statistic": {
            "nodeTotalCount": rec.nodes.len(),
            "nodeNormalCount": if ready { rec.nodes.len() } else { 0 },
            "contractCount": 0,
            "namespaceCount": 1
        },
        "actionStatus": action_status,
        "role": 2,
        "manageType": 1,
        "consensusType": rec.consensus_type,
        "isConnected": ready,
        "isTLS": rec.enable_tls,
        "message": if failed { "Pod 镜像拉取失败" } else { "" },
        "source": "dc_chain",
        "deployType": rec.deploy_type,
        "deployHost": if rec.deploy_type == "k8s" { "sandbox-k8s-cluster" } else { "" },
        "deployHostID": if rec.deploy_type == "k8s" { CLUSTER_HOST_ID } else { "host-100001" },
        "customConfigs": rec.custom_configs
    })
}

async fn handle_conn(mut stream: TcpStream, state: Arc<Mutex<BaasMockState>>) -> anyhow::Result<()> {
    let mut buf = Vec::with_capacity(8192);
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 1024 * 1024 {
            return Ok(());
        }
    }

    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_uppercase();
    let target = parts.next().unwrap_or("/");

    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while buf.len() < header_end + content_len {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body_bytes = &buf[header_end..(header_end + content_len).min(buf.len())];

    let parsed_url = Url::parse(&format!("http://127.0.0.1{}", target))
        .unwrap_or_else(|_| Url::parse("http://127.0.0.1/").unwrap());
    let path = parsed_url.path();
    let query: HashMap<String, String> = parsed_url.query_pairs().into_owned().collect();

    let is_public = matches!(
        (method.as_str(), path),
        ("GET", "/api/v1/user/public-key")
            | ("POST", "/api/v1/user/login")
            | ("GET", "/api/v1/user/casdoor/config")
            | ("POST", "/api/v1/user/casdoor/signin")
    );
    let resp_json = if !is_public && !is_authorized(&headers) {
        envelope_err(401, "缺少或无效的 Authorization Token")
    } else {
        route_request(&method, path, &query, &headers, body_bytes, &state)
    };

    let out = serde_json::to_vec(&resp_json)?;
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        out.len()
    );
    stream.write_all(reply.as_bytes()).await?;
    stream.write_all(&out).await?;
    let _ = stream.flush().await;
    Ok(())
}

fn is_authorized(headers: &HashMap<String, String>) -> bool {
    let Some(auth) = headers.get("authorization") else {
        return false;
    };
    let clean = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))
        .unwrap_or(auth)
        .trim();
    clean == MOCK_TOKEN
}

fn route_request(
    method: &str,
    path: &str,
    query: &HashMap<String, String>,
    headers: &HashMap<String, String>,
    body_bytes: &[u8],
    state: &Arc<Mutex<BaasMockState>>,
) -> Value {
    let body_json: Value = serde_json::from_slice(body_bytes).unwrap_or(Value::Null);
    match (method, path) {
        ("GET", "/api/v1/user/public-key") => envelope_ok(json!({
            "publicKey": MOCK_PUBLIC_KEY,
            "useExternalSSO": false
        })),
        ("POST", "/api/v1/user/login") => {
            let user = body_json.get("username").and_then(Value::as_str).unwrap_or("");
            let pwd = body_json.get("password").and_then(Value::as_str).unwrap_or("");
            let expected = aes128_cbc_pkcs7_hex("admin123", MOCK_PUBLIC_KEY);
            if user.is_empty() || !is_hex(pwd) {
                return envelope_err(1001, "密码必须先经过 AES-128-CBC + PKCS7 hex 加密");
            }
            if user == "admin" && pwd != expected {
                return envelope_err(1002, "用户名或加密密码错误");
            }
            envelope_ok(json!({
                "token": MOCK_TOKEN,
                "refreshToken": ""
            }))
        }
        ("GET", "/api/v1/user/casdoor/config") => envelope_ok(json!({
            "serverUrl": "https://sso.example.com",
            "clientId": "baas-mock-client",
            "organizationName": "bcds",
            "appName": "baas",
            "redirectPath": "/callback",
            "signinPath": "/api/v1/user/casdoor/signin"
        })),
        ("POST", "/api/v1/user/casdoor/signin") => envelope_ok(json!({
            "token": MOCK_TOKEN,
            "refreshToken": ""
        })),
        ("POST", "/api/v1/common/upload-file") => {
            let ct = headers.get("content-type").map(String::as_str).unwrap_or("");
            if !ct.to_lowercase().contains("multipart/form-data") {
                return envelope_err(1003, "upload-file 必须使用 multipart/form-data 上传");
            }
            envelope_ok(json!({
                "uri": "local://uploads/mock-file-01",
                "isExistSameFile": false
            }))
        }
        ("GET", "/api/v1/common/enum") => envelope_ok(json!({
            "list": [
                { "key": "chain_deploy_type", "value": "bare_metal", "text": "裸金属", "color": "blue" },
                { "key": "chain_deploy_type", "value": "k8s", "text": "容器化", "color": "green" },
                { "key": "deploy_mode", "value": "auto", "text": "自动安装", "color": "blue" },
                { "key": "action_status", "value": "1", "text": "执行中", "color": "processing" },
                { "key": "action_status", "value": "2", "text": "成功", "color": "success" },
                { "key": "action_status", "value": "3", "text": "失败", "color": "error" },
                { "key": "license_type", "value": "universal", "text": "通用", "color": "purple" }
            ]
        })),
        ("POST", "/api/v1/chainpackage/") => envelope_ok(json!({
            "packageId": "pkg-v200-amd64"
        })),
        ("GET", "/api/v1/chainpackage/list") => {
            let list = vec![
                json!({
                    "id": 1,
                    "packageId": "pkg-v200-amd64",
                    "name": "blockchain_v2.0.0_CentOS7_amd64.tar.gz",
                    "source": "Local",
                    "system": "CentOS7",
                    "arch": "amd64",
                    "chainVersion": "v2.0.0",
                    "fileSize": 104857600,
                    "fileUri": "local://uploads/blockchain_v2.0.0_CentOS7_amd64.tar.gz",
                    "description": "标准联盟链安装包",
                    "createdBy": "admin",
                    "createdAt": 1766469600,
                    "updatedAt": 1766469600
                }),
                json!({
                    "id": 2,
                    "packageId": "pkg-v200-arm64",
                    "name": "blockchain_v2.0.0_CentOS7_arm64.tar.gz",
                    "source": "Remote",
                    "system": "CentOS7",
                    "arch": "arm64",
                    "chainVersion": "v2.0.0",
                    "fileSize": 102760448,
                    "fileUri": "local://uploads/blockchain_v2.0.0_CentOS7_arm64.tar.gz",
                    "description": "ARM64 联盟链安装包",
                    "createdBy": "admin",
                    "createdAt": 1766469600,
                    "updatedAt": 1766469600
                }),
            ];
            envelope_ok(json!({
                "list": list,
                "total": list.len(),
                "current": 1,
                "pageSize": 1000
            }))
        }
        ("GET", "/api/v1/chainpackage/arch-list") => envelope_ok(json!({
            "version": query.get("chainVersion").cloned().unwrap_or_else(|| "v2.0.0".to_string()),
            "architectures": [
                { "arch": "amd64", "available": true, "packageId": "pkg-v200-amd64" },
                { "arch": "arm64", "available": true, "packageId": "pkg-v200-arm64" }
            ]
        })),
        ("POST", "/api/v1/host/check-connectivity") => {
            let mode = body_json.get("deployMode").and_then(Value::as_str).unwrap_or("ssh");
            if mode == "k8s" {
                envelope_ok(json!({
                    "isConnected": true,
                    "message": "K8s 集群连通性及 RBAC 校验通过",
                    "k8sConnection": {
                        "isConnected": true,
                        "clusterInfo": "v1.29.6",
                        "version": "v1.29.6",
                        "nodeCount": 4,
                        "message": "OK",
                        "namespaceExists": true,
                        "namespaceMessage": "已存在"
                    },
                    "k8sPermissions": [
                        { "resource": "nodes", "verb": "list", "isAllowed": true, "message": "允许" }
                    ]
                }))
            } else {
                envelope_ok(json!({
                    "isConnected": true,
                    "message": "SSH 连通性正常"
                }))
            }
        }
        ("POST", "/api/v1/host/") => {
            let mode = body_json.get("deployMode").and_then(Value::as_str).unwrap_or("auto");
            let host_id = if mode == "k8s" { CLUSTER_HOST_ID } else { "host-100001" };
            envelope_ok(json!({
                "hostId": host_id,
                "agentId": "agent-mock-01",
                "script": if mode == "manual" { "curl -sSL http://mock/install.sh | bash" } else { "" },
                "system": "centos7",
                "arch": "amd64"
            }))
        }
        ("GET", "/api/v1/host/") => {
            let hid = query.get("hostId").map(String::as_str).unwrap_or(CLUSTER_HOST_ID);
            if hid == CLUSTER_HOST_ID {
                envelope_ok(k8s_cluster_host())
            } else {
                let host = bare_metal_hosts()
                    .into_iter()
                    .find(|h| h.get("hostId").and_then(Value::as_str) == Some(hid))
                    .unwrap_or_else(k8s_cluster_host);
                envelope_ok(host)
            }
        }
        ("GET", "/api/v1/host/list") => {
            let deploy_type = query.get("chainDeployType").map(String::as_str).unwrap_or("");
            let list = match deploy_type {
                "k8s" => vec![k8s_cluster_host()],
                "bare_metal" => bare_metal_hosts(),
                _ => {
                    let mut all = vec![k8s_cluster_host()];
                    all.extend(bare_metal_hosts());
                    all
                }
            };
            envelope_ok(json!({
                "list": list,
                "total": list.len(),
                "current": 1,
                "pageSize": 100
            }))
        }
        ("GET", "/api/v1/host/k8s-nodes") | ("POST", "/api/v1/host/k8s-nodes/sync") => {
            let list = physical_nodes_fixture();
            envelope_ok(json!({
                "list": list,
                "total": list.len()
            }))
        }
        ("POST", "/api/v1/host/k8s-nodes/collect") => {
            let name = body_json.get("nodeName").and_then(Value::as_str).unwrap_or("k8s-node1");
            let found = physical_nodes_fixture()
                .into_iter()
                .find(|n| n.get("nodename").and_then(Value::as_str) == Some(name))
                .unwrap_or_else(|| physical_nodes_fixture().remove(0));
            envelope_ok(found)
        }
        ("POST", "/api/v1/license/upload") => envelope_ok(json!({
            "licenses": [{
                "id": 201,
                "licenseId": "LIC-201",
                "fileName": "license-201.lic",
                "licenseType": "universal",
                "verificationType": "offline",
                "machineCodes": ["mc-k8s-01"],
                "relationStatus": "bound",
                "isAllHosts": false,
                "hosts": [],
                "hostTypes": ["k8s"],
                "nodes": [],
                "isUsed": false,
                "canUpdateRelation": true,
                "canDelete": true,
                "status": "normal",
                "message": "正常",
                "expireAt": 1924905600000i64,
                "createdAt": 1766469600000i64,
                "uploadedAt": 1766469600000i64,
                "updatedAt": 1766469600000i64
            }]
        })),
        ("GET", "/api/v1/license/relation/hosts") => envelope_ok(json!({
            "id": query.get("id").and_then(|v| v.parse::<i64>().ok()).unwrap_or(201),
            "canUpdateRelation": true,
            "disabledReason": "",
            "candidateHosts": [{
                "id": 1,
                "hostId": CLUSTER_HOST_ID,
                "hostname": "sandbox-k8s-cluster",
                "machineCode": "",
                "hostType": "k8s",
                "status": "normal",
                "specifyPhysicalNode": true,
                "nodes": [{
                    "id": 2,
                    "hostId": "host-k8s-node01",
                    "hostname": "k8s-node1",
                    "machineCode": "mc-k8s-01",
                    "hostType": "k8s_node",
                    "status": "normal",
                    "parentHostId": CLUSTER_HOST_ID,
                    "parentHostname": "sandbox-k8s-cluster",
                    "parentHostType": "k8s"
                }]
            }]
        })),
        ("PUT", "/api/v1/license/relation") => envelope_ok(json!({
            "license": {
                "id": body_json.get("id").and_then(Value::as_i64).unwrap_or(201),
                "relationStatus": "bound",
                "status": "normal"
            }
        })),
        ("GET", "/api/v1/host/licenses") => {
            let host_id = query.get("hostId").map(String::as_str).unwrap_or("");
            let mode = query.get("mode").map(String::as_str).unwrap_or("list");
            if mode == "deploy" && host_id == CLUSTER_HOST_ID {
                return envelope_err(4001, "请选择目标物理节点");
            }
            let licenses = licenses_for_host(host_id);
            envelope_ok(json!({
                "total": licenses.len(),
                "licenses": licenses
            }))
        }
        ("GET", "/api/v1/chain/custom-configs/meta") => envelope_ok(json!({
            "constraints": {
                "p2pMaxMessageSizeKB": 1048576,
                "rbftCheckpointK": 10
            },
            "rules": [
                {
                    "key": "chain.system.http.request.max_content_length",
                    "scope": "chain",
                    "file": "system.toml",
                    "tomlKey": "http.request.max_content_length",
                    "valueType": "size_kb",
                    "unit": "kb",
                    "defaultValue": "1024kb",
                    "runtimeEditable": false,
                    "description": "HTTP 请求最大包体大小"
                },
                {
                    "key": "namespace.ns_dynamic.consensus.pool.batch_size",
                    "scope": "namespace",
                    "file": "ns_dynamic.toml",
                    "tomlKey": "consensus.pool.batch_size",
                    "valueType": "int",
                    "defaultValue": 500,
                    "runtimeEditable": true,
                    "description": "共识出块批大小"
                }
            ]
        })),
        ("POST", "/api/v1/chain/deploy/check") => {
            let st = state.lock().unwrap();
            let errs = validate_deploy_request(&body_json, &st);
            if errs.is_empty() {
                envelope_ok(json!({ "status": 1, "errorMsg": [] }))
            } else {
                envelope_ok(json!({ "status": 0, "errorMsg": errs }))
            }
        }
        ("POST", "/api/v1/chain/deploy") => {
            let mut st = state.lock().unwrap();
            let errs = validate_deploy_request(&body_json, &st);
            if !errs.is_empty() {
                return envelope_err(4002, errs.join("；"));
            }
            st.seq += 1;
            let chain_id = format!("chain-4f1f{:04x}", st.seq);
            let ns_id = format!("namespace-3149{:04x}", st.seq);
            let remark = body_json.get("remark").and_then(Value::as_str).unwrap_or("").to_string();
            let nodes = body_json
                .get("nodes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for n in &nodes {
                if let Some(name) = n.get("name").and_then(Value::as_str) {
                    st.used_node_ids.insert(name.to_string());
                }
            }
            let rec = MockChainRecord {
                chain_id: chain_id.clone(),
                chain_name: body_json.get("chainName").and_then(Value::as_str).unwrap_or("demo").to_string(),
                namespace_id: ns_id,
                namespace_name: body_json.get("namespace").and_then(Value::as_str).unwrap_or("global").to_string(),
                chain_version: body_json.get("chainVersion").and_then(Value::as_str).unwrap_or("v2.0.0").to_string(),
                consensus_type: body_json.get("consensusType").and_then(Value::as_str).unwrap_or("RBFT").to_string(),
                enable_tls: body_json.get("enableTLS").and_then(Value::as_bool).unwrap_or(true),
                deploy_type: body_json.get("chainDeployType").and_then(Value::as_str).unwrap_or("k8s").to_string(),
                early_fail: remark.contains("SIMULATE_EARLY_FAIL"),
                remark,
                nodes,
                custom_configs: body_json.get("customConfigs").cloned().unwrap_or_else(|| json!({})),
                node_custom_configs: body_json.get("nodeCustomConfigs").cloned().unwrap_or_else(|| json!({})),
                polls: 0,
                created_at_ms: chrono::Utc::now().timestamp_millis(),
            };
            st.chains.insert(chain_id.clone(), rec);
            envelope_ok(json!({
                "deployId": chain_id,
                "chainId": chain_id
            }))
        }
        ("GET", "/api/v1/chain/deploy/status") => {
            let deploy_id = query.get("deployId").map(String::as_str).unwrap_or("");
            let mut st = state.lock().unwrap();
            let Some(rec) = st.chains.get_mut(deploy_id) else {
                return envelope_err(4004, format!("未找到部署任务: {}", deploy_id));
            };
            rec.polls += 1;
            let ready = !rec.early_fail && rec.polls >= 3;
            let node_status: Vec<Value> = rec
                .nodes
                .iter()
                .map(|n| {
                    json!({
                        "nodeName": n.get("name").and_then(Value::as_str).unwrap_or(""),
                        "nodeIp": "10.0.1.11",
                        "status": if ready { 1 } else { 0 },
                        "errorMsg": ""
                    })
                })
                .collect();
            envelope_ok(json!({
                "deployId": rec.chain_id,
                "chainId": rec.chain_id,
                "status": if ready { 1 } else { 0 },
                "progress": 100,
                "startTime": rec.created_at_ms / 1000,
                "endTime": chrono::Utc::now().timestamp(),
                "nodeStatus": node_status,
                "errorMsg": ""
            }))
        }
        ("GET", "/api/v1/chain/list") => {
            let st = state.lock().unwrap();
            let list: Vec<Value> = st.chains.values().map(chain_detail_json).collect();
            envelope_ok(json!({
                "list": list,
                "total": list.len(),
                "current": 1,
                "pageSize": 10
            }))
        }
        ("GET", "/api/v1/chain/") => {
            let cid = query.get("chainId").map(String::as_str).unwrap_or("");
            let st = state.lock().unwrap();
            let Some(rec) = st.chains.get(cid) else {
                return envelope_err(4004, format!("未找到链: {}", cid));
            };
            envelope_ok(chain_detail_json(rec))
        }
        ("GET", "/api/v1/chain/node/list") => {
            let cid = query.get("chainId").map(String::as_str).unwrap_or("");
            let st = state.lock().unwrap();
            let Some(rec) = st.chains.get(cid) else {
                return envelope_err(4004, format!("未找到链: {}", cid));
            };
            let ready = !rec.early_fail && rec.polls >= 3;
            let list: Vec<Value> = rec
                .nodes
                .iter()
                .enumerate()
                .map(|(idx, n)| {
                    let nid = n.get("name").and_then(Value::as_str).unwrap_or("");
                    json!({
                        "id": idx + 1,
                        "nodeId": nid,
                        "name": nid,
                        "nickname": n.get("nickname").and_then(Value::as_str).unwrap_or(""),
                        "orgName": n.get("orgName").and_then(Value::as_str).unwrap_or(""),
                        "nodeType": n.get("type").and_then(Value::as_str).unwrap_or("VP"),
                        "nodeIp": "10.0.1.11",
                        "bandWidth": n.get("bandWidth").and_then(Value::as_str).unwrap_or(""),
                        "isTLS": rec.enable_tls,
                        "status": if ready { 0 } else { 2 },
                        "actionStatus": {
                            "actionType": "chain-deploy",
                            "status": if rec.early_fail { 3 } else if ready { 2 } else { 1 },
                            "message": if rec.early_fail { "Pod 镜像拉取失败" } else if ready { "验证节点状态通过" } else { "启动节点" },
                            "lastTime": chrono::Utc::now().timestamp_millis()
                        },
                        "isConnected": ready,
                        "blockHeight": if ready { 12 } else { 0 },
                        "hostId": n.get("hostId").and_then(Value::as_str).unwrap_or(""),
                        "hostname": "sandbox-host",
                        "version": rec.chain_version,
                        "connectedNodes": n.get("directConnectTo").cloned().unwrap_or_else(|| json!([])),
                        "k8sOptions": n.get("k8sOptions").cloned().unwrap_or(Value::Null)
                    })
                })
                .collect();
            envelope_ok(json!({
                "list": list,
                "total": list.len(),
                "current": 1,
                "pageSize": 100
            }))
        }
        ("GET", "/api/v1/chain/node/") => {
            let nid = query.get("nodeId").map(String::as_str).unwrap_or("");
            let st = state.lock().unwrap();
            let rec = st.chains.values().find(|c| {
                c.nodes
                    .iter()
                    .any(|n| n.get("name").and_then(Value::as_str) == Some(nid))
            });
            let (ready, early_fail) = rec.map(|r| (!r.early_fail && r.polls >= 3, r.early_fail)).unwrap_or((false, false));
            envelope_ok(json!({
                "nodeId": nid,
                "name": nid,
                "status": if ready { 0 } else if early_fail { 3 } else { 2 },
                "actionStatus": {
                    "actionType": query.get("actionType").cloned().unwrap_or_else(|| "chain-deploy".to_string()),
                    "status": if early_fail { 3 } else if ready { 2 } else { 1 },
                    "message": if early_fail { "Pod 镜像拉取失败 (ImagePullBackOff)" } else if ready { "验证节点状态完成，共识正常" } else { "等待 Agent 注册" },
                    "lastTime": chrono::Utc::now().timestamp_millis()
                }
            }))
        }
        ("GET", "/api/v1/namespace/list") => {
            let cid = query.get("chainId").map(String::as_str).unwrap_or("");
            let st = state.lock().unwrap();
            let Some(rec) = st.chains.get(cid) else {
                return envelope_err(4004, format!("未找到链: {}", cid));
            };
            let ready = !rec.early_fail && rec.polls >= 3;
            let vp_count = rec.nodes.iter().filter(|n| n.get("type").and_then(Value::as_str) == Some("VP")).count();
            envelope_ok(json!({
                "list": [{
                    "id": rec.namespace_id,
                    "name": rec.namespace_name,
                    "status": if ready { 0 } else { 2 },
                    "isMain": true,
                    "nodeCount": rec.nodes.len(),
                    "vpNodeCount": vp_count,
                    "normalNodeCount": if ready { rec.nodes.len() } else { 0 },
                    "consensusType": rec.consensus_type,
                    "createdAt": rec.created_at_ms,
                    "isFavorited": false
                }],
                "total": 1,
                "current": 1,
                "pageSize": 10
            }))
        }
        ("GET", "/api/v1/namespace/detail") => {
            let nsid = query.get("namespaceId").map(String::as_str).unwrap_or("");
            let st = state.lock().unwrap();
            let Some(rec) = st.chains.values().find(|c| c.namespace_id == nsid) else {
                return envelope_err(4004, format!("未找到分区: {}", nsid));
            };
            let ready = !rec.early_fail && rec.polls >= 3;
            let vp_count = rec.nodes.iter().filter(|n| n.get("type").and_then(Value::as_str) == Some("VP")).count();
            let nvp_count = rec.nodes.len() - vp_count;
            let nodes: Vec<Value> = rec
                .nodes
                .iter()
                .map(|n| {
                    json!({
                        "nodeId": n.get("name").and_then(Value::as_str).unwrap_or(""),
                        "nodeName": n.get("nickname").and_then(Value::as_str).unwrap_or(""),
                        "hostId": n.get("hostId").and_then(Value::as_str).unwrap_or(""),
                        "type": n.get("type").and_then(Value::as_str).unwrap_or("VP"),
                        "status": if ready { 0 } else { 2 },
                        "directConnections": n.get("directConnectTo").cloned().unwrap_or_else(|| json!([]))
                    })
                })
                .collect();
            envelope_ok(json!({
                "id": rec.namespace_id,
                "name": rec.namespace_name,
                "chainId": rec.chain_id,
                "status": if ready { 0 } else { 2 },
                "consensusType": rec.consensus_type,
                "enableTLS": rec.enable_tls,
                "isMain": true,
                "description": rec.remark,
                "certType": "Center",
                "remark": rec.remark,
                "nodeCount": rec.nodes.len(),
                "contractCount": 0,
                "vpNodeStats": { "total": vp_count, "normal": if ready { vp_count } else { 0 } },
                "nvpNodeStats": { "total": nvp_count, "normal": if ready { nvp_count } else { 0 } },
                "nodes": nodes,
                "customConfigs": rec.custom_configs,
                "nodeCustomConfigs": rec.node_custom_configs,
                "role": 2
            }))
        }
        _ => envelope_err(404, format!("未实现的仿真接口: {} {}", method, path)),
    }
}
