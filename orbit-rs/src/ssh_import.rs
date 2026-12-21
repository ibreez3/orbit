use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::models::Server;
use crate::server_organization::normalize_name;

const MAX_INCLUDE_DEPTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SshCandidateStatus {
    New,
    ConflictExisting,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConflictAction {
    #[default]
    Skip,
    ImportAsCopy,
    UpdateNonSecretFields,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SshImportCandidate {
    pub candidate_key: String,
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_type: String,
    pub key_file_path: Option<String>,
    pub proxy_jump_key: Option<String>,
    pub proxy_jump_display: Option<String>,
    #[serde(default)]
    pub relative_folder: Option<String>,
    pub status: SshCandidateStatus,
    pub existing_server_id: Option<String>,
    pub existing_server_name: Option<String>,
    pub default_selected: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SshImportPreview {
    pub source_path: String,
    pub candidates: Vec<SshImportCandidate>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshImportSelectionItem {
    pub candidate_key: String,
    pub selected: bool,
    #[serde(default)]
    pub conflict_action: ConflictAction,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshImportApplyRequest {
    pub source_path: Option<String>,
    pub selections: Vec<SshImportSelectionItem>,
    pub folder_id: Option<String>,
    pub create_folder_name: Option<String>,
    pub tag_name: Option<String>,
    #[serde(default)]
    pub tag_names: Vec<String>,
    #[serde(default)]
    pub preserve_folders: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SshImportApplyResult {
    pub imported_count: usize,
    pub updated_count: usize,
    pub skipped_count: usize,
    pub created_server_ids: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
struct HostBlock {
    patterns: Vec<String>,
    directives: Vec<(String, String)>,
}

#[derive(Debug, Default, Clone)]
struct ResolvedHost {
    host_name: Option<String>,
    user: Option<String>,
    port: Option<u16>,
    identity_files: Vec<String>,
    proxy_jump: Option<String>,
    proxy_command: Option<String>,
}

pub fn default_ssh_config_path() -> Result<PathBuf> {
    let home = home_dir().ok_or_else(|| anyhow!("无法确定用户主目录"))?;
    Ok(home.join(".ssh").join("config"))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn default_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "root".to_string())
}

fn expand_path_tokens(raw: &str, home: Option<&Path>) -> PathBuf {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    if let Some(home) = home {
        if trimmed == "~" {
            return home.to_path_buf();
        }
        if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\")) {
            return home.join(rest);
        }
        if let Some(rest) = trimmed.strip_prefix("%d/").or_else(|| trimmed.strip_prefix("%d\\")) {
            return home.join(rest);
        }
        if trimmed == "%d" {
            return home.to_path_buf();
        }
    }
    PathBuf::from(trimmed)
}

pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_idx: Option<usize> = None;
    let mut match_idx = 0usize;

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn block_matches_alias(patterns: &[String], alias: &str) -> bool {
    let mut positive = false;
    for pat in patterns {
        if let Some(neg) = pat.strip_prefix('!') {
            if wildcard_match(neg, alias) {
                return false;
            }
        } else if wildcard_match(pat, alias) {
            positive = true;
        }
    }
    positive
}

fn is_concrete_alias(pattern: &str) -> bool {
    !pattern.is_empty()
        && !pattern.starts_with('!')
        && !pattern.contains('*')
        && !pattern.contains('?')
}

fn strip_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn split_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_double = false;
    let mut in_single = false;
    for ch in input.chars() {
        match ch {
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            c if c.is_whitespace() && !in_double && !in_single => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn parse_directive(raw_line: &str) -> Option<(String, String)> {
    let line = strip_comment(raw_line).trim();
    if line.is_empty() {
        return None;
    }
    let mut split_at = None;
    for (idx, ch) in line.char_indices() {
        if ch.is_whitespace() || ch == '=' {
            split_at = Some(idx);
            break;
        }
    }
    let idx = split_at?;
    let key = line[..idx].trim().to_ascii_lowercase();
    let mut rest = line[idx..].trim_start();
    if let Some(stripped) = rest.strip_prefix('=') {
        rest = stripped.trim_start();
    }
    let val = rest.trim();
    if key.is_empty() || val.is_empty() {
        return None;
    }
    Some((key, val.to_string()))
}

fn expand_include_paths(pattern: &str, base_dir: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let expanded = expand_path_tokens(pattern, home);
    let full = if expanded.is_absolute() {
        expanded
    } else {
        base_dir.join(expanded)
    };
    let full_str = full.to_string_lossy();
    if !full_str.contains('*') && !full_str.contains('?') {
        return if full.is_file() { vec![full] } else { Vec::new() };
    }

    let Some(parent) = full.parent() else {
        return Vec::new();
    };
    let Some(file_pat) = full.file_name().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut matched: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|name| wildcard_match(file_pat, name))
                    .unwrap_or(false)
        })
        .collect();
    matched.sort();
    matched
}

fn parse_file_recursive(
    path: &Path,
    base_dir: &Path,
    home: Option<&Path>,
    depth: usize,
    active_stack: &mut HashSet<PathBuf>,
    blocks: &mut Vec<HostBlock>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    if depth > MAX_INCLUDE_DEPTH {
        warnings.push(format!("Include 超过最大递归深度 {MAX_INCLUDE_DEPTH}，已跳过: {}", path.display()));
        return Ok(());
    }
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !active_stack.insert(canonical.clone()) {
        warnings.push(format!("检测到 Include 循环引用，已跳过: {}", path.display()));
        return Ok(());
    }

    let content = fs::read_to_string(path)
        .map_err(|e| anyhow!("无法读取 SSH 配置文件 {}: {}", path.display(), e))?;

    let mut current_patterns: Option<Vec<String>> = Some(vec!["*".to_string()]);
    let mut current_directives: Vec<(String, String)> = Vec::new();
    let mut skipping_match = false;

    let flush_block = |patterns: &mut Option<Vec<String>>,
                       directives: &mut Vec<(String, String)>,
                       blocks: &mut Vec<HostBlock>| {
        if let Some(pats) = patterns.take() {
            if !directives.is_empty() || pats.iter().any(|p| is_concrete_alias(p)) {
                blocks.push(HostBlock {
                    patterns: pats,
                    directives: std::mem::take(directives),
                });
            }
        }
    };

    for raw_line in content.lines() {
        let Some((key, value)) = parse_directive(raw_line) else {
            continue;
        };

        match key.as_str() {
            "host" => {
                flush_block(&mut current_patterns, &mut current_directives, blocks);
                skipping_match = false;
                let pats = split_tokens(&value);
                if !pats.is_empty() {
                    current_patterns = Some(pats);
                }
            }
            "match" => {
                flush_block(&mut current_patterns, &mut current_directives, blocks);
                skipping_match = true;
                warnings.push(format!("跳过 Match 块（不支持动态 Match 条件）: Match {value}"));
            }
            "include" => {
                if skipping_match {
                    continue;
                }
                flush_block(&mut current_patterns, &mut current_directives, blocks);
                for pat in split_tokens(&value) {
                    let files = expand_include_paths(&pat, base_dir, home);
                    for file in files {
                        parse_file_recursive(
                            &file,
                            base_dir,
                            home,
                            depth + 1,
                            active_stack,
                            blocks,
                            warnings,
                        )?;
                    }
                }
                current_patterns = Some(vec!["*".to_string()]);
            }
            _ => {
                if skipping_match {
                    continue;
                }
                current_directives.push((key, value));
            }
        }
    }

    flush_block(&mut current_patterns, &mut current_directives, blocks);
    active_stack.remove(&canonical);
    Ok(())
}

fn evaluate_alias(alias: &str, blocks: &[HostBlock]) -> ResolvedHost {
    let mut resolved = ResolvedHost::default();
    for block in blocks {
        if !block_matches_alias(&block.patterns, alias) {
            continue;
        }
        for (key, value) in &block.directives {
            match key.as_str() {
                "hostname" => {
                    if resolved.host_name.is_none() {
                        let clean = value.trim_matches('"').trim_matches('\'');
                        resolved.host_name = Some(clean.replace("%h", alias));
                    }
                }
                "user" => {
                    if resolved.user.is_none() {
                        resolved.user = Some(value.trim_matches('"').trim_matches('\'').to_string());
                    }
                }
                "port" => {
                    if resolved.port.is_none() {
                        if let Ok(p) = value.trim().parse::<u16>() {
                            if p > 0 {
                                resolved.port = Some(p);
                            }
                        }
                    }
                }
                "identityfile" => {
                    let clean = value.trim_matches('"').trim_matches('\'').to_string();
                    if !clean.is_empty() {
                        resolved.identity_files.push(clean);
                    }
                }
                "proxyjump" => {
                    if resolved.proxy_jump.is_none() {
                        let clean = value.trim_matches('"').trim_matches('\'').to_string();
                        resolved.proxy_jump = Some(clean);
                    }
                }
                "proxycommand" => {
                    if resolved.proxy_command.is_none() {
                        let clean = value.trim_matches('"').trim_matches('\'').to_string();
                        if !clean.eq_ignore_ascii_case("none") {
                            resolved.proxy_command = Some(clean);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    resolved
}

#[derive(Debug, Clone)]
struct InlineHopSpec {
    user: Option<String>,
    host: String,
    port: u16,
}

fn parse_inline_hop(spec: &str) -> Option<InlineHopSpec> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (user, host_port) = if let Some((u, rest)) = trimmed.split_once('@') {
        (
            if u.trim().is_empty() { None } else { Some(u.trim().to_string()) },
            rest.trim(),
        )
    } else {
        (None, trimmed)
    };

    let (host, port) = if host_port.starts_with('[') {
        let close = host_port.find(']')?;
        let h = &host_port[1..close];
        let rest = &host_port[close + 1..];
        let p = if let Some(port_str) = rest.strip_prefix(':') {
            port_str.parse::<u16>().ok().filter(|&v| v > 0)?
        } else {
            22
        };
        (h.to_string(), p)
    } else if let Some((h, port_str)) = host_port.rsplit_once(':') {
        if let Ok(p) = port_str.parse::<u16>() {
            if p > 0 {
                (h.to_string(), p)
            } else {
                return None;
            }
        } else {
            (host_port.to_string(), 22)
        }
    } else {
        (host_port.to_string(), 22)
    };

    if host.is_empty() {
        return None;
    }
    Some(InlineHopSpec { user, host, port })
}

fn find_existing_server<'a>(
    servers: &'a [Server],
    alias: &str,
    host: &str,
    port: u16,
    username: &str,
) -> Option<&'a Server> {
    servers
        .iter()
        .find(|s| {
            s.host.eq_ignore_ascii_case(host)
                && s.port == port
                && s.username == username
        })
        .or_else(|| servers.iter().find(|s| s.name == alias))
}

fn resolve_key_file(identity_files: &[String], home: Option<&Path>) -> (String, Option<String>, Option<String>) {
    if identity_files.is_empty() {
        return ("password".to_string(), None, None);
    }
    for raw in identity_files {
        let expanded = expand_path_tokens(raw, home);
        let is_pub = expanded
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("pub"))
            .unwrap_or(false);
        if !is_pub && expanded.is_file() {
            return (
                "key".to_string(),
                Some(expanded.to_string_lossy().to_string()),
                None,
            );
        }
    }
    (
        "password".to_string(),
        None,
        Some(format!(
            "配置的 IdentityFile 不存在或不可用（{}），已默认设为密码认证",
            identity_files.join(", ")
        )),
    )
}

pub fn preview_ssh_config(db: &Database, config_path: Option<&Path>) -> Result<SshImportPreview> {
    let path = match config_path {
        Some(p) => p.to_path_buf(),
        None => default_ssh_config_path()?,
    };
    if !path.is_file() {
        bail!("找不到 SSH 配置文件: {}", path.display());
    }

    let home = home_dir();
    let base_dir = path
        .parent()
        .map(Path::to_path_buf)
        .or_else(|| home.as_ref().map(|h| h.join(".ssh")))
        .unwrap_or_else(|| PathBuf::from("."));

    let mut blocks = Vec::new();
    let mut warnings = Vec::new();
    let mut active_stack = HashSet::new();
    parse_file_recursive(
        &path,
        &base_dir,
        home.as_deref(),
        0,
        &mut active_stack,
        &mut blocks,
        &mut warnings,
    )?;

    let mut aliases = Vec::new();
    let mut seen_aliases = HashSet::new();
    for block in &blocks {
        for pat in &block.patterns {
            if is_concrete_alias(pat) && seen_aliases.insert(pat.clone()) {
                aliases.push(pat.clone());
            }
        }
    }

    let existing_servers = db.list_servers()?;
    let fallback_user = default_username();
    let mut candidates: Vec<SshImportCandidate> = Vec::new();
    let mut raw_proxy_jumps: HashMap<String, String> = HashMap::new();
    let mut key_by_alias: HashMap<String, String> = HashMap::new();

    for alias in aliases {
        let resolved = evaluate_alias(&alias, &blocks);
        let host = resolved.host_name.unwrap_or_else(|| alias.clone());
        let port = resolved.port.unwrap_or(22);
        let username = resolved.user.unwrap_or_else(|| fallback_user.clone());
        let candidate_key = format!("alias:{alias}");
        key_by_alias.insert(alias.clone(), candidate_key.clone());

        let mut item_warnings = Vec::new();
        let (auth_type, key_file_path, key_warning) =
            resolve_key_file(&resolved.identity_files, home.as_deref());
        if let Some(w) = key_warning {
            item_warnings.push(w);
        }

        let proxy_jump_clean = resolved
            .proxy_jump
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
            .map(str::to_string);

        if let Some(pj) = proxy_jump_clean.clone() {
            raw_proxy_jumps.insert(candidate_key.clone(), pj);
        }

        let unsupported_proxy_cmd = proxy_jump_clean.is_none() && resolved.proxy_command.is_some();
        if unsupported_proxy_cmd {
            item_warnings.push("unsupported_proxy_command: 配置了 ProxyCommand，暂不支持任意本地命令代理".to_string());
        }

        let existing = find_existing_server(&existing_servers, &alias, &host, port, &username);
        let (status, existing_server_id, existing_server_name, default_selected) = if unsupported_proxy_cmd {
            (SshCandidateStatus::Unsupported, None, None, false)
        } else if let Some(srv) = existing {
            (
                SshCandidateStatus::ConflictExisting,
                Some(srv.id.clone()),
                Some(srv.name.clone()),
                false,
            )
        } else {
            (SshCandidateStatus::New, None, None, true)
        };

        candidates.push(SshImportCandidate {
            candidate_key,
            alias,
            host,
            port,
            username,
            auth_type,
            key_file_path,
            proxy_jump_key: None,
            proxy_jump_display: proxy_jump_clean,
            relative_folder: None,
            status,
            existing_server_id,
            existing_server_name,
            default_selected,
            warnings: item_warnings,
        });
    }

    let mut synthesized: Vec<SshImportCandidate> = Vec::new();
    let mut synthesized_keys: HashSet<String> = HashSet::new();
    let mut jump_assignments: HashMap<String, String> = HashMap::new();

    for (target_key, raw_chain) in &raw_proxy_jumps {
        let hops: Vec<&str> = raw_chain
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if hops.is_empty() {
            continue;
        }

        let mut prev_hop_key: Option<String> = None;
        for hop in hops {
            let hop_key = if let Some(ck) = key_by_alias.get(hop) {
                ck.clone()
            } else if let Some(srv) = existing_servers.iter().find(|s| s.name == hop) {
                format!("existing:{}", srv.id)
            } else if let Some(spec) = parse_inline_hop(hop) {
                let hop_user = spec.user.unwrap_or_else(|| fallback_user.clone());
                if let Some(srv) = find_existing_server(
                    &existing_servers,
                    &spec.host,
                    &spec.host,
                    spec.port,
                    &hop_user,
                ) {
                    format!("existing:{}", srv.id)
                } else {
                    let key = format!("inline:{}@{}:{}", hop_user, spec.host, spec.port);
                    if synthesized_keys.insert(key.clone()) {
                        synthesized.push(SshImportCandidate {
                            candidate_key: key.clone(),
                            alias: format!("{} (跳板)", spec.host),
                            host: spec.host,
                            port: spec.port,
                            username: hop_user,
                            auth_type: "password".to_string(),
                            key_file_path: None,
                            proxy_jump_key: None,
                            proxy_jump_display: None,
                            relative_folder: None,
                            status: SshCandidateStatus::New,
                            existing_server_id: None,
                            existing_server_name: None,
                            default_selected: true,
                            warnings: vec!["由 ProxyJump 内联地址自动生成的跳板机".to_string()],
                        });
                    }
                    key
                }
            } else {
                continue;
            };

            if let Some(ref prev) = prev_hop_key {
                if !hop_key.starts_with("existing:") && !jump_assignments.contains_key(&hop_key) {
                    jump_assignments.insert(hop_key.clone(), prev.clone());
                }
            }
            prev_hop_key = Some(hop_key);
        }

        if let Some(last_hop) = prev_hop_key {
            jump_assignments.insert(target_key.clone(), last_hop);
        }
    }

    candidates.extend(synthesized);
    for cand in &mut candidates {
        if let Some(jk) = jump_assignments.get(&cand.candidate_key) {
            cand.proxy_jump_key = Some(jk.clone());
        }
    }

    Ok(SshImportPreview {
        source_path: path.to_string_lossy().to_string(),
        candidates,
        warnings,
    })
}

fn topological_order(
    keys: &HashSet<String>,
    candidates_by_key: &HashMap<String, SshImportCandidate>,
) -> Result<Vec<String>> {
    let mut in_degree: HashMap<String, usize> = keys.iter().map(|k| (k.clone(), 0)).collect();
    let mut dependents: HashMap<String, Vec<String>> = HashMap::new();

    for key in keys {
        if let Some(cand) = candidates_by_key.get(key) {
            if let Some(dep) = &cand.proxy_jump_key {
                if keys.contains(dep) {
                    if dep == key {
                        bail!("检测到 ProxyJump 自引用环路: {}", cand.alias);
                    }
                    *in_degree.entry(key.clone()).or_insert(0) += 1;
                    dependents.entry(dep.clone()).or_default().push(key.clone());
                }
            }
        }
    }

    let mut queue: VecDeque<String> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(k, _)| k.clone())
        .collect();
    let mut sorted = Vec::with_capacity(keys.len());

    while let Some(curr) = queue.pop_front() {
        sorted.push(curr.clone());
        if let Some(children) = dependents.get(&curr) {
            for child in children {
                if let Some(deg) = in_degree.get_mut(child) {
                    *deg -= 1;
                    if *deg == 0 {
                        queue.push_back(child.clone());
                    }
                }
            }
        }
    }

    if sorted.len() != keys.len() {
        bail!("检测到 ProxyJump 循环引用，无法建立跳板机拓扑链");
    }
    Ok(sorted)
}

pub fn apply_ssh_import(
    db: &Database,
    req: &SshImportApplyRequest,
) -> Result<SshImportApplyResult> {
    let path_buf = req.source_path.as_deref().map(PathBuf::from);
    let preview = preview_ssh_config(db, path_buf.as_deref())?;
    apply_preview_candidates(db, preview, req, "SSH Import")
}

pub fn apply_xshell_import(
    db: &Database,
    req: &SshImportApplyRequest,
) -> Result<SshImportApplyResult> {
    let path_buf = req.source_path.as_deref().map(PathBuf::from);
    let preview = preview_xshell_import(db, path_buf.as_deref())?;
    apply_preview_candidates(db, preview, req, "Xshell Import")
}

fn folder_depth_in_tx(tx: &rusqlite::Transaction<'_>, folder_id: &str) -> Result<usize> {
    let mut depth = 0usize;
    let mut curr = Some(folder_id.to_string());
    let mut seen = HashSet::new();
    while let Some(id) = curr {
        if !seen.insert(id.clone()) || depth >= 16 {
            break;
        }
        depth += 1;
        curr = tx
            .query_row(
                "SELECT parent_id FROM server_folders WHERE id = ?1",
                [&id],
                |row| row.get::<_, Option<String>>(0),
            )
            .ok()
            .flatten();
    }
    Ok(depth)
}

fn ensure_folder_in_tx(
    tx: &rusqlite::Transaction<'_>,
    parent_id: Option<&str>,
    name: &str,
    now: &str,
) -> Result<String> {
    let norm = normalize_name(name)?;
    let existing: Option<String> = match parent_id {
        Some(pid) => tx
            .query_row(
                "SELECT id FROM server_folders WHERE parent_id = ?1 AND normalized_name = ?2",
                rusqlite::params![pid, &norm],
                |row| row.get(0),
            )
            .ok(),
        None => tx
            .query_row(
                "SELECT id FROM server_folders WHERE parent_id IS NULL AND normalized_name = ?1",
                [&norm],
                |row| row.get(0),
            )
            .ok(),
    };
    if let Some(id) = existing {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute(
        "INSERT INTO server_folders (id, name, normalized_name, parent_id, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
        rusqlite::params![id, name.trim(), norm, parent_id, now, now],
    )?;
    Ok(id)
}

fn resolve_candidate_folder_id(
    tx: &rusqlite::Transaction<'_>,
    base_folder_id: Option<&str>,
    base_depth: usize,
    relative_folder: Option<&str>,
    preserve_folders: bool,
    now: &str,
    cache: &mut HashMap<String, String>,
) -> Result<Option<String>> {
    if !preserve_folders {
        return Ok(base_folder_id.map(str::to_string));
    }
    let Some(rel) = relative_folder else {
        return Ok(base_folder_id.map(str::to_string));
    };
    let raw_segments: Vec<&str> = rel
        .split(['/', '\\'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if raw_segments.is_empty() {
        return Ok(base_folder_id.map(str::to_string));
    }
    let remaining_levels = 3usize.saturating_sub(base_depth);
    if remaining_levels == 0 {
        return Ok(base_folder_id.map(str::to_string));
    }
    let segments: Vec<String> = if raw_segments.len() <= remaining_levels {
        raw_segments.into_iter().map(str::to_string).collect()
    } else {
        let mut clamped: Vec<String> = raw_segments[..remaining_levels - 1]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        clamped.push(raw_segments[remaining_levels - 1..].join(" / "));
        clamped
    };
    let cache_key = format!("{}::{}", base_folder_id.unwrap_or(""), segments.join("/"));
    if let Some(cached) = cache.get(&cache_key) {
        return Ok(Some(cached.clone()));
    }
    let mut parent = base_folder_id.map(str::to_string);
    for seg in segments {
        let id = ensure_folder_in_tx(tx, parent.as_deref(), &seg, now)?;
        parent = Some(id);
    }
    if let Some(ref fid) = parent {
        cache.insert(cache_key, fid.clone());
    }
    Ok(parent)
}

fn apply_preview_candidates(
    db: &Database,
    preview: SshImportPreview,
    req: &SshImportApplyRequest,
    copy_suffix: &str,
) -> Result<SshImportApplyResult> {
    let candidates_by_key: HashMap<String, SshImportCandidate> = preview
        .candidates
        .into_iter()
        .map(|c| (c.candidate_key.clone(), c))
        .collect();

    let mut action_by_key: HashMap<String, ConflictAction> = HashMap::new();
    let mut selected_keys: HashSet<String> = HashSet::new();

    for sel in &req.selections {
        action_by_key.insert(sel.candidate_key.clone(), sel.conflict_action);
        if sel.selected {
            if let Some(cand) = candidates_by_key.get(&sel.candidate_key) {
                if cand.status == SshCandidateStatus::ConflictExisting
                    && sel.conflict_action == ConflictAction::Skip
                {
                    continue;
                }
                selected_keys.insert(sel.candidate_key.clone());
            }
        }
    }

    // Automatically pull in required upstream jump candidates that don't already exist in DB.
    let mut expand_queue: VecDeque<String> = selected_keys.iter().cloned().collect();
    while let Some(key) = expand_queue.pop_front() {
        if let Some(cand) = candidates_by_key.get(&key) {
            if let Some(dep) = &cand.proxy_jump_key {
                if let Some(dep_cand) = candidates_by_key.get(dep) {
                    if dep_cand.existing_server_id.is_none() && selected_keys.insert(dep.clone()) {
                        expand_queue.push_back(dep.clone());
                    }
                }
            }
        }
    }

    let ordered_keys = topological_order(&selected_keys, &candidates_by_key)?;

    let mut warnings = preview.warnings;
    let mut imported_count = 0usize;
    let mut updated_count = 0usize;
    let mut skipped_count = 0usize;
    let mut created_server_ids = Vec::new();
    let mut resolved_ids: HashMap<String, String> = HashMap::new();

    for (key, cand) in &candidates_by_key {
        if let Some(existing_id) = &cand.existing_server_id {
            resolved_ids.insert(key.clone(), existing_id.clone());
        }
    }

    let now = chrono::Utc::now().to_rfc3339();
    let mut conn = db.conn.lock().unwrap();
    let tx = conn.transaction()?;

    let target_folder_id: Option<String> = if let Some(ref fid) = req.folder_id {
        if fid.trim().is_empty() {
            None
        } else {
            Some(fid.clone())
        }
    } else if let Some(ref name) = req.create_folder_name {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            None
        } else {
            let norm = normalize_name(trimmed)?;
            let existing: Option<String> = tx
                .query_row(
                    "SELECT id FROM server_folders WHERE parent_id IS NULL AND normalized_name = ?1",
                    [&norm],
                    |row| row.get(0),
                )
                .ok();
            if let Some(id) = existing {
                Some(id)
            } else {
                let id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO server_folders (id, name, normalized_name, parent_id, sort_order, created_at, updated_at)
                     VALUES (?1, ?2, ?3, NULL, 0, ?4, ?5)",
                    rusqlite::params![id, trimmed, norm, now, now],
                )?;
                Some(id)
            }
        }
    } else {
        None
    };

    let mut seen_tag_norms = HashSet::new();
    let mut target_tag_ids: Vec<String> = Vec::new();
    let raw_tags = req
        .tag_name
        .iter()
        .map(String::as_str)
        .chain(req.tag_names.iter().map(String::as_str));
    for tag_name in raw_tags {
        let trimmed = tag_name.trim();
        if trimmed.is_empty() {
            continue;
        }
        let norm = normalize_name(trimmed)?;
        if !seen_tag_norms.insert(norm.clone()) {
            continue;
        }
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM server_tags WHERE normalized_name = ?1",
                [&norm],
                |row| row.get(0),
            )
            .ok();
        let tid = if let Some(id) = existing {
            id
        } else {
            let id = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO server_tags (id, name, normalized_name, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![id, trimmed, norm, now, now],
            )?;
            id
        };
        target_tag_ids.push(tid);
    }

    let preserve_folders = req.preserve_folders.unwrap_or(true);
    let base_depth = match target_folder_id.as_deref() {
        Some(fid) => folder_depth_in_tx(&tx, fid)?,
        None => 0,
    };
    let mut folder_cache: HashMap<String, String> = HashMap::new();

    for key in &ordered_keys {
        let Some(cand) = candidates_by_key.get(key) else {
            continue;
        };

        let cand_folder_id = resolve_candidate_folder_id(
            &tx,
            target_folder_id.as_deref(),
            base_depth,
            cand.relative_folder.as_deref(),
            preserve_folders,
            &now,
            &mut folder_cache,
        )?;

        let jump_server_id = cand
            .proxy_jump_key
            .as_deref()
            .and_then(|jk| {
                if let Some(existing) = jk.strip_prefix("existing:") {
                    Some(existing.to_string())
                } else {
                    resolved_ids.get(jk).cloned()
                }
            })
            .unwrap_or_default();

        let conflict_action = action_by_key.get(key).copied().unwrap_or(ConflictAction::Skip);

        if cand.status == SshCandidateStatus::ConflictExisting {
            match conflict_action {
                ConflictAction::Skip => {
                    skipped_count += 1;
                    continue;
                }
                ConflictAction::UpdateNonSecretFields => {
                    if let Some(existing_id) = &cand.existing_server_id {
                        tx.execute(
                            "UPDATE servers SET name=?1, host=?2, port=?3, username=?4, jump_server_id=CASE WHEN ?5 <> '' THEN ?5 ELSE jump_server_id END, folder_id=COALESCE(?6, folder_id), updated_at=?7 WHERE id=?8",
                            rusqlite::params![
                                cand.alias,
                                cand.host,
                                cand.port,
                                cand.username,
                                jump_server_id,
                                cand_folder_id.as_deref(),
                                now,
                                existing_id,
                            ],
                        )?;
                        for tid in &target_tag_ids {
                            tx.execute(
                                "INSERT OR IGNORE INTO server_tag_links (server_id, tag_id) VALUES (?1, ?2)",
                                rusqlite::params![existing_id, tid],
                            )?;
                        }
                        resolved_ids.insert(key.clone(), existing_id.clone());
                        updated_count += 1;
                        continue;
                    }
                }
                ConflictAction::ImportAsCopy => {}
            }
        }

        let new_id = uuid::Uuid::new_v4().to_string();
        let name = if cand.status == SshCandidateStatus::ConflictExisting
            && conflict_action == ConflictAction::ImportAsCopy
        {
            format!("{} ({copy_suffix})", cand.alias)
        } else {
            cand.alias.clone()
        };
        let key_source = if cand.auth_type == "key" { "file" } else { "content" };
        let key_file_path = cand.key_file_path.as_deref().unwrap_or("");
        let enc_empty = db.cipher.encrypt("")?;

        tx.execute(
            "INSERT INTO servers (id, name, host, port, group_name, auth_type, username, password, private_key, key_source, key_file_path, key_passphrase, credential_group_id, jump_server_id, folder_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, '', ?5, ?6, ?7, ?8, ?9, ?10, ?11, '', ?12, ?13, ?14, ?15)",
            rusqlite::params![
                new_id,
                name,
                cand.host,
                cand.port,
                cand.auth_type,
                cand.username,
                enc_empty,
                enc_empty,
                key_source,
                key_file_path,
                enc_empty,
                jump_server_id,
                cand_folder_id.as_deref(),
                now,
                now,
            ],
        )?;
        for tid in &target_tag_ids {
            tx.execute(
                "INSERT OR IGNORE INTO server_tag_links (server_id, tag_id) VALUES (?1, ?2)",
                rusqlite::params![new_id, tid],
            )?;
        }
        resolved_ids.insert(key.clone(), new_id.clone());
        created_server_ids.push(new_id);
        imported_count += 1;
    }

    for sel in &req.selections {
        if !sel.selected {
            skipped_count += 1;
        }
    }

    tx.commit()?;
    warnings.retain(|w| !w.is_empty());

    Ok(SshImportApplyResult {
        imported_count,
        updated_count,
        skipped_count,
        created_server_ids,
        warnings,
    })
}

pub fn default_xshell_sessions_path() -> Result<PathBuf> {
    let mut candidates = Vec::new();
    let versions = ["8", "7", "6", "5"];
    if let Some(home) = home_dir() {
        for ver in versions {
            candidates.push(home.join("Documents").join("NetSarang Computer").join(ver).join("Xshell").join("Sessions"));
        }
        for ver in versions {
            candidates.push(home.join("OneDrive").join("Documents").join("NetSarang Computer").join(ver).join("Xshell").join("Sessions"));
        }
        candidates.push(home.join("Documents").join("NetSarang").join("Xshell").join("Sessions"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        candidates.push(appdata.join("NetSarang").join("Xshell").join("Sessions"));
    }
    for dir in candidates {
        if dir.is_dir() {
            return Ok(dir);
        }
    }
    bail!("未找到默认 Xshell Sessions 目录，请手动选择 Xshell 会话目录或 .xsh / .xts 文件")
}

fn decode_gb18030_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;
        const K_CF_STRING_ENCODING_GB_18030_2000: u32 = 0x0632;
        const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFStringCreateWithBytes(
                alloc: *const c_void,
                bytes: *const u8,
                num_bytes: isize,
                encoding: u32,
                is_external_representation: u8,
            ) -> *const c_void;
            fn CFStringGetLength(the_string: *const c_void) -> isize;
            fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
            fn CFStringGetCString(
                the_string: *const c_void,
                buffer: *mut u8,
                buffer_size: isize,
                encoding: u32,
            ) -> u8;
            fn CFRelease(cf: *const c_void);
        }
        unsafe {
            let cf_str = CFStringCreateWithBytes(
                std::ptr::null(),
                bytes.as_ptr(),
                bytes.len() as isize,
                K_CF_STRING_ENCODING_GB_18030_2000,
                0,
            );
            if cf_str.is_null() {
                return None;
            }
            let len = CFStringGetLength(cf_str);
            let max_bytes = CFStringGetMaximumSizeForEncoding(len, K_CF_STRING_ENCODING_UTF8) + 1;
            if max_bytes <= 1 {
                CFRelease(cf_str);
                return Some(String::new());
            }
            let mut buf = vec![0u8; max_bytes as usize];
            let ok = CFStringGetCString(cf_str, buf.as_mut_ptr(), max_bytes, K_CF_STRING_ENCODING_UTF8);
            CFRelease(cf_str);
            if ok != 0 {
                let nul_pos = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                return String::from_utf8(buf[..nul_pos].to_vec()).ok();
            }
        }
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        extern "system" {
            fn MultiByteToWideChar(
                code_page: u32,
                dw_flags: u32,
                lp_multi_byte_str: *const u8,
                cb_multi_byte: i32,
                lp_wide_char_str: *mut u16,
                cch_wide_char: i32,
            ) -> i32;
        }
        const CP_GB18030: u32 = 54936;
        unsafe {
            let wide_len = MultiByteToWideChar(
                CP_GB18030,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                std::ptr::null_mut(),
                0,
            );
            if wide_len <= 0 {
                return None;
            }
            let mut wide = vec![0u16; wide_len as usize];
            let written = MultiByteToWideChar(
                CP_GB18030,
                0,
                bytes.as_ptr(),
                bytes.len() as i32,
                wide.as_mut_ptr(),
                wide_len,
            );
            if written > 0 {
                return Some(String::from_utf16_lossy(&wide[..written as usize]));
            }
        }
        return None;
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        let Ok(src) = std::ffi::CString::new("GB18030") else { return None; };
        let Ok(dst) = std::ffi::CString::new("UTF-8") else { return None; };
        unsafe {
            let cd = libc::iconv_open(dst.as_ptr(), src.as_ptr());
            if cd == (-1isize as libc::iconv_t) {
                return None;
            }
            let mut in_ptr = bytes.as_ptr() as *mut libc::c_char;
            let mut in_left = bytes.len();
            let mut out_buf = vec![0u8; bytes.len() * 4 + 16];
            let mut out_ptr = out_buf.as_mut_ptr() as *mut libc::c_char;
            let mut out_left = out_buf.len();
            let rc = libc::iconv(cd, &mut in_ptr, &mut in_left, &mut out_ptr, &mut out_left);
            libc::iconv_close(cd);
            if rc != usize::MAX {
                let written = out_buf.len() - out_left;
                return String::from_utf8(out_buf[..written].to_vec()).ok();
            }
        }
        None
    }
}

fn decode_text_with_gb18030_fallback(bytes: &[u8]) -> String {
    if bytes.iter().all(|&b| b < 0x80) {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        if !s.chars().any(|c| ('\u{0080}'..='\u{07FF}').contains(&c)) {
            return s.to_owned();
        }
    }
    decode_gb18030_bytes(bytes).unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

fn decode_zip_entry_name(raw: &[u8], flags: u16) -> String {
    let decoded = if (flags & 0x0800) != 0 {
        String::from_utf8_lossy(raw).into_owned()
    } else {
        decode_text_with_gb18030_fallback(raw)
    };
    decoded.replace('\\', "/")
}

fn decode_xshell_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if bytes.len() >= 4 && bytes.len() % 2 == 0 {
        let sample = bytes.len().min(32);
        let pairs = sample / 2;
        let zero_odd = (1..sample).step_by(2).filter(|&i| bytes[i] == 0).count();
        if pairs > 0 && zero_odd * 2 >= pairs {
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            return String::from_utf16_lossy(&units);
        }
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    decode_text_with_gb18030_fallback(bytes)
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_xts_zip_entries(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    const EOCD_SIG: u32 = 0x0605_4b50;
    const CD_SIG: u32 = 0x0201_4b50;
    const LFH_SIG: u32 = 0x0403_4b50;
    const MAX_XSH_ENTRIES: usize = 1024;
    const MAX_ENTRY_BYTES: u64 = 2 * 1024 * 1024;

    if bytes.len() < 22 {
        bail!("无效的 .xts / .zip 归档文件");
    }
    let min_eocd = bytes.len().saturating_sub(22 + 65535);
    let mut eocd_off = None;
    for pos in (min_eocd..=bytes.len() - 22).rev() {
        if read_u32_le(bytes, pos) == Some(EOCD_SIG) {
            eocd_off = Some(pos);
            break;
        }
    }
    let eocd = eocd_off.ok_or_else(|| anyhow!("未找到 ZIP 结束目录标记，请确认文件为有效的 Xshell .xts 导出包"))?;
    let total_entries = read_u16_le(bytes, eocd + 10).unwrap_or(0) as usize;
    let cd_offset = read_u32_le(bytes, eocd + 16).unwrap_or(0) as usize;
    if cd_offset >= bytes.len() {
        bail!("无效的 .xts 归档目录偏移");
    }

    let mut pos = cd_offset;
    let mut out = Vec::new();
    for _ in 0..total_entries {
        if out.len() >= MAX_XSH_ENTRIES {
            break;
        }
        if read_u32_le(bytes, pos) != Some(CD_SIG) || pos + 46 > bytes.len() {
            break;
        }
        let flags = read_u16_le(bytes, pos + 8).unwrap_or(0);
        let method = read_u16_le(bytes, pos + 10).unwrap_or(0);
        let compressed_size = read_u32_le(bytes, pos + 20).unwrap_or(0) as usize;
        let name_len = read_u16_le(bytes, pos + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(bytes, pos + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(bytes, pos + 32).unwrap_or(0) as usize;
        let lfh_offset = read_u32_le(bytes, pos + 42).unwrap_or(0) as usize;
        let name_start = pos + 46;
        let name_end = name_start + name_len;
        if name_end > bytes.len() {
            break;
        }
        let name = decode_zip_entry_name(&bytes[name_start..name_end], flags);
        pos = name_end + extra_len + comment_len;

        if name.ends_with('/') || !name.to_ascii_lowercase().ends_with(".xsh") {
            continue;
        }
        if read_u32_le(bytes, lfh_offset) != Some(LFH_SIG) || lfh_offset + 30 > bytes.len() {
            continue;
        }
        let lfh_name_len = read_u16_le(bytes, lfh_offset + 26).unwrap_or(0) as usize;
        let lfh_extra_len = read_u16_le(bytes, lfh_offset + 28).unwrap_or(0) as usize;
        let data_start = lfh_offset + 30 + lfh_name_len + lfh_extra_len;
        let data_end = data_start.saturating_add(compressed_size);
        if data_end > bytes.len() {
            continue;
        }
        let raw = &bytes[data_start..data_end];
        let decoded = match method {
            0 => raw.iter().copied().take(MAX_ENTRY_BYTES as usize).collect(),
            8 => {
                let mut dec = DeflateDecoder::new(raw).take(MAX_ENTRY_BYTES);
                let mut buf = Vec::new();
                if dec.read_to_end(&mut buf).is_err() {
                    continue;
                }
                buf
            }
            _ => continue,
        };
        out.push((name, decoded));
    }
    Ok(out)
}

fn resolve_xshell_key_file(user_key: &str, home: Option<&Path>) -> Option<String> {
    let trimmed = user_key.trim().trim_matches('"').trim_matches('\'');
    if trimmed.is_empty() {
        return None;
    }
    let direct = expand_path_tokens(trimmed, home);
    if direct.is_file() {
        return Some(direct.to_string_lossy().to_string());
    }
    if let Some(home) = home {
        let ssh_dir = home.join(".ssh");
        for candidate in [
            ssh_dir.join(trimmed),
            ssh_dir.join(format!("{trimmed}.pem")),
            ssh_dir.join(format!("{trimmed}.key")),
        ] {
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    None
}

fn parse_xsh_content(
    alias: &str,
    relative_folder: Option<String>,
    candidate_key: String,
    content: &str,
    existing_servers: &[Server],
    home: Option<&Path>,
    fallback_user: &str,
) -> SshImportCandidate {
    let mut section = String::new();
    let mut fields: HashMap<(String, String), String> = HashMap::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_lowercase();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            fields.insert(
                (section.clone(), k.trim().to_ascii_lowercase()),
                v.trim().to_string(),
            );
        }
    }

    let get = |sec: &str, key: &str| -> Option<String> {
        fields
            .get(&(sec.to_string(), key.to_string()))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };

    let protocol = get("connection", "protocol").unwrap_or_else(|| "SSH".to_string());
    let host = get("connection", "host").unwrap_or_default();
    let port = get("connection", "port")
        .and_then(|p| p.parse::<u16>().ok())
        .filter(|&p| p > 0)
        .unwrap_or(22);
    let username = get("connection:authentication", "username")
        .or_else(|| get("connection", "username"))
        .unwrap_or_else(|| fallback_user.to_string());
    let method = get("connection:authentication", "method").unwrap_or_default();
    let auth_method_list = get("connection:authentication", "authmethodlist");
    let user_key = get("connection:authentication", "userkey");
    let has_saved_password = get("connection:authentication", "password").is_some();

    let mut warnings = Vec::new();
    let proto_upper = protocol.to_ascii_uppercase();
    let unsupported_proto = proto_upper != "SSH" && proto_upper != "SFTP";
    if unsupported_proto {
        warnings.push(format!("暂不支持 Xshell 协议 {protocol}（仅支持 SSH / SFTP）"));
    } else if host.is_empty() {
        warnings.push("会话缺少 Host 主机地址".to_string());
    }

    let resolved_key = user_key
        .as_deref()
        .and_then(|key_ref| resolve_xshell_key_file(key_ref, home));

    let wants_key = if let Some(ref list) = auth_method_list {
        let enabled: Vec<&str> = list
            .split(',')
            .map(str::trim)
            .filter(|tok| tok.len() == 2 && tok.ends_with('1'))
            .collect();
        enabled.first().copied() == Some("11")
            || (enabled.contains(&"11") && resolved_key.is_some())
    } else {
        method.to_ascii_lowercase().contains("publickey") || (method.is_empty() && user_key.is_some())
    };

    let (auth_type, key_file_path) = if wants_key {
        if let Some(resolved) = resolved_key {
            ("key".to_string(), Some(resolved))
        } else if let Some(ref key_ref) = user_key {
            warnings.push(format!("Xshell 私钥引用「{key_ref}」未在本地找到文件，已设为密码认证，导入后请手动绑定私钥"));
            ("password".to_string(), None)
        } else {
            warnings.push("Xshell 配置为公钥认证但未指定密钥路径，导入后请手动绑定私钥".to_string());
            ("password".to_string(), None)
        }
    } else {
        ("password".to_string(), None)
    };

    if has_saved_password && auth_type == "password" {
        warnings.push("Xshell 保存的密码为本机加密格式，导入后需手动补全密码".to_string());
    }

    let is_unsupported = unsupported_proto || host.is_empty();
    let existing = if is_unsupported {
        None
    } else {
        find_existing_server(existing_servers, alias, &host, port, &username)
    };

    let (status, existing_server_id, existing_server_name, default_selected) = if is_unsupported {
        (SshCandidateStatus::Unsupported, None, None, false)
    } else if let Some(srv) = existing {
        (
            SshCandidateStatus::ConflictExisting,
            Some(srv.id.clone()),
            Some(srv.name.clone()),
            false,
        )
    } else {
        (SshCandidateStatus::New, None, None, true)
    };

    SshImportCandidate {
        candidate_key,
        alias: alias.to_string(),
        host,
        port,
        username,
        auth_type,
        key_file_path,
        proxy_jump_key: None,
        proxy_jump_display: None,
        relative_folder,
        status,
        existing_server_id,
        existing_server_name,
        default_selected,
        warnings,
    }
}

fn collect_xsh_files_recursive(
    root: &Path,
    dir: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, Option<String>)>,
) -> Result<()> {
    if depth > 6 {
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .collect();
    entries.sort();

    for path in entries {
        if path.is_dir() {
            collect_xsh_files_recursive(root, &path, depth + 1, out)?;
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("xsh"))
            .unwrap_or(false)
        {
            let rel_folder = path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .map(|p| {
                    p.components()
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join("/")
                })
                .filter(|s| !s.is_empty());
            out.push((path, rel_folder));
        }
    }
    Ok(())
}

pub fn preview_xshell_import(db: &Database, source_path: Option<&Path>) -> Result<SshImportPreview> {
    let path = match source_path {
        Some(p) => p.to_path_buf(),
        None => default_xshell_sessions_path()?,
    };
    if !path.exists() {
        bail!("找不到 Xshell 会话路径: {}", path.display());
    }

    let existing_servers = db.list_servers()?;
    let home = home_dir();
    let fallback_user = default_username();
    let mut candidates = Vec::new();
    let mut warnings = Vec::new();

    if path.is_dir() {
        let mut files = Vec::new();
        collect_xsh_files_recursive(&path, &path, 0, &mut files)?;
        for (idx, (file_path, rel_folder)) in files.into_iter().enumerate() {
            let bytes = match fs::read(&file_path) {
                Ok(b) => b,
                Err(e) => {
                    warnings.push(format!("读取 {} 失败: {e}", file_path.display()));
                    continue;
                }
            };
            let alias = file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Xshell Session")
                .to_string();
            let rel_key = file_path
                .strip_prefix(&path)
                .unwrap_or(&file_path)
                .to_string_lossy()
                .replace('\\', "/");
            let content = decode_xshell_bytes(&bytes);
            candidates.push(parse_xsh_content(
                &alias,
                rel_folder,
                format!("xsh:{idx}:{rel_key}"),
                &content,
                &existing_servers,
                home.as_deref(),
                &fallback_user,
            ));
        }
    } else {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let bytes = fs::read(&path)
            .map_err(|e| anyhow!("无法读取 Xshell 文件 {}: {e}", path.display()))?;
        if ext == "xts" || ext == "zip" {
            let entries = read_xts_zip_entries(&bytes)?;
            for (idx, (entry_name, entry_bytes)) in entries.into_iter().enumerate() {
                let normalized = entry_name.trim_start_matches('/');
                let stripped = strip_xts_root_prefix(normalized);
                let parts: Vec<&str> = stripped.split('/').filter(|s| !s.is_empty()).collect();
                let Some(file_name) = parts.last() else { continue };
                let alias = Path::new(file_name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Xshell Session")
                    .to_string();
                let rel_folder = if parts.len() > 1 {
                    Some(parts[..parts.len() - 1].join("/"))
                } else {
                    None
                };
                let content = decode_xshell_bytes(&entry_bytes);
                candidates.push(parse_xsh_content(
                    &alias,
                    rel_folder,
                    format!("xts:{idx}:{normalized}"),
                    &content,
                    &existing_servers,
                    home.as_deref(),
                    &fallback_user,
                ));
            }
        } else {
            let alias = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Xshell Session")
                .to_string();
            let content = decode_xshell_bytes(&bytes);
            candidates.push(parse_xsh_content(
                &alias,
                None,
                format!("xsh:single:{alias}"),
                &content,
                &existing_servers,
                home.as_deref(),
                &fallback_user,
            ));
        }
    }

    Ok(SshImportPreview {
        source_path: path.to_string_lossy().to_string(),
        candidates,
        warnings,
    })
}

fn strip_xts_root_prefix(path: &str) -> &str {
    let lower = path.to_ascii_lowercase();
    for prefix in ["xshell/sessions/", "xshell/", "sessions/"] {
        if lower.starts_with(prefix) {
            return &path[prefix.len()..];
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apply_import_attaches_multiple_deduplicated_tags() {
        let db = Database::new(":memory:").unwrap();
        let existing_tag = db.create_server_tag("xshell").unwrap();
        let dir = std::env::temp_dir().join(format!("orbit-xshell-tag-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let xsh = dir.join("web-1.xsh");
        fs::write(
            &xsh,
            "[CONNECTION]\nHost=10.0.1.10\nPort=22\nProtocol=SSH\n[CONNECTION:AUTHENTICATION]\nUserName=root\n",
        )
        .unwrap();
        let preview = preview_xshell_import(&db, Some(&xsh)).unwrap();
        assert_eq!(preview.candidates.len(), 1);
        let req = SshImportApplyRequest {
            source_path: Some(preview.source_path),
            selections: vec![SshImportSelectionItem {
                candidate_key: preview.candidates[0].candidate_key.clone(),
                selected: true,
                conflict_action: ConflictAction::Skip,
            }],
            folder_id: None,
            create_folder_name: None,
            tag_name: None,
            tag_names: vec!["测试主机".into(), "xshell".into(), " 测试主机 ".into()],
            preserve_folders: Some(false),
        };
        let result = apply_xshell_import(&db, &req).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(result.imported_count, 1);
        let org = db.server_organization().unwrap();
        assert_eq!(org.tags.len(), 2);
        let custom_tag = org.tags.iter().find(|t| t.name == "测试主机").unwrap();
        let attached = db.server_tag_ids(&result.created_server_ids[0]).unwrap();
        assert_eq!(attached.len(), 2);
        assert!(attached.contains(&existing_tag.id));
        assert!(attached.contains(&custom_tag.id));
    }
}
