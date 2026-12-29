pub mod manifest;
pub mod policy;
pub mod registry;
pub mod rpc;

use crate::db::Database;
use crate::models::ServerInput;
use crate::plugins::manifest::{
    load_manifest_from_dir, InstalledPluginView, PluginManifest, PluginRuntime,
};
use crate::plugins::registry::{PluginRegistryResponse, PluginRegistrySource};
use crate::plugins::rpc::PluginRpcOutcome;
use crate::server_organization::FolderInput;
use crate::transport::SessionPool;
use crate::tunnel::TunnelRegistry;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::Duration;

const MAX_PINNED_PLUGINS: usize = 4;
const MAX_LOG_LINES: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCatalogResponse {
    pub plugins_dir: String,
    pub installed: Vec<InstalledPluginView>,
}

pub struct PluginWebviewAsset {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
}

pub enum PluginWebviewAssetResult {
    Found(PluginWebviewAsset),
    NotFound,
    Forbidden(String),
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

struct DaemonSlot {
    session: Mutex<Option<rpc::DaemonSession>>,
    kill_handle: rpc::DaemonKillHandle,
}

impl DaemonSlot {
    fn new() -> Self {
        Self {
            session: Mutex::new(None),
            kill_handle: rpc::DaemonKillHandle::new(),
        }
    }

    fn stop_now(&self) {
        match self.session.try_lock() {
            Ok(mut guard) => {
                self.kill_handle.mark_cancelled();
                let session = guard.take();
                drop(guard);
                if let Some(session) = session {
                    session.shutdown();
                }
            }
            Err(TryLockError::WouldBlock) => {
                self.kill_handle.cancel_and_kill();
            }
            Err(TryLockError::Poisoned(p)) => {
                self.kill_handle.cancel_and_kill();
                let session = p.into_inner().take();
                if let Some(session) = session {
                    session.shutdown();
                }
            }
        }
    }
}

pub struct PluginHost {
    plugins_dir: PathBuf,
    logs: Arc<Mutex<HashMap<String, VecDeque<String>>>>,
    daemons: Mutex<HashMap<String, Arc<DaemonSlot>>>,
}

impl PluginHost {
    pub fn new(plugins_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&plugins_dir);
        Self {
            plugins_dir,
            logs: Arc::new(Mutex::new(HashMap::new())),
            daemons: Mutex::new(HashMap::new()),
        }
    }

    fn remove_slot_if_same(&self, plugin_id: &str, slot: &Arc<DaemonSlot>) {
        if let Ok(mut map) = self.daemons.lock() {
            if map.get(plugin_id).is_some_and(|cur| Arc::ptr_eq(cur, slot)) {
                map.remove(plugin_id);
            }
        }
    }

    pub fn stop_daemon(&self, plugin_id: &str, tunnels: Option<&TunnelRegistry>) {
        let slot = self
            .daemons
            .lock()
            .ok()
            .and_then(|mut map| map.remove(plugin_id));
        if let Some(slot) = slot {
            slot.stop_now();
        }
        if let Some(registry) = tunnels {
            registry.stop_tunnels_for_session(&format!("plugin:{}", plugin_id));
        }
    }

    pub fn shutdown_all(&self, tunnels: Option<&TunnelRegistry>) {
        let entries: Vec<(String, Arc<DaemonSlot>)> = self
            .daemons
            .lock()
            .ok()
            .map(|mut map| map.drain().collect())
            .unwrap_or_default();
        for (pid, slot) in entries {
            slot.stop_now();
            if let Some(registry) = tunnels {
                registry.stop_tunnels_for_session(&format!("plugin:{}", pid));
            }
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

    pub fn resolve_webview_asset(
        &self,
        db: &Database,
        plugin_id: &str,
        relative_path: &str,
    ) -> Result<PluginWebviewAssetResult> {
        if plugin_id.trim().is_empty()
            || !plugin_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        {
            return Ok(PluginWebviewAssetResult::Forbidden("无效的插件 ID".into()));
        }

        let catalog = self.list_catalog(db)?;
        let Some(plugin) = catalog.installed.into_iter().find(|p| p.id == plugin_id) else {
            return Ok(PluginWebviewAssetResult::NotFound);
        };
        if !plugin.enabled || plugin.load_error.is_some() {
            return Ok(PluginWebviewAssetResult::Forbidden(
                "插件未启用或加载异常".into(),
            ));
        }
        let Some(panel) = plugin
            .manifest
            .contributes
            .panels
            .iter()
            .find(|p| p.renderer == "webview")
        else {
            return Ok(PluginWebviewAssetResult::Forbidden(
                "插件未声明 webview 面板".into(),
            ));
        };

        let trimmed = relative_path.trim_matches('/');
        let rel = if trimmed.is_empty() {
            panel.entry.as_deref().unwrap_or("ui/index.html").trim_matches('/')
        } else {
            trimmed
        };
        if rel.is_empty() || rel.contains('\0') || rel.contains('\\') || rel.starts_with('/') {
            return Ok(PluginWebviewAssetResult::Forbidden("非法的资源路径".into()));
        }
        for comp in Path::new(rel).components() {
            match comp {
                std::path::Component::Normal(_) | std::path::Component::CurDir => {}
                _ => {
                    return Ok(PluginWebviewAssetResult::Forbidden(
                        "不允许路径穿越".into(),
                    ));
                }
            }
        }

        let root = match std::fs::canonicalize(&plugin.path) {
            Ok(p) => p,
            Err(_) => return Ok(PluginWebviewAssetResult::NotFound),
        };
        let candidate = match std::fs::canonicalize(root.join(rel)) {
            Ok(p) => p,
            Err(_) => return Ok(PluginWebviewAssetResult::NotFound),
        };
        if !candidate.starts_with(&root) {
            return Ok(PluginWebviewAssetResult::Forbidden(
                "不允许越界访问符号链接".into(),
            ));
        }
        if !candidate.is_file() {
            return Ok(PluginWebviewAssetResult::NotFound);
        }
        let bytes = std::fs::read(&candidate)?;
        Ok(PluginWebviewAssetResult::Found(PluginWebviewAsset {
            path: candidate,
            bytes,
        }))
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

        Ok(PluginCatalogResponse {
            plugins_dir: self.plugins_dir.to_string_lossy().to_string(),
            installed,
        })
    }

    pub fn set_state(
        &self,
        db: &Database,
        plugin_id: &str,
        enabled: bool,
        pinned: bool,
        tunnels: Option<&TunnelRegistry>,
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
        if !enabled {
            self.stop_daemon(plugin_id, tunnels);
        }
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
        self.stop_daemon(plugin_id, None);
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

    pub fn handle_agent_request(
        &self,
        db: &Database,
        pool: &SessionPool,
        redact_secrets: bool,
        action: &str,
        args: Value,
    ) -> Result<Value> {
        policy::handle_agent_request(self, db, pool, redact_secrets, action, args)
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
        self.stop_daemon(&manifest.id, None);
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
        self.stop_daemon(&manifest.id, None);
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

    pub fn uninstall(
        &self,
        db: &Database,
        plugin_id: &str,
        tunnels: Option<&TunnelRegistry>,
    ) -> Result<PluginCatalogResponse> {
        if plugin_id.contains('/') || plugin_id.contains('\\') || plugin_id.contains("..") {
            bail!("非法的插件 ID");
        }
        self.stop_daemon(plugin_id, tunnels);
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
        self.call_plugin_with_tunnels(db, pool, None, redact_secrets, plugin_id, method, params)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn call_plugin_with_tunnels(
        &self,
        db: &Database,
        pool: &SessionPool,
        tunnels: Option<&TunnelRegistry>,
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

        let mut outcome = if plugin.manifest.runtime.kind == "process"
            && plugin.manifest.runtime.lifecycle == "daemon"
        {
            let slot = self
                .daemons
                .lock()
                .map_err(|_| anyhow!("守护插件注册表锁定失败"))?
                .entry(plugin.id.clone())
                .or_insert_with(|| Arc::new(DaemonSlot::new()))
                .clone();
            let mut guard = slot
                .session
                .lock()
                .map_err(|_| anyhow!("守护插件会话锁定失败"))?;
            let still_enabled = !slot.kill_handle.is_cancelled()
                && Path::new(&plugin.path).is_dir()
                && db.get_plugin_state(&plugin.id)?.enabled;
            if !still_enabled {
                if let Some(old) = guard.take() {
                    old.shutdown();
                }
                slot.kill_handle.clear();
                drop(guard);
                self.remove_slot_if_same(&plugin.id, &slot);
                bail!("插件 {} 当前已禁用", plugin.manifest.name);
            }
            let needs_spawn = match guard.as_mut() {
                Some(session) => !session.is_alive(),
                None => true,
            };
            if needs_spawn {
                if let Some(old) = guard.take() {
                    old.shutdown();
                }
                slot.kill_handle.clear();
                let logs_ref = Arc::clone(&self.logs);
                let pid_owned = plugin.id.clone();
                let spawned = rpc::DaemonSession::spawn_and_init(
                    Path::new(&plugin.path),
                    &plugin.manifest,
                    &plugin.config,
                    &data_dir,
                    db,
                    pool,
                    tunnels,
                    redact_secrets,
                    Some(&slot.kill_handle),
                    move |line| {
                        if let Ok(mut g) = logs_ref.lock() {
                            let entry = g.entry(pid_owned.clone()).or_default();
                            if entry.len() >= MAX_LOG_LINES {
                                entry.pop_front();
                            }
                            entry.push_back(line);
                        }
                    },
                )?;
                if slot.kill_handle.is_cancelled() {
                    spawned.shutdown();
                    slot.kill_handle.clear();
                    drop(guard);
                    self.remove_slot_if_same(&plugin.id, &slot);
                    bail!("插件 {} 当前已禁用", plugin.manifest.name);
                }
                *guard = Some(spawned);
            }
            let timeout = Duration::from_millis(plugin.manifest.runtime.timeout_ms.clamp(1_000, 120_000));
            let res = guard
                .as_mut()
                .expect("daemon initialized")
                .call(
                    &plugin.manifest,
                    &data_dir,
                    method,
                    params,
                    timeout,
                    db,
                    pool,
                    tunnels,
                    redact_secrets,
                );
            match res {
                Ok(out) => {
                    if slot.kill_handle.is_cancelled() {
                        if let Some(old) = guard.take() {
                            old.shutdown();
                        }
                        slot.kill_handle.clear();
                        drop(guard);
                        self.remove_slot_if_same(&plugin.id, &slot);
                    }
                    out
                }
                Err(err) => {
                    let cancelled = slot.kill_handle.is_cancelled();
                    let should_drop = cancelled
                        || guard
                            .as_mut()
                            .map(|s| !s.is_alive())
                            .unwrap_or(true);
                    if should_drop {
                        if let Some(dead) = guard.take() {
                            dead.shutdown();
                        }
                        slot.kill_handle.clear();
                    }
                    drop(guard);
                    if cancelled {
                        self.remove_slot_if_same(&plugin.id, &slot);
                    }
                    return Err(err);
                }
            }
        } else {
            let logs_ref = Arc::clone(&self.logs);
            let pid_owned = plugin.id.clone();
            rpc::invoke_plugin(
                Path::new(&plugin.path),
                &plugin.manifest,
                &plugin.config,
                &data_dir,
                method,
                params,
                db,
                pool,
                tunnels,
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
            )?
        };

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
  platforms:
    windows-x64:
      command: python
      args: ["bin/main.py"]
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
        assert!(manifest.runtime.platforms.contains_key("windows-x64"));
        assert_eq!(manifest.config_schema.len(), 1);
        assert_eq!(manifest.config_schema[0].options.len(), 1);
        assert!(manifest.has_permission("ssh.exec"));
        assert!(!manifest.has_permission("network"));
    }

    #[test]
    fn plugin_host_install_secrets_isolation_and_rpc_roundtrip() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let root = std::env::temp_dir().join(format!("orbit-plugin-test-{}", uuid::Uuid::new_v4()));
        let temp_dir = root.join("plugins");
        let host = PluginHost::new(temp_dir.clone());

        let log_pack_src = root.join("src-log-pack");
        std::fs::create_dir_all(&log_pack_src).unwrap();
        std::fs::write(
            log_pack_src.join("manifest.yaml"),
            r##"apiVersion: orbit.plugin/v1
id: com.test.log-pack
name: Log Pack Test
version: 1.0.0
runtime:
  type: declarative
permissions: []
contributes:
  highlights:
    - id: h1
      pattern: "ERROR"
      colorHex: "#FF3B30"
    - id: h2
      pattern: "WARN"
      colorHex: "#FF9500"
    - id: h3
      pattern: "FATAL"
      colorHex: "#FF2D55"
  snippets:
    - name: s1
      command: "echo 1"
      description: "d1"
      tags: ["log"]
    - name: s2
      command: "echo 2"
      description: "d2"
      tags: ["log"]
    - name: s3
      command: "echo 3"
      description: "d3"
      tags: ["log"]
"##,
        )
        .unwrap();
        let cat = host
            .install_from_local(&db, log_pack_src.to_str().unwrap())
            .unwrap();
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
        assert_eq!(db.get_plugin_secret("com.test.log-pack", "apiToken").unwrap(), None);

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

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn local_install_executes_panel_action_and_preserves_state_on_reinstall() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let root = std::env::temp_dir().join(format!("orbit-local-plugin-{}", uuid::Uuid::new_v4()));
        let plugins_dir = root.join("plugins");
        let src_dir = root.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1
id: com.test.panel
name: Panel Test
version: 1.0.0
runtime:
  type: process
  command: python3
  args: ["main.py"]
permissions:
  - panel.render
contributes:
  panels:
    - id: main-panel
      title: Panel Test
      icon: puzzlepiece.extension
      location: right_dock
      scope: ssh_session
"#,
        )
        .unwrap();
        std::fs::write(
            src_dir.join("main.py"),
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
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"title": "Panel OK", "blocks": []}})
    elif m == "panel.action":
        name = ((msg.get("params") or {}).get("payload") or {}).get("name", "")
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"insertCommand": f"echo {name}"}})
"#,
        )
        .unwrap();
        let host = PluginHost::new(plugins_dir);

        let cat = host.install_from_local(&db, src_dir.to_str().unwrap()).unwrap();
        let plugin = cat.installed.iter().find(|p| p.id == "com.test.panel").unwrap();
        assert!(plugin.enabled);
        assert!(plugin.pinned);

        let render = host
            .call_plugin(&db, &pool, true, "com.test.panel", "panel.render", json!({"panelId": "main-panel", "sessionContext": {}}))
            .unwrap();
        assert_eq!(render.result["title"], "Panel OK");

        let action = host
            .call_plugin(
                &db,
                &pool,
                true,
                "com.test.panel",
                "panel.action",
                json!({"panelId": "main-panel", "actionId": "run", "payload": {"name": "demo"}, "sessionContext": {}}),
            )
            .unwrap();
        assert_eq!(action.result["insertCommand"], "echo demo");

        host.set_state(&db, "com.test.panel", true, false, None).unwrap();
        let reinstalled = host.install_from_local(&db, src_dir.to_str().unwrap()).unwrap();
        let after = reinstalled.installed.iter().find(|p| p.id == "com.test.panel").unwrap();
        assert!(after.enabled);
        assert!(!after.pinned);

        let _ = std::fs::remove_dir_all(&root);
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
        host.uninstall(&db, "com.test.permok", None).unwrap();
        assert!(!expected_data_dir.exists());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn opp_v1_1_manifest_validates_workspace_webview_and_rejects_traversal() {
        let valid_yaml = r#"
apiVersion: orbit.plugin/v1.1
id: com.orbit.testing
name: Testing Workbench
version: 0.1.0
runtime:
  type: process
  lifecycle: daemon
  command: bin/orbit-testing-engine
  timeoutMs: 60000
permissions:
  - panel.render
  - ssh.tunnel
contributes:
  panels:
    - id: testing-workbench
      title: 测试工作台
      icon: flask
      location: workspace_tab
      renderer: webview
      entry: ui/index.html
      scope: any
"#;
        let val = parse_yaml_document(valid_yaml).expect("parse valid v1.1 yaml");
        let manifest: PluginManifest = serde_json::from_value(val).expect("deserialize v1.1 manifest");
        manifest.validate().expect("validate v1.1 manifest");
        assert_eq!(manifest.runtime.lifecycle, "daemon");
        assert_eq!(manifest.contributes.panels[0].location, "workspace_tab");
        assert_eq!(manifest.contributes.panels[0].renderer, "webview");
        assert_eq!(manifest.contributes.panels[0].entry.as_deref(), Some("ui/index.html"));

        let traversal_yaml = valid_yaml.replace("ui/index.html", "../outside.html");
        let bad_val = parse_yaml_document(&traversal_yaml).expect("parse traversal yaml");
        let bad_manifest: PluginManifest = serde_json::from_value(bad_val).expect("deserialize bad manifest");
        assert!(bad_manifest.validate().is_err());

        let bad_lifecycle_yaml = valid_yaml.replace("daemon", "forever");
        let bad_lc_val = parse_yaml_document(&bad_lifecycle_yaml).expect("parse bad lifecycle yaml");
        let bad_lc_manifest: PluginManifest = serde_json::from_value(bad_lc_val).expect("deserialize bad lc");
        assert!(bad_lc_manifest.validate().is_err());
    }

    #[test]
    fn manifest_validates_known_and_clipboard_permissions() {
        let base = r#"
apiVersion: orbit.plugin/v1.1
id: com.example.perms
name: Perms Test
version: 0.1.0
runtime:
  type: declarative
permissions:
"#;
        let make = |perms: &str| -> PluginManifest {
            let yaml = format!("{}{}", base, perms);
            let val = parse_yaml_document(&yaml).expect("parse yaml");
            serde_json::from_value(val).expect("deserialize")
        };

        let write_only = make("  - clipboard.write\n  - network:api.example.com\n");
        write_only.validate().expect("clipboard.write and scoped network should be valid");
        assert!(write_only.has_permission("clipboard.write"));
        assert!(!write_only.has_permission("clipboard.read"));
        assert!(write_only.has_permission("network"));

        let read_only = make("  - clipboard.read\n");
        read_only.validate().expect("clipboard.read should be valid");
        assert!(read_only.has_permission("clipboard.read"));
        assert!(!read_only.has_permission("clipboard.write"));

        for invalid in [
            "  - clipboard.all\n",
            "  - unknown.perm\n",
            "  - \"*\"\n",
            "  - \"\"\n",
            "  - \"network:\"\n",
        ] {
            let m = make(invalid);
            assert!(m.validate().is_err(), "expected invalid permissions: {}", invalid);
        }
    }

    #[test]
    fn daemon_plugin_persists_process_across_calls_and_stops_on_disable() {
        let db = Database::new(":memory:").unwrap();
        let pool = SessionPool::new();
        let root = std::env::temp_dir().join(format!("orbit-daemon-test-{}", uuid::Uuid::new_v4()));
        let plugins_dir = root.join("plugins");
        let src_dir = root.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1.1
id: com.test.daemon
name: Daemon Test
version: 1.0.0
runtime:
  type: process
  lifecycle: daemon
  command: python3
  args: ["main.py"]
permissions:
  - panel.render
"#,
        )
        .unwrap();
        std::fs::write(
            src_dir.join("main.py"),
            r#"import json, sys
count = 0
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
    elif m == "counter.inc":
        count += 1
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"count": count}})
"#,
        )
        .unwrap();

        let host = PluginHost::new(plugins_dir);
        host.install_from_local(&db, src_dir.to_str().unwrap()).unwrap();

        let r1 = host.call_plugin(&db, &pool, true, "com.test.daemon", "counter.inc", json!({})).unwrap();
        let r2 = host.call_plugin(&db, &pool, true, "com.test.daemon", "counter.inc", json!({})).unwrap();
        let r3 = host.call_plugin(&db, &pool, true, "com.test.daemon", "counter.inc", json!({})).unwrap();
        assert_eq!(r1.result["count"], 1);
        assert_eq!(r2.result["count"], 2);
        assert_eq!(r3.result["count"], 3);

        host.set_state(&db, "com.test.daemon", false, false, None).unwrap();
        host.set_state(&db, "com.test.daemon", true, false, None).unwrap();
        let r4 = host.call_plugin(&db, &pool, true, "com.test.daemon", "counter.inc", json!({})).unwrap();
        assert_eq!(r4.result["count"], 1);

        host.shutdown_all(None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn daemon_disable_kills_inflight_call_within_one_second_and_prevents_respawn() {
        use std::time::Instant;

        let db = Arc::new(Database::new(":memory:").unwrap());
        let pool = Arc::new(SessionPool::new());
        let root = std::env::temp_dir().join(format!("orbit-daemon-kill-{}", uuid::Uuid::new_v4()));
        let plugins_dir = root.join("plugins");
        let src_dir = root.join("src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            src_dir.join("manifest.yaml"),
            r#"apiVersion: orbit.plugin/v1.1
id: com.test.slow
name: Slow Daemon
version: 1.0.0
runtime:
  type: process
  lifecycle: daemon
  command: python3
  args: ["main.py"]
  timeoutMs: 15000
permissions:
  - panel.render
"#,
        )
        .unwrap();
        std::fs::write(
            src_dir.join("main.py"),
            r#"import json, os, sys, time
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
    elif m == "slow.sleep":
        marker = os.path.join(os.environ.get("ORBIT_PLUGIN_DATA_DIR", ""), "started")
        with open(marker, "w", encoding="utf-8") as fh:
            fh.write("1")
            fh.flush()
        time.sleep(5)
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"ok": True}})
"#,
        )
        .unwrap();

        let host = Arc::new(PluginHost::new(plugins_dir));
        host.install_from_local(&db, src_dir.to_str().unwrap()).unwrap();
        let marker = host.data_dir_for("com.test.slow").join("started");

        let (h1, d1, p1) = (Arc::clone(&host), Arc::clone(&db), Arc::clone(&pool));
        let t1 = std::thread::spawn(move || {
            h1.call_plugin(&d1, &p1, true, "com.test.slow", "slow.sleep", json!({}))
        });

        let wait_deadline = Instant::now() + Duration::from_secs(3);
        while !marker.exists() && Instant::now() < wait_deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(marker.exists(), "slow daemon did not start handling request");

        let (h2, d2, p2) = (Arc::clone(&host), Arc::clone(&db), Arc::clone(&pool));
        let t2 = std::thread::spawn(move || {
            h2.call_plugin(&d2, &p2, true, "com.test.slow", "slow.sleep", json!({}))
        });
        std::thread::sleep(Duration::from_millis(100));

        let t0 = Instant::now();
        host.set_state(&db, "com.test.slow", false, false, None).unwrap();
        let disable_elapsed = t0.elapsed();
        assert!(
            disable_elapsed < Duration::from_secs(1),
            "set_state(enabled=false) blocked for {:?}",
            disable_elapsed
        );

        let r1 = t1.join().unwrap();
        let r2 = t2.join().unwrap();
        let total_elapsed = t0.elapsed();
        assert!(r1.is_err(), "inflight call should fail after daemon kill");
        assert!(r2.is_err(), "queued call should fail after disable recheck");
        assert!(
            total_elapsed < Duration::from_secs(2),
            "threads took too long to finish after disable: {:?}",
            total_elapsed
        );
        assert!(
            host.daemons.lock().unwrap().is_empty(),
            "daemons map must not retain a session after disable"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn resolve_webview_asset_enforces_sandbox_and_state() {
        let root = std::env::temp_dir().join(format!("orbit-webview-test-{}", uuid::Uuid::new_v4()));
        let plugins_dir = root.join("plugins");
        let src_dir = root.join("src-webview");
        let ui_dir = src_dir.join("ui");
        std::fs::create_dir_all(&ui_dir).unwrap();
        std::fs::write(
            src_dir.join("manifest.yaml"),
            r#"
apiVersion: orbit.plugin/v1.1
id: com.test.webview
name: WebView Test
version: 1.0.0
runtime:
  type: declarative
permissions:
  - panel.render
contributes:
  panels:
    - id: bench
      title: Workbench
      icon: flask
      location: workspace_tab
      renderer: webview
      entry: ui/index.html
      scope: any
"#,
        )
        .unwrap();
        std::fs::write(ui_dir.join("index.html"), "<html><head></head><body>ok</body></html>").unwrap();
        std::fs::write(ui_dir.join("app.js"), "console.log('hi')").unwrap();
        let outside = root.join("secret.txt");
        std::fs::write(&outside, "secret").unwrap();

        let decl_dir = root.join("src-decl");
        std::fs::create_dir_all(&decl_dir).unwrap();
        std::fs::write(
            decl_dir.join("manifest.yaml"),
            r#"
apiVersion: orbit.plugin/v1
id: com.test.decl
name: Decl Test
version: 1.0.0
runtime:
  type: declarative
permissions: []
contributes:
  panels: []
"#,
        )
        .unwrap();

        let db = Database::new(":memory:").unwrap();
        let host = PluginHost::new(plugins_dir.clone());
        host.install_from_local(&db, src_dir.to_str().unwrap()).unwrap();
        host.install_from_local(&db, decl_dir.to_str().unwrap()).unwrap();

        // Default entry fallback
        match host.resolve_webview_asset(&db, "com.test.webview", "").unwrap() {
            PluginWebviewAssetResult::Found(asset) => {
                assert!(String::from_utf8_lossy(&asset.bytes).contains("ok"));
            }
            _ => panic!("expected default entry found"),
        }

        // Explicit asset
        match host.resolve_webview_asset(&db, "com.test.webview", "ui/app.js").unwrap() {
            PluginWebviewAssetResult::Found(asset) => {
                assert_eq!(String::from_utf8_lossy(&asset.bytes), "console.log('hi')");
            }
            _ => panic!("expected app.js found"),
        }

        // Path traversal rejected
        assert!(matches!(
            host.resolve_webview_asset(&db, "com.test.webview", "../secret.txt").unwrap(),
            PluginWebviewAssetResult::Forbidden(_)
        ));

        // Symlink escape rejected (unix)
        #[cfg(unix)]
        {
            let link_path = plugins_dir.join("com.test.webview").join("ui").join("escape.txt");
            std::os::unix::fs::symlink(&outside, &link_path).unwrap();
            assert!(matches!(
                host.resolve_webview_asset(&db, "com.test.webview", "ui/escape.txt").unwrap(),
                PluginWebviewAssetResult::Forbidden(_)
            ));
        }

        // Non-webview plugin rejected
        assert!(matches!(
            host.resolve_webview_asset(&db, "com.test.decl", "ui/index.html").unwrap(),
            PluginWebviewAssetResult::Forbidden(_)
        ));

        // Disabled plugin rejected
        host.set_state(&db, "com.test.webview", false, false, None).unwrap();
        assert!(matches!(
            host.resolve_webview_asset(&db, "com.test.webview", "").unwrap(),
            PluginWebviewAssetResult::Forbidden(_)
        ));

        let _ = std::fs::remove_dir_all(&root);
    }
}
