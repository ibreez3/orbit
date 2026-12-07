use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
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

    let target_tag_id: Option<String> = if let Some(ref tag_name) = req.tag_name {
        let trimmed = tag_name.trim();
        if trimmed.is_empty() {
            None
        } else {
            let norm = normalize_name(trimmed)?;
            let existing: Option<String> = tx
                .query_row(
                    "SELECT id FROM server_tags WHERE normalized_name = ?1",
                    [&norm],
                    |row| row.get(0),
                )
                .ok();
            if let Some(id) = existing {
                Some(id)
            } else {
                let id = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO server_tags (id, name, normalized_name, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![id, trimmed, norm, now, now],
                )?;
                Some(id)
            }
        }
    } else {
        None
    };

    for key in &ordered_keys {
        let Some(cand) = candidates_by_key.get(key) else {
            continue;
        };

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
                                target_folder_id.as_deref(),
                                now,
                                existing_id,
                            ],
                        )?;
                        if let Some(ref tid) = target_tag_id {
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
            format!("{} (SSH Import)", cand.alias)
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
                target_folder_id.as_deref(),
                now,
                now,
            ],
        )?;
        if let Some(ref tid) = target_tag_id {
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
