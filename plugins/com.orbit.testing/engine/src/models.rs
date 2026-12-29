use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub fn normalize_folder_path(raw: &str) -> String {
    raw.split('/')
        .map(str::trim)
        .filter(|seg| !seg.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

pub fn expand_folder_prefixes(path: &str) -> Vec<String> {
    let norm = normalize_folder_path(path);
    if norm.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let mut cur = String::new();
    for seg in norm.split('/') {
        if !cur.is_empty() {
            cur.push('/');
        }
        cur.push_str(seg);
        out.push(cur.clone());
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsScriptSpec {
    pub id: String,
    pub key: String,
    pub name: String,
    #[serde(default = "default_script_category")]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_cache_policy")]
    pub cache_policy: String,
    #[serde(default)]
    pub code: String,
}

fn default_script_category() -> String {
    "通用工具".to_string()
}

fn default_cache_policy() -> String {
    "per_run".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSharedConfig {
    pub folder: String,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default = "AuthConfig::inherit")]
    pub auth: AuthConfig,
    #[serde(default)]
    pub pre_script: String,
    #[serde(default)]
    pub post_script: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct OpenApiSyncSource {
    pub url: String,
    #[serde(default)]
    pub egress_server_id: Option<String>,
    #[serde(default = "default_incremental")]
    pub merge_mode: String,
    #[serde(default)]
    pub last_synced_at: Option<String>,
}

fn default_incremental() -> String {
    "incremental".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DbConnectionSpec {
    pub id: String,
    pub name: String,
    #[serde(default = "default_mysql_engine")]
    pub engine: String,
    #[serde(default)]
    pub host: String,
    #[serde(default = "default_mysql_port")]
    pub port: u16,
    #[serde(default)]
    pub database: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub sqlite_path: String,
    #[serde(default)]
    pub egress_server_id: Option<String>,
}

fn default_mysql_engine() -> String {
    "mysql".to_string()
}

fn default_mysql_port() -> u16 {
    3306
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowScheduleSpec {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub flow_id: String,
    #[serde(default)]
    pub environment_id: Option<String>,
    #[serde(default = "default_cron_expr")]
    pub cron_expr: String,
    #[serde(default)]
    pub last_run_at: Option<String>,
    #[serde(default)]
    pub last_status: Option<String>,
    #[serde(default)]
    pub last_run_id: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
}

fn default_cron_expr() -> String {
    "0 * * * *".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DelayNodeConfig {
    #[serde(default = "default_delay_ms")]
    pub delay_ms: String,
}

fn default_delay_ms() -> String {
    "1000".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SubFlowNodeConfig {
    #[serde(default)]
    pub flow_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshNodeConfig {
    #[serde(default)]
    pub server_id: Option<String>,
    #[serde(default)]
    pub command: String,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub assertions: Vec<AssertionRule>,
}

impl Default for SshNodeConfig {
    fn default() -> Self {
        Self {
            server_id: None,
            command: String::new(),
            timeout_ms: default_timeout_ms(),
            assertions: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbNodeConfig {
    #[serde(default)]
    pub connection_id: Option<String>,
    #[serde(default)]
    pub sql: String,
    #[serde(default = "default_true")]
    pub read_only: bool,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default = "default_db_max_rows")]
    pub max_rows: usize,
    #[serde(default)]
    pub assertions: Vec<AssertionRule>,
}

fn default_db_max_rows() -> usize {
    100
}

impl Default for DbNodeConfig {
    fn default() -> Self {
        Self {
            connection_id: None,
            sql: String::new(),
            read_only: true,
            timeout_ms: default_timeout_ms(),
            max_rows: default_db_max_rows(),
            assertions: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DatasetIterationResult {
    pub index: usize,
    #[serde(default)]
    pub row: HashMap<String, String>,
    pub status: String,
    pub duration_ms: u64,
    pub passed_count: usize,
    pub failed_count: usize,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TestProject {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub environments: Vec<TestEnvironment>,
    #[serde(default)]
    pub active_environment_id: Option<String>,
    #[serde(default)]
    pub requests: Vec<ApiRequestSpec>,
    #[serde(default)]
    pub open_request_ids: Vec<String>,
    #[serde(default)]
    pub active_request_id: Option<String>,
    #[serde(default)]
    pub api_folders: Vec<String>,
    #[serde(default)]
    pub flow_folders: Vec<String>,
    #[serde(default)]
    pub shared_headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub shared_auth: AuthConfig,
    #[serde(default)]
    pub shared_pre_script: String,
    #[serde(default)]
    pub shared_post_script: String,
    #[serde(default)]
    pub folder_configs: Vec<FolderSharedConfig>,
    #[serde(default)]
    pub openapi_source: Option<OpenApiSyncSource>,
    #[serde(default)]
    pub db_connections: Vec<DbConnectionSpec>,
    #[serde(default)]
    pub schedules: Vec<FlowScheduleSpec>,
    #[serde(default)]
    pub baas_seeded: bool,
    #[serde(default)]
    pub baas_folders_migrated: bool,
    #[serde(default)]
    pub scripts: Vec<JsScriptSpec>,
    #[serde(default)]
    pub flows: Vec<FunctionalFlow>,
    #[serde(default)]
    pub active_flow_id: Option<String>,
}

impl TestProject {
    pub fn seed_default(id: impl Into<String>, name: impl Into<String>) -> Self {
        let req_id = format!("req-{}", Uuid::new_v4());
        let env_id = format!("env-{}", Uuid::new_v4());
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            environments: vec![TestEnvironment {
                id: env_id.clone(),
                name: "默认环境".to_string(),
                variables: vec![],
            }],
            active_environment_id: Some(env_id),
            requests: vec![ApiRequestSpec::default_with_id(req_id.clone(), "未命名请求")],
            open_request_ids: vec![req_id.clone()],
            active_request_id: Some(req_id),
            api_folders: vec![],
            flow_folders: vec![],
            shared_headers: vec![],
            shared_auth: AuthConfig::default(),
            shared_pre_script: String::new(),
            shared_post_script: String::new(),
            folder_configs: vec![],
            openapi_source: None,
            db_connections: vec![],
            schedules: vec![],
            baas_seeded: false,
            baas_folders_migrated: false,
            scripts: vec![],
            flows: vec![],
            active_flow_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WebhookChannel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_dingtalk_provider")]
    pub provider: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub secret: String,
    #[serde(default)]
    pub custom_headers: Vec<KeyValueItem>,
    #[serde(default)]
    pub egress_server_id: Option<String>,
    #[serde(default)]
    pub default_at_all: bool,
    #[serde(default)]
    pub default_at_mobiles: Vec<String>,
}

fn default_dingtalk_provider() -> String {
    "dingtalk".to_string()
}

fn default_markdown_format() -> String {
    "markdown".to_string()
}

fn default_auto_level() -> String {
    "auto".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotifyNodeConfig {
    #[serde(default)]
    pub channel_id: Option<String>,
    #[serde(default = "default_dingtalk_provider")]
    pub inline_provider: String,
    #[serde(default)]
    pub inline_url: String,
    #[serde(default)]
    pub inline_secret: String,
    #[serde(default = "default_markdown_format")]
    pub message_format: String,
    #[serde(default = "default_auto_level")]
    pub level: String,
    #[serde(default)]
    pub title_template: String,
    #[serde(default)]
    pub body_template: String,
    #[serde(default)]
    pub at_all: bool,
    #[serde(default)]
    pub at_mobiles: Vec<String>,
}

impl Default for NotifyNodeConfig {
    fn default() -> Self {
        Self {
            channel_id: None,
            inline_provider: default_dingtalk_provider(),
            inline_url: String::new(),
            inline_secret: String::new(),
            message_format: default_markdown_format(),
            level: default_auto_level(),
            title_template: String::new(),
            body_template: String::new(),
            at_all: false,
            at_mobiles: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowNotifyPolicy {
    #[serde(default)]
    pub on_failure: bool,
    #[serde(default)]
    pub on_success: bool,
    #[serde(default = "default_true")]
    pub skip_if_node_notified: bool,
    #[serde(default)]
    pub channel_ids: Vec<String>,
    #[serde(default)]
    pub title_template: String,
    #[serde(default)]
    pub body_template: String,
    #[serde(default)]
    pub at_all_on_failure: bool,
    #[serde(default)]
    pub at_mobiles: Vec<String>,
}

impl Default for FlowNotifyPolicy {
    fn default() -> Self {
        Self {
            on_failure: false,
            on_success: false,
            skip_if_node_notified: true,
            channel_ids: vec![],
            title_template: String::new(),
            body_template: String::new(),
            at_all_on_failure: false,
            at_mobiles: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NotificationDeliveryResult {
    pub channel_id: String,
    pub channel_name: String,
    pub provider: String,
    pub event: String,
    pub ok: bool,
    #[serde(default)]
    pub http_status: Option<u16>,
    pub duration_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
    pub timestamp: String,
}

pub const WORKSPACE_SECRET_MASK: &str = "***";

fn is_template_only_ref(val: &str) -> bool {
    let t = val.trim();
    t.starts_with("{{")
        && t.ends_with("}}")
        && t.matches("{{").count() == 1
        && t.matches("}}").count() == 1
}

fn mask_secret_field(val: &mut String) {
    if !val.is_empty() && !is_template_only_ref(val) {
        *val = WORKSPACE_SECRET_MASK.to_string();
    }
}

fn restore_secret_field(target: &mut String, prev: Option<&str>) {
    if target == WORKSPACE_SECRET_MASK {
        if let Some(original) = prev {
            *target = original.to_string();
        } else {
            target.clear();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceState {
    #[serde(default)]
    pub projects: Vec<TestProject>,
    #[serde(default)]
    pub active_project_id: Option<String>,
    #[serde(default)]
    pub global_scripts: Vec<JsScriptSpec>,
    #[serde(default)]
    pub webhook_channels: Vec<WebhookChannel>,
    #[serde(default)]
    pub allowed_upload_dirs: Vec<String>,
    #[serde(default, skip_serializing)]
    pub environments: Vec<TestEnvironment>,
    #[serde(default, skip_serializing)]
    pub active_environment_id: Option<String>,
    #[serde(default, skip_serializing)]
    pub requests: Vec<ApiRequestSpec>,
    #[serde(default, skip_serializing)]
    pub open_request_ids: Vec<String>,
    #[serde(default, skip_serializing)]
    pub active_request_id: Option<String>,
    #[serde(default, skip_serializing)]
    pub flows: Vec<FunctionalFlow>,
    #[serde(default, skip_serializing)]
    pub active_flow_id: Option<String>,
}

pub fn default_global_scripts() -> Vec<JsScriptSpec> {
    vec![
        JsScriptSpec {
            id: "gjs-hmac-sign".to_string(),
            key: "hmac_request_sign".to_string(),
            name: "HMAC-SHA256 请求签名".to_string(),
            category: "加解密与签名".to_string(),
            description: "每次请求生成 timestamp、nonce 与 HMAC-SHA256 signature，可通过 {{inputs.js.hmac_request_sign.signature}} 引用".to_string(),
            cache_policy: "per_request".to_string(),
            code: r#"const timestamp = String(Math.floor(Date.now() / 1000));
const nonce = uuid().replace(/-/g, '').slice(0, 12);
const secret = inputs.env.signSecret || 'hostwren-default-secret';
const signature = crypto.hmacSha256(secret, `${timestamp}:${nonce}`);
return { timestamp, nonce, signature };"#.to_string(),
        },
        JsScriptSpec {
            id: "gjs-hash-digest".to_string(),
            key: "hash_digest_tool".to_string(),
            name: "摘要与 Base64 编码工具".to_string(),
            category: "加解密与签名".to_string(),
            description: "根据 inputs.env.payloadText 计算 MD5、SHA256 与 Base64 结果".to_string(),
            cache_policy: "per_request".to_string(),
            code: r#"const text = String(inputs.env.payloadText || 'hostwren');
return {
  md5: crypto.md5(text),
  sha256: crypto.sha256(text),
  base64: btoa(text),
};"#.to_string(),
        },
        JsScriptSpec {
            id: "gjs-unique-meta".to_string(),
            key: "unique_run_meta".to_string(),
            name: "唯一运行标识生成器".to_string(),
            category: "随机数据生成".to_string(),
            description: "同次编排复用同一组 runTag、uuid 与毫秒时间戳，确保幂等与防重名".to_string(),
            cache_policy: "per_run".to_string(),
            code: r#"const fullUuid = uuid();
const tag = fullUuid.replace(/-/g, '').slice(0, 6);
return {
  tag,
  uuid: fullUuid,
  timestampMs: Date.now(),
};"#.to_string(),
        },
    ]
}

impl WorkspaceState {
    pub fn seed_default() -> Self {
        let project = TestProject::seed_default("proj-default", "默认项目");
        Self {
            active_project_id: Some(project.id.clone()),
            projects: vec![project],
            global_scripts: default_global_scripts(),
            ..Default::default()
        }
    }

    pub fn normalize_and_migrate(&mut self) {
        let has_legacy = !self.environments.is_empty()
            || !self.requests.is_empty()
            || !self.flows.is_empty();
        if self.projects.is_empty() && has_legacy {
            let is_baas = self
                .requests
                .iter()
                .any(|r| r.id.starts_with("baas-"))
                || self
                    .environments
                    .iter()
                    .any(|e| e.id.starts_with("env-baas-"));
            let (id, name, desc) = if is_baas {
                (
                    "proj-baas".to_string(),
                    "BaaS 联盟链部署".to_string(),
                    "联盟链部署接口、环境与功能编排项目".to_string(),
                )
            } else {
                (
                    "proj-default".to_string(),
                    "默认项目".to_string(),
                    String::new(),
                )
            };
            let migrated = TestProject {
                id: id.clone(),
                name,
                description: desc,
                environments: std::mem::take(&mut self.environments),
                active_environment_id: self.active_environment_id.take(),
                requests: std::mem::take(&mut self.requests),
                open_request_ids: std::mem::take(&mut self.open_request_ids),
                active_request_id: self.active_request_id.take(),
                api_folders: vec![],
                flow_folders: vec![],
                shared_headers: vec![],
                shared_auth: AuthConfig::default(),
                shared_pre_script: String::new(),
                shared_post_script: String::new(),
                folder_configs: vec![],
                openapi_source: None,
                db_connections: vec![],
                schedules: vec![],
                baas_seeded: false,
                baas_folders_migrated: false,
                scripts: vec![],
                flows: std::mem::take(&mut self.flows),
                active_flow_id: self.active_flow_id.take(),
            };
            self.projects.push(migrated);
            self.active_project_id = Some(id);
        } else {
            self.environments.clear();
            self.active_environment_id = None;
            self.requests.clear();
            self.open_request_ids.clear();
            self.active_request_id = None;
            self.flows.clear();
            self.active_flow_id = None;
        }
        if self.projects.is_empty() {
            let proj = TestProject::seed_default("proj-default", "默认项目");
            self.active_project_id = Some(proj.id.clone());
            self.projects.push(proj);
        }
        let valid_active = self
            .active_project_id
            .as_deref()
            .is_some_and(|id| self.projects.iter().any(|p| p.id == id));
        if !valid_active {
            self.active_project_id = self.projects.first().map(|p| p.id.clone());
        }
        for proj in &mut self.projects {
            let mut folders = Vec::new();
            let mut seen = HashSet::new();
            for raw in std::mem::take(&mut proj.api_folders) {
                for prefix in expand_folder_prefixes(&raw) {
                    if seen.insert(prefix.clone()) {
                        folders.push(prefix);
                    }
                }
            }
            for req in &mut proj.requests {
                req.folder = normalize_folder_path(&req.folder);
                if !req.folder.is_empty() {
                    for prefix in expand_folder_prefixes(&req.folder) {
                        if seen.insert(prefix.clone()) {
                            folders.push(prefix);
                        }
                    }
                }
            }
            proj.api_folders = folders;
            let mut flow_folders = Vec::new();
            let mut flow_seen = HashSet::new();
            for raw in std::mem::take(&mut proj.flow_folders) {
                for prefix in expand_folder_prefixes(&raw) {
                    if flow_seen.insert(prefix.clone()) {
                        flow_folders.push(prefix);
                    }
                }
            }
            for flow in &mut proj.flows {
                flow.folder = normalize_folder_path(&flow.folder);
                if !flow.folder.is_empty() {
                    for prefix in expand_folder_prefixes(&flow.folder) {
                        if flow_seen.insert(prefix.clone()) {
                            flow_folders.push(prefix);
                        }
                    }
                }
            }
            proj.flow_folders = flow_folders;
        }
    }

    pub fn active_project(&self) -> Option<&TestProject> {
        self.active_project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|p| p.id == id))
            .or_else(|| self.projects.first())
    }

    pub fn active_project_mut(&mut self) -> Option<&mut TestProject> {
        let target_id = self
            .active_project_id
            .clone()
            .filter(|id| self.projects.iter().any(|p| &p.id == id))
            .or_else(|| self.projects.first().map(|p| p.id.clone()))?;
        self.projects.iter_mut().find(|p| p.id == target_id)
    }

    pub fn project_by_id(&self, project_id: Option<&str>) -> Option<&TestProject> {
        if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
            return self.projects.iter().find(|p| p.id == pid);
        }
        self.active_project()
    }

    pub fn project_by_id_mut(&mut self, project_id: Option<&str>) -> Option<&mut TestProject> {
        if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
            return self.projects.iter_mut().find(|p| p.id == pid);
        }
        self.active_project_mut()
    }

    pub fn masked_for_client(&self) -> Self {
        let mut copy = self.clone();
        for ch in &mut copy.webhook_channels {
            mask_secret_field(&mut ch.secret);
        }
        for proj in &mut copy.projects {
            for conn in &mut proj.db_connections {
                mask_secret_field(&mut conn.password);
            }
            mask_secret_field(&mut proj.shared_auth.password);
            for cfg in &mut proj.folder_configs {
                mask_secret_field(&mut cfg.auth.password);
            }
            for req in &mut proj.requests {
                mask_secret_field(&mut req.auth.password);
            }
            for flow in &mut proj.flows {
                for node in &mut flow.nodes {
                    if let Some(req) = &mut node.request {
                        mask_secret_field(&mut req.auth.password);
                    }
                    if let Some(notify) = &mut node.notify {
                        mask_secret_field(&mut notify.inline_secret);
                    }
                }
            }
        }
        copy
    }

    pub fn restore_masked_secrets_from(&mut self, previous: &Self) {
        for ch in &mut self.webhook_channels {
            let prev_secret = previous
                .webhook_channels
                .iter()
                .find(|p| p.id == ch.id)
                .map(|p| p.secret.as_str());
            restore_secret_field(&mut ch.secret, prev_secret);
        }
        for proj in &mut self.projects {
            let prev_proj = previous.projects.iter().find(|p| p.id == proj.id);
            for conn in &mut proj.db_connections {
                let prev_pw = prev_proj
                    .and_then(|p| p.db_connections.iter().find(|c| c.id == conn.id))
                    .map(|c| c.password.as_str());
                restore_secret_field(&mut conn.password, prev_pw);
            }
            restore_secret_field(
                &mut proj.shared_auth.password,
                prev_proj.map(|p| p.shared_auth.password.as_str()),
            );
            for cfg in &mut proj.folder_configs {
                let prev_pw = prev_proj
                    .and_then(|p| p.folder_configs.iter().find(|c| c.folder == cfg.folder))
                    .map(|c| c.auth.password.as_str());
                restore_secret_field(&mut cfg.auth.password, prev_pw);
            }
            for req in &mut proj.requests {
                let prev_pw = prev_proj
                    .and_then(|p| p.requests.iter().find(|r| r.id == req.id))
                    .map(|r| r.auth.password.as_str());
                restore_secret_field(&mut req.auth.password, prev_pw);
            }
            for flow in &mut proj.flows {
                let prev_flow = prev_proj.and_then(|p| p.flows.iter().find(|f| f.id == flow.id));
                for node in &mut flow.nodes {
                    let prev_node =
                        prev_flow.and_then(|f| f.nodes.iter().find(|n| n.id == node.id));
                    if let Some(req) = &mut node.request {
                        let prev_pw = prev_node
                            .and_then(|n| n.request.as_ref())
                            .map(|r| r.auth.password.as_str());
                        restore_secret_field(&mut req.auth.password, prev_pw);
                    }
                    if let Some(notify) = &mut node.notify {
                        let prev_sec = prev_node
                            .and_then(|n| n.notify.as_ref())
                            .map(|n| n.inline_secret.as_str());
                        restore_secret_field(&mut notify.inline_secret, prev_sec);
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TestEnvironment {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub variables: Vec<KeyValueItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KeyValueItem {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub description: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthConfig {
    #[serde(default = "default_none")]
    pub kind: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub api_key_name: String,
    #[serde(default)]
    pub api_key_value: String,
    #[serde(default = "default_header")]
    pub api_key_in: String,
}

impl AuthConfig {
    pub fn inherit() -> Self {
        Self {
            kind: "inherit".to_string(),
            ..Self::default()
        }
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            kind: default_none(),
            token: String::new(),
            username: String::new(),
            password: String::new(),
            api_key_name: String::new(),
            api_key_value: String::new(),
            api_key_in: default_header(),
        }
    }
}

fn default_none() -> String {
    "none".to_string()
}

fn default_header() -> String {
    "header".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RequestSettings {
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default = "default_true")]
    pub follow_redirects: bool,
    #[serde(default = "default_true")]
    pub verify_tls: bool,
    #[serde(default)]
    pub egress_server_id: Option<String>,
}

impl Default for RequestSettings {
    fn default() -> Self {
        Self {
            timeout_ms: default_timeout_ms(),
            follow_redirects: true,
            verify_tls: true,
            egress_server_id: None,
        }
    }
}

fn default_timeout_ms() -> u64 {
    15_000
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AssertionRule {
    pub id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_status_source")]
    pub source: String,
    #[serde(default)]
    pub path: String,
    #[serde(default = "default_eq")]
    pub operator: String,
    #[serde(default)]
    pub expected: String,
}

fn default_status_source() -> String {
    "status".to_string()
}

fn default_eq() -> String {
    "eq".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResponseExtractor {
    pub id: String,
    #[serde(default)]
    pub var_name: String,
    #[serde(default = "default_json_source")]
    pub source: String,
    #[serde(default)]
    pub path: String,
}

fn default_json_source() -> String {
    "json".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRequestSpec {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub params: Vec<KeyValueItem>,
    #[serde(default)]
    pub headers: Vec<KeyValueItem>,
    #[serde(default = "default_none")]
    pub body_mode: String,
    #[serde(default)]
    pub body_text: String,
    #[serde(default)]
    pub body_form: Vec<KeyValueItem>,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub assertions: Vec<AssertionRule>,
    #[serde(default)]
    pub extractors: Vec<ResponseExtractor>,
    #[serde(default)]
    pub pre_script: String,
    #[serde(default)]
    pub post_script: String,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub settings: RequestSettings,
}

fn default_method() -> String {
    "GET".to_string()
}

impl ApiRequestSpec {
    pub fn default_with_id(id: String, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            folder: String::new(),
            method: "GET".to_string(),
            url: String::new(),
            params: vec![],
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
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PollingPolicy {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_poll_interval_ms")]
    pub interval_ms: u64,
    #[serde(default = "default_poll_max_attempts")]
    pub max_attempts: u32,
    #[serde(default = "default_poll_max_duration_ms")]
    pub max_duration_ms: u64,
    #[serde(default)]
    pub until_assertions: Vec<AssertionRule>,
    #[serde(default)]
    pub fail_fast_assertions: Vec<AssertionRule>,
}

impl Default for PollingPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_ms: default_poll_interval_ms(),
            max_attempts: default_poll_max_attempts(),
            max_duration_ms: default_poll_max_duration_ms(),
            until_assertions: vec![],
            fail_fast_assertions: vec![],
        }
    }
}

fn default_poll_interval_ms() -> u64 {
    2_000
}

fn default_poll_max_attempts() -> u32 {
    30
}

fn default_poll_max_duration_ms() -> u64 {
    120_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForEachPolicy {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub items_expr: String,
    #[serde(default = "default_foreach_item_var")]
    pub item_var: String,
    #[serde(default = "default_foreach_concurrency")]
    pub max_concurrency: usize,
    #[serde(default = "default_foreach_failure_policy")]
    pub failure_policy: String,
}

impl Default for ForEachPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            items_expr: String::new(),
            item_var: default_foreach_item_var(),
            max_concurrency: default_foreach_concurrency(),
            failure_policy: default_foreach_failure_policy(),
        }
    }
}

fn default_foreach_item_var() -> String {
    "item".to_string()
}

fn default_foreach_concurrency() -> usize {
    4
}

fn default_foreach_failure_policy() -> String {
    "fail_fast".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NodePos {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowNode {
    pub id: String,
    pub key: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub position: NodePos,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub max_concurrency: Option<usize>,
    #[serde(default)]
    pub failure_policy: Option<String>,
    #[serde(default)]
    pub ref_request_id: Option<String>,
    #[serde(default)]
    pub request: Option<ApiRequestSpec>,
    #[serde(default)]
    pub notify: Option<NotifyNodeConfig>,
    #[serde(default)]
    pub delay: Option<DelayNodeConfig>,
    #[serde(default)]
    pub sub_flow: Option<SubFlowNodeConfig>,
    #[serde(default)]
    pub ssh: Option<SshNodeConfig>,
    #[serde(default)]
    pub db: Option<DbNodeConfig>,
    #[serde(default)]
    pub polling: PollingPolicy,
    #[serde(default)]
    pub for_each: ForEachPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowEdge {
    pub id: String,
    pub source: String,
    #[serde(default = "default_pass")]
    pub source_handle: String,
    pub target: String,
}

fn default_pass() -> String {
    "pass".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FunctionalFlow {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default_egress_server_id: Option<String>,
    #[serde(default)]
    pub inputs: Vec<KeyValueItem>,
    #[serde(default)]
    pub nodes: Vec<FlowNode>,
    #[serde(default)]
    pub edges: Vec<FlowEdge>,
    #[serde(default)]
    pub notify_policy: FlowNotifyPolicy,
    #[serde(default = "default_true")]
    pub cookie_jar_enabled: bool,
    #[serde(default = "default_csv_format")]
    pub dataset_format: String,
    #[serde(default)]
    pub dataset_text: String,
}

fn default_csv_format() -> String {
    "csv".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AssertionResult {
    pub rule_id: String,
    pub passed: bool,
    pub source: String,
    pub path: String,
    pub operator: String,
    pub expected: String,
    pub actual: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SentRequestSnapshot {
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body_mode: String,
    #[serde(default)]
    pub body_text: String,
    #[serde(default)]
    pub egress: String,
    #[serde(default)]
    pub curl: String,
    #[serde(default)]
    pub curl_redacted: String,
    #[serde(default)]
    pub unreplaced_vars: Vec<String>,
}

fn is_sensitive_env_key(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    lower.contains("token") || lower.contains("password") || lower.contains("secret")
}

fn redact_header_map(headers: &mut HashMap<String, String>, secrets: &HashMap<String, String>) {
    for (k, v) in headers.iter_mut() {
        if crate::curl::is_sensitive_header(k) {
            *v = crate::curl::redact_header_value(k, v, secrets);
        } else {
            *v = crate::curl::redact_urls_in_text(v, secrets);
        }
    }
}

impl SentRequestSnapshot {
    pub fn redacted_clone(&self, secrets: &HashMap<String, String>) -> Self {
        let mut copy = self.clone();
        if copy.curl_redacted.is_empty() && !copy.curl.is_empty() {
            copy.curl_redacted = copy.curl.clone();
        }
        copy.url = crate::curl::redact_url_query(&copy.url, secrets);
        copy.body_text = crate::curl::redact_urls_in_text(&copy.body_text, secrets);
        copy.headers = copy
            .headers
            .into_iter()
            .map(|(k, v)| {
                let masked = if crate::curl::is_sensitive_header(&k) {
                    crate::curl::redact_header_value(&k, &v, secrets)
                } else {
                    crate::curl::redact_urls_in_text(&v, secrets)
                };
                (k, masked)
            })
            .collect();
        copy.curl_redacted = crate::curl::redact_urls_in_text(&copy.curl_redacted, secrets);
        copy.curl = copy.curl_redacted.clone();
        copy
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepOutput {
    pub status: u16,
    pub duration_ms: u64,
    pub size_bytes: usize,
    pub egress: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    #[serde(default)]
    pub body: Value,
    #[serde(default)]
    pub body_text: String,
    #[serde(default)]
    pub body_is_base64: bool,
    #[serde(default)]
    pub extracted: HashMap<String, Value>,
    #[serde(default)]
    pub assertions: Vec<AssertionResult>,
    #[serde(default)]
    pub sent_request: Option<SentRequestSnapshot>,
    #[serde(default)]
    pub script_logs: Vec<String>,
    #[serde(default)]
    pub env_updates: HashMap<String, Option<String>>,
    #[serde(default)]
    pub cookies_saved: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlowContext {
    #[serde(default)]
    pub env: HashMap<String, String>,
    #[serde(default)]
    pub inputs: HashMap<String, Value>,
    #[serde(default)]
    pub secrets: HashMap<String, String>,
    #[serde(default)]
    pub nodes: HashMap<String, StepOutput>,
    #[serde(default)]
    pub js: HashMap<String, Value>,
    #[serde(default)]
    pub steps: HashMap<String, StepOutput>,
}

impl FlowContext {
    pub fn insert_node_output(&mut self, key: String, output: StepOutput) {
        self.nodes.insert(key.clone(), output.clone());
        self.steps.insert(key, output);
    }

    pub fn remove_node_output(&mut self, key: &str) {
        self.nodes.remove(key);
        self.steps.remove(key);
    }

    pub fn redacted_clone(&self) -> Self {
        let mut copy = self.clone();
        for (k, v) in copy.env.iter_mut() {
            if is_sensitive_env_key(k) {
                if !v.is_empty() {
                    *v = "***".to_string();
                }
            } else {
                *v = crate::curl::redact_urls_in_text(v, &self.secrets);
            }
        }
        for out in copy.nodes.values_mut() {
            redact_header_map(&mut out.headers, &self.secrets);
            for (k, v) in out.env_updates.iter_mut() {
                if is_sensitive_env_key(k) {
                    if let Some(s) = v.as_mut() {
                        if !s.is_empty() {
                            *s = "***".to_string();
                        }
                    }
                }
            }
            if let Some(req) = &out.sent_request {
                out.sent_request = Some(req.redacted_clone(&self.secrets));
            }
        }
        for out in copy.steps.values_mut() {
            redact_header_map(&mut out.headers, &self.secrets);
            for (k, v) in out.env_updates.iter_mut() {
                if is_sensitive_env_key(k) {
                    if let Some(s) = v.as_mut() {
                        if !s.is_empty() {
                            *s = "***".to_string();
                        }
                    }
                }
            }
            if let Some(req) = &out.sent_request {
                out.sent_request = Some(req.redacted_clone(&self.secrets));
            }
        }
        copy.secrets = self
            .secrets
            .keys()
            .map(|k| (k.clone(), "***".to_string()))
            .collect();
        copy
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptSnapshot {
    pub attempt: u32,
    pub timestamp: String,
    pub status: Option<u16>,
    pub duration_ms: u64,
    pub passed: bool,
    pub fail_fast_hit: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub body_preview: String,
    #[serde(default)]
    pub assertions: Vec<AssertionResult>,
    #[serde(default)]
    pub sent_request: Option<SentRequestSnapshot>,
    #[serde(default)]
    pub response_headers: HashMap<String, String>,
    #[serde(default)]
    pub response_body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeRunState {
    pub status: String,
    #[serde(default)]
    pub attempt: u32,
    #[serde(default)]
    pub max_attempts: u32,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub http_status: Option<u16>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub attempts: Vec<AttemptSnapshot>,
}

impl NodeRunState {
    pub fn pending(max_attempts: u32) -> Self {
        Self {
            status: "pending".to_string(),
            attempt: 0,
            max_attempts,
            duration_ms: 0,
            http_status: None,
            error: None,
            attempts: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowRunSnapshot {
    pub run_id: String,
    pub flow_id: String,
    pub mode: String,
    pub status: String,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub context: FlowContext,
    #[serde(default)]
    pub node_states: HashMap<String, NodeRunState>,
    #[serde(default)]
    pub edge_states: HashMap<String, String>,
    #[serde(default)]
    pub notifications: Vec<NotificationDeliveryResult>,
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub env_name: String,
    #[serde(default)]
    pub iterations: Vec<DatasetIterationResult>,
}

impl FlowRunSnapshot {
    pub fn redacted_clone(&self) -> Self {
        let mut clean = self.clone();
        let secrets = &self.context.secrets;
        if let Some(err) = clean.error.as_deref() {
            clean.error = Some(crate::curl::redact_urls_in_text(err, secrets));
        }
        for st in clean.node_states.values_mut() {
            if let Some(err) = st.error.as_deref() {
                st.error = Some(crate::curl::redact_urls_in_text(err, secrets));
            }
            for att in &mut st.attempts {
                if let Some(err) = att.error.as_deref() {
                    att.error = Some(crate::curl::redact_urls_in_text(err, secrets));
                }
                if let Some(req) = &att.sent_request {
                    att.sent_request = Some(req.redacted_clone(secrets));
                }
                redact_header_map(&mut att.response_headers, secrets);
            }
        }
        for notif in &mut clean.notifications {
            if let Some(err) = notif.error.as_deref() {
                notif.error = Some(crate::curl::redact_urls_in_text(err, secrets));
            }
        }
        for iter in &mut clean.iterations {
            if let Some(err) = iter.error.as_deref() {
                iter.error = Some(crate::curl::redact_urls_in_text(err, secrets));
            }
        }
        clean.context = self.context.redacted_clone();
        clean
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiRunSnapshot {
    pub run_id: String,
    pub status: String,
    pub started_at: String,
    #[serde(default)]
    pub finished_at: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub output: Option<StepOutput>,
    #[serde(default)]
    pub sent_request: Option<SentRequestSnapshot>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_mask_and_restore_preserves_originals_templates_and_empties() {
        let mut ws = WorkspaceState::seed_default();
        ws.webhook_channels.push(WebhookChannel {
            id: "wh-1".to_string(),
            secret: "wh-raw-secret".to_string(),
            ..Default::default()
        });
        ws.webhook_channels.push(WebhookChannel {
            id: "wh-tpl".to_string(),
            secret: "{{secret.webhookSec}}".to_string(),
            ..Default::default()
        });
        ws.webhook_channels.push(WebhookChannel {
            id: "wh-empty".to_string(),
            secret: String::new(),
            ..Default::default()
        });
        let proj = &mut ws.projects[0];
        proj.db_connections.push(DbConnectionSpec {
            id: "db-1".to_string(),
            password: "db-raw-password".to_string(),
            ..Default::default()
        });
        proj.shared_auth.password = "shared-pass".to_string();
        proj.folder_configs.push(FolderSharedConfig {
            folder: "auth".to_string(),
            headers: vec![],
            auth: AuthConfig {
                kind: "basic".to_string(),
                password: "folder-pass".to_string(),
                ..Default::default()
            },
            pre_script: String::new(),
            post_script: String::new(),
        });
        proj.requests[0].auth.password = "req-pass".to_string();
        proj.flows.push(FunctionalFlow {
            id: "f-1".to_string(),
            name: "f1".to_string(),
            nodes: vec![FlowNode {
                id: "n-1".to_string(),
                key: "k1".to_string(),
                kind: "webhook_notify".to_string(),
                title: "notify".to_string(),
                request: Some(ApiRequestSpec {
                    auth: AuthConfig {
                        kind: "basic".to_string(),
                        password: "node-req-pass".to_string(),
                        ..Default::default()
                    },
                    ..ApiRequestSpec::default_with_id("nr1".to_string(), "nr1")
                }),
                notify: Some(NotifyNodeConfig {
                    inline_secret: "node-inline-secret".to_string(),
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        });

        let masked = ws.masked_for_client();
        assert_eq!(masked.webhook_channels[0].secret, WORKSPACE_SECRET_MASK);
        assert_eq!(masked.webhook_channels[1].secret, "{{secret.webhookSec}}");
        assert_eq!(masked.webhook_channels[2].secret, "");
        assert_eq!(masked.projects[0].db_connections[0].password, WORKSPACE_SECRET_MASK);
        assert_eq!(masked.projects[0].shared_auth.password, WORKSPACE_SECRET_MASK);
        assert_eq!(
            masked.projects[0].folder_configs[0].auth.password,
            WORKSPACE_SECRET_MASK
        );
        assert_eq!(masked.projects[0].requests[0].auth.password, WORKSPACE_SECRET_MASK);
        assert_eq!(
            masked.projects[0].flows[0].nodes[0]
                .request
                .as_ref()
                .unwrap()
                .auth
                .password,
            WORKSPACE_SECRET_MASK
        );
        assert_eq!(
            masked.projects[0].flows[0].nodes[0]
                .notify
                .as_ref()
                .unwrap()
                .inline_secret,
            WORKSPACE_SECRET_MASK
        );

        let mut incoming = masked;
        incoming.projects[0].db_connections[0].password = "updated-db-pass".to_string();
        incoming.restore_masked_secrets_from(&ws);
        assert_eq!(incoming.webhook_channels[0].secret, "wh-raw-secret");
        assert_eq!(incoming.webhook_channels[1].secret, "{{secret.webhookSec}}");
        assert_eq!(incoming.webhook_channels[2].secret, "");
        assert_eq!(incoming.projects[0].db_connections[0].password, "updated-db-pass");
        assert_eq!(incoming.projects[0].shared_auth.password, "shared-pass");
        assert_eq!(incoming.projects[0].folder_configs[0].auth.password, "folder-pass");
        assert_eq!(incoming.projects[0].requests[0].auth.password, "req-pass");
        assert_eq!(
            incoming.projects[0].flows[0].nodes[0]
                .request
                .as_ref()
                .unwrap()
                .auth
                .password,
            "req-pass".replace("req-", "node-req-")
        );
        assert_eq!(
            incoming.projects[0].flows[0].nodes[0]
                .notify
                .as_ref()
                .unwrap()
                .inline_secret,
            "node-inline-secret"
        );
    }

    #[test]
    fn flow_run_snapshot_redacted_clone_masks_all_error_and_secret_surfaces() {
        let mut secrets = HashMap::new();
        secrets.insert("tok".to_string(), "RAW_TOK_XYZ".to_string());
        let mut node_states = HashMap::new();
        node_states.insert(
            "n1".to_string(),
            NodeRunState {
                status: "failed".to_string(),
                attempt: 1,
                max_attempts: 1,
                duration_ms: 10,
                http_status: None,
                error: Some("failed url (http://127.0.0.1:9/hook?access_token=SECRET) RAW_TOK_XYZ".to_string()),
                attempts: vec![AttemptSnapshot {
                    attempt: 1,
                    timestamp: "2026-01-01T00:00:00Z".to_string(),
                    status: None,
                    duration_ms: 10,
                    passed: false,
                    fail_fast_hit: false,
                    error: Some("http://127.0.0.1:9/hook?access_token=SECRET".to_string()),
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: Some(SentRequestSnapshot {
                        method: "POST".to_string(),
                        url: "http://127.0.0.1:9/hook?access_token=SECRET".to_string(),
                        curl: "curl 'http://127.0.0.1:9/hook?access_token=SECRET'".to_string(),
                        curl_redacted: String::new(),
                        ..Default::default()
                    }),
                    response_headers: HashMap::new(),
                    response_body: String::new(),
                }],
            },
        );
        let snap = FlowRunSnapshot {
            run_id: "r1".to_string(),
            flow_id: "f1".to_string(),
            mode: "full".to_string(),
            status: "failed".to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: None,
            error: Some("http://127.0.0.1:9/hook?access_token=SECRET".to_string()),
            context: FlowContext {
                secrets,
                ..Default::default()
            },
            node_states,
            edge_states: HashMap::new(),
            notifications: vec![NotificationDeliveryResult {
                error: Some("http://127.0.0.1:9/fb?access_token=SECRET RAW_TOK_XYZ".to_string()),
                ..Default::default()
            }],
            trigger: "manual".to_string(),
            env_name: "test".to_string(),
            iterations: vec![DatasetIterationResult {
                error: Some("RAW_TOK_XYZ".to_string()),
                ..Default::default()
            }],
        };

        let clean = snap.redacted_clone();
        let serialized = serde_json::to_string(&clean).unwrap();
        assert!(!serialized.contains("SECRET"));
        assert!(!serialized.contains("RAW_TOK_XYZ"));
        assert_eq!(clean.context.secrets.get("tok").map(String::as_str), Some("***"));
    }

    #[test]
    fn redacted_clone_masks_url_query_response_headers_node_headers_and_sensitive_env() {
        let mut secrets = HashMap::new();
        secrets.insert("api".to_string(), "SUPER_VAL".to_string());

        let sent = SentRequestSnapshot {
            method: "GET".to_string(),
            url: "https://user:pw123@example.com/hook?token=TVAL&password=PVAL&secret=SVAL&sign=SIGNV&ok=1".to_string(),
            headers: vec![
                ("Authorization".to_string(), "Bearer tok-abc".to_string()),
                ("Set-Cookie".to_string(), "sid=cookie-val".to_string()),
                ("X-Auth-Token".to_string(), "hdr-tok".to_string()),
                ("X-Trace".to_string(), "trace-1".to_string()),
            ],
            ..Default::default()
        };
        let clean_sent = sent.redacted_clone(&secrets);
        assert!(!clean_sent.url.contains("pw123"));
        assert!(!clean_sent.url.contains("TVAL"));
        assert!(!clean_sent.url.contains("PVAL"));
        assert!(!clean_sent.url.contains("SVAL"));
        assert!(!clean_sent.url.contains("SIGNV"));
        assert!(clean_sent.url.contains("ok=1"));
        assert_eq!(clean_sent.headers[0].1, "Bearer ***");
        assert_eq!(clean_sent.headers[1].1, "***");
        assert_eq!(clean_sent.headers[2].1, "***");
        assert_eq!(clean_sent.headers[3].1, "trace-1");

        let mut env = HashMap::new();
        env.insert("adminPassword".to_string(), "my-pass".to_string());
        env.insert("AUTH_TOKEN".to_string(), "my-jwt".to_string());
        env.insert("clientSecret".to_string(), "my-sec".to_string());
        env.insert("token".to_string(), String::new());
        env.insert("baseUrl".to_string(), "http://127.0.0.1:8888".to_string());

        let mut node_headers = HashMap::new();
        node_headers.insert("Set-Cookie".to_string(), "node-cookie=xyz".to_string());
        node_headers.insert("X-Api-Secret".to_string(), "node-sec".to_string());
        node_headers.insert("X-Trace-Id".to_string(), "t-99".to_string());
        let mut node_env_updates = HashMap::new();
        node_env_updates.insert("accessToken".to_string(), Some("upd-tok".to_string()));
        let mut ctx = FlowContext {
            env,
            secrets,
            ..Default::default()
        };
        ctx.insert_node_output(
            "login".to_string(),
            StepOutput {
                status: 200,
                headers: node_headers,
                env_updates: node_env_updates,
                sent_request: Some(sent),
                ..Default::default()
            },
        );

        let mut resp_headers = HashMap::new();
        resp_headers.insert("Set-Cookie".to_string(), "att-cookie=abc".to_string());
        resp_headers.insert("Authorization".to_string(), "Bearer att-tok".to_string());
        resp_headers.insert("X-Auth-Token".to_string(), "att-x-tok".to_string());
        resp_headers.insert("Content-Type".to_string(), "application/json".to_string());

        let mut node_states = HashMap::new();
        node_states.insert(
            "n1".to_string(),
            NodeRunState {
                status: "passed".to_string(),
                attempt: 1,
                max_attempts: 1,
                duration_ms: 5,
                http_status: Some(200),
                error: None,
                attempts: vec![AttemptSnapshot {
                    attempt: 1,
                    timestamp: "2026-01-01T00:00:00Z".to_string(),
                    status: Some(200),
                    duration_ms: 5,
                    passed: true,
                    fail_fast_hit: false,
                    error: None,
                    body_preview: String::new(),
                    assertions: vec![],
                    sent_request: None,
                    response_headers: resp_headers,
                    response_body: String::new(),
                }],
            },
        );

        let snap = FlowRunSnapshot {
            run_id: "r-mask".to_string(),
            flow_id: "f-mask".to_string(),
            mode: "full".to_string(),
            status: "passed".to_string(),
            started_at: "2026-01-01T00:00:00Z".to_string(),
            finished_at: None,
            error: None,
            context: ctx,
            node_states,
            edge_states: HashMap::new(),
            notifications: vec![],
            trigger: "manual".to_string(),
            env_name: "local".to_string(),
            iterations: vec![],
        };

        let clean = snap.redacted_clone();
        assert_eq!(clean.context.env.get("adminPassword").map(String::as_str), Some("***"));
        assert_eq!(clean.context.env.get("AUTH_TOKEN").map(String::as_str), Some("***"));
        assert_eq!(clean.context.env.get("clientSecret").map(String::as_str), Some("***"));
        assert_eq!(clean.context.env.get("token").map(String::as_str), Some(""));
        assert_eq!(clean.context.env.get("baseUrl").map(String::as_str), Some("http://127.0.0.1:8888/"));

        for map in [&clean.context.nodes["login"].headers, &clean.context.steps["login"].headers] {
            assert_eq!(map.get("Set-Cookie").map(String::as_str), Some("***"));
            assert_eq!(map.get("X-Api-Secret").map(String::as_str), Some("***"));
            assert_eq!(map.get("X-Trace-Id").map(String::as_str), Some("t-99"));
        }
        assert_eq!(
            clean.context.nodes["login"].env_updates.get("accessToken").and_then(|v| v.as_deref()),
            Some("***")
        );

        let rh = &clean.node_states["n1"].attempts[0].response_headers;
        assert_eq!(rh.get("Set-Cookie").map(String::as_str), Some("***"));
        assert_eq!(rh.get("Authorization").map(String::as_str), Some("Bearer ***"));
        assert_eq!(rh.get("X-Auth-Token").map(String::as_str), Some("***"));
        assert_eq!(rh.get("Content-Type").map(String::as_str), Some("application/json"));
    }
}
