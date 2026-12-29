use crate::db::Database;
use crate::plugins::manifest::{load_manifest_from_dir, PluginManifest};
use anyhow::{anyhow, bail, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

pub const DEFAULT_REGISTRY_NAME: &str = "Hostwren Official Plugins";
pub const DEFAULT_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/registry.json";
const HOST_STORAGE_KEY: &str = "__orbit_host__";
const MAX_ARCHIVE_BYTES: u64 = 50 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginRegistrySource {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRegistryDocument {
    #[serde(default)]
    registry_name: String,
    #[serde(default)]
    plugins: Vec<RawRegistryPlugin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRegistryPlugin {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    min_orbit_version: Option<String>,
    #[serde(default)]
    author: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    runtime_type: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    homepage: Option<String>,
    #[serde(default)]
    permissions: Vec<String>,
    download_url: String,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    official: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlinePluginItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub min_orbit_version: Option<String>,
    pub author: String,
    pub category: String,
    pub runtime_type: String,
    pub description: String,
    pub icon: String,
    pub homepage: Option<String>,
    pub permissions: Vec<String>,
    pub download_url: String,
    pub sha256: Option<String>,
    pub size: u64,
    pub official: bool,
    pub source_name: String,
    pub source_url: String,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRegistryResponse {
    pub sources: Vec<PluginRegistrySource>,
    pub plugins: Vec<OnlinePluginItem>,
    pub errors: Vec<String>,
    pub fetched_at: String,
}

pub fn list_registry_sources(db: &Database) -> Result<Vec<PluginRegistrySource>> {
    let mut sources = vec![PluginRegistrySource {
        name: DEFAULT_REGISTRY_NAME.to_string(),
        url: DEFAULT_REGISTRY_URL.to_string(),
        builtin: true,
    }];
    let storage = db.get_plugin_storage(HOST_STORAGE_KEY)?;
    if let Some(arr) = storage.get("registries").and_then(Value::as_array) {
        for item in arr {
            if let Ok(mut src) = serde_json::from_value::<PluginRegistrySource>(item.clone()) {
                src.builtin = false;
                if !src.url.trim().is_empty() && !sources.iter().any(|s| s.url == src.url) {
                    sources.push(src);
                }
            }
        }
    }
    Ok(sources)
}

pub fn add_registry_source(db: &Database, name: &str, url: &str) -> Result<Vec<PluginRegistrySource>> {
    let clean_url = url.trim().to_string();
    if !(clean_url.starts_with("https://")
        || clean_url.starts_with("http://")
        || clean_url.starts_with("file://"))
    {
        bail!("插件源地址必须以 https:// 或 http:// 开头");
    }
    let clean_name = if name.trim().is_empty() {
        "自定义插件源".to_string()
    } else {
        name.trim().to_string()
    };

    let bytes = download_bytes(&clean_url, 15, 5 * 1024 * 1024)?;
    let _doc: RawRegistryDocument =
        serde_json::from_slice(&bytes).map_err(|e| anyhow!("无法解析该插件源 registry.json: {}", e))?;

    let mut storage = db.get_plugin_storage(HOST_STORAGE_KEY)?;
    let mut custom: Vec<PluginRegistrySource> = storage
        .get("registries")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    if clean_url != DEFAULT_REGISTRY_URL && !custom.iter().any(|s| s.url == clean_url) {
        custom.push(PluginRegistrySource {
            name: clean_name,
            url: clean_url,
            builtin: false,
        });
    }

    if let Some(obj) = storage.as_object_mut() {
        obj.insert("registries".to_string(), serde_json::to_value(&custom)?);
    } else {
        storage = json!({ "registries": custom });
    }
    db.set_plugin_storage(HOST_STORAGE_KEY, &storage)?;
    list_registry_sources(db)
}

pub fn remove_registry_source(db: &Database, url: &str) -> Result<Vec<PluginRegistrySource>> {
    let clean_url = url.trim();
    if clean_url == DEFAULT_REGISTRY_URL {
        bail!("官方默认插件源不可删除");
    }
    let mut storage = db.get_plugin_storage(HOST_STORAGE_KEY)?;
    let mut custom: Vec<PluginRegistrySource> = storage
        .get("registries")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    custom.retain(|s| s.url != clean_url);
    if let Some(obj) = storage.as_object_mut() {
        obj.insert("registries".to_string(), serde_json::to_value(&custom)?);
    }
    db.set_plugin_storage(HOST_STORAGE_KEY, &storage)?;
    list_registry_sources(db)
}

pub fn fetch_registry(
    plugins_dir: &Path,
    db: &Database,
    installed_versions: &HashMap<String, String>,
) -> Result<PluginRegistryResponse> {
    let sources = list_registry_sources(db)?;
    let cache_path = plugins_dir.join(".registry-cache.json");
    let mut cached_by_url: HashMap<String, RawRegistryDocument> = std::fs::read(&cache_path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();

    let mut errors = Vec::new();
    let mut by_id: HashMap<String, OnlinePluginItem> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for source in &sources {
        let fetched = download_bytes(&source.url, 15, 5 * 1024 * 1024)
            .and_then(|bytes| {
                serde_json::from_slice::<RawRegistryDocument>(&bytes)
                    .map_err(|e| anyhow!("解析失败: {}", e))
            });

        let doc = match fetched {
            Ok(doc) => {
                cached_by_url.insert(source.url.clone(), doc.clone());
                Some(doc)
            }
            Err(err) => {
                if let Some(cached) = cached_by_url.get(&source.url).cloned() {
                    errors.push(format!("{} 拉取失败（已使用本地缓存）：{}", source.name, err));
                    Some(cached)
                } else {
                    errors.push(format!("{} 拉取失败：{}", source.name, err));
                    None
                }
            }
        };

        if let Some(doc) = doc {
            let src_label = if !doc.registry_name.trim().is_empty() {
                doc.registry_name.clone()
            } else {
                source.name.clone()
            };
            for raw in doc.plugins {
                let installed_ver = installed_versions.get(&raw.id).cloned();
                let update_available = installed_ver
                    .as_deref()
                    .map(|cur| is_newer_version(&raw.version, cur))
                    .unwrap_or(false);
                let item = OnlinePluginItem {
                    id: raw.id.clone(),
                    name: raw.name,
                    version: raw.version,
                    min_orbit_version: raw.min_orbit_version,
                    author: raw.author,
                    category: if raw.category.is_empty() {
                        "社区插件".to_string()
                    } else {
                        raw.category
                    },
                    runtime_type: if raw.runtime_type.is_empty() {
                        "declarative".to_string()
                    } else {
                        raw.runtime_type
                    },
                    description: raw.description,
                    icon: if raw.icon.is_empty() {
                        "puzzlepiece.extension".to_string()
                    } else {
                        raw.icon
                    },
                    homepage: raw.homepage,
                    permissions: raw.permissions,
                    download_url: raw.download_url,
                    sha256: raw.sha256,
                    size: raw.size,
                    official: raw.official,
                    source_name: src_label.clone(),
                    source_url: source.url.clone(),
                    installed: installed_ver.is_some(),
                    installed_version: installed_ver,
                    update_available,
                };
                if let Some(existing) = by_id.get(&item.id) {
                    if is_newer_version(&item.version, &existing.version) {
                        by_id.insert(item.id.clone(), item);
                    }
                } else {
                    order.push(item.id.clone());
                    by_id.insert(item.id.clone(), item);
                }
            }
        }
    }

    if !cached_by_url.is_empty() {
        let _ = std::fs::create_dir_all(plugins_dir);
        if let Ok(serialized) = serde_json::to_vec_pretty(&cached_by_url) {
            let _ = std::fs::write(&cache_path, serialized);
        }
    }

    let plugins = order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect();

    Ok(PluginRegistryResponse {
        sources,
        plugins,
        errors,
        fetched_at: Utc::now().to_rfc3339(),
    })
}

pub fn install_from_url(
    plugins_dir: &Path,
    raw_url: &str,
    expected_sha256: Option<&str>,
) -> Result<PluginManifest> {
    let candidates = normalize_download_urls(raw_url)?;
    let mut last_err = None;
    let mut downloaded: Option<Vec<u8>> = None;

    for url in candidates {
        match download_bytes(&url, 45, MAX_ARCHIVE_BYTES) {
            Ok(bytes) => {
                downloaded = Some(bytes);
                break;
            }
            Err(err) => last_err = Some(err),
        }
    }

    let bytes = downloaded.ok_or_else(|| {
        last_err.unwrap_or_else(|| anyhow!("下载插件包失败: {}", raw_url))
    })?;

    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(expected) {
            bail!("插件包 SHA-256 校验失败（期望 {}，实际 {}）", expected, actual);
        }
    }

    std::fs::create_dir_all(plugins_dir)?;
    let staging = plugins_dir.join(format!(".tmp-install-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging)?;
    let res = (|| {
        let archive_path = staging.join("package.archive");
        std::fs::write(&archive_path, &bytes)?;
        install_archive_file(plugins_dir, &staging, &archive_path)
    })();
    let _ = std::fs::remove_dir_all(&staging);
    res
}

pub fn install_from_local(plugins_dir: &Path, raw_path: &str) -> Result<PluginManifest> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        bail!("本地路径不能为空");
    }
    let path = PathBuf::from(trimmed);
    if !path.exists() {
        bail!("找不到指定路径：{}", trimmed);
    }

    std::fs::create_dir_all(plugins_dir)?;
    let staging = plugins_dir.join(format!(".tmp-install-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging)?;

    let res = if path.is_dir() {
        let copied = staging.join("copied");
        copy_dir_no_symlinks(&path, &copied)?;
        commit_staged_plugin(plugins_dir, &copied)
    } else {
        install_archive_file(plugins_dir, &staging, &path)
    };

    let _ = std::fs::remove_dir_all(&staging);
    res
}

fn install_archive_file(
    plugins_dir: &Path,
    staging: &Path,
    archive_path: &Path,
) -> Result<PluginManifest> {
    validate_archive_entries(archive_path)?;
    let extracted = staging.join("extracted");
    std::fs::create_dir_all(&extracted)?;

    let output = crate::background_command("tar")
        .arg("-xf")
        .arg(archive_path)
        .arg("-C")
        .arg(&extracted)
        .output()
        .map_err(|e| anyhow!("调用 tar 解压失败: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("解压插件包失败（支持 .tar.gz / .tgz / .zip）：{}", stderr.trim());
    }

    reject_symlinks_recursive(&extracted)?;
    let plugin_root = locate_plugin_root(&extracted)?;
    commit_staged_plugin(plugins_dir, &plugin_root)
}

fn commit_staged_plugin(plugins_dir: &Path, staged_root: &Path) -> Result<PluginManifest> {
    let manifest = load_manifest_from_dir(staged_root)?;
    validate_safe_plugin_id(&manifest.id)?;

    let target_dir = plugins_dir.join(&manifest.id);
    let backup_dir = plugins_dir.join(format!(".backup-{}-{}", manifest.id, uuid::Uuid::new_v4()));
    let had_old = target_dir.exists();
    if had_old {
        std::fs::rename(&target_dir, &backup_dir)?;
    }

    let copy_result = copy_dir_no_symlinks(staged_root, &target_dir);
    if let Err(err) = copy_result {
        let _ = std::fs::remove_dir_all(&target_dir);
        if had_old {
            let _ = std::fs::rename(&backup_dir, &target_dir);
        }
        return Err(err);
    }

    if had_old {
        let _ = std::fs::remove_dir_all(&backup_dir);
    }

    Ok(manifest)
}

fn locate_plugin_root(extracted: &Path) -> Result<PathBuf> {
    if extracted.join("manifest.yaml").is_file() || extracted.join("manifest.json").is_file() {
        return Ok(extracted.to_path_buf());
    }
    let mut dirs = Vec::new();
    for entry in std::fs::read_dir(extracted)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        if entry.path().is_dir() {
            dirs.push(entry.path());
        }
    }
    if dirs.len() == 1 {
        let candidate = &dirs[0];
        if candidate.join("manifest.yaml").is_file() || candidate.join("manifest.json").is_file() {
            return Ok(candidate.clone());
        }
    }
    bail!("压缩包中未找到有效的 manifest.yaml 或 manifest.json")
}

fn validate_archive_entries(archive_path: &Path) -> Result<()> {
    let output = crate::background_command("tar")
        .arg("-tf")
        .arg(archive_path)
        .output()
        .map_err(|e| anyhow!("无法检查插件压缩包内容: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("插件包格式无效或已损坏：{}", stderr.trim());
    }

    let list = String::from_utf8_lossy(&output.stdout);
    let mut count = 0usize;
    for raw_line in list.lines() {
        let entry = raw_line.trim();
        if entry.is_empty() {
            continue;
        }
        count += 1;
        if entry.starts_with('/') || entry.starts_with('\\') || entry.contains('\\') {
            bail!("安全校验失败：压缩包包含非法路径 {}", entry);
        }
        if entry.len() >= 2 && entry.as_bytes()[1] == b':' {
            bail!("安全校验失败：压缩包包含驱动器绝对路径 {}", entry);
        }
        for comp in Path::new(entry).components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    bail!("安全校验失败：压缩包存在路径穿越风险 {}", entry);
                }
                _ => {}
            }
        }
    }
    if count == 0 {
        bail!("插件压缩包为空");
    }
    Ok(())
}

fn reject_symlinks_recursive(dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            bail!("安全校验失败：插件包不允许包含符号链接 ({})", path.display());
        }
        if meta.is_dir() {
            reject_symlinks_recursive(&path)?;
        }
    }
    Ok(())
}

fn copy_dir_no_symlinks(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == ".git" || name_str == ".DS_Store" || name_str == "__MACOSX" {
            continue;
        }
        let src_path = entry.path();
        let meta = std::fs::symlink_metadata(&src_path)?;
        if meta.file_type().is_symlink() {
            bail!("安全校验失败：插件目录不允许包含符号链接 ({})", src_path.display());
        }
        let dst_path = dst.join(name);
        if meta.is_dir() {
            copy_dir_no_symlinks(&src_path, &dst_path)?;
        } else if meta.is_file() {
            std::fs::copy(&src_path, &dst_path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = meta.permissions();
                let _ = std::fs::set_permissions(&dst_path, std::fs::Permissions::from_mode(perms.mode()));
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_safe_plugin_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || id.starts_with('.')
        || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
    {
        bail!("非法的插件 ID：{}", id);
    }
    Ok(())
}

fn normalize_download_urls(raw_url: &str) -> Result<Vec<String>> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        bail!("插件下载链接不能为空");
    }
    if !(trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("file://"))
    {
        bail!("插件下载链接必须以 https:// 或 http:// 开头");
    }

    if let Some(rest) = trimmed.strip_prefix("https://github.com/") {
        let segs: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
        if segs.len() == 2 {
            let owner = segs[0];
            let repo = segs[1].trim_end_matches(".git");
            return Ok(vec![
                format!("https://github.com/{}/{}/archive/refs/heads/main.tar.gz", owner, repo),
                format!("https://github.com/{}/{}/archive/refs/heads/master.tar.gz", owner, repo),
            ]);
        }
    }

    Ok(vec![trimmed.to_string()])
}

fn download_bytes(url: &str, timeout_secs: u64, max_bytes: u64) -> Result<Vec<u8>> {
    if let Some(local) = url.strip_prefix("file://") {
        let path = PathBuf::from(local);
        let bytes = std::fs::read(&path)
            .map_err(|e| anyhow!("读取本地源 {} 失败: {}", path.display(), e))?;
        if bytes.len() as u64 > max_bytes {
            bail!("文件超过大小限制 ({} MB)", max_bytes / (1024 * 1024));
        }
        return Ok(bytes);
    }

    let output = crate::background_command("curl")
        .arg("-fsSL")
        .arg("--max-time")
        .arg(timeout_secs.to_string())
        .arg("--max-filesize")
        .arg(max_bytes.to_string())
        .arg("-A")
        .arg("Orbit-Plugin-Manager/1.0")
        .arg(url)
        .output()
        .map_err(|e| anyhow!("调用 curl 下载失败: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("网络请求失败 ({}): {}", url, stderr.trim());
    }
    if output.stdout.len() as u64 > max_bytes {
        bail!("下载内容超过大小限制");
    }
    Ok(output.stdout)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02x}", b);
    }
    hex
}

pub fn is_newer_version(remote: &str, local: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let r = parse(remote);
    let l = parse(local);
    let max_len = r.len().max(l.len());
    for i in 0..max_len {
        let rv = *r.get(i).unwrap_or(&0);
        let lv = *l.get(i).unwrap_or(&0);
        if rv != lv {
            return rv > lv;
        }
    }
    false
}

pub fn installed_version_map(installed: &[crate::plugins::manifest::InstalledPluginView]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut seen = HashSet::new();
    for item in installed {
        if item.load_error.is_none() && seen.insert(item.id.clone()) {
            map.insert(item.id.clone(), item.manifest.version.clone());
        }
    }
    map
}
