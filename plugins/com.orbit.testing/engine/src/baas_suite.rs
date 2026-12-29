use crate::models::{
    ApiRequestSpec, AssertionRule, AuthConfig, FlowEdge, FlowNode, FunctionalFlow, JsScriptSpec,
    KeyValueItem, NodePos, PollingPolicy, RequestSettings, ResponseExtractor, TestEnvironment,
    TestProject, WorkspaceState,
};
use serde_json::json;

pub const BAAS_PROJECT_ID: &str = "proj-baas";

pub fn build_global_scripts() -> Vec<JsScriptSpec> {
    crate::models::default_global_scripts()
}

pub fn build_baas_project_scripts() -> Vec<JsScriptSpec> {
    vec![
        JsScriptSpec {
            id: "pjs-baas-login-cipher".to_string(),
            key: "baas_login_cipher".to_string(),
            name: "BaaS 登录密码 AES 加密".to_string(),
            category: "加解密与签名".to_string(),
            description: "优先读取上游 pub_key 节点返回的公钥，缺省回退 inputs.env.publicKey，输出 AES-128-CBC hex 密文".to_string(),
            cache_policy: "per_request".to_string(),
            code: r#"const pk = inputs.nodes.pub_key?.data?.publicKey || inputs.env.publicKey || '';
const pwd = inputs.env.adminPassword || '';
if (!pk) {
  throw new Error('缺少登录公钥：请先运行 0.1 获取公钥或在环境变量填入 publicKey');
}
return crypto.aes128CbcHex(pwd, pk);"#.to_string(),
        },
        JsScriptSpec {
            id: "pjs-baas-chain-gen".to_string(),
            key: "baas_chain_gen".to_string(),
            name: "BaaS 联盟链名称与节点 ID 生成".to_string(),
            category: "建链参数生成".to_string(),
            description: "单次编排内固定生成链名后缀及符合 ^node-[a-zA-Z0-9]{6}$ 的 5 个节点 ID".to_string(),
            cache_policy: "per_run".to_string(),
            code: r#"const hex = uuid().replace(/-/g, '').slice(0, 6);
const short = hex.slice(0, 4);
return {
  runTag: hex,
  k8sChainName: `hwk8s${hex}`,
  bmChainName: `hwbm${hex}`,
  vp1NodeId: `node-v1${short}`,
  vp2NodeId: `node-v2${short}`,
  vp3NodeId: `node-v3${short}`,
  vp4NodeId: `node-v4${short}`,
  nvp1NodeId: `node-n1${short}`,
};"#.to_string(),
        },
        JsScriptSpec {
            id: "pjs-baas-pick-k8s".to_string(),
            key: "baas_pick_k8s_nodes".to_string(),
            name: "筛选可部署 K8s 物理节点".to_string(),
            category: "节点数据清洗".to_string(),
            description: "从上游 k8s_nodes 响应中过滤 deployable !== false 的前 4 台物理节点并打印日志".to_string(),
            cache_policy: "per_request".to_string(),
            code: r#"const rawList = inputs.nodes.k8s_nodes?.data?.list || [];
const picked = rawList.filter((n) => n && n.deployable !== false).slice(0, 4);
console.log('筛选可部署物理节点数量:', picked.length);
return {
  count: picked.length,
  nodes: picked,
  hostIds: picked.map((n) => n.hostId),
};"#.to_string(),
        },
        JsScriptSpec {
            id: "pjs-baas-random-k8s-hosts".to_string(),
            key: "baas_random_k8s_hosts".to_string(),
            name: "随机抽取 K8s 物理节点 (For-Each 数据源)".to_string(),
            category: "节点数据清洗".to_string(),
            description: "按 inputs.env.vpCount / nvpCount 随机抽取可部署 K8s 物理节点并生成 nodeId/nickname，供 For-Each 并发查询 License 与组装 NodeConfig[]".to_string(),
            cache_policy: "per_run".to_string(),
            code: r#"let candidateList = inputs.nodes.k8s_nodes?.data?.list || inputs.nodes.step_6?.data?.list;
if (!Array.isArray(candidateList)) {
  for (const val of Object.values(inputs.nodes || {})) {
    const arr = val?.data?.list;
    if (Array.isArray(arr) && arr.length > 0 && arr[0]?.nodename && arr[0]?.nodeUid) {
      candidateList = arr;
      break;
    }
  }
}
const deployable = (candidateList || []).filter((n) => n && n.deployable !== false);
if (deployable.length === 0) {
  throw new Error('未找到可部署的 K8s 物理节点列表，请确认上游已连接 17 [联动] 查询 K8s 可部署物理节点');
}
const rawVp = inputs.env.vpCount !== undefined && String(inputs.env.vpCount).trim() !== '' ? Number(inputs.env.vpCount) : 4;
const rawNvp = inputs.env.nvpCount !== undefined && String(inputs.env.nvpCount).trim() !== '' ? Number(inputs.env.nvpCount) : 0;
const vpCount = Number.isFinite(rawVp) ? Math.max(0, Math.floor(rawVp)) : 4;
const nvpCount = Number.isFinite(rawNvp) ? Math.max(0, Math.floor(rawNvp)) : 0;
const total = vpCount + nvpCount;
if (total <= 0) {
  throw new Error('vpCount + nvpCount 必须大于 0');
}
const pool = [...deployable];
for (let i = pool.length - 1; i > 0; i--) {
  const j = Math.floor(Math.random() * (i + 1));
  const tmp = pool[i];
  pool[i] = pool[j];
  pool[j] = tmp;
}
const runTag = uuid().replace(/-/g, '').slice(0, 6);
const shortTag = runTag.slice(0, 4);
const items = [];
for (let i = 0; i < total; i++) {
  const isVp = i < vpCount;
  const roleIdx = isVp ? i + 1 : i - vpCount + 1;
  const pickedHost = pool[i % pool.length];
  items.push({
    index: i,
    role: isVp ? 'VP' : 'NVP',
    nodeId: isVp ? `node-v${roleIdx}${shortTag}` : `node-n${roleIdx}${shortTag}`,
    nickname: isVp ? `node${roleIdx}` : `nvp${roleIdx}`,
    hostId: pickedHost.hostId,
    nodename: pickedHost.nodename,
    nodeUid: pickedHost.nodeUid,
  });
}
console.log('随机抽取 K8s 物理节点:', items.map((it) => `${it.role}:${it.nodename}`).join(', '));
return {
  runTag,
  chainName: `hwk8s${runTag}`,
  namespaceName: `ns${runTag}`,
  vpCount,
  nvpCount,
  count: items.length,
  items,
};"#.to_string(),
        },
        JsScriptSpec {
            id: "pjs-baas-foreach-nodes-plan".to_string(),
            key: "baas_foreach_nodes_plan".to_string(),
            name: "组装 For-Each 多节点部署配置 (NodeConfig[])".to_string(),
            category: "建链参数生成".to_string(),
            description: "读取上游 For-Each License 聚合结果与父级 K8s 集群信息，独占 License 自动去重并清理 storageClass 默认后缀，输出 { chainName, namespaceName, nodes }".to_string(),
            cache_policy: "per_run".to_string(),
            code: r#"let cluster = inputs.nodes.hosts?.data?.list?.[0] || inputs.nodes.step_5?.data?.list?.[0] || null;
if (!cluster) {
  for (const val of Object.values(inputs.nodes || {})) {
    const first = val?.data?.list?.[0];
    if (first && (first.k8sClusterInfo || first.k8sNamespace)) {
      cluster = first;
      break;
    }
  }
}
const clusterHostId = cluster?.hostId || inputs.env.clusterHostId || '';
if (!clusterHostId) {
  throw new Error('缺少父级 K8s 集群 hostId');
}
const rawSc = cluster?.k8sClusterInfo?.storageClasses?.[0] || inputs.env.storageClass || 'nfs-client-delete';
const storageClass = String(rawSc).replace(/\s*\(default\)\s*$/i, '').trim() || 'nfs-client-delete';
const k8sNamespace = cluster?.k8sNamespace || inputs.env.k8sNamespace || 'baas';
let licStep = inputs.nodes.lic_foreach || inputs.nodes.licenses || null;
if (!licStep || !Array.isArray(licStep.items)) {
  for (const val of Object.values(inputs.nodes || {})) {
    if (Array.isArray(val?.items) && val.items.length > 0 && (val.items[0]?.data?.licenses || val.items[0]?.body?.data?.licenses)) {
      licStep = val;
      break;
    }
  }
}
if (!licStep || !Array.isArray(licStep.items) || licStep.items.length === 0) {
  throw new Error('未找到上游 For-Each License 聚合输出（需包含 items 数组）');
}
const usedAllIds = new Set();
const usedExclusiveIds = new Set();
function pickLicense(entry, idx) {
  const candidates = entry?.data?.licenses || entry?.body?.data?.licenses || [];
  let hit = candidates.find((l) => !usedAllIds.has(l.id) && !usedExclusiveIds.has(l.id));
  if (!hit) {
    hit = candidates.find((l) => l.verificationType === 'none');
  }
  if (!hit) {
    throw new Error(`第 ${idx + 1} 个节点无可用 License`);
  }
  usedAllIds.add(hit.id);
  if (hit.verificationType !== 'none') {
    usedExclusiveIds.add(hit.id);
  }
  return Number(hit.id);
}
const firstItem = licStep.items[0]?.item || {};
const derivedTag = typeof firstItem.nodeId === 'string' && firstItem.nodeId.length >= 11 ? firstItem.nodeId.slice(-4) : '';
const runTag = derivedTag ? `${derivedTag}${uuid().replace(/-/g, '').slice(0, 2)}` : uuid().replace(/-/g, '').slice(0, 6);
const firstVp = licStep.items.find((it) => (it?.item?.role || 'VP') === 'VP')?.item;
const firstVpId = firstVp?.nodeId || '';
const nodeConfigs = licStep.items.map((entry, idx) => {
  const meta = entry?.item || {};
  const role = meta.role || 'VP';
  const cfg = {
    name: meta.nodeId || `node-v${idx + 1}${runTag.slice(0, 4)}`,
    nickname: meta.nickname || `node${idx + 1}`,
    type: role,
    hostId: clusterHostId,
    licenseResourceId: pickLicense(entry, idx),
    bandWidth: '100Mb',
    k8sOptions: {
      physicalNodeName: meta.nodename || meta.physicalNodeName || '',
      physicalNodeUid: meta.nodeUid || meta.physicalNodeUid || '',
      cpuRequest: 1,
      cpuLimit: 2,
      memRequest: 2,
      memLimit: 4,
      storageClass,
      storageSize: '20Gi',
      k8sNamespace,
    },
  };
  if (role === 'NVP' && firstVpId) {
    cfg.directConnectTo = [firstVpId];
  }
  return cfg;
});
console.log('已组装 NodeConfig[] 数量:', nodeConfigs.length, 'storageClass:', storageClass);
return {
  runTag,
  chainName: `hwk8s${runTag}`,
  namespaceName: `ns${runTag}`,
  clusterHostId,
  count: nodeConfigs.length,
  nodes: nodeConfigs,
};"#.to_string(),
        },
    ]
}

pub fn ensure_global_scripts(global_scripts: &mut Vec<JsScriptSpec>, force_reset: bool) {
    for script in build_global_scripts() {
        if let Some(existing) = global_scripts.iter_mut().find(|s| s.id == script.id) {
            if force_reset {
                *existing = script;
            }
        } else if !global_scripts.iter().any(|s| s.key == script.key) {
            global_scripts.push(script);
        }
    }
}

fn kv(id: &str, key: &str, value: &str, desc: &str) -> KeyValueItem {
    KeyValueItem {
        id: id.to_string(),
        enabled: true,
        key: key.to_string(),
        value: value.to_string(),
        description: desc.to_string(),
    }
}

fn eq_json(id: &str, path: &str, expected: &str) -> AssertionRule {
    AssertionRule {
        id: id.to_string(),
        enabled: true,
        source: "json".to_string(),
        path: path.to_string(),
        operator: "eq".to_string(),
        expected: expected.to_string(),
    }
}

fn not_empty_json(id: &str, path: &str) -> AssertionRule {
    AssertionRule {
        id: id.to_string(),
        enabled: true,
        source: "json".to_string(),
        path: path.to_string(),
        operator: "not_empty".to_string(),
        expected: String::new(),
    }
}

fn extract_json(id: &str, var_name: &str, path: &str) -> ResponseExtractor {
    ResponseExtractor {
        id: id.to_string(),
        var_name: var_name.to_string(),
        source: "json".to_string(),
        path: path.to_string(),
    }
}

fn bearer_env() -> AuthConfig {
    AuthConfig {
        kind: "apikey".to_string(),
        api_key_name: "Authorization".to_string(),
        api_key_value: "{{inputs.env.token}}".to_string(),
        api_key_in: "header".to_string(),
        ..Default::default()
    }
}

fn bearer_login() -> AuthConfig {
    AuthConfig {
        kind: "apikey".to_string(),
        api_key_name: "Authorization".to_string(),
        api_key_value: "{{inputs.nodes.login.data.token}}".to_string(),
        api_key_in: "header".to_string(),
        ..Default::default()
    }
}

pub fn default_baas_folder(req_id: &str) -> &'static str {
    match req_id {
        "baas-req-01" | "baas-req-02" => "01 鉴权与基础/登录鉴权",
        "baas-req-02b" | "baas-req-02c" => "01 鉴权与基础/Casdoor SSO",
        "baas-req-03" | "baas-req-04" => "01 鉴权与基础/公共基础",
        "baas-req-05" => "02 资源准备/链安装包",
        "baas-req-06" | "baas-req-07" | "baas-req-08" | "baas-req-09" | "baas-req-10" => {
            "02 资源准备/主机与 K8s 集群"
        }
        "baas-req-11" | "baas-req-12" | "baas-req-13" => "02 资源准备/License 授权",
        "baas-req-14" | "baas-req-15" | "baas-req-16" | "baas-req-17" | "baas-req-18"
        | "baas-req-19" => "03 建链联动查询",
        "baas-req-20a" | "baas-req-20b" => "04 联盟链部署/建链预检查",
        "baas-req-21a" | "baas-req-21b" => "04 联盟链部署/正式部署",
        "baas-req-22" | "baas-req-23" | "baas-req-24" => "05 部署状态与验收/链与部署状态",
        "baas-req-25a" | "baas-req-25b" | "baas-req-26" | "baas-req-27" | "baas-req-28" => {
            "05 部署状态与验收/节点与分区验收"
        }
        _ => "",
    }
}

fn base_req(
    id: &str,
    name: &str,
    method: &str,
    path: &str,
    params: Vec<KeyValueItem>,
    body_mode: &str,
    body_text: String,
    body_form: Vec<KeyValueItem>,
    auth: AuthConfig,
    mut assertions: Vec<AssertionRule>,
    extractors: Vec<ResponseExtractor>,
) -> ApiRequestSpec {
    if assertions.is_empty() {
        assertions.push(eq_json(&format!("{}-ok", id), "success", "true"));
        assertions.push(eq_json(&format!("{}-ec", id), "errorCode", "0"));
    }
    ApiRequestSpec {
        id: id.to_string(),
        name: name.to_string(),
        folder: default_baas_folder(id).to_string(),
        method: method.to_string(),
        url: format!("{{{{inputs.env.baseUrl}}}}{}", path),
        params,
        headers: vec![],
        body_mode: body_mode.to_string(),
        body_text,
        body_form,
        auth,
        assertions,
        extractors,
        pre_script: String::new(),
        post_script: String::new(),
        source_key: None,
        settings: RequestSettings {
            timeout_ms: 30_000,
            follow_redirects: true,
            verify_tls: false,
            egress_server_id: None,
        },
    }
}

const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8888";
const DEFAULT_KUBECONFIG_PATH: &str = "./kubeconfig";
const DEFAULT_ADMIN_PASSWORD_PLACEHOLDER: &str = "<your-admin-password>";

fn env_non_empty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn common_env_vars(base_url: &str, kubeconfig_path: &str, admin_password: &str) -> Vec<KeyValueItem> {
    vec![
        kv("baas-env-url", "baseUrl", base_url, "BaaS 后端服务地址"),
        kv("baas-env-user", "adminUsername", "admin", "管理员用户名"),
        kv("baas-env-pass", "adminPassword", admin_password, "管理员明文密码（登录自动 AES-128-CBC 加密）"),
        kv("baas-env-pk", "publicKey", "87b9ddee32d99330", "AES 登录公钥（调用 01 后自动更新）"),
        kv("baas-env-tok", "token", "", "JWT Token（调用 02 后自动填充）"),
        kv("baas-env-ver", "chainVersion", "v2.0.0", "链安装包版本"),
        kv("baas-env-ns", "k8sNamespace", "baas-chain-dev", "默认 K8s 命名空间"),
        kv("baas-env-sc", "storageClass", "nfs-client", "K8s 存储类"),
        kv("baas-env-img", "imageRegistry", "harbor.bcds.org.cn/library/bcds/baas/agent:latest", "Agent 镜像地址"),
        kv("baas-env-sec", "imagePullSecret", "harbor-regcred", "镜像拉取 Secret"),
        kv("baas-env-kc", "kubeconfigPath", kubeconfig_path, "kubeconfig 本地路径"),
        kv("baas-env-cluster", "clusterHostId", "host-k8s-cluster01", "父级 K8s 集群 Host ID"),
        kv("baas-env-host", "hostId", "host-100001", "裸金属主机 ID"),
        kv("baas-env-lic-host", "licenseQueryHostId", "host-k8s-node01", "查 License 用派生物理节点 ID"),
        kv("baas-env-pnode", "physicalNodeName", "k8s-node1", "K8s 物理节点名称"),
        kv("baas-env-puid", "physicalNodeUid", "88bd1af8-f359-4d37-836c-53ca83eabadd", "K8s 物理节点 UID"),
        kv("baas-env-lic-id", "licenseId", "201", "License 数据库自增 ID"),
        kv("baas-env-uri", "packageFileUri", "", "通用上传返回的 fileUri"),
        kv("baas-env-dep", "deployId", "", "部署任务 ID"),
        kv("baas-env-cid", "chainId", "", "联盟链 ID"),
        kv("baas-env-nid", "nodeId", "node-k8v001", "节点 ID"),
        kv("baas-env-nsid", "namespaceId", "", "主分区 ID (namespace-xxxxxxxx)"),
    ]
}

fn build_baas_environments_with(
    sandbox_url: &str,
    base_url_override: Option<&str>,
    kubeconfig_override: Option<&str>,
    admin_password_override: Option<&str>,
) -> Vec<TestEnvironment> {
    let base_url = base_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_BASE_URL);
    let kubeconfig_path = kubeconfig_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_KUBECONFIG_PATH);
    let admin_password = admin_password_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_ADMIN_PASSWORD_PLACEHOLDER);

    let mut vars_141 = common_env_vars(base_url, kubeconfig_path, admin_password);
    for kv_item in &mut vars_141 {
        match kv_item.key.as_str() {
            "adminUsername" => {
                kv_item.value = "bcds".to_string();
                kv_item.description = "目标环境建链账号（请在值中填入对应密码）".to_string();
            }
            "k8sNamespace" => kv_item.value = "baas".to_string(),
            "storageClass" => kv_item.value = "nfs-client-delete".to_string(),
            "clusterHostId" => kv_item.value = "host-c4b18622".to_string(),
            "physicalNodeName" => kv_item.value = "k8s-node10".to_string(),
            "physicalNodeUid" => kv_item.value = "6aa49070-eab5-484e-a454-e35695e4fc3e".to_string(),
            "licenseId" => kv_item.value = "2".to_string(),
            "chainId" => kv_item.value = "chain-960eb003".to_string(),
            "namespaceId" => kv_item.value = "namespace-91049979".to_string(),
            _ => {}
        }
    }
    vec![
        TestEnvironment {
            id: "env-baas-141".to_string(),
            name: format!("BaaS 目标环境 ({})", base_url),
            variables: vars_141,
        },
        TestEnvironment {
            id: "env-baas-sandbox".to_string(),
            name: "BaaS 协议仿真沙箱 (本机闭环)".to_string(),
            variables: common_env_vars(sandbox_url, kubeconfig_path, admin_password),
        },
        TestEnvironment {
            id: "env-baas-real".to_string(),
            name: "BaaS 部署联调环境 (127.0.0.1:8888)".to_string(),
            variables: common_env_vars(DEFAULT_BASE_URL, kubeconfig_path, admin_password),
        },
    ]
}

pub fn build_baas_environments(sandbox_url: &str) -> Vec<TestEnvironment> {
    let base_url = env_non_empty("ORBIT_BAAS_BASE_URL");
    let kubeconfig = env_non_empty("ORBIT_BAAS_KUBECONFIG").or_else(|| env_non_empty("KUBECONFIG"));
    let admin_password = env_non_empty("ORBIT_BAAS_ADMIN_PASSWORD");
    build_baas_environments_with(
        sandbox_url,
        base_url.as_deref(),
        kubeconfig.as_deref(),
        admin_password.as_deref(),
    )
}

fn k8s_deploy_body_for_env() -> String {
    serde_json::to_string_pretty(&json!({
        "packageSource": "2",
        "chainVersion": "{{inputs.env.chainVersion}}",
        "chainName": "demo-k8s-chain",
        "namespace": "global",
        "consensusType": "RBFT",
        "certType": "Center",
        "enableTLS": true,
        "chainDeployType": "k8s",
        "remark": "K8s 指定物理节点部署测试",
        "nodes": [
            {
                "name": "node-k8v001",
                "nickname": "vp1",
                "type": "VP",
                "hostId": "{{inputs.env.clusterHostId}}",
                "licenseResourceId": "{{json:inputs.env.licenseId}}",
                "bandWidth": "100Mb",
                "k8sOptions": {
                    "physicalNodeName": "{{inputs.env.physicalNodeName}}",
                    "physicalNodeUid": "{{inputs.env.physicalNodeUid}}",
                    "cpuRequest": 2,
                    "cpuLimit": 4,
                    "memRequest": 4,
                    "memLimit": 8,
                    "storageClass": "{{inputs.env.storageClass}}",
                    "storageSize": "20Gi",
                    "k8sNamespace": "{{inputs.env.k8sNamespace}}"
                }
            },
            {
                "name": "node-k8v002",
                "nickname": "vp2",
                "type": "VP",
                "hostId": "{{inputs.env.clusterHostId}}",
                "licenseResourceId": 202,
                "k8sOptions": {
                    "physicalNodeName": "k8s-node2",
                    "physicalNodeUid": "11ac2be9-a418-4c11-941a-72da10fbc112",
                    "cpuRequest": 2,
                    "cpuLimit": 4,
                    "memRequest": 4,
                    "memLimit": 8,
                    "storageClass": "{{inputs.env.storageClass}}",
                    "storageSize": "20Gi",
                    "k8sNamespace": "{{inputs.env.k8sNamespace}}"
                }
            },
            {
                "name": "node-k8v003",
                "nickname": "vp3",
                "type": "VP",
                "hostId": "{{inputs.env.clusterHostId}}",
                "licenseResourceId": 203,
                "k8sOptions": {
                    "physicalNodeName": "k8s-node3",
                    "physicalNodeUid": "22df3cf0-b529-4d22-852b-83eb21ecd223",
                    "cpuRequest": 2,
                    "cpuLimit": 4,
                    "memRequest": 4,
                    "memLimit": 8,
                    "storageClass": "{{inputs.env.storageClass}}",
                    "storageSize": "20Gi",
                    "k8sNamespace": "{{inputs.env.k8sNamespace}}"
                }
            },
            {
                "name": "node-k8v004",
                "nickname": "vp4",
                "type": "VP",
                "hostId": "{{inputs.env.clusterHostId}}",
                "licenseResourceId": 204,
                "k8sOptions": {
                    "physicalNodeName": "k8s-node4",
                    "physicalNodeUid": "33ef4df1-c630-4e33-963c-94fc32fde334",
                    "cpuRequest": 2,
                    "cpuLimit": 4,
                    "memRequest": 4,
                    "memLimit": 8,
                    "storageClass": "{{inputs.env.storageClass}}",
                    "storageSize": "20Gi",
                    "k8sNamespace": "{{inputs.env.k8sNamespace}}"
                }
            }
        ],
        "customConfigs": {
            "chain.system.http.request.max_content_length": "1024kb",
            "namespace.ns_dynamic.consensus.pool.batch_size": 500
        },
        "nodeCustomConfigs": {
            "node-k8v001": {
                "node.dynamic.log.module.main": "INFO"
            }
        }
    }))
    .unwrap()
}

fn bare_metal_deploy_body_for_env() -> String {
    serde_json::to_string_pretty(&json!({
        "packageSource": "2",
        "chainVersion": "{{inputs.env.chainVersion}}",
        "chainName": "demo-bare-chain",
        "namespace": "global",
        "consensusType": "RBFT",
        "certType": "Center",
        "enableTLS": true,
        "chainDeployType": "bare_metal",
        "remark": "裸金属 4VP+1NVP 测试链",
        "nodes": [
            {
                "name": "node-bmv001", "nickname": "vp1", "type": "VP", "hostId": "host-100001",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": 101, "bandWidth": "100Mb"
            },
            {
                "name": "node-bmv002", "nickname": "vp2", "type": "VP", "hostId": "host-100002",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": 102, "bandWidth": "100Mb"
            },
            {
                "name": "node-bmv003", "nickname": "vp3", "type": "VP", "hostId": "host-100003",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": 103, "bandWidth": "100Mb"
            },
            {
                "name": "node-bmv004", "nickname": "vp4", "type": "VP", "hostId": "host-100004",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": 104, "bandWidth": "100Mb"
            },
            {
                "name": "node-bmn001", "nickname": "nvp1", "type": "NVP",
                "directConnectTo": ["node-bmv001"], "hostId": "host-100004",
                "jsonRpcPort": 8081, "grpcPort": 50011, "grpcApiPort": 11001, "metricPort": 9001,
                "licenseResourceId": 105, "bandWidth": "none"
            }
        ]
    }))
    .unwrap()
}

pub fn build_baas_requests() -> Vec<ApiRequestSpec> {
    let k8s_body = k8s_deploy_body_for_env();
    let bm_body = bare_metal_deploy_body_for_env();
    vec![
        base_req(
            "baas-req-01",
            "01 [鉴权] 获取登录公钥与认证模式",
            "GET",
            "/api/v1/user/public-key",
            vec![],
            "none",
            String::new(),
            vec![],
            AuthConfig::default(),
            vec![
                eq_json("r01-s", "success", "true"),
                not_empty_json("r01-pk", "data.publicKey"),
            ],
            vec![extract_json("r01-ex-pk", "publicKey", "data.publicKey")],
        ),
        base_req(
            "baas-req-02",
            "02 [鉴权] 本地用户登录 (AES-128-CBC)",
            "POST",
            "/api/v1/user/login",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "username": "{{inputs.env.adminUsername}}",
                "password": "{{inputs.js.baas_login_cipher}}"
            }))
            .unwrap(),
            vec![],
            AuthConfig::default(),
            vec![
                eq_json("r02-s", "success", "true"),
                not_empty_json("r02-tok", "data.token"),
            ],
            vec![extract_json("r02-ex-tok", "token", "data.token")],
        ),
        base_req(
            "baas-req-02b",
            "02b [鉴权] Casdoor SSO 获取配置",
            "GET",
            "/api/v1/user/casdoor/config",
            vec![],
            "none",
            String::new(),
            vec![],
            AuthConfig::default(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-02c",
            "02c [鉴权] Casdoor SSO 登录换 Token",
            "POST",
            "/api/v1/user/casdoor/signin",
            vec![
                kv("r02c-code", "code", "mock-code", "SSO 回调 code"),
                kv("r02c-state", "state", "mock-state", "SSO 回调 state"),
            ],
            "none",
            String::new(),
            vec![],
            AuthConfig::default(),
            vec![],
            vec![extract_json("r02c-ex-tok", "token", "data.token")],
        ),
        base_req(
            "baas-req-03",
            "03 [基础] 通用文件上传 (multipart)",
            "POST",
            "/api/v1/common/upload-file",
            vec![],
            "formdata",
            String::new(),
            vec![kv("r03-file", "file", "@{{inputs.env.kubeconfigPath}}", "文件字段固定为 file，前缀 @ 读取本地文件")],
            bearer_env(),
            vec![
                eq_json("r03-s", "success", "true"),
                not_empty_json("r03-uri", "data.uri"),
            ],
            vec![extract_json("r03-ex-uri", "packageFileUri", "data.uri")],
        ),
        base_req(
            "baas-req-04",
            "04 [基础] 查询全局枚举字典",
            "GET",
            "/api/v1/common/enum",
            vec![kv("r04-k", "enumKey", "", "留空返回全部枚举")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-05",
            "05 [资源] 上传/登记链安装包",
            "POST",
            "/api/v1/chainpackage/",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "name": "blockchain_v2.0.0_CentOS7_amd64.tar.gz",
                "fileUri": "{{inputs.env.packageFileUri}}"
            }))
            .unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-06",
            "06 [资源] 主机连通性检测 (K8s/SSH)",
            "POST",
            "/api/v1/host/check-connectivity",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "deployMode": "k8s",
                "specifyPhysicalNode": true,
                "kubeConfigUri": "{{inputs.env.packageFileUri}}",
                "k8sNamespace": "{{inputs.env.k8sNamespace}}",
                "imageRegistry": "{{inputs.env.imageRegistry}}",
                "imagePullSecret": "{{inputs.env.imagePullSecret}}"
            }))
            .unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-07",
            "07 [资源] 创建主机 / 注册 K8s 集群",
            "POST",
            "/api/v1/host/",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "deployMode": "k8s",
                "name": "e2e-k8s-cluster",
                "kubeConfigUri": "{{inputs.env.packageFileUri}}",
                "k8sNamespace": "{{inputs.env.k8sNamespace}}",
                "specifyPhysicalNode": true,
                "imageRegistry": "{{inputs.env.imageRegistry}}",
                "imagePullSecret": "{{inputs.env.imagePullSecret}}",
                "remark": "Hostwren 测试工作台注册"
            }))
            .unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![extract_json("r07-ex-hid", "clusterHostId", "data.hostId")],
        ),
        base_req(
            "baas-req-08",
            "08 [资源] 查询主机详情",
            "GET",
            "/api/v1/host/",
            vec![kv("r08-hid", "hostId", "{{inputs.env.clusterHostId}}", "主机 ID")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-09",
            "09 [资源] 主动同步 K8s 物理节点",
            "POST",
            "/api/v1/host/k8s-nodes/sync",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({ "hostId": "{{inputs.env.clusterHostId}}" })).unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-10",
            "10 [资源] 采集单个 K8s 物理节点机器码",
            "POST",
            "/api/v1/host/k8s-nodes/collect",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "hostId": "{{inputs.env.clusterHostId}}",
                "nodeName": "{{inputs.env.physicalNodeName}}",
                "nodeUid": "{{inputs.env.physicalNodeUid}}"
            }))
            .unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-11",
            "11 [资源] 批量上传 License",
            "POST",
            "/api/v1/license/upload",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "licenses": [
                    { "name": "license-201.lic", "fileUri": "{{inputs.env.packageFileUri}}" }
                ]
            }))
            .unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![extract_json("r11-ex-id", "licenseId", "data.licenses[0].id")],
        ),
        base_req(
            "baas-req-12",
            "12 [资源] 查询 License 关联候选主机",
            "GET",
            "/api/v1/license/relation/hosts",
            vec![kv("r12-id", "id", "{{inputs.env.licenseId}}", "License 数据库整数 ID")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-13",
            "13 [资源] 更新 License 关联主机",
            "PUT",
            "/api/v1/license/relation",
            vec![],
            "json",
            serde_json::to_string_pretty(&json!({
                "id": "{{json:inputs.env.licenseId}}",
                "hostId": "{{inputs.env.licenseQueryHostId}}",
                "parentHostId": "{{inputs.env.clusterHostId}}"
            }))
            .unwrap(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-14",
            "14 [联动] 查询安装包列表",
            "GET",
            "/api/v1/chainpackage/list",
            vec![
                kv("r14-p", "pageIndex", "1", "页码"),
                kv("r14-s", "pageSize", "1000", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![
                eq_json("r14-ok", "success", "true"),
                not_empty_json("r14-ver", "data.list[0].chainVersion"),
            ],
            vec![extract_json("r14-ex-ver", "chainVersion", "data.list[0].chainVersion")],
        ),
        base_req(
            "baas-req-15",
            "15 [联动] 查询版本支持架构列表",
            "GET",
            "/api/v1/chainpackage/arch-list",
            vec![kv("r15-v", "chainVersion", "{{inputs.env.chainVersion}}", "链版本号")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-16",
            "16 [联动] 查询候选部署主机列表",
            "GET",
            "/api/v1/host/list",
            vec![
                kv("r16-dt", "chainDeployType", "k8s", "bare_metal 或 k8s"),
                kv("r16-p", "pageIndex", "1", "页码"),
                kv("r16-s", "pageSize", "100", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![extract_json("r16-ex-ch", "clusterHostId", "data.list[0].hostId")],
        ),
        base_req(
            "baas-req-17",
            "17 [联动] 查询 K8s 可部署物理节点",
            "GET",
            "/api/v1/host/k8s-nodes",
            vec![
                kv("r17-h", "hostId", "{{inputs.env.clusterHostId}}", "父级 K8s 集群 ID"),
                kv("r17-v", "chainVersion", "{{inputs.env.chainVersion}}", "链版本"),
                kv("r17-d", "deployable", "true", "仅可部署节点"),
                kv("r17-p", "pageIndex", "1", "页码"),
                kv("r17-s", "pageSize", "1000", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![
                extract_json("r17-ex-hid", "licenseQueryHostId", "data.list[0].hostId"),
                extract_json("r17-ex-nn", "physicalNodeName", "data.list[0].nodename"),
                extract_json("r17-ex-uid", "physicalNodeUid", "data.list[0].nodeUid"),
            ],
        ),
        base_req(
            "baas-req-18",
            "18 [联动] 查询部署候选 License",
            "GET",
            "/api/v1/host/licenses",
            vec![
                kv("r18-h", "hostId", "{{inputs.env.licenseQueryHostId}}", "指定物理节点时必传派生 hostId"),
                kv("r18-m", "mode", "deploy", "部署必传 deploy"),
                kv("r18-t", "nodeType", "VP", "VP / NVP / LP"),
                kv("r18-p", "pageIndex", "1", "页码"),
                kv("r18-s", "pageSize", "100", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![extract_json("r18-ex-id", "licenseId", "data.licenses[0].id")],
        ),
        base_req(
            "baas-req-19",
            "19 [联动] 查询自定义配置白名单元数据",
            "GET",
            "/api/v1/chain/custom-configs/meta",
            vec![],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-20a",
            "20a [部署] 建链预检查 (K8s 4-VP)",
            "POST",
            "/api/v1/chain/deploy/check",
            vec![],
            "json",
            k8s_body.clone(),
            vec![],
            bearer_env(),
            vec![
                eq_json("r20a-ok", "success", "true"),
                eq_json("r20a-st", "data.status", "1"),
            ],
            vec![],
        ),
        base_req(
            "baas-req-20b",
            "20b [部署] 建链预检查 (裸金属 4VP+1NVP)",
            "POST",
            "/api/v1/chain/deploy/check",
            vec![],
            "json",
            bm_body.clone(),
            vec![],
            bearer_env(),
            vec![
                eq_json("r20b-ok", "success", "true"),
                eq_json("r20b-st", "data.status", "1"),
            ],
            vec![],
        ),
        base_req(
            "baas-req-21a",
            "21a [部署] 正式部署联盟链 (K8s 4-VP)",
            "POST",
            "/api/v1/chain/deploy",
            vec![],
            "json",
            k8s_body,
            vec![],
            bearer_env(),
            vec![
                eq_json("r21a-ok", "success", "true"),
                not_empty_json("r21a-dep", "data.deployId"),
                not_empty_json("r21a-cid", "data.chainId"),
            ],
            vec![
                extract_json("r21a-ex-dep", "deployId", "data.deployId"),
                extract_json("r21a-ex-cid", "chainId", "data.chainId"),
            ],
        ),
        base_req(
            "baas-req-21b",
            "21b [部署] 正式部署联盟链 (裸金属 4VP+1NVP)",
            "POST",
            "/api/v1/chain/deploy",
            vec![],
            "json",
            bm_body,
            vec![],
            bearer_env(),
            vec![
                eq_json("r21b-ok", "success", "true"),
                not_empty_json("r21b-dep", "data.deployId"),
                not_empty_json("r21b-cid", "data.chainId"),
            ],
            vec![
                extract_json("r21b-ex-dep", "deployId", "data.deployId"),
                extract_json("r21b-ex-cid", "chainId", "data.chainId"),
            ],
        ),
        base_req(
            "baas-req-22",
            "22 [验收] 查询部署状态 (deploy/status)",
            "GET",
            "/api/v1/chain/deploy/status",
            vec![kv("r22-d", "deployId", "{{inputs.env.deployId}}", "部署任务 ID")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-23",
            "23 [验收] 查询自建联盟链列表",
            "GET",
            "/api/v1/chain/list",
            vec![
                kv("r23-m", "manageType", "1", "1=自建部署，0=纳管"),
                kv("r23-p", "pageIndex", "1", "页码"),
                kv("r23-s", "pageSize", "10", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-24",
            "24 [验收] 查询联盟链详情 (含 actionStatus)",
            "GET",
            "/api/v1/chain/",
            vec![kv("r24-c", "chainId", "{{inputs.env.chainId}}", "链 ID")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-25a",
            "25a [验收] 查询节点列表 (进程维度)",
            "GET",
            "/api/v1/chain/node/list",
            vec![
                kv("r25a-c", "chainId", "{{inputs.env.chainId}}", "链 ID"),
                kv("r25a-p", "pageIndex", "1", "页码"),
                kv("r25a-s", "pageSize", "100", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![extract_json("r25a-ex-nid", "nodeId", "data.list[0].nodeId")],
        ),
        base_req(
            "baas-req-25b",
            "25b [验收] 查询节点列表 (分区同步维度)",
            "GET",
            "/api/v1/chain/node/list",
            vec![
                kv("r25b-c", "chainId", "{{inputs.env.chainId}}", "链 ID"),
                kv("r25b-ns", "namespaceId", "{{inputs.env.namespaceId}}", "传入触发 peer status 同步"),
                kv("r25b-p", "pageIndex", "1", "页码"),
                kv("r25b-s", "pageSize", "100", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-26",
            "26 [验收] 查询单个节点详情与部署日志",
            "GET",
            "/api/v1/chain/node/",
            vec![
                kv("r26-n", "nodeId", "{{inputs.env.nodeId}}", "节点 ID"),
                kv("r26-a", "actionType", "chain-deploy", "动作类型"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![],
            vec![],
        ),
        base_req(
            "baas-req-27",
            "27 [验收] 查询链分区列表 (取主分区 ID)",
            "GET",
            "/api/v1/namespace/list",
            vec![
                kv("r27-c", "chainId", "{{inputs.env.chainId}}", "链 ID"),
                kv("r27-p", "pageIndex", "1", "页码"),
                kv("r27-s", "pageSize", "10", "每页条数"),
            ],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![
                eq_json("r27-ok", "success", "true"),
                not_empty_json("r27-id", "data.list[0].id"),
            ],
            vec![extract_json("r27-ex-ns", "namespaceId", "data.list[0].id")],
        ),
        base_req(
            "baas-req-28",
            "28 [验收] 查询主分区详情",
            "GET",
            "/api/v1/namespace/detail",
            vec![kv("r28-ns", "namespaceId", "{{inputs.env.namespaceId}}", "主分区 ID")],
            "none",
            String::new(),
            vec![],
            bearer_env(),
            vec![
                eq_json("r28-ok", "success", "true"),
                eq_json("r28-st", "data.status", "0"),
            ],
            vec![],
        ),
    ]
}

fn flow_node_step(
    id: &str,
    key: &str,
    parent_id: Option<&str>,
    title: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    request: ApiRequestSpec,
    polling: PollingPolicy,
) -> FlowNode {
    FlowNode {
        id: id.to_string(),
        key: key.to_string(),
        parent_id: parent_id.map(str::to_string),
        kind: "api_step".to_string(),
        title: title.to_string(),
        position: NodePos { x, y },
        width: Some(width),
        height: Some(height),
        max_concurrency: None,
        failure_policy: None,
        ref_request_id: None,
        request: Some(request),
        notify: None,
        delay: None,
        sub_flow: None,
        ssh: None,
        db: None,
        polling,
        for_each: crate::models::ForEachPolicy::default(),
    }
}

fn flow_group(
    id: &str,
    key: &str,
    title: &str,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    max_concurrency: usize,
) -> FlowNode {
    FlowNode {
        id: id.to_string(),
        key: key.to_string(),
        parent_id: None,
        kind: "parallel_group".to_string(),
        title: title.to_string(),
        position: NodePos { x, y },
        width: Some(width),
        height: Some(height),
        max_concurrency: Some(max_concurrency),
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
    }
}

fn flow_edge(id: &str, source: &str, target: &str) -> FlowEdge {
    FlowEdge {
        id: id.to_string(),
        source: source.to_string(),
        source_handle: "pass".to_string(),
        target: target.to_string(),
    }
}

fn k8s_flow_deploy_body() -> String {
    serde_json::to_string_pretty(&json!({
        "packageSource": "2",
        "chainVersion": "{{inputs.nodes.pkg_list.data.list[0].chainVersion}}",
        "chainName": "{{inputs.js.baas_chain_gen.k8sChainName}}",
        "namespace": "{{inputs.namespace}}",
        "consensusType": "{{inputs.consensusType}}",
        "certType": "Center",
        "enableTLS": "{{json:inputs.enableTLS}}",
        "chainDeployType": "k8s",
        "remark": "{{inputs.remark}}",
        "nodes": [
            {
                "name": "{{inputs.js.baas_chain_gen.vp1NodeId}}",
                "nickname": "vp1",
                "type": "VP",
                "hostId": "{{inputs.nodes.host_list.data.list[0].hostId}}",
                "licenseResourceId": "{{json:inputs.nodes.lic_vp1.data.licenses[0].id}}",
                "bandWidth": "100Mb",
                "k8sOptions": {
                    "physicalNodeName": "{{inputs.nodes.k8s_nodes.data.list[0].nodename}}",
                    "physicalNodeUid": "{{inputs.nodes.k8s_nodes.data.list[0].nodeUid}}",
                    "cpuRequest": "{{json:inputs.cpuRequest}}",
                    "cpuLimit": "{{json:inputs.cpuLimit}}",
                    "memRequest": "{{json:inputs.memRequest}}",
                    "memLimit": "{{json:inputs.memLimit}}",
                    "storageClass": "{{inputs.storageClass}}",
                    "storageSize": "{{inputs.storageSize}}",
                    "k8sNamespace": "{{inputs.nodes.host_list.data.list[0].k8sNamespace}}"
                }
            },
            {
                "name": "{{inputs.js.baas_chain_gen.vp2NodeId}}",
                "nickname": "vp2",
                "type": "VP",
                "hostId": "{{inputs.nodes.host_list.data.list[0].hostId}}",
                "licenseResourceId": "{{json:inputs.nodes.lic_vp2.data.licenses[0].id}}",
                "k8sOptions": {
                    "physicalNodeName": "{{inputs.nodes.k8s_nodes.data.list[1].nodename}}",
                    "physicalNodeUid": "{{inputs.nodes.k8s_nodes.data.list[1].nodeUid}}",
                    "cpuRequest": "{{json:inputs.cpuRequest}}",
                    "cpuLimit": "{{json:inputs.cpuLimit}}",
                    "memRequest": "{{json:inputs.memRequest}}",
                    "memLimit": "{{json:inputs.memLimit}}",
                    "storageClass": "{{inputs.storageClass}}",
                    "storageSize": "{{inputs.storageSize}}",
                    "k8sNamespace": "{{inputs.nodes.host_list.data.list[0].k8sNamespace}}"
                }
            },
            {
                "name": "{{inputs.js.baas_chain_gen.vp3NodeId}}",
                "nickname": "vp3",
                "type": "VP",
                "hostId": "{{inputs.nodes.host_list.data.list[0].hostId}}",
                "licenseResourceId": "{{json:inputs.nodes.lic_vp3.data.licenses[0].id}}",
                "k8sOptions": {
                    "physicalNodeName": "{{inputs.nodes.k8s_nodes.data.list[2].nodename}}",
                    "physicalNodeUid": "{{inputs.nodes.k8s_nodes.data.list[2].nodeUid}}",
                    "cpuRequest": "{{json:inputs.cpuRequest}}",
                    "cpuLimit": "{{json:inputs.cpuLimit}}",
                    "memRequest": "{{json:inputs.memRequest}}",
                    "memLimit": "{{json:inputs.memLimit}}",
                    "storageClass": "{{inputs.storageClass}}",
                    "storageSize": "{{inputs.storageSize}}",
                    "k8sNamespace": "{{inputs.nodes.host_list.data.list[0].k8sNamespace}}"
                }
            },
            {
                "name": "{{inputs.js.baas_chain_gen.vp4NodeId}}",
                "nickname": "vp4",
                "type": "VP",
                "hostId": "{{inputs.nodes.host_list.data.list[0].hostId}}",
                "licenseResourceId": "{{json:inputs.nodes.lic_vp4.data.licenses[0].id}}",
                "k8sOptions": {
                    "physicalNodeName": "{{inputs.nodes.k8s_nodes.data.list[3].nodename}}",
                    "physicalNodeUid": "{{inputs.nodes.k8s_nodes.data.list[3].nodeUid}}",
                    "cpuRequest": "{{json:inputs.cpuRequest}}",
                    "cpuLimit": "{{json:inputs.cpuLimit}}",
                    "memRequest": "{{json:inputs.memRequest}}",
                    "memLimit": "{{json:inputs.memLimit}}",
                    "storageClass": "{{inputs.storageClass}}",
                    "storageSize": "{{inputs.storageSize}}",
                    "k8sNamespace": "{{inputs.nodes.host_list.data.list[0].k8sNamespace}}"
                }
            }
        ],
        "customConfigs": {
            "chain.system.http.request.max_content_length": "1024kb",
            "namespace.ns_dynamic.consensus.pool.batch_size": 500
        }
    }))
    .unwrap()
}

pub fn build_baas_k8s_flow(poll_ms: u64) -> FunctionalFlow {
    let deploy_body = k8s_flow_deploy_body();
    let poll_status = PollingPolicy {
        enabled: true,
        interval_ms: poll_ms,
        max_attempts: 60,
        max_duration_ms: 600_000,
        until_assertions: vec![eq_json("k8s-ps-u", "data.status", "1")],
        fail_fast_assertions: vec![eq_json("k8s-ps-f", "data.status", "2")],
    };
    let poll_chain = PollingPolicy {
        enabled: true,
        interval_ms: poll_ms,
        max_attempts: 60,
        max_duration_ms: 600_000,
        until_assertions: vec![
            eq_json("k8s-pc-u1", "data.status", "0"),
            eq_json("k8s-pc-u2", "data.actionStatus.status", "2"),
        ],
        fail_fast_assertions: vec![eq_json("k8s-pc-f", "data.actionStatus.status", "3")],
    };

    FunctionalFlow {
        id: "flow-baas-k8s-deploy".to_string(),
        name: "BaaS 联盟链部署全链路 (K8s 物理节点 4-VP)".to_string(),
        folder: String::new(),
        description: "完整覆盖登录(AES)→级联查询→4物理节点License并发查询→预检查门禁→部署→双路轮询(防卡死Fail-Fast)→主分区验收。把入参 remark 设为 SIMULATE_EARLY_FAIL 可验证早期失败立停。".to_string(),
        default_egress_server_id: None,
        inputs: vec![
            kv("k8s-in-prefix", "chainNamePrefix", "hwk8s", "纯字母数字前缀（每轮拼 runTag 防重名）"),
            kv("k8s-in-ns", "namespace", "global", "主分区昵称（真实 ID 由后端生成）"),
            kv("k8s-in-cons", "consensusType", "RBFT", "共识类型：RBFT / NoxBFT / DagBFT / SOLO"),
            kv("k8s-in-tls", "enableTLS", "true", "是否开启 TLS"),
            kv("k8s-in-sc", "storageClass", "nfs-client-delete", "集群 StorageClass 名称（141 可用）"),
            kv("k8s-in-creq", "cpuRequest", "1", "CPU 请求（核）"),
            kv("k8s-in-clim", "cpuLimit", "1", "CPU 限制（核）"),
            kv("k8s-in-mreq", "memRequest", "2", "内存请求（Gi）"),
            kv("k8s-in-mlim", "memLimit", "2", "内存限制（Gi）"),
            kv("k8s-in-stor", "storageSize", "20Gi", "节点存储大小"),
            kv("k8s-in-remark", "remark", "K8s E2E", "设为 SIMULATE_EARLY_FAIL 可触发沙箱早期失败立停"),
        ],
        nodes: vec![
            flow_node_step(
                "bk8s-pub", "pub_key", None, "0.1 获取加密公钥", 20.0, 230.0, 220.0, 108.0,
                base_req("bk8s-r-pub", "获取公钥", "GET", "/api/v1/user/public-key", vec![], "none", String::new(), vec![], AuthConfig::default(), vec![eq_json("bk8s-p-ok", "success", "true"), not_empty_json("bk8s-p-k", "data.publicKey")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-login", "login", None, "0.2 AES 登录鉴权", 275.0, 230.0, 220.0, 108.0,
                base_req(
                    "bk8s-r-login", "本地登录", "POST", "/api/v1/user/login", vec![], "json",
                    json!({ "username": "{{inputs.env.adminUsername}}", "password": "{{inputs.js.baas_login_cipher}}" }).to_string(),
                    vec![], AuthConfig::default(),
                    vec![eq_json("bk8s-l-ok", "success", "true"), not_empty_json("bk8s-l-t", "data.token")],
                    vec![],
                ),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-pkg", "pkg_list", None, "1. 查询安装包版本", 530.0, 230.0, 220.0, 108.0,
                base_req(
                    "bk8s-r-pkg", "安装包列表", "GET", "/api/v1/chainpackage/list",
                    vec![kv("bk8s-pkg-p", "pageIndex", "1", ""), kv("bk8s-pkg-s", "pageSize", "1000", "")],
                    "none", String::new(), vec![], bearer_login(),
                    vec![eq_json("bk8s-pkg-ok", "success", "true"), not_empty_json("bk8s-pkg-v", "data.list[0].chainVersion")],
                    vec![],
                ),
                PollingPolicy::default(),
            ),
            flow_group("bk8s-grp-cas", "cascade_group", "级联元数据并发组", 785.0, 30.0, 276.0, 524.0, 4),
            flow_node_step(
                "bk8s-arch", "arch_list", Some("bk8s-grp-cas"), "2. 版本架构可用性", 16.0, 74.0, 244.0, 100.0,
                base_req("bk8s-r-arch", "架构列表", "GET", "/api/v1/chainpackage/arch-list", vec![kv("bk8s-a-v", "chainVersion", "{{inputs.nodes.pkg_list.data.list[0].chainVersion}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bk8s-a-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-hosts", "host_list", Some("bk8s-grp-cas"), "3. 查询 K8s 集群主机", 16.0, 186.0, 244.0, 100.0,
                base_req("bk8s-r-hosts", "主机列表", "GET", "/api/v1/host/list", vec![kv("bk8s-h-t", "chainDeployType", "k8s", ""), kv("bk8s-h-p", "pageIndex", "1", ""), kv("bk8s-h-s", "pageSize", "100", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bk8s-h-ok", "success", "true"), not_empty_json("bk8s-h-id", "data.list[0].hostId")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-meta", "cfg_meta", Some("bk8s-grp-cas"), "6. 自定义配置白名单", 16.0, 298.0, 244.0, 100.0,
                base_req("bk8s-r-meta", "配置元数据", "GET", "/api/v1/chain/custom-configs/meta", vec![], "none", String::new(), vec![], bearer_login(), vec![eq_json("bk8s-m-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-enum", "enums", Some("bk8s-grp-cas"), "0.3 查询全局枚举", 16.0, 410.0, 244.0, 100.0,
                base_req("bk8s-r-enum", "枚举字典", "GET", "/api/v1/common/enum", vec![], "none", String::new(), vec![], bearer_login(), vec![eq_json("bk8s-e-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-nodes", "k8s_nodes", None, "4. 查可部署物理节点", 1096.0, 230.0, 226.0, 108.0,
                base_req(
                    "bk8s-r-nodes", "K8s 物理节点", "GET", "/api/v1/host/k8s-nodes",
                    vec![
                        kv("bk8s-n-h", "hostId", "{{inputs.nodes.host_list.data.list[0].hostId}}", ""),
                        kv("bk8s-n-v", "chainVersion", "{{inputs.nodes.pkg_list.data.list[0].chainVersion}}", ""),
                        kv("bk8s-n-d", "deployable", "true", ""),
                        kv("bk8s-n-p", "pageIndex", "1", ""),
                        kv("bk8s-n-s", "pageSize", "1000", ""),
                    ],
                    "none", String::new(), vec![], bearer_login(),
                    vec![eq_json("bk8s-n-ok", "success", "true"), not_empty_json("bk8s-n-0", "data.list[3].nodeUid")],
                    vec![],
                ),
                PollingPolicy::default(),
            ),
            flow_group("bk8s-grp-lic", "lic_group", "5. 四节点 License 并发查询", 1358.0, 30.0, 276.0, 524.0, 4),
            flow_node_step(
                "bk8s-lic1", "lic_vp1", Some("bk8s-grp-lic"), "VP1 物理节点 License", 16.0, 74.0, 244.0, 100.0,
                base_req("bk8s-r-l1", "VP1 License", "GET", "/api/v1/host/licenses", vec![kv("l1-h", "hostId", "{{inputs.nodes.k8s_nodes.data.list[0].hostId}}", ""), kv("l1-m", "mode", "deploy", ""), kv("l1-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("l1-ok", "success", "true"), not_empty_json("l1-id", "data.licenses[0].id")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-lic2", "lic_vp2", Some("bk8s-grp-lic"), "VP2 物理节点 License", 16.0, 186.0, 244.0, 100.0,
                base_req("bk8s-r-l2", "VP2 License", "GET", "/api/v1/host/licenses", vec![kv("l2-h", "hostId", "{{inputs.nodes.k8s_nodes.data.list[1].hostId}}", ""), kv("l2-m", "mode", "deploy", ""), kv("l2-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("l2-ok", "success", "true"), not_empty_json("l2-id", "data.licenses[0].id")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-lic3", "lic_vp3", Some("bk8s-grp-lic"), "VP3 物理节点 License", 16.0, 298.0, 244.0, 100.0,
                base_req("bk8s-r-l3", "VP3 License", "GET", "/api/v1/host/licenses", vec![kv("l3-h", "hostId", "{{inputs.nodes.k8s_nodes.data.list[2].hostId}}", ""), kv("l3-m", "mode", "deploy", ""), kv("l3-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("l3-ok", "success", "true"), not_empty_json("l3-id", "data.licenses[0].id")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-lic4", "lic_vp4", Some("bk8s-grp-lic"), "VP4 物理节点 License", 16.0, 410.0, 244.0, 100.0,
                base_req("bk8s-r-l4", "VP4 License", "GET", "/api/v1/host/licenses", vec![kv("l4-h", "hostId", "{{inputs.nodes.k8s_nodes.data.list[3].hostId}}", ""), kv("l4-m", "mode", "deploy", ""), kv("l4-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("l4-ok", "success", "true"), not_empty_json("l4-id", "data.licenses[0].id")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-check", "deploy_check", None, "7. 建链预检查门禁", 1670.0, 230.0, 230.0, 108.0,
                base_req("bk8s-r-check", "部署预检查", "POST", "/api/v1/chain/deploy/check", vec![], "json", deploy_body.clone(), vec![], bearer_login(), vec![eq_json("bk8s-ck-ok", "success", "true"), eq_json("bk8s-ck-st", "data.status", "1")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-deploy", "deploy", None, "8. 正式发起 K8s 部署", 1936.0, 230.0, 230.0, 108.0,
                base_req("bk8s-r-deploy", "正式部署", "POST", "/api/v1/chain/deploy", vec![], "json", deploy_body, vec![], bearer_login(), vec![eq_json("bk8s-dp-ok", "success", "true"), not_empty_json("bk8s-dp-id", "data.deployId"), not_empty_json("bk8s-dp-cid", "data.chainId")], vec![]),
                PollingPolicy::default(),
            ),
            flow_group("bk8s-grp-poll", "poll_group", "9. 双路轮询监控 (防早期卡死)", 2202.0, 130.0, 276.0, 300.0, 2),
            flow_node_step(
                "bk8s-ps", "poll_status", Some("bk8s-grp-poll"), "轮询 deploy/status", 16.0, 74.0, 244.0, 100.0,
                base_req("bk8s-r-ps", "部署状态", "GET", "/api/v1/chain/deploy/status", vec![kv("ps-d", "deployId", "{{inputs.nodes.deploy.data.deployId}}", "")], "none", String::new(), vec![], bearer_login(), vec![], vec![]),
                poll_status,
            ),
            flow_node_step(
                "bk8s-pc", "poll_chain", Some("bk8s-grp-poll"), "轮询 chain/ actionStatus", 16.0, 186.0, 244.0, 100.0,
                base_req("bk8s-r-pc", "链详情状态", "GET", "/api/v1/chain/", vec![kv("pc-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", "")], "none", String::new(), vec![], bearer_login(), vec![], vec![]),
                poll_chain,
            ),
            flow_node_step(
                "bk8s-nslist", "ns_list", None, "10a. 获取主分区 ID", 2514.0, 230.0, 224.0, 108.0,
                base_req("bk8s-r-nslist", "分区列表", "GET", "/api/v1/namespace/list", vec![kv("nsl-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", ""), kv("nsl-p", "pageIndex", "1", ""), kv("nsl-s", "pageSize", "10", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("nsl-ok", "success", "true"), not_empty_json("nsl-id", "data.list[0].id")], vec![]),
                PollingPolicy::default(),
            ),
            flow_group("bk8s-grp-ver", "verify_group", "10b. 部署验收并发组", 2774.0, 30.0, 276.0, 524.0, 4),
            flow_node_step(
                "bk8s-nsd", "ns_detail", Some("bk8s-grp-ver"), "主分区详情验收", 16.0, 74.0, 244.0, 100.0,
                base_req("bk8s-r-nsd", "分区详情", "GET", "/api/v1/namespace/detail", vec![kv("nsd-id", "namespaceId", "{{inputs.nodes.ns_list.data.list[0].id}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("nsd-ok", "success", "true"), eq_json("nsd-st", "data.status", "0")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-nsn", "ns_nodes", Some("bk8s-grp-ver"), "分区节点同步验收", 16.0, 186.0, 244.0, 100.0,
                base_req("bk8s-r-nsn", "分区节点状态", "GET", "/api/v1/chain/node/list", vec![kv("nsn-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", ""), kv("nsn-ns", "namespaceId", "{{inputs.nodes.ns_list.data.list[0].id}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("nsn-ok", "success", "true"), eq_json("nsn-s0", "data.list[0].status", "0")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-nlog", "node_log", Some("bk8s-grp-ver"), "VP1 节点部署阶段日志", 16.0, 298.0, 244.0, 100.0,
                base_req("bk8s-r-nlog", "节点详情日志", "GET", "/api/v1/chain/node/", vec![kv("nl-n", "nodeId", "{{inputs.js.baas_chain_gen.vp1NodeId}}", ""), kv("nl-a", "actionType", "chain-deploy", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("nl-ok", "success", "true"), eq_json("nl-st", "data.actionStatus.status", "2")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bk8s-clist", "chain_list", Some("bk8s-grp-ver"), "自建链列表核对", 16.0, 410.0, 244.0, 100.0,
                base_req("bk8s-r-clist", "自建链列表", "GET", "/api/v1/chain/list", vec![kv("cl-m", "manageType", "1", ""), kv("cl-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("cl-ok", "success", "true"), not_empty_json("cl-0", "data.list[0].chainId")], vec![]),
                PollingPolicy::default(),
            ),
        ],
        edges: vec![
            flow_edge("ek-1", "bk8s-pub", "bk8s-login"),
            flow_edge("ek-2", "bk8s-login", "bk8s-pkg"),
            flow_edge("ek-3", "bk8s-pkg", "bk8s-grp-cas"),
            flow_edge("ek-4", "bk8s-grp-cas", "bk8s-nodes"),
            flow_edge("ek-5", "bk8s-nodes", "bk8s-grp-lic"),
            flow_edge("ek-6", "bk8s-grp-lic", "bk8s-check"),
            flow_edge("ek-7", "bk8s-check", "bk8s-deploy"),
            flow_edge("ek-8", "bk8s-deploy", "bk8s-grp-poll"),
            flow_edge("ek-9", "bk8s-grp-poll", "bk8s-nslist"),
            flow_edge("ek-10", "bk8s-nslist", "bk8s-grp-ver"),
        ],
        notify_policy: Default::default(),
        cookie_jar_enabled: true,
        dataset_format: "csv".to_string(),
        dataset_text: String::new(),
    }
}

fn bm_flow_deploy_body() -> String {
    serde_json::to_string_pretty(&json!({
        "packageSource": "2",
        "chainVersion": "{{inputs.nodes.pkg_list.data.list[0].chainVersion}}",
        "chainName": "{{inputs.js.baas_chain_gen.bmChainName}}",
        "namespace": "{{inputs.namespace}}",
        "consensusType": "{{inputs.consensusType}}",
        "certType": "Center",
        "enableTLS": "{{json:inputs.enableTLS}}",
        "chainDeployType": "bare_metal",
        "remark": "{{inputs.remark}}",
        "nodes": [
            {
                "name": "{{inputs.js.baas_chain_gen.vp1NodeId}}", "nickname": "vp1", "type": "VP",
                "hostId": "{{inputs.nodes.ssh_hosts.data.list[0].hostId}}",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": "{{json:inputs.nodes.lic_vp1.data.licenses[0].id}}", "bandWidth": "100Mb"
            },
            {
                "name": "{{inputs.js.baas_chain_gen.vp2NodeId}}", "nickname": "vp2", "type": "VP",
                "hostId": "{{inputs.nodes.ssh_hosts.data.list[1].hostId}}",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": "{{json:inputs.nodes.lic_vp2.data.licenses[0].id}}", "bandWidth": "100Mb"
            },
            {
                "name": "{{inputs.js.baas_chain_gen.vp3NodeId}}", "nickname": "vp3", "type": "VP",
                "hostId": "{{inputs.nodes.ssh_hosts.data.list[2].hostId}}",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": "{{json:inputs.nodes.lic_vp3.data.licenses[0].id}}", "bandWidth": "100Mb"
            },
            {
                "name": "{{inputs.js.baas_chain_gen.vp4NodeId}}", "nickname": "vp4", "type": "VP",
                "hostId": "{{inputs.nodes.ssh_hosts.data.list[3].hostId}}",
                "jsonRpcPort": 8080, "grpcPort": 50010, "grpcApiPort": 11000, "metricPort": 9000,
                "licenseResourceId": "{{json:inputs.nodes.lic_vp4.data.licenses[0].id}}", "bandWidth": "100Mb"
            },
            {
                "name": "{{inputs.js.baas_chain_gen.nvp1NodeId}}", "nickname": "nvp1", "type": "NVP",
                "directConnectTo": ["{{inputs.js.baas_chain_gen.vp1NodeId}}"],
                "hostId": "{{inputs.nodes.ssh_hosts.data.list[3].hostId}}",
                "jsonRpcPort": 8081, "grpcPort": 50011, "grpcApiPort": 11001, "metricPort": 9001,
                "licenseResourceId": "{{json:inputs.nodes.lic_nvp1.data.licenses[1].id}}", "bandWidth": "none"
            }
        ]
    }))
    .unwrap()
}

pub fn build_baas_bare_metal_flow(poll_ms: u64) -> FunctionalFlow {
    let deploy_body = bm_flow_deploy_body();
    let poll_status = PollingPolicy {
        enabled: true,
        interval_ms: poll_ms,
        max_attempts: 60,
        max_duration_ms: 600_000,
        until_assertions: vec![eq_json("bm-ps-u", "data.status", "1")],
        fail_fast_assertions: vec![eq_json("bm-ps-f", "data.status", "2")],
    };
    let poll_chain = PollingPolicy {
        enabled: true,
        interval_ms: poll_ms,
        max_attempts: 60,
        max_duration_ms: 600_000,
        until_assertions: vec![
            eq_json("bm-pc-u1", "data.status", "0"),
            eq_json("bm-pc-u2", "data.actionStatus.status", "2"),
        ],
        fail_fast_assertions: vec![eq_json("bm-pc-f", "data.actionStatus.status", "3")],
    };

    FunctionalFlow {
        id: "flow-baas-bare-metal-deploy".to_string(),
        name: "BaaS 联盟链部署全链路 (裸金属 4VP+1NVP)".to_string(),
        folder: String::new(),
        description: "裸金属 SSH 主机 4 个共识节点 + 1 个直连 NVP 节点部署与验收流程（含端口、bandWidth 与 directConnectTo 校验）。".to_string(),
        default_egress_server_id: None,
        inputs: vec![
            kv("bm-in-prefix", "chainNamePrefix", "hwbm", "纯字母数字链名称前缀"),
            kv("bm-in-ns", "namespace", "global", "主分区昵称"),
            kv("bm-in-cons", "consensusType", "RBFT", "共识类型"),
            kv("bm-in-tls", "enableTLS", "true", "是否开启 TLS"),
            kv("bm-in-remark", "remark", "BareMetal E2E", "备注（设为 SIMULATE_EARLY_FAIL 触发早期失败立停）"),
        ],
        nodes: vec![
            flow_node_step(
                "bm-pub", "pub_key", None, "0.1 获取加密公钥", 20.0, 240.0, 220.0, 108.0,
                base_req("bm-r-pub", "获取公钥", "GET", "/api/v1/user/public-key", vec![], "none", String::new(), vec![], AuthConfig::default(), vec![eq_json("bm-p-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-login", "login", None, "0.2 AES 登录鉴权", 275.0, 240.0, 220.0, 108.0,
                base_req(
                    "bm-r-login", "本地登录", "POST", "/api/v1/user/login", vec![], "json",
                    json!({ "username": "{{inputs.env.adminUsername}}", "password": "{{inputs.js.baas_login_cipher}}" }).to_string(),
                    vec![], AuthConfig::default(), vec![eq_json("bm-l-ok", "success", "true"), not_empty_json("bm-l-t", "data.token")], vec![],
                ),
                PollingPolicy::default(),
            ),
            flow_group("bm-grp-prep", "prep_group", "前置查询并发组", 530.0, 88.0, 276.0, 412.0, 3),
            flow_node_step(
                "bm-pkg", "pkg_list", Some("bm-grp-prep"), "1. 查询安装包版本", 16.0, 74.0, 244.0, 100.0,
                base_req("bm-r-pkg", "安装包列表", "GET", "/api/v1/chainpackage/list", vec![kv("bm-pkg-p", "pageIndex", "1", ""), kv("bm-pkg-s", "pageSize", "1000", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bm-pkg-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-hosts", "ssh_hosts", Some("bm-grp-prep"), "3. 查询裸金属主机", 16.0, 186.0, 244.0, 100.0,
                base_req("bm-r-hosts", "SSH 主机列表", "GET", "/api/v1/host/list", vec![kv("bm-h-t", "chainDeployType", "bare_metal", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bm-h-ok", "success", "true"), not_empty_json("bm-h-3", "data.list[3].hostId")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-meta", "cfg_meta", Some("bm-grp-prep"), "6. 配置白名单元数据", 16.0, 298.0, 244.0, 100.0,
                base_req("bm-r-meta", "配置元数据", "GET", "/api/v1/chain/custom-configs/meta", vec![], "none", String::new(), vec![], bearer_login(), vec![eq_json("bm-m-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_group("bm-grp-lic", "lic_group", "5. 5节点 License 并发查询", 842.0, 88.0, 532.0, 412.0, 5),
            flow_node_step(
                "bm-l1", "lic_vp1", Some("bm-grp-lic"), "VP1 License", 16.0, 74.0, 244.0, 100.0,
                base_req("bm-r-l1", "VP1 License", "GET", "/api/v1/host/licenses", vec![kv("bml1-h", "hostId", "{{inputs.nodes.ssh_hosts.data.list[0].hostId}}", ""), kv("bml1-m", "mode", "deploy", ""), kv("bml1-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bml1-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-l2", "lic_vp2", Some("bm-grp-lic"), "VP2 License", 272.0, 74.0, 244.0, 100.0,
                base_req("bm-r-l2", "VP2 License", "GET", "/api/v1/host/licenses", vec![kv("bml2-h", "hostId", "{{inputs.nodes.ssh_hosts.data.list[1].hostId}}", ""), kv("bml2-m", "mode", "deploy", ""), kv("bml2-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bml2-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-l3", "lic_vp3", Some("bm-grp-lic"), "VP3 License", 16.0, 186.0, 244.0, 100.0,
                base_req("bm-r-l3", "VP3 License", "GET", "/api/v1/host/licenses", vec![kv("bml3-h", "hostId", "{{inputs.nodes.ssh_hosts.data.list[2].hostId}}", ""), kv("bml3-m", "mode", "deploy", ""), kv("bml3-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bml3-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-l4", "lic_vp4", Some("bm-grp-lic"), "VP4 License", 272.0, 186.0, 244.0, 100.0,
                base_req("bm-r-l4", "VP4 License", "GET", "/api/v1/host/licenses", vec![kv("bml4-h", "hostId", "{{inputs.nodes.ssh_hosts.data.list[3].hostId}}", ""), kv("bml4-m", "mode", "deploy", ""), kv("bml4-t", "nodeType", "VP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bml4-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-ln", "lic_nvp1", Some("bm-grp-lic"), "NVP1 License", 16.0, 298.0, 244.0, 100.0,
                base_req("bm-r-ln", "NVP1 License", "GET", "/api/v1/host/licenses", vec![kv("bmln-h", "hostId", "{{inputs.nodes.ssh_hosts.data.list[3].hostId}}", ""), kv("bmln-m", "mode", "deploy", ""), kv("bmln-t", "nodeType", "NVP", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bmln-ok", "success", "true")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-check", "deploy_check", None, "7. 建链预检查门禁", 1410.0, 240.0, 230.0, 108.0,
                base_req("bm-r-check", "部署预检查", "POST", "/api/v1/chain/deploy/check", vec![], "json", deploy_body.clone(), vec![], bearer_login(), vec![eq_json("bm-ck-ok", "success", "true"), eq_json("bm-ck-st", "data.status", "1")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-deploy", "deploy", None, "8. 正式发起裸金属部署", 1676.0, 240.0, 230.0, 108.0,
                base_req("bm-r-deploy", "正式部署", "POST", "/api/v1/chain/deploy", vec![], "json", deploy_body, vec![], bearer_login(), vec![eq_json("bm-dp-ok", "success", "true"), not_empty_json("bm-dp-id", "data.deployId")], vec![]),
                PollingPolicy::default(),
            ),
            flow_group("bm-grp-poll", "poll_group", "9. 双路轮询监控", 1942.0, 144.0, 276.0, 300.0, 2),
            flow_node_step(
                "bm-ps", "poll_status", Some("bm-grp-poll"), "轮询 deploy/status", 16.0, 74.0, 244.0, 100.0,
                base_req("bm-r-ps", "部署状态", "GET", "/api/v1/chain/deploy/status", vec![kv("bmps-d", "deployId", "{{inputs.nodes.deploy.data.deployId}}", "")], "none", String::new(), vec![], bearer_login(), vec![], vec![]),
                poll_status,
            ),
            flow_node_step(
                "bm-pc", "poll_chain", Some("bm-grp-poll"), "轮询 chain/ actionStatus", 16.0, 186.0, 244.0, 100.0,
                base_req("bm-r-pc", "链详情状态", "GET", "/api/v1/chain/", vec![kv("bmpc-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", "")], "none", String::new(), vec![], bearer_login(), vec![], vec![]),
                poll_chain,
            ),
            flow_node_step(
                "bm-nslist", "ns_list", None, "10a. 获取主分区 ID", 2254.0, 240.0, 224.0, 108.0,
                base_req("bm-r-nslist", "分区列表", "GET", "/api/v1/namespace/list", vec![kv("bmnsl-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bmnsl-ok", "success", "true"), not_empty_json("bmnsl-id", "data.list[0].id")], vec![]),
                PollingPolicy::default(),
            ),
            flow_group("bm-grp-ver", "verify_group", "10b. 部署验收并发组", 2514.0, 144.0, 276.0, 300.0, 2),
            flow_node_step(
                "bm-nsd", "ns_detail", Some("bm-grp-ver"), "主分区详情验收", 16.0, 74.0, 244.0, 100.0,
                base_req("bm-r-nsd", "分区详情", "GET", "/api/v1/namespace/detail", vec![kv("bmnsd-id", "namespaceId", "{{inputs.nodes.ns_list.data.list[0].id}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bmnsd-ok", "success", "true"), eq_json("bmnsd-st", "data.status", "0")], vec![]),
                PollingPolicy::default(),
            ),
            flow_node_step(
                "bm-nsn", "ns_nodes", Some("bm-grp-ver"), "分区节点同步验收", 16.0, 186.0, 244.0, 100.0,
                base_req("bm-r-nsn", "分区节点状态", "GET", "/api/v1/chain/node/list", vec![kv("bmnsn-c", "chainId", "{{inputs.nodes.deploy.data.chainId}}", ""), kv("bmnsn-ns", "namespaceId", "{{inputs.nodes.ns_list.data.list[0].id}}", "")], "none", String::new(), vec![], bearer_login(), vec![eq_json("bmnsn-ok", "success", "true"), eq_json("bmnsn-s0", "data.list[0].status", "0")], vec![]),
                PollingPolicy::default(),
            ),
        ],
        edges: vec![
            flow_edge("ebm-1", "bm-pub", "bm-login"),
            flow_edge("ebm-2", "bm-login", "bm-grp-prep"),
            flow_edge("ebm-3", "bm-grp-prep", "bm-grp-lic"),
            flow_edge("ebm-4", "bm-grp-lic", "bm-check"),
            flow_edge("ebm-5", "bm-check", "bm-deploy"),
            flow_edge("ebm-6", "bm-deploy", "bm-grp-poll"),
            flow_edge("ebm-7", "bm-grp-poll", "bm-nslist"),
            flow_edge("ebm-8", "bm-nslist", "bm-grp-ver"),
        ],
        notify_policy: Default::default(),
        cookie_jar_enabled: true,
        dataset_format: "csv".to_string(),
        dataset_text: String::new(),
    }
}

fn upgrade_legacy_baas_auth(auth: &mut AuthConfig) {
    if auth.kind == "bearer"
        && (auth.token == "{{env.token}}"
            || auth.token == "{{inputs.env.token}}"
            || auth.token == "{{steps.login.body.data.token}}"
            || auth.token == "{{inputs.nodes.login.data.token}}")
    {
        auth.kind = "apikey".to_string();
        auth.api_key_name = "Authorization".to_string();
        auth.api_key_value = if auth.token.contains("login") {
            "{{inputs.nodes.login.data.token}}".to_string()
        } else {
            "{{inputs.env.token}}".to_string()
        };
        auth.api_key_in = "header".to_string();
        auth.token.clear();
    } else if auth.kind == "apikey" {
        auth.api_key_value = auth
            .api_key_value
            .replace("{{env.", "{{inputs.env.")
            .replace("{{steps.login.body.", "{{inputs.nodes.login.");
    }
}

fn upgrade_env_141_placeholders(env: &mut TestEnvironment) {
    let is_placeholder = env
        .variables
        .iter()
        .any(|kv| kv.key == "clusterHostId" && kv.value == "host-k8s-cluster01");
    if !is_placeholder {
        return;
    }
    for kv_item in &mut env.variables {
        match kv_item.key.as_str() {
            "adminUsername" if kv_item.value == "admin" => {
                kv_item.value = "bcds".to_string();
                kv_item.description = "141 建链账号（K8S主机归属 bcds，请在值中填 bcds 密码）".to_string();
            }
            "k8sNamespace" => kv_item.value = "baas".to_string(),
            "storageClass" => kv_item.value = "nfs-client-delete".to_string(),
            "clusterHostId" => kv_item.value = "host-c4b18622".to_string(),
            "physicalNodeName" => kv_item.value = "k8s-node10".to_string(),
            "physicalNodeUid" => kv_item.value = "6aa49070-eab5-484e-a454-e35695e4fc3e".to_string(),
            "licenseId" => kv_item.value = "2".to_string(),
            _ => {}
        }
    }
}

fn find_or_create_baas_project(ws: &mut WorkspaceState) -> &mut TestProject {
    if !ws.projects.iter().any(|p| p.id == BAAS_PROJECT_ID) {
        if let Some(pos) = ws.projects.iter().position(|p| {
            p.requests.iter().any(|r| r.id.starts_with("baas-"))
                || p.environments.iter().any(|e| e.id.starts_with("env-baas-"))
        }) {
            ws.projects[pos].id = BAAS_PROJECT_ID.to_string();
            if ws.projects[pos].name == "默认项目" {
                ws.projects[pos].name = "BaaS 联盟链部署".to_string();
            }
        } else if ws.projects.len() == 1
            && ws.projects[0].id == "proj-default"
            && ws.projects[0].requests.len() <= 1
            && ws.projects[0].flows.is_empty()
            && ws.projects[0]
                .requests
                .first()
                .map(|r| r.url.trim().is_empty())
                .unwrap_or(true)
        {
            ws.projects[0].id = BAAS_PROJECT_ID.to_string();
            ws.projects[0].name = "BaaS 联盟链部署".to_string();
            ws.projects[0].description = "联盟链部署接口、环境与功能编排项目".to_string();
        } else {
            ws.projects.insert(
                0,
                TestProject {
                    id: BAAS_PROJECT_ID.to_string(),
                    name: "BaaS 联盟链部署".to_string(),
                    description: "联盟链部署接口、环境与功能编排项目".to_string(),
                    ..Default::default()
                },
            );
        }
    }
    ws.projects
        .iter_mut()
        .find(|p| p.id == BAAS_PROJECT_ID)
        .unwrap()
}

#[allow(dead_code)]
pub fn add_or_restore_baas_flows(
    ws: &mut WorkspaceState,
    sandbox_url: &str,
    project_id: Option<&str>,
) {
    ensure_baas_suite(ws, sandbox_url, false);
    let target_proj = project_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|pid| ws.projects.iter().any(|p| p.id == *pid))
        .unwrap_or(BAAS_PROJECT_ID)
        .to_string();
    if let Some(proj) = ws.projects.iter_mut().find(|p| p.id == target_proj) {
        for script in build_baas_project_scripts() {
            if !proj.scripts.iter().any(|s| s.key == script.key) {
                proj.scripts.push(script);
            }
        }
        if let Some(env141) = proj.environments.iter_mut().find(|e| e.id == "env-baas-141") {
            upgrade_env_141_placeholders(env141);
        }
        for flow in [
            build_baas_k8s_flow(1_200),
            build_baas_bare_metal_flow(1_200),
        ] {
            if let Some(existing) = proj.flows.iter_mut().find(|f| f.id == flow.id) {
                *existing = flow;
            } else {
                proj.flows.push(flow);
            }
        }
        proj.active_flow_id = Some("flow-baas-k8s-deploy".to_string());
    }
}

pub fn ensure_baas_suite(ws: &mut WorkspaceState, sandbox_url: &str, force_reset: bool) {
    ws.normalize_and_migrate();
    ensure_global_scripts(&mut ws.global_scripts, force_reset);

    let proj = find_or_create_baas_project(ws);
    let already_populated = proj.baas_seeded
        || proj.requests.iter().any(|r| r.id.starts_with("baas-"))
        || proj.environments.iter().any(|e| e.id.starts_with("env-baas-"))
        || proj.flows.iter().any(|f| f.id.starts_with("flow-baas-"));

    if !force_reset && already_populated {
        if let Some(existing) = proj.environments.iter_mut().find(|e| e.id == "env-baas-sandbox") {
            if let Some(v) = existing.variables.iter_mut().find(|kv| kv.key == "baseUrl") {
                v.value = sandbox_url.to_string();
            } else {
                existing.variables.insert(
                    0,
                    kv("baas-env-url", "baseUrl", sandbox_url, "BaaS 协议仿真沙箱地址"),
                );
            }
        }
        if let Some(existing) = proj.environments.iter_mut().find(|e| e.id == "env-baas-141") {
            upgrade_env_141_placeholders(existing);
        }
        for req in &mut proj.requests {
            upgrade_legacy_baas_auth(&mut req.auth);
            if !proj.baas_folders_migrated && req.folder.trim().is_empty() {
                let folder = default_baas_folder(&req.id);
                if !folder.is_empty() {
                    req.folder = folder.to_string();
                }
            }
        }
        proj.baas_folders_migrated = true;
        for flow in &mut proj.flows {
            for node in &mut flow.nodes {
                if let Some(req) = &mut node.request {
                    upgrade_legacy_baas_auth(&mut req.auth);
                }
            }
        }
        for script in build_baas_project_scripts() {
            if !proj.scripts.iter().any(|s| s.key == script.key) {
                proj.scripts.push(script);
            }
        }
        let active_env_valid = proj
            .active_environment_id
            .as_deref()
            .is_some_and(|id| proj.environments.iter().any(|e| e.id == id));
        if !active_env_valid {
            proj.active_environment_id = proj.environments.first().map(|e| e.id.clone());
        }
        let active_flow_valid = proj
            .active_flow_id
            .as_deref()
            .is_some_and(|id| proj.flows.iter().any(|f| f.id == id));
        if !active_flow_valid {
            proj.active_flow_id = proj.flows.first().map(|f| f.id.clone());
        }
        proj.baas_seeded = true;
    } else {
        let envs = build_baas_environments(sandbox_url);
        for env in envs {
            if let Some(existing) = proj.environments.iter_mut().find(|e| e.id == env.id) {
                if force_reset {
                    *existing = env;
                } else if existing.id == "env-baas-sandbox" {
                    if let Some(v) = existing.variables.iter_mut().find(|kv| kv.key == "baseUrl") {
                        v.value = sandbox_url.to_string();
                    } else {
                        existing.variables.insert(
                            0,
                            kv("baas-env-url", "baseUrl", sandbox_url, "BaaS 协议仿真沙箱地址"),
                        );
                    }
                } else if existing.id == "env-baas-141" {
                    upgrade_env_141_placeholders(existing);
                }
            } else {
                proj.environments.push(env);
            }
        }
        proj.active_environment_id = Some("env-baas-141".to_string());

        for script in build_baas_project_scripts() {
            if let Some(existing) = proj.scripts.iter_mut().find(|s| s.id == script.id) {
                if force_reset {
                    *existing = script;
                }
            } else if !proj.scripts.iter().any(|s| s.key == script.key) {
                proj.scripts.push(script);
            }
        }

        let only_blank_request = proj.requests.len() == 1
            && proj.requests[0].name == "未命名请求"
            && proj.requests[0].url.trim().is_empty();
        let reqs = build_baas_requests();
        for req in reqs {
            if let Some(existing) = proj.requests.iter_mut().find(|r| r.id == req.id) {
                if force_reset {
                    *existing = req;
                } else {
                    upgrade_legacy_baas_auth(&mut existing.auth);
                }
            } else {
                proj.requests.push(req);
            }
        }
        if only_blank_request || force_reset {
            proj.requests
                .retain(|r| !(r.name == "未命名请求" && r.url.trim().is_empty()));
            proj.open_request_ids = vec![
                "baas-req-01".to_string(),
                "baas-req-02".to_string(),
                "baas-req-20a".to_string(),
                "baas-req-21a".to_string(),
                "baas-req-24".to_string(),
                "baas-req-28".to_string(),
            ];
            proj.active_request_id = Some("baas-req-01".to_string());
        }

        let flows = vec![
            build_baas_k8s_flow(1_200),
            build_baas_bare_metal_flow(1_200),
        ];
        let removed_empty_ids: Vec<String> = if force_reset {
            vec![]
        } else {
            proj.flows
                .iter()
                .filter(|f| f.nodes.is_empty() && f.edges.is_empty())
                .map(|f| f.id.clone())
                .collect()
        };
        if !removed_empty_ids.is_empty() {
            proj.flows.retain(|f| !removed_empty_ids.contains(&f.id));
        }
        for flow in flows {
            if let Some(existing) = proj.flows.iter_mut().find(|f| f.id == flow.id) {
                if force_reset {
                    *existing = flow;
                } else {
                    for node in &mut existing.nodes {
                        if let Some(req) = &mut node.request {
                            upgrade_legacy_baas_auth(&mut req.auth);
                        }
                    }
                }
            } else {
                proj.flows.push(flow);
            }
        }
        let active_missing_or_removed = proj
            .active_flow_id
            .as_deref()
            .map(|id| {
                removed_empty_ids.iter().any(|r| r == id)
                    || !proj.flows.iter().any(|f| f.id == id)
            })
            .unwrap_or(true);
        if force_reset || active_missing_or_removed {
            proj.active_flow_id = Some("flow-baas-k8s-deploy".to_string());
        }
        proj.baas_seeded = true;
        proj.baas_folders_migrated = true;
    }

    if force_reset
        || ws
            .active_project_id
            .as_deref()
            .is_none_or(|id| !ws.projects.iter().any(|p| p.id == id))
    {
        ws.active_project_id = Some(BAAS_PROJECT_ID.to_string());
    }
    ws.normalize_and_migrate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baas_environments_use_loopback_env_vars_and_placeholders() {
        let defaults = build_baas_environments_with("http://127.0.0.1:18888", None, None, None);
        let serialized = serde_json::to_string(&defaults).unwrap();
        assert!(!serialized.contains("10.1.101.141"));
        assert!(!serialized.contains("/Users/sunyang"));
        assert!(!serialized.contains("admin123"));

        let env_141 = defaults.iter().find(|e| e.id == "env-baas-141").unwrap();
        let val = |env: &TestEnvironment, key: &str| {
            env.variables
                .iter()
                .find(|kv| kv.key == key)
                .unwrap()
                .value
                .clone()
        };
        assert_eq!(val(env_141, "baseUrl"), "http://127.0.0.1:8888");
        assert_eq!(val(env_141, "kubeconfigPath"), "./kubeconfig");
        assert_eq!(val(env_141, "adminPassword"), "<your-admin-password>");

        let overridden = build_baas_environments_with(
            "http://127.0.0.1:18888",
            Some("http://127.0.0.1:9999"),
            Some("/tmp/custom-kubeconfig"),
            Some("placeholder-pass"),
        );
        let env_ov = overridden.iter().find(|e| e.id == "env-baas-141").unwrap();
        assert_eq!(val(env_ov, "baseUrl"), "http://127.0.0.1:9999");
        assert_eq!(val(env_ov, "kubeconfigPath"), "/tmp/custom-kubeconfig");
        assert_eq!(val(env_ov, "adminPassword"), "placeholder-pass");
    }
}
