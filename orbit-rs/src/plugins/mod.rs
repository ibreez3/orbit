pub mod manifest;
pub mod registry;
pub mod rpc;
pub mod templates;

use crate::db::Database;
use crate::models::ServerInput;
use crate::plugins::manifest::{
    load_manifest_from_dir, InstalledPluginView, PluginManifest, PluginRuntime,
    PluginTemplateSummary,
};
use crate::plugins::registry::{PluginRegistryResponse, PluginRegistrySource};
use crate::plugins::rpc::PluginRpcOutcome;
use crate::server_organization::FolderInput;
use crate::transport::SessionPool;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_PINNED_PLUGINS: usize = 4;
const MAX_LOG_LINES: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogResponse {
    pub plugins_dir: String,
    pub installed: Vec<InstalledPluginView>,
    pub templates: Vec<PluginTemplateSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySyncFolder {
    pub external_id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySyncServer {
    pub external_id: String,
    pub name: String,
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    #[serde(default = "default_username")]
    pub username: String,
    #[serde(default)]
    pub folder_id: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub metadata: Value,
}

fn default_ssh_port() -> u16 {
    22
}

fn default_username() -> String {
    "root".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySyncPayload {
    #[serde(default)]
    pub folders: Vec<InventorySyncFolder>,
    #[serde(default)]
    pub servers: Vec<InventorySyncServer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySyncSummary {
    pub plugin_id: String,
    pub created: usize,
    pub updated: usize,
    pub total: usize,
}

pub struct PluginHost {
    plugins_dir: PathBuf,
    logs: Arc<Mutex<HashMap<String, VecDeque<String>>>>,
}

impl PluginHost {
    pub fn new(plugins_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&plugins_dir);
        Self {
            plugins_dir,
            logs: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn for_db_path(db_path: &str) -> Self {
        let dir = if db_path == ":memory:" || db_path.trim().is_empty() {
            std::env::temp_dir().join(format!("orbit-plugins-{}", uuid::Uuid::new_v4()))
        } else {
            Path::new(db_path)
                .parent()
                .map(|p| p.join("plugins"))
                .unwrap_or_else(|| PathBuf::from("plugins"))
        };
        Self::new(dir)
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }

    pub fn data_dir_for(&self, plugin_id: &str) -> PathBuf {
        self.plugins_dir.join(".data").join(plugin_id)
    }

    pub fn append_log(&self, plugin_id: &str, line: String) {
        if let Ok(mut guard) = self.logs.lock() {
            let entry = guard.entry(plugin_id.to_string()).or_default();
            if entry.len() >= MAX_LOG_LINES {
                entry.pop_front();
            }
            entry.push_back(line);
        }
    }

    pub fn get_logs(&self, plugin_id: &str) -> Vec<String> {
        self.logs
            .lock()
            .ok()
            .and_then(|g| g.get(plugin_id).map(|q| q.iter().cloned().collect()))
            .unwrap_or_default()
    }

    pub fn list_catalog(&self, db: &Database) -> Result<PluginCatalogResponse> {
        let _ = std::fs::create_dir_all(&self.plugins_dir);
        let mut installed = Vec::new();
        let mut installed_ids = HashSet::new();

        if let Ok(entries) = std::fs::read_dir(&self.plugins_dir) {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();

            for dir in dirs {
                let dir_name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string();
                if dir_name.starts_with('.') {
                    continue;
                }
                match load_manifest_from_dir(&dir) {
                    Ok(manifest) => {
                        let state = db.get_plugin_state(&manifest.id)?;
                        let configured_secrets = db.list_plugin_secret_keys(&manifest.id)?;
                        let merged_config = merge_default_config(&manifest, &state.config);
                        installed_ids.insert(manifest.id.clone());
                        installed.push(InstalledPluginView {
                            id: manifest.id.clone(),
                            manifest,
                            path: dir.to_string_lossy().to_string(),
                            enabled: state.enabled,
                            pinned: state.pinned,
                            pin_order: state.pin_order,
                            config: merged_config,
                            configured_secrets,
                            load_error: None,
                        });
                    }
                    Err(err) => {
                        let fallback = PluginManifest {
                            api_version: "orbit.plugin/v1".to_string(),
                            id: dir_name.clone(),
                            name: dir_name.clone(),
                            version: "0.0.0".to_string(),
                            min_orbit_version: None,
                            author: String::new(),
                            description: String::new(),
                            homepage: None,
                            runtime: PluginRuntime::default(),
                            config_schema: Vec::new(),
                            secrets: Vec::new(),
                            permissions: Vec::new(),
                            contributes: Default::default(),
                        };
                        installed.push(InstalledPluginView {
                            id: dir_name,
                            manifest: fallback,
                            path: dir.to_string_lossy().to_string(),
                            enabled: false,
                            pinned: false,
                            pin_order: 0,
                            config: json!({}),
                            configured_secrets: Vec::new(),
                            load_error: Some(err.to_string()),
                        });
                    }
                }
            }
        }

        installed.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        let templates = templates::list_templates(&installed_ids);

        Ok(PluginCatalogResponse {
            plugins_dir: self.plugins_dir.to_string_lossy().to_string(),
            installed,
            templates,
        })
    }

    pub fn set_state(
        &self,
        db: &Database,
        plugin_id: &str,
        enabled: bool,
        pinned: bool,
    ) -> Result<PluginCatalogResponse> {
        let final_pinned = pinned && enabled;
        if final_pinned {
            let catalog = self.list_catalog(db)?;
            let current_pinned = catalog
                .installed
                .iter()
                .filter(|p| p.pinned && p.id != plugin_id)
                .count();
            if current_pinned >= MAX_PINNED_PLUGINS {
                bail!("右侧工具栏最多固定 {} 个插件，请先取消其他固定插件", MAX_PINNED_PLUGINS);
            }
        }
        db.upsert_plugin_state(plugin_id, enabled, final_pinned)?;
        self.list_catalog(db)
    }

    pub fn save_config(
        &self,
        db: &Database,
        plugin_id: &str,
        config: &Value,
        secrets: &HashMap<String, String>,
    ) -> Result<PluginCatalogResponse> {
        db.set_plugin_config(plugin_id, config)?;
        for (key, value) in secrets {
            if !value.is_empty() {
                db.set_plugin_secret(plugin_id, key, value)?;
            }
        }
        self.list_catalog(db)
    }

    pub fn install_template(
        &self,
        db: &Database,
        template_id: &str,
    ) -> Result<PluginCatalogResponse> {
        let already_installed = self.plugins_dir.join(template_id).is_dir();
        let prev_state = if already_installed {
            Some(db.get_plugin_state(template_id)?)
        } else {
            None
        };
        let installed_id = templates::install_template(&self.plugins_dir, template_id)?;
        if let Some(prev) = prev_state {
            db.upsert_plugin_state(&installed_id, prev.enabled, prev.pinned)?;
        } else {
            let should_pin = matches!(installed_id.as_str(), "com.orbit.docker" | "com.orbit.aliyun");
            let existing_pinned = self
                .list_catalog(db)?
                .installed
                .iter()
                .filter(|p| p.pinned && p.id != installed_id)
                .count();
            db.upsert_plugin_state(&installed_id, true, should_pin && existing_pinned < MAX_PINNED_PLUGINS)?;
        }
        self.list_catalog(db)
    }

    pub fn fetch_registry(&self, db: &Database) -> Result<PluginRegistryResponse> {
        let catalog = self.list_catalog(db)?;
        let versions = registry::installed_version_map(&catalog.installed);
        registry::fetch_registry(&self.plugins_dir, db, &versions)
    }

    pub fn add_registry_source(
        &self,
        db: &Database,
        name: &str,
        url: &str,
    ) -> Result<Vec<PluginRegistrySource>> {
        registry::add_registry_source(db, name, url)
    }

    pub fn remove_registry_source(
        &self,
        db: &Database,
        url: &str,
    ) -> Result<Vec<PluginRegistrySource>> {
        registry::remove_registry_source(db, url)
    }

    pub fn install_from_url(
        &self,
        db: &Database,
        url: &str,
        expected_sha256: Option<&str>,
    ) -> Result<PluginCatalogResponse> {
        let existing_ids: HashSet<String> = self
            .list_catalog(db)?
            .installed
            .into_iter()
            .map(|p| p.id)
            .collect();
        let manifest = registry::install_from_url(&self.plugins_dir, url, expected_sha256)?;
        self.apply_post_install_state(db, &manifest, existing_ids.contains(&manifest.id))?;
        self.list_catalog(db)
    }

    pub fn install_from_local(
        &self,
        db: &Database,
        path: &str,
    ) -> Result<PluginCatalogResponse> {
        let existing_ids: HashSet<String> = self
            .list_catalog(db)?
            .installed
            .into_iter()
            .map(|p| p.id)
            .collect();
        let manifest = registry::install_from_local(&self.plugins_dir, path)?;
        self.apply_post_install_state(db, &manifest, existing_ids.contains(&manifest.id))?;
        self.list_catalog(db)
    }

    fn apply_post_install_state(
        &self,
        db: &Database,
        manifest: &PluginManifest,
        was_installed: bool,
    ) -> Result<()> {
        if was_installed {
            let prev = db.get_plugin_state(&manifest.id)?;
            db.upsert_plugin_state(&manifest.id, prev.enabled, prev.pinned)?;
        } else {
            let has_panel = !manifest.contributes.panels.is_empty();
            let existing_pinned = self
                .list_catalog(db)?
                .installed
                .iter()
                .filter(|p| p.pinned && p.id != manifest.id)
                .count();
            let should_pin = has_panel && existing_pinned < MAX_PINNED_PLUGINS;
            db.upsert_plugin_state(&manifest.id, true, should_pin)?;
        }
        Ok(())
    }

    pub fn uninstall(&self, db: &Database, plugin_id: &str) -> Result<PluginCatalogResponse> {
        if plugin_id.contains('/') || plugin_id.contains('\\') || plugin_id.contains("..") {
            bail!("非法的插件 ID");
        }
        let target = self.plugins_dir.join(plugin_id);
        if target.is_dir() {
            std::fs::remove_dir_all(&target)?;
        }
        let data_dir = self.data_dir_for(plugin_id);
        if let Err(err) = std::fs::remove_dir_all(&data_dir) {
            if err.kind() != std::io::ErrorKind::NotFound {
                return Err(err.into());
            }
        }
        db.delete_plugin_data(plugin_id)?;
        self.list_catalog(db)
    }

    pub fn call_plugin(
        &self,
        db: &Database,
        pool: &SessionPool,
        redact_secrets: bool,
        plugin_id: &str,
        method: &str,
        params: Value,
    ) -> Result<PluginRpcOutcome> {
        registry::validate_safe_plugin_id(plugin_id)?;
        let catalog = self.list_catalog(db)?;
        let plugin = catalog
            .installed
            .into_iter()
            .find(|p| p.id == plugin_id)
            .ok_or_else(|| anyhow!("未找到插件: {}", plugin_id))?;
        if let Some(err) = plugin.load_error {
            bail!("插件清单异常: {}", err);
        }
        if !plugin.enabled {
            bail!("插件 {} 当前已禁用", plugin.manifest.name);
        }

        let data_dir = self.data_dir_for(&plugin.id);
        std::fs::create_dir_all(&data_dir)?;

        let logs_ref = Arc::clone(&self.logs);
        let pid_owned = plugin.id.clone();
        let mut outcome = rpc::invoke_plugin(
            Path::new(&plugin.path),
            &plugin.manifest,
            &plugin.config,
            &data_dir,
            method,
            params,
            db,
            pool,
            redact_secrets,
            move |line| {
                if let Ok(mut guard) = logs_ref.lock() {
                    let entry = guard.entry(pid_owned.clone()).or_default();
                    if entry.len() >= MAX_LOG_LINES {
                        entry.pop_front();
                    }
                    entry.push_back(line);
                }
            },
        )?;

        if method == "panel.action" {
            if let Some(open_path) = outcome
                .result
                .get("openPath")
                .and_then(Value::as_str)
                .map(str::to_string)
            {
                let allowed = Path::new(&open_path).is_absolute()
                    && std::fs::canonicalize(&data_dir)
                        .and_then(|canon_dir| {
                            std::fs::canonicalize(&open_path).map(|canon_file| {
                                canon_file.is_file() && canon_file.starts_with(&canon_dir)
                            })
                        })
                        .unwrap_or(false);
                if !allowed {
                    if let Some(obj) = outcome.result.as_object_mut() {
                        obj.remove("openPath");
                    }
                    outcome.toasts.push(rpc::PluginToast {
                        level: "error".to_string(),
                        message: "已拒绝打开插件数据目录之外的路径".to_string(),
                    });
                }
            }
        }

        Ok(outcome)
    }

    pub fn sync_inventory(
        &self,
        db: &Database,
        pool: &SessionPool,
        redact_secrets: bool,
        plugin_id: &str,
    ) -> Result<InventorySyncSummary> {
        let outcome = self.call_plugin(db, pool, redact_secrets, plugin_id, "inventory.sync", json!({}))?;
        let payload: InventorySyncPayload = serde_json::from_value(outcome.result)
            .map_err(|e| anyhow!("inventory.sync 返回格式无效: {}", e))?;

        let snapshot = db.server_organization()?;
        let mut folder_id_map: HashMap<String, String> = HashMap::new();
        for folder in &payload.folders {
            let parent_real = folder
                .parent_id
                .as_ref()
                .and_then(|pid| folder_id_map.get(pid).cloned());
            let existing = snapshot.folders.iter().find(|f| {
                f.normalized_name == folder.name.trim().to_lowercase() && f.parent_id == parent_real
            });
            let real_id = if let Some(found) = existing {
                found.id.clone()
            } else {
                db.create_server_folder(&FolderInput {
                    name: folder.name.clone(),
                    parent_id: parent_real,
                    sort_order: None,
                })?
                .id
            };
            folder_id_map.insert(folder.external_id.clone(), real_id);
        }

        let mut tag_map: HashMap<String, String> = snapshot
            .tags
            .iter()
            .map(|t| (t.normalized_name.clone(), t.id.clone()))
            .collect();

        let mut created = 0usize;
        let mut updated = 0usize;

        for item in &payload.servers {
            let folder_real_id = item
                .folder_id
                .as_ref()
                .and_then(|fid| folder_id_map.get(fid).cloned());

            let server_id = if let Some(existing_server_id) =
                db.find_plugin_external_server(plugin_id, &item.external_id)?
            {
                if let Ok(existing) = db.get_server(&existing_server_id) {
                    let input = ServerInput {
                        name: item.name.clone(),
                        host: item.host.clone(),
                        port: Some(item.port),
                        group_name: Some(existing.group_name),
                        auth_type: Some(existing.auth_type),
                        username: if existing.username.is_empty() {
                            item.username.clone()
                        } else {
                            existing.username
                        },
                        password: None,
                        private_key: None,
                        key_source: Some(existing.key_source),
                        key_file_path: Some(existing.key_file_path),
                        key_passphrase: None,
                        credential_group_id: Some(existing.credential_group_id),
                        jump_server_id: Some(existing.jump_server_id),
                        proxy_type: Some(existing.proxy_type),
                        proxy_host: Some(existing.proxy_host),
                        proxy_port: Some(existing.proxy_port),
                        proxy_username: Some(existing.proxy_username),
                        proxy_password: None,
                        folder_id: folder_real_id.or(existing.folder_id),
                    };
                    let _ = db.update_server(&existing_server_id, &input)?;
                    updated += 1;
                    existing_server_id
                } else {
                    let server = db.add_server(&ServerInput {
                        name: item.name.clone(),
                        host: item.host.clone(),
                        port: Some(item.port),
                        group_name: None,
                        auth_type: Some("key".to_string()),
                        username: item.username.clone(),
                        folder_id: folder_real_id,
                        ..Default::default()
                    })?;
                    created += 1;
                    server.id
                }
            } else {
                let server = db.add_server(&ServerInput {
                    name: item.name.clone(),
                    host: item.host.clone(),
                    port: Some(item.port),
                    group_name: None,
                    auth_type: Some("key".to_string()),
                    username: item.username.clone(),
                    folder_id: folder_real_id,
                    ..Default::default()
                })?;
                created += 1;
                server.id
            };

            db.upsert_plugin_external_asset(
                plugin_id,
                &item.external_id,
                &server_id,
                &item.metadata,
            )?;

            if !item.tags.is_empty() {
                let mut tag_ids = Vec::new();
                for raw_tag in &item.tags {
                    let norm = raw_tag.trim().to_lowercase();
                    if norm.is_empty() {
                        continue;
                    }
                    let tid = if let Some(existing_id) = tag_map.get(&norm) {
                        existing_id.clone()
                    } else {
                        let created_tag = db.create_server_tag(raw_tag.trim())?;
                        tag_map.insert(norm, created_tag.id.clone());
                        created_tag.id
                    };
                    tag_ids.push(tid);
                }
                let _ = db.set_server_tags(&server_id, &tag_ids);
            }
        }

        Ok(InventorySyncSummary {
            plugin_id: plugin_id.to_string(),
            created,
            updated,
            total: payload.servers.len(),
        })
    }
}

fn merge_default_config(manifest: &PluginManifest, saved: &Value) -> Value {
    let mut map = serde_json::Map::new();
    for field in &manifest.config_schema {
        if let Some(default_val) = &field.default {
            map.insert(field.key.clone(), default_val.clone());
        }
    }
    if let Some(saved_obj) = saved.as_object() {
        for (k, v) in saved_obj {
            map.insert(k.clone(), v.clone());
        }
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::manifest::parse_yaml_document;

    #[test]
    fn yaml_parser_handles_nested_maps_and_lists() {
        let yaml = r#"
apiVersion: orbit.plugin/v1
id: com.example.demo
name: Demo Plugin
version: 1.2.3
runtime:
  type: process
  command: python3
  args: ["bin/main.py"]
  timeoutMs: 8000
configSchema:
  - key: enabled
    label: Enable Flag
    type: boolean
    default: true
    options:
      - label: Yes
        value: yes
permissions:
  - panel.render
  - ssh.exec
"#;
        let val = parse_yaml_document(yaml).expect("parse yaml");
        let manifest: PluginManifest = serde_json::from_value(val).expect("deserialize manifest");
        manifest.validate().expect("validate");
        assert_eq!(manifest.id, "com.example.demo");
        assert_eq!(manifest.runtime.kind, "process");
        assert_eq!(manifest.runtime.args, vec!["bin/main.py"]);
        assert_eq!(manifest.config_schema.len(), 1);
        assert_eq!(manifest.config_schema[0].options.len(), 1);
        assert!(manifest.has_permission("ssh.exec"));
        assert!(!manifest.has_permission("network"));
    }

    #[test]
    fn plugin_host_install_secrets_isolation_and_rpc_roundtrip() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let temp_dir = std::env::temp_dir().join(format!("orbit-plugin-test-{}", uuid::Uuid::new_v4()));
        let host = PluginHost::new(temp_dir.clone());

        let cat = host.install_template(&db, "com.orbit.log-pack").unwrap();
        assert_eq!(cat.installed.len(), 1);
        assert_eq!(cat.installed[0].manifest.contributes.highlights.len(), 3);
        assert_eq!(cat.installed[0].manifest.contributes.snippets.len(), 3);

        let echo_dir = temp_dir.join("com.test.echo");
        std::fs::create_dir_all(&echo_dir).unwrap();
        std::fs::write(
            echo_dir.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1
id: com.test.echo
name: Echo Test
version: 1.0.0
runtime:
  type: process
  command: python3
  args: ["main.py"]
secrets:
  - key: apiToken
    label: Token
permissions:
  - inventory.provide
  - panel.render
"#,
        )
        .unwrap();
        std::fs::write(
            echo_dir.join("main.py"),
            r#"import json, sys
def send(o):
    sys.stdout.write(json.dumps(o) + "\n")
    sys.stdout.flush()
for line in sys.stdin:
    msg = json.loads(line)
    m = msg.get("method")
    if m == "shutdown":
        break
    if m == "initialize":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"ok": True}})
    elif m == "panel.render":
        send({"jsonrpc": "2.0", "id": "cb1", "method": "host.secrets.get", "params": {"key": "apiToken"}})
        sec = json.loads(sys.stdin.readline())["result"]["value"]
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"title": "Secret OK", "tokenEcho": sec}})
    elif m == "inventory.sync":
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {
            "folders": [{"externalId": "hz", "name": "杭州区"}],
            "servers": [{"externalId": "ecs-1", "name": "web-01", "host": "10.0.0.10", "port": 22, "username": "root", "folderId": "hz", "tags": ["aliyun", "prod"]}]
        }})
"#,
        )
        .unwrap();

        let mut secrets = HashMap::new();
        secrets.insert("apiToken".to_string(), "super-secret-xyz".to_string());
        host.save_config(&db, "com.test.echo", &json!({}), &secrets).unwrap();

        assert_eq!(db.get_plugin_secret("com.test.echo", "apiToken").unwrap().as_deref(), Some("super-secret-xyz"));
        assert_eq!(db.get_plugin_secret("com.orbit.log-pack", "apiToken").unwrap(), None);

        let res = host
            .call_plugin(&db, &pool, true, "com.test.echo", "panel.render", json!({}))
            .unwrap();
        assert_eq!(res.result["tokenEcho"], "super-secret-xyz");

        let sync = host.sync_inventory(&db, &pool, true, "com.test.echo").unwrap();
        assert_eq!(sync.created, 1);
        assert_eq!(sync.updated, 0);

        let sync2 = host.sync_inventory(&db, &pool, true, "com.test.echo").unwrap();
        assert_eq!(sync2.created, 0);
        assert_eq!(sync2.updated, 1);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn docker_template_executes_and_preserves_state_on_reinstall() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let temp_dir = std::env::temp_dir().join(format!("orbit-docker-plugin-{}", uuid::Uuid::new_v4()));
        let host = PluginHost::new(temp_dir.clone());

        let cat = host.install_template(&db, "com.orbit.docker").unwrap();
        let docker = cat.installed.iter().find(|p| p.id == "com.orbit.docker").unwrap();
        assert_eq!(docker.manifest.version, "1.1.1");
        assert!(docker.pinned);

        let render = host
            .call_plugin(&db, &pool, true, "com.orbit.docker", "panel.render", json!({"panelId": "docker-containers", "sessionContext": {}}))
            .unwrap();
        assert_eq!(render.result["title"], "Docker 管理");

        let exec_res = host
            .call_plugin(
                &db,
                &pool,
                true,
                "com.orbit.docker",
                "panel.action",
                json!({
                    "panelId": "docker-containers",
                    "actionId": "exec_shell",
                    "payload": {"name": "doc-image-store"},
                    "sessionContext": {"serverId": "srv-1"}
                }),
            )
            .unwrap();
        assert!(exec_res.result["insertCommand"].as_str().unwrap().contains("docker exec -it doc-image-store"));

        let pull_res = host
            .call_plugin(
                &db,
                &pool,
                true,
                "com.orbit.docker",
                "panel.action",
                json!({
                    "panelId": "docker-containers",
                    "actionId": "pull_image",
                    "payload": {"image": "nginx:alpine"},
                    "sessionContext": {"serverId": "srv-1"}
                }),
            )
            .unwrap();
        assert_eq!(pull_res.result["insertCommand"], "docker pull nginx:alpine");

        host.set_state(&db, "com.orbit.docker", true, false).unwrap();
        let reinstalled = host.install_template(&db, "com.orbit.docker").unwrap();
        let docker_after = reinstalled.installed.iter().find(|p| p.id == "com.orbit.docker").unwrap();
        assert!(docker_after.enabled);
        assert!(!docker_after.pinned);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn online_registry_sha256_and_local_custom_plugin_install() {
        let db = Database::new(":memory:").unwrap();
        let root = std::env::temp_dir().join(format!("orbit-registry-test-{}", uuid::Uuid::new_v4()));
        let plugins_dir = root.join("plugins");
        let custom_src = root.join("custom-src");
        std::fs::create_dir_all(&custom_src).unwrap();
        std::fs::write(
            custom_src.join("manifest.yaml"),
            r##"apiVersion: orbit.plugin/v1
id: com.community.demo
name: Community Demo
version: 1.0.0
author: Community
description: Demo custom plugin
runtime:
  type: declarative
permissions: []
contributes:
  highlights:
    - id: demo-err
      pattern: "DEMO_ERR"
      colorHex: "#FF0000"
"##,
        )
        .unwrap();

        let host = PluginHost::new(plugins_dir.clone());
        let cat = host.install_from_local(&db, custom_src.to_str().unwrap()).unwrap();
        assert_eq!(cat.installed.len(), 1);
        assert_eq!(cat.installed[0].id, "com.community.demo");
        assert_eq!(cat.installed[0].manifest.version, "1.0.0");

        let v2_src = root.join("v2-src");
        std::fs::create_dir_all(&v2_src).unwrap();
        std::fs::write(
            v2_src.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1
id: com.community.demo
name: Community Demo
version: 1.2.0
author: Community
description: Demo custom plugin v2
runtime:
  type: declarative
permissions: []
"#,
        )
        .unwrap();
        let archive_path = root.join("com.community.demo-1.2.0.tar.gz");
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive_path)
            .arg("-C")
            .arg(&v2_src)
            .arg(".")
            .status()
            .unwrap();
        assert!(status.success());

        let archive_bytes = std::fs::read(&archive_path).unwrap();
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(&archive_bytes);
        let digest = hasher.finalize().iter().map(|b| format!("{:02x}", b)).collect::<String>();

        let archive_url = format!("file://{}", archive_path.display());
        let bad = host.install_from_url(&db, &archive_url, Some("0000deadbeef"));
        assert!(bad.is_err());

        let reg_path = root.join("registry.json");
        std::fs::write(
            &reg_path,
            serde_json::to_string(&json!({
                "schemaVersion": 1,
                "registryName": "Local Test Registry",
                "plugins": [{
                    "id": "com.community.demo",
                    "name": "Community Demo",
                    "version": "1.2.0",
                    "author": "Community",
                    "category": "社区插件",
                    "runtimeType": "declarative",
                    "description": "v2",
                    "icon": "puzzlepiece.extension",
                    "permissions": [],
                    "downloadUrl": archive_url,
                    "sha256": digest,
                    "size": archive_bytes.len(),
                    "official": false
                }]
            }))
            .unwrap(),
        )
        .unwrap();

        let reg_url = format!("file://{}", reg_path.display());
        let sources = host.add_registry_source(&db, "Local Test", &reg_url).unwrap();
        assert!(sources.iter().any(|s| s.url == reg_url));

        assert!(registry::is_newer_version("1.2.0", "1.0.0"));
        assert!(!registry::is_newer_version("1.0.0", "1.0.0"));

        let upgraded = host.install_from_url(&db, &archive_url, Some(&digest)).unwrap();
        let demo = upgraded.installed.iter().find(|p| p.id == "com.community.demo").unwrap();
        assert_eq!(demo.manifest.version, "1.2.0");

        let remaining = host.remove_registry_source(&db, &reg_url).unwrap();
        assert!(!remaining.iter().any(|s| s.url == reg_url));
        assert!(host.remove_registry_source(&db, registry::DEFAULT_REGISTRY_URL).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn host_callbacks_enforce_permissions_and_data_dir() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let srv = db
            .add_server(&ServerInput {
                name: "load-01".to_string(),
                host: "10.0.0.50".to_string(),
                port: Some(22),
                username: "ops".to_string(),
                password: Some("secret-pass".to_string()),
                group_name: Some("perf".to_string()),
                ..Default::default()
            })
            .unwrap();

        let temp_dir = std::env::temp_dir().join(format!("orbit-plugin-cb-{}", uuid::Uuid::new_v4()));
        let host = PluginHost::new(temp_dir.clone());

        let py_script = r#"import json, os, sys
init_data_dir = ""
cb_seq = 0
def send(o):
    sys.stdout.write(json.dumps(o) + "\n")
    sys.stdout.flush()
def call_host(method, params):
    global cb_seq
    cb_seq += 1
    rid = f"cb-{cb_seq}"
    send({"jsonrpc": "2.0", "id": rid, "method": method, "params": params})
    while True:
        msg = json.loads(sys.stdin.readline())
        if msg.get("id") == rid:
            return msg
for line in sys.stdin:
    msg = json.loads(line)
    m = msg.get("method")
    if m == "shutdown":
        break
    if m == "initialize":
        init_data_dir = (msg.get("params") or {}).get("dataDir", "")
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"ok": True}})
    elif m == "panel.render":
        p = msg.get("params") or {}
        mode = p.get("mode", "list")
        if mode == "bad_dl":
            r = call_host("host.sftp.download", {"serverId": "fake", "remotePath": "/tmp/a", "localSubdir": "../x"})
            send({"jsonrpc": "2.0", "id": msg["id"], "result": {"resp": r}})
        else:
            r = call_host("host.servers.list", {})
            send({"jsonrpc": "2.0", "id": msg["id"], "result": {
                "resp": r,
                "envDataDir": os.environ.get("ORBIT_PLUGIN_DATA_DIR", ""),
                "initDataDir": init_data_dir,
            }})
    elif m == "panel.action":
        p = msg.get("params") or {}
        if p.get("kind") == "valid":
            f = os.path.join(init_data_dir, "report.html")
            with open(f, "w", encoding="utf-8") as fh:
                fh.write("<h1>ok</h1>")
            send({"jsonrpc": "2.0", "id": msg["id"], "result": {"openPath": f}})
        else:
            send({"jsonrpc": "2.0", "id": msg["id"], "result": {"openPath": "/etc/hosts"}})
"#;

        let ok_dir = temp_dir.join("com.test.permok");
        std::fs::create_dir_all(&ok_dir).unwrap();
        std::fs::write(
            ok_dir.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1
id: com.test.permok
name: Perm OK
version: 1.0.0
runtime:
  type: process
  command: python3
  args: ["main.py"]
permissions:
  - servers.read
  - sftp.transfer
  - panel.render
"#,
        )
        .unwrap();
        std::fs::write(ok_dir.join("main.py"), py_script).unwrap();

        let no_dir = temp_dir.join("com.test.noperm");
        std::fs::create_dir_all(&no_dir).unwrap();
        std::fs::write(
            no_dir.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1
id: com.test.noperm
name: No Perm
version: 1.0.0
runtime:
  type: process
  command: python3
  args: ["main.py"]
permissions:
  - panel.render
"#,
        )
        .unwrap();
        std::fs::write(no_dir.join("main.py"), py_script).unwrap();

        let res_ok = host
            .call_plugin(&db, &pool, true, "com.test.permok", "panel.render", json!({"mode": "list"}))
            .unwrap();
        let expected_data_dir = host.data_dir_for("com.test.permok");
        assert_eq!(res_ok.result["envDataDir"], expected_data_dir.to_string_lossy().as_ref());
        assert_eq!(res_ok.result["initDataDir"], expected_data_dir.to_string_lossy().as_ref());
        let servers = res_ok.result["resp"]["result"]["servers"].as_array().unwrap();
        let found = servers.iter().find(|s| s["id"] == srv.id).unwrap();
        assert_eq!(found["name"], "load-01");
        assert!(found.get("password").is_none());
        assert!(found.get("privateKey").is_none());
        assert!(found.get("private_key").is_none());

        let res_no = host
            .call_plugin(&db, &pool, true, "com.test.noperm", "panel.render", json!({"mode": "list"}))
            .unwrap();
        assert!(res_no.result["resp"].get("error").is_some());

        let res_bad_dl = host
            .call_plugin(&db, &pool, true, "com.test.permok", "panel.render", json!({"mode": "bad_dl"}))
            .unwrap();
        assert!(res_bad_dl.result["resp"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("localSubdir 非法"));

        let res_open_ok = host
            .call_plugin(&db, &pool, true, "com.test.permok", "panel.action", json!({"kind": "valid"}))
            .unwrap();
        assert!(res_open_ok.result["openPath"].as_str().unwrap().ends_with("report.html"));
        assert!(res_open_ok.toasts.is_empty());

        let res_open_bad = host
            .call_plugin(&db, &pool, true, "com.test.permok", "panel.action", json!({"kind": "outside"}))
            .unwrap();
        assert!(res_open_bad.result.get("openPath").is_none());
        assert!(!res_open_bad.toasts.is_empty());
        assert_eq!(res_open_bad.toasts[0].level, "error");

        assert!(expected_data_dir.is_dir());
        host.uninstall(&db, "com.test.permok").unwrap();
        assert!(!expected_data_dir.exists());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn jmeter_template_installs_and_renders_without_session() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let temp_dir = std::env::temp_dir().join(format!("orbit-jmeter-tpl-{}", uuid::Uuid::new_v4()));
        let host = PluginHost::new(temp_dir.clone());

        let cat = host.install_template(&db, "com.orbit.jmeter").unwrap();
        let jm = cat.installed.iter().find(|p| p.id == "com.orbit.jmeter").unwrap();
        assert!(jm.load_error.is_none(), "load_error: {:?}", jm.load_error);
        assert!(jm.manifest.runtime.platforms.contains_key("windows-x64"));
        assert!(jm.manifest.has_permission("ssh.exec"));
        assert!(jm.manifest.has_permission("sftp.transfer"));
        assert!(jm.manifest.has_permission("servers.read"));
        assert!(jm.manifest.has_permission("panel.render"));

        let render = host
            .call_plugin(
                &db,
                &pool,
                true,
                "com.orbit.jmeter",
                "panel.render",
                json!({"panelId": "jmeter-console", "sessionContext": {}}),
            )
            .unwrap();
        assert!(render.result["title"].as_str().unwrap().contains("JMeter"));
        assert_eq!(render.result["blocks"][0]["type"], "empty_state");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
