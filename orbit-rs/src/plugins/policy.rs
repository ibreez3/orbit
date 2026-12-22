use crate::db::{Database, PluginAgentPolicyRow};
use crate::plugins::manifest::{
    InstalledPluginView, PluginAIPolicySpec, PluginAIToolContribution, PluginManifest,
};
use crate::plugins::PluginHost;
use crate::redact::redact_text;
use crate::transport::SessionPool;
use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};

pub const DEFAULT_TARGET_ID: &str = "__default__";
pub const MAX_PLUGIN_MCP_OUTPUT_BYTES: usize = 256 * 1024;

pub const CLUSTER_SCOPED_KINDS: &[&str] = &[
    "node",
    "namespace",
    "persistentvolume",
    "clusterrole",
    "clusterrolebinding",
    "customresourcedefinition",
    "mutatingwebhookconfiguration",
    "validatingwebhookconfiguration",
    "storageclass",
    "ingressclass",
    "priorityclass",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PolicyViolation {
    pub code: String,
    pub message: String,
}

impl PolicyViolation {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestDocMeta {
    pub kind: String,
    pub namespace: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAgentTarget {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub server_id: Option<String>,
    #[serde(default)]
    pub known_scopes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectivePluginPolicy {
    pub plugin_id: String,
    pub target_id: String,
    pub enabled: bool,
    pub access_mode: String,
    pub allowed_scopes: Vec<String>,
    pub denied_scopes: Vec<String>,
    pub disabled_tools: Vec<String>,
    pub enabled_tools: Vec<String>,
    pub denied_read_resources: Vec<String>,
    pub denied_write_resources: Vec<String>,
    pub effective_enabled_tools: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginMcpToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginToolEvaluation {
    pub plugin_id: String,
    pub tool_id: String,
    pub mcp_name: String,
    pub mode: String,
    pub approval: String,
    pub grant_key: String,
    pub fingerprint: String,
    pub target_id: String,
    pub target_name: String,
    pub summary: String,
    pub resolved_args: Value,
    pub policy_context: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAgentToolSummary {
    pub id: String,
    pub mcp_name: String,
    pub title: String,
    pub description: String,
    pub mode: String,
    pub default_enabled: bool,
    pub is_list_targets: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAgentTargetOverview {
    pub target: PluginAgentTarget,
    pub policy: EffectivePluginPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAgentOverviewItem {
    pub plugin_id: String,
    pub plugin_name: String,
    pub enabled: bool,
    pub ai_policy: Option<PluginAIPolicySpec>,
    pub tools: Vec<PluginAgentToolSummary>,
    pub targets: Vec<PluginAgentTargetOverview>,
    pub target_error: Option<String>,
}

pub fn normalize_single_kind(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return String::new();
    }
    let head = if let Some((left, _)) = trimmed.split_once('.') {
        left
    } else {
        &trimmed
    };
    let canonical = match head {
        "sec" | "secret" | "secrets" => "secret",
        "po" | "pod" | "pods" => "pod",
        "deploy" | "deployment" | "deployments" => "deployment",
        "sts" | "statefulset" | "statefulsets" => "statefulset",
        "ds" | "daemonset" | "daemonsets" => "daemonset",
        "rs" | "replicaset" | "replicasets" => "replicaset",
        "rc" | "replicationcontroller" | "replicationcontrollers" => "replicationcontroller",
        "cm" | "configmap" | "configmaps" => "configmap",
        "svc" | "service" | "services" => "service",
        "ing" | "ingress" | "ingresses" => "ingress",
        "no" | "node" | "nodes" => "node",
        "ns" | "namespace" | "namespaces" => "namespace",
        "pv" | "persistentvolume" | "persistentvolumes" => "persistentvolume",
        "pvc" | "persistentvolumeclaim" | "persistentvolumeclaims" => "persistentvolumeclaim",
        "sa" | "serviceaccount" | "serviceaccounts" => "serviceaccount",
        "ev" | "event" | "events" => "event",
        "cj" | "cronjob" | "cronjobs" => "cronjob",
        "job" | "jobs" => "job",
        "cr" | "clusterrole" | "clusterroles" => "clusterrole",
        "crb" | "clusterrolebinding" | "clusterrolebindings" => "clusterrolebinding",
        "rb" | "rolebinding" | "rolebindings" => "rolebinding",
        "role" | "roles" => "role",
        "crd" | "crds" | "customresourcedefinition" | "customresourcedefinitions" => {
            "customresourcedefinition"
        }
        "mutatingwebhookconfiguration" | "mutatingwebhookconfigurations" => {
            "mutatingwebhookconfiguration"
        }
        "validatingwebhookconfiguration" | "validatingwebhookconfigurations" => {
            "validatingwebhookconfiguration"
        }
        "netpol" | "networkpolicy" | "networkpolicies" => "networkpolicy",
        "ep" | "endpoints" => "endpoints",
        "hpa" | "horizontalpodautoscaler" | "horizontalpodautoscalers" => {
            "horizontalpodautoscaler"
        }
        "sc" | "storageclass" | "storageclasses" => "storageclass",
        "ic" | "ingressclass" | "ingressclasses" => "ingressclass",
        "pc" | "priorityclass" | "priorityclasses" => "priorityclass",
        other => {
            if other.ends_with('s') && !other.ends_with("ss") && other.len() > 2 {
                &other[..other.len() - 1]
            } else {
                other
            }
        }
    };
    canonical.to_string()
}

pub fn normalize_resource_kinds(raw: &str) -> Vec<String> {
    let mut out = BTreeSet::new();
    for item in raw.split(',') {
        let part = item.trim();
        if part.is_empty() {
            continue;
        }
        if part.contains('/') {
            let segments: Vec<&str> = part.split('/').filter(|s| !s.trim().is_empty()).collect();
            for seg in segments {
                let seg_l = seg.trim().to_ascii_lowercase();
                if seg_l == "v1"
                    || seg_l == "v2"
                    || seg_l.starts_with("v1alpha")
                    || seg_l.starts_with("v1beta")
                    || seg_l.contains(".k8s.io")
                    || seg_l == "apps"
                    || seg_l == "batch"
                    || seg_l == "extensions"
                    || seg_l == "autoscaling"
                    || seg_l == "policy"
                {
                    continue;
                }
                let norm = normalize_single_kind(seg);
                if !norm.is_empty() {
                    out.insert(norm);
                }
            }
        } else {
            let norm = normalize_single_kind(part);
            if !norm.is_empty() {
                out.insert(norm);
            }
        }
    }
    out.into_iter().collect()
}

pub fn is_valid_namespace_name(raw: &str) -> bool {
    if raw.is_empty() || raw.len() > 63 {
        return false;
    }
    let bytes = raw.as_bytes();
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum(bytes[0]) || !is_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|b| is_alnum(*b) || *b == b'-')
}

pub fn scope_matches(pattern: &str, value: &str) -> bool {
    let p = pattern.trim().to_ascii_lowercase();
    let v = value.trim().to_ascii_lowercase();
    if p.is_empty() || v.is_empty() {
        return false;
    }
    if p == "*" {
        return true;
    }
    if let Some(prefix) = p.strip_suffix('*') {
        return v.starts_with(prefix);
    }
    p == v
}

pub fn is_scope_permitted(value: &str, allowed_scopes: &[String], denied_scopes: &[String]) -> bool {
    if !is_valid_namespace_name(value) {
        return false;
    }
    if denied_scopes.iter().any(|p| scope_matches(p, value)) {
        return false;
    }
    if allowed_scopes.is_empty() {
        return false;
    }
    allowed_scopes.iter().any(|p| scope_matches(p, value))
}

fn collect_json_manifest_docs(value: &Value, out: &mut Vec<ManifestDocMeta>) {
    match value {
        Value::Array(items) => {
            for item in items {
                collect_json_manifest_docs(item, out);
            }
        }
        Value::Object(map) => {
            let kind_raw = map.get("kind").and_then(Value::as_str).unwrap_or("").trim();
            let norm_kind = normalize_single_kind(kind_raw);
            let ns = map
                .get("metadata")
                .and_then(|m| m.get("namespace"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if norm_kind == "list" {
                if let Some(items) = map.get("items").and_then(Value::as_array) {
                    for item in items {
                        collect_json_manifest_docs(item, out);
                    }
                    return;
                }
            }
            if !norm_kind.is_empty() {
                out.push(ManifestDocMeta {
                    kind: norm_kind,
                    namespace: ns,
                });
            }
        }
        _ => {}
    }
}

fn unquote_yaml_val(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(pos) = s.find(" #") {
        s = s[..pos].trim();
    }
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s = &s[1..s.len() - 1];
    }
    s.trim().to_string()
}

pub fn inspect_manifest_documents(raw: &str) -> Result<Vec<ManifestDocMeta>, PolicyViolation> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(PolicyViolation::new("invalid_request", "YAML/JSON 清单不能为空"));
    }
    if trimmed.len() > 256 * 1024 {
        return Err(PolicyViolation::new("invalid_request", "清单大小超过 256 KiB 上限"));
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let parsed: Value = serde_json::from_str(trimmed)
            .map_err(|e| PolicyViolation::new("invalid_request", format!("JSON 清单解析失败: {}", e)))?;
        let mut docs = Vec::new();
        collect_json_manifest_docs(&parsed, &mut docs);
        if docs.is_empty() {
            return Err(PolicyViolation::new("invalid_request", "JSON 清单缺少有效的 kind 字段"));
        }
        return Ok(docs);
    }

    let mut docs = Vec::new();
    let mut cur_kind: Option<String> = None;
    let mut cur_ns: Option<String> = None;
    let mut extra_kinds: Vec<String> = Vec::new();
    let mut in_metadata = false;
    let mut metadata_indent = 0usize;

    let flush_doc = |docs: &mut Vec<ManifestDocMeta>,
                     cur_kind: &mut Option<String>,
                     cur_ns: &mut Option<String>,
                     extra_kinds: &mut Vec<String>| {
        if let Some(k) = cur_kind.take() {
            let ns = cur_ns.take();
            if k != "list" {
                docs.push(ManifestDocMeta {
                    kind: k,
                    namespace: ns.clone(),
                });
            }
            for ek in extra_kinds.drain(..) {
                if ek != "list" {
                    docs.push(ManifestDocMeta {
                        kind: ek,
                        namespace: ns.clone(),
                    });
                }
            }
        } else {
            cur_ns.take();
            extra_kinds.clear();
        }
    };

    for line in trimmed.replace("\r\n", "\n").lines() {
        let line_trimmed = line.trim();
        if line_trimmed.is_empty() || line_trimmed.starts_with('#') {
            continue;
        }
        if line_trimmed == "---" || line_trimmed == "..." {
            flush_doc(&mut docs, &mut cur_kind, &mut cur_ns, &mut extra_kinds);
            in_metadata = false;
            continue;
        }
        let indent = line.chars().take_while(|c| *c == ' ').count();
        if in_metadata && indent <= metadata_indent && !line_trimmed.starts_with('-') {
            in_metadata = false;
        }
        let body = if let Some(rest) = line_trimmed.strip_prefix("- ") {
            rest.trim()
        } else {
            line_trimmed
        };
        if let Some((k, v)) = body.split_once(':') {
            let key = k.trim();
            let val = unquote_yaml_val(v);
            if key == "kind" && !val.is_empty() {
                let norm = normalize_single_kind(&val);
                if cur_kind.is_none() && indent == 0 {
                    cur_kind = Some(norm);
                } else {
                    extra_kinds.push(norm);
                }
            } else if key == "metadata" && val.is_empty() && indent == 0 {
                in_metadata = true;
                metadata_indent = indent;
            } else if key == "namespace" && !val.is_empty() {
                if in_metadata {
                    cur_ns = Some(val);
                } else {
                    docs.push(ManifestDocMeta {
                        kind: cur_kind.clone().unwrap_or_else(|| "unknown".to_string()),
                        namespace: Some(val),
                    });
                }
            }
        }
    }
    flush_doc(&mut docs, &mut cur_kind, &mut cur_ns, &mut extra_kinds);

    if docs.is_empty() {
        return Err(PolicyViolation::new("invalid_request", "YAML 清单缺少有效的 kind 字段"));
    }
    Ok(docs)
}

pub fn default_policy_for_manifest(
    manifest: &PluginManifest,
    target_id: &str,
) -> EffectivePluginPolicy {
    let spec = manifest.contributes.ai_policy.as_ref();
    let allowed_scopes = spec
        .map(|s| s.default_allowed_scopes.clone())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec!["default".to_string()]);
    let denied_scopes = spec
        .map(|s| s.default_denied_scopes.clone())
        .unwrap_or_default();
    let denied_read_resources = spec
        .map(|s| s.default_denied_read_resources.clone())
        .unwrap_or_default();
    let denied_write_resources = spec
        .map(|s| s.default_denied_write_resources.clone())
        .unwrap_or_default();
    let effective_enabled_tools = manifest
        .contributes
        .ai_tools
        .iter()
        .filter(|t| t.is_default_enabled(spec))
        .map(|t| t.effective_mcp_name())
        .collect();
    EffectivePluginPolicy {
        plugin_id: manifest.id.clone(),
        target_id: target_id.to_string(),
        enabled: false,
        access_mode: "read_only".to_string(),
        allowed_scopes,
        denied_scopes,
        disabled_tools: Vec::new(),
        enabled_tools: Vec::new(),
        denied_read_resources,
        denied_write_resources,
        effective_enabled_tools,
        updated_at: String::new(),
    }
}

pub fn merge_policy_row(
    manifest: &PluginManifest,
    row: Option<&PluginAgentPolicyRow>,
    target_id: &str,
) -> EffectivePluginPolicy {
    let Some(saved) = row else {
        return default_policy_for_manifest(manifest, target_id);
    };
    let spec = manifest.contributes.ai_policy.as_ref();
    let disabled_set: HashSet<&str> = saved.disabled_tools.iter().map(String::as_str).collect();
    let enabled_set: HashSet<&str> = saved.enabled_tools.iter().map(String::as_str).collect();
    let effective_enabled_tools = manifest
        .contributes
        .ai_tools
        .iter()
        .filter(|tool| is_tool_enabled_for_row(tool, spec, &disabled_set, &enabled_set))
        .map(|tool| tool.effective_mcp_name())
        .collect();
    let access_mode = if saved.access_mode == "write_with_approval" {
        "write_with_approval".to_string()
    } else {
        "read_only".to_string()
    };
    EffectivePluginPolicy {
        plugin_id: manifest.id.clone(),
        target_id: target_id.to_string(),
        enabled: saved.enabled,
        access_mode,
        allowed_scopes: saved.allowed_scopes.clone(),
        denied_scopes: saved.denied_scopes.clone(),
        disabled_tools: saved.disabled_tools.clone(),
        enabled_tools: saved.enabled_tools.clone(),
        denied_read_resources: saved.denied_read_resources.clone(),
        denied_write_resources: saved.denied_write_resources.clone(),
        effective_enabled_tools,
        updated_at: saved.updated_at.clone(),
    }
}

fn is_tool_enabled_for_row(
    tool: &PluginAIToolContribution,
    spec: Option<&PluginAIPolicySpec>,
    disabled_set: &HashSet<&str>,
    enabled_set: &HashSet<&str>,
) -> bool {
    let mcp = tool.effective_mcp_name();
    if disabled_set.contains(mcp.as_str()) || disabled_set.contains(tool.id.as_str()) {
        return false;
    }
    if tool.is_default_enabled(spec) {
        return true;
    }
    enabled_set.contains(mcp.as_str()) || enabled_set.contains(tool.id.as_str())
}

fn is_tool_enabled(tool: &PluginAIToolContribution, manifest: &PluginManifest, policy: &EffectivePluginPolicy) -> bool {
    let disabled_set: HashSet<&str> = policy.disabled_tools.iter().map(String::as_str).collect();
    let enabled_set: HashSet<&str> = policy.enabled_tools.iter().map(String::as_str).collect();
    is_tool_enabled_for_row(tool, manifest.contributes.ai_policy.as_ref(), &disabled_set, &enabled_set)
}

fn default_input_schema() -> Value {
    json!({
        "type": "object",
        "properties": {},
        "additionalProperties": true
    })
}

pub fn collect_exposed_mcp_tools(
    plugins: &[InstalledPluginView],
    policies: &[PluginAgentPolicyRow],
) -> Vec<PluginMcpToolDefinition> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for plugin in plugins {
        if !plugin.enabled || plugin.load_error.is_some() {
            continue;
        }
        if !plugin.manifest.has_permission("ai.tool") || plugin.manifest.contributes.ai_tools.is_empty() {
            continue;
        }
        let requires_targets = plugin
            .manifest
            .contributes
            .ai_policy
            .as_ref()
            .map(|p| p.supports_targets)
            .unwrap_or(false);
        let enabled_policies: Vec<EffectivePluginPolicy> = policies
            .iter()
            .filter(|r| r.plugin_id == plugin.id && r.enabled)
            .map(|r| merge_policy_row(&plugin.manifest, Some(r), &r.target_id))
            .collect();
        if requires_targets && enabled_policies.is_empty() {
            continue;
        }
        for tool in &plugin.manifest.contributes.ai_tools {
            let mcp_name = tool.effective_mcp_name();
            if seen.contains(&mcp_name) {
                continue;
            }
            let exposed = if tool.policy_bindings.is_list_targets {
                !enabled_policies.is_empty() || !requires_targets
            } else if requires_targets {
                enabled_policies
                    .iter()
                    .any(|p| is_tool_enabled(tool, &plugin.manifest, p))
            } else if let Some(default_policy) = enabled_policies.first() {
                is_tool_enabled(tool, &plugin.manifest, default_policy)
            } else {
                tool.is_default_enabled(plugin.manifest.contributes.ai_policy.as_ref())
            };
            if exposed {
                seen.insert(mcp_name.clone());
                out.push(PluginMcpToolDefinition {
                    name: mcp_name,
                    description: tool.description.clone(),
                    input_schema: tool
                        .input_schema
                        .clone()
                        .unwrap_or_else(default_input_schema),
                });
            }
        }
    }
    out
}

fn validate_scope_access(
    policy: &EffectivePluginPolicy,
    scope: Option<&str>,
    all_scopes: bool,
    requires_scope: bool,
    cluster_scoped: bool,
    resource_kinds: &[String],
) -> Result<(), PolicyViolation> {
    let has_restricted_allowlist = !policy.allowed_scopes.is_empty()
        && !policy.allowed_scopes.iter().any(|s| s.trim() == "*");
    let effective_cluster_scoped = cluster_scoped
        || resource_kinds
            .iter()
            .any(|k| CLUSTER_SCOPED_KINDS.contains(&k.as_str()));

    if effective_cluster_scoped && has_restricted_allowlist {
        return Err(PolicyViolation::new(
            "namespace_out_of_scope",
            "当前集群仅开放了特定 Namespace，禁止访问集群级资源",
        ));
    }

    if let Some(raw_ns) = scope.map(str::trim).filter(|s| !s.is_empty()) {
        if !is_valid_namespace_name(raw_ns) {
            return Err(PolicyViolation::new(
                "invalid_request",
                format!("无效的 Namespace 名称: {}", raw_ns),
            ));
        }
        if policy.denied_scopes.iter().any(|p| scope_matches(p, raw_ns)) {
            return Err(PolicyViolation::new(
                "namespace_out_of_scope",
                format!("Namespace '{}' 位于当前集群策略的禁止列表中", raw_ns),
            ));
        }
        if !policy.allowed_scopes.iter().any(|p| scope_matches(p, raw_ns)) {
            return Err(PolicyViolation::new(
                "namespace_out_of_scope",
                format!(
                    "Namespace '{}' 不在允许范围 {:?} 内",
                    raw_ns, policy.allowed_scopes
                ),
            ));
        }
        return Ok(());
    }

    if all_scopes {
        if has_restricted_allowlist || !policy.denied_scopes.is_empty() {
            return Err(PolicyViolation::new(
                "namespace_out_of_scope",
                "当前集群策略限制了 Namespace 范围，禁止使用 allNamespaces / -A 查询全集群",
            ));
        }
        return Ok(());
    }

    if effective_cluster_scoped {
        if has_restricted_allowlist {
            return Err(PolicyViolation::new(
                "namespace_out_of_scope",
                "当前集群仅开放了特定 Namespace，禁止访问集群级资源",
            ));
        }
        return Ok(());
    }

    if requires_scope && has_restricted_allowlist {
        return Err(PolicyViolation::new(
            "namespace_out_of_scope",
            format!(
                "当前集群策略要求显式指定允许的 Namespace ({:?})",
                policy.allowed_scopes
            ),
        ));
    }

    if has_restricted_allowlist {
        return Err(PolicyViolation::new(
            "namespace_out_of_scope",
            "当前集群策略要求指定 Namespace",
        ));
    }

    Ok(())
}

fn check_resource_denylist(
    policy: &EffectivePluginPolicy,
    effective_mode: &str,
    kinds: &[String],
) -> Result<(), PolicyViolation> {
    let denied_read: HashSet<String> = policy
        .denied_read_resources
        .iter()
        .map(|s| normalize_single_kind(s))
        .collect();
    let denied_write: HashSet<String> = policy
        .denied_write_resources
        .iter()
        .map(|s| normalize_single_kind(s))
        .collect();
    for kind in kinds {
        if kind.is_empty() {
            continue;
        }
        if denied_read.contains(kind) {
            return Err(PolicyViolation::new(
                "resource_denied",
                format!("当前集群策略禁止访问资源类型 '{}'", kind),
            ));
        }
        if effective_mode != "read" && denied_write.contains(kind) {
            return Err(PolicyViolation::new(
                "resource_denied",
                format!("当前集群策略禁止修改资源类型 '{}'", kind),
            ));
        }
    }
    Ok(())
}

fn compute_fingerprint(plugin_id: &str, target_id: &str, mcp_name: &str, args: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(plugin_id.as_bytes());
    hasher.update(b":");
    hasher.update(target_id.as_bytes());
    hasher.update(b":");
    hasher.update(mcp_name.as_bytes());
    hasher.update(b":");
    hasher.update(serde_json::to_string(args).unwrap_or_default().as_bytes());
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{:02x}", b)).collect()
}

fn build_action_summary(
    mcp_name: &str,
    target_name: &str,
    scope: Option<&str>,
    kinds: &[String],
    args: &Value,
) -> String {
    let mut parts = vec![format!("{} @ {}", mcp_name, target_name)];
    if let Some(ns) = scope.filter(|s| !s.is_empty()) {
        parts.push(format!("ns={}", ns));
    }
    if !kinds.is_empty() {
        parts.push(format!("kind={}", kinds.join(",")));
    }
    if let Some(name) = args.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(format!("name={}", name));
    }
    if let Some(action) = args.get("action").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        parts.push(format!("action={}", action));
    }
    if let Some(replicas) = args.get("replicas").and_then(Value::as_i64) {
        parts.push(format!("replicas={}", replicas));
    }
    if let Some(cmd) = args.get("command").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let clipped: String = cmd.chars().take(120).collect();
        parts.push(format!("cmd={}", clipped));
    }
    parts.join(" · ")
}

pub fn evaluate_plugin_tool_call(
    plugin: &InstalledPluginView,
    tool: &PluginAIToolContribution,
    args: &Value,
    policy_row: Option<&PluginAgentPolicyRow>,
    targets: &[PluginAgentTarget],
) -> Result<PluginToolEvaluation, PolicyViolation> {
    if !plugin.enabled {
        return Err(PolicyViolation::new(
            "target_not_exposed",
            format!("插件 '{}' 当前已禁用", plugin.manifest.name),
        ));
    }
    if !plugin.manifest.has_permission("ai.tool") {
        return Err(PolicyViolation::new(
            "tool_disabled",
            format!("插件 '{}' 未声明 ai.tool 权限", plugin.manifest.name),
        ));
    }
    let mcp_name = tool.effective_mcp_name();
    let bindings = &tool.policy_bindings;
    let mut resolved_args = args.clone();
    if !resolved_args.is_object() {
        resolved_args = json!({});
    }

    if bindings.is_list_targets {
        return Ok(PluginToolEvaluation {
            plugin_id: plugin.id.clone(),
            tool_id: tool.id.clone(),
            mcp_name: mcp_name.clone(),
            mode: "read".to_string(),
            approval: "none".to_string(),
            grant_key: String::new(),
            fingerprint: String::new(),
            target_id: String::new(),
            target_name: plugin.manifest.name.clone(),
            summary: mcp_name,
            resolved_args,
            policy_context: json!({}),
        });
    }

    let target_id = if let Some(target_param) = bindings.target_param.as_deref() {
        let raw_target = resolved_args
            .get(target_param)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                PolicyViolation::new("invalid_request", format!("缺少参数: {}", target_param))
            })?;
        let matched = targets.iter().find(|t| t.id == raw_target);
        let resolved_target = if let Some(t) = matched {
            t
        } else {
            let by_name: Vec<&PluginAgentTarget> =
                targets.iter().filter(|t| t.name == raw_target).collect();
            if by_name.len() == 1 {
                by_name[0]
            } else if by_name.len() > 1 {
                return Err(PolicyViolation::new(
                    "invalid_request",
                    format!("目标名称 '{}' 不唯一，请使用 ID", raw_target),
                ));
            } else {
                return Err(PolicyViolation::new(
                    "target_not_exposed",
                    format!("未找到目标 '{}' 或尚未开放给 AI Agent", raw_target),
                ));
            }
        };
        if let Some(obj) = resolved_args.as_object_mut() {
            obj.insert(target_param.to_string(), json!(resolved_target.id));
        }
        resolved_target.id.clone()
    } else {
        DEFAULT_TARGET_ID.to_string()
    };

    let target_name = targets
        .iter()
        .find(|t| t.id == target_id)
        .map(|t| t.name.clone())
        .unwrap_or_else(|| target_id.clone());

    let policy = merge_policy_row(&plugin.manifest, policy_row, &target_id);
    if !policy.enabled {
        return Err(PolicyViolation::new(
            "target_not_exposed",
            format!("目标 '{}' 尚未开放给 AI Agent", target_name),
        ));
    }

    if !is_tool_enabled(tool, &plugin.manifest, &policy) {
        return Err(PolicyViolation::new(
            "tool_disabled",
            format!("能力 '{}' 在目标 '{}' 上已被禁用", mcp_name, target_name),
        ));
    }

    let effective_mode = if let Some(action_param) = bindings.action_param.as_deref() {
        let action_val = resolved_args
            .get(action_param)
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        if !action_val.is_empty()
            && bindings
                .read_actions
                .iter()
                .any(|a| a.trim().eq_ignore_ascii_case(&action_val))
        {
            "read".to_string()
        } else {
            tool.mode.clone()
        }
    } else {
        tool.mode.clone()
    };

    let approval = match effective_mode.as_str() {
        "read" => "none",
        "write" => {
            if policy.access_mode != "write_with_approval" {
                return Err(PolicyViolation::new(
                    "read_only_policy",
                    format!("目标 '{}' 当前为仅只读模式，已拒绝写操作 '{}'", target_name, mcp_name),
                ));
            }
            "sessionWrite"
        }
        "high_risk" => {
            if policy.access_mode != "write_with_approval" {
                return Err(PolicyViolation::new(
                    "read_only_policy",
                    format!(
                        "目标 '{}' 当前为仅只读模式，已拒绝高危操作 '{}'",
                        target_name, mcp_name
                    ),
                ));
            }
            "perCallHighRisk"
        }
        _ => {
            return Err(PolicyViolation::new(
                "invalid_request",
                format!("未知工具风险级别: {}", effective_mode),
            ));
        }
    };

    let arg_scope = bindings
        .scope_param
        .as_deref()
        .and_then(|p| resolved_args.get(p))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let all_scopes = bindings
        .all_scopes_param
        .as_deref()
        .and_then(|p| resolved_args.get(p))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut kinds = Vec::new();
    if let Some(fixed) = bindings.fixed_resource_kind.as_deref() {
        kinds.extend(normalize_resource_kinds(fixed));
    }
    if let Some(kind_param) = bindings.resource_kind_param.as_deref() {
        if let Some(raw_kind) = resolved_args.get(kind_param).and_then(Value::as_str) {
            let normalized = normalize_resource_kinds(raw_kind);
            if normalized.is_empty() {
                return Err(PolicyViolation::new(
                    "invalid_request",
                    format!("无效的资源类型参数: {}", raw_kind),
                ));
            }
            kinds.extend(normalized);
        }
    }

    if bindings.scope_param.is_some()
        || bindings.all_scopes_param.is_some()
        || bindings.requires_scope
        || bindings.cluster_scoped
    {
        validate_scope_access(
            &policy,
            arg_scope,
            all_scopes,
            bindings.requires_scope,
            bindings.cluster_scoped,
            &kinds,
        )?;
    }

    if !kinds.is_empty() {
        check_resource_denylist(&policy, &effective_mode, &kinds)?;
    }

    if let Some(manifest_param) = bindings.manifest_param.as_deref() {
        let raw_manifest = resolved_args
            .get(manifest_param)
            .and_then(Value::as_str)
            .ok_or_else(|| {
                PolicyViolation::new("invalid_request", format!("缺少参数: {}", manifest_param))
            })?;
        let docs = inspect_manifest_documents(raw_manifest)?;
        for doc in docs {
            if let (Some(a_ns), Some(d_ns)) = (arg_scope, doc.namespace.as_deref()) {
                if !a_ns.eq_ignore_ascii_case(d_ns) {
                    return Err(PolicyViolation::new(
                        "namespace_out_of_scope",
                        format!(
                            "清单内 metadata.namespace '{}' 与参数 namespace '{}' 不一致",
                            d_ns, a_ns
                        ),
                    ));
                }
            }
            let effective_ns = doc.namespace.as_deref().or(arg_scope);
            let doc_kinds = vec![doc.kind.clone()];
            validate_scope_access(&policy, effective_ns, false, true, false, &doc_kinds)?;
            check_resource_denylist(&policy, &effective_mode, &doc_kinds)?;
            if !kinds.contains(&doc.kind) {
                kinds.push(doc.kind);
            }
        }
    }

    let grant_key = format!("plugin:{}:{}", plugin.id, target_id);
    let fingerprint = compute_fingerprint(&plugin.id, &target_id, &mcp_name, &resolved_args);
    let summary = build_action_summary(&mcp_name, &target_name, arg_scope, &kinds, &resolved_args);
    let policy_context = json!({
        "targetId": target_id,
        "accessMode": policy.access_mode,
        "allowedScopes": policy.allowed_scopes,
        "deniedScopes": policy.denied_scopes,
        "deniedReadResources": policy.denied_read_resources,
        "deniedWriteResources": policy.denied_write_resources,
        "effectiveMode": effective_mode,
    });

    Ok(PluginToolEvaluation {
        plugin_id: plugin.id.clone(),
        tool_id: tool.id.clone(),
        mcp_name,
        mode: effective_mode,
        approval: approval.to_string(),
        grant_key,
        fingerprint,
        target_id,
        target_name,
        summary,
        resolved_args,
        policy_context,
    })
}

fn find_plugin_tool<'a>(
    plugins: &'a [InstalledPluginView],
    mcp_name: &str,
) -> Option<(&'a InstalledPluginView, &'a PluginAIToolContribution)> {
    for plugin in plugins {
        if !plugin.enabled || plugin.load_error.is_some() {
            continue;
        }
        if !plugin.manifest.has_permission("ai.tool") {
            continue;
        }
        for tool in &plugin.manifest.contributes.ai_tools {
            if tool.effective_mcp_name() == mcp_name {
                return Some((plugin, tool));
            }
        }
    }
    None
}

fn resolve_target_id_hint(
    plugin: &InstalledPluginView,
    tool: &PluginAIToolContribution,
    args: &Value,
    targets: &[PluginAgentTarget],
) -> Option<String> {
    let target_param = tool.policy_bindings.target_param.as_deref()?;
    let raw = args.get(target_param)?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    if targets.iter().any(|t| t.id == raw) {
        return Some(raw.to_string());
    }
    let matches: Vec<&PluginAgentTarget> = targets.iter().filter(|t| t.name == raw).collect();
    if matches.len() == 1 {
        return Some(matches[0].id.clone());
    }
    if !plugin.manifest.contributes.ai_policy.as_ref().map(|p| p.supports_targets).unwrap_or(false) {
        return Some(DEFAULT_TARGET_ID.to_string());
    }
    Some(raw.to_string())
}

fn list_plugin_targets(
    host: &PluginHost,
    db: &Database,
    pool: &SessionPool,
    redact_secrets: bool,
    plugin: &InstalledPluginView,
) -> Result<Vec<PluginAgentTarget>> {
    let supports_targets = plugin
        .manifest
        .contributes
        .ai_policy
        .as_ref()
        .map(|p| p.supports_targets)
        .unwrap_or(false);
    if !supports_targets {
        return Ok(vec![PluginAgentTarget {
            id: DEFAULT_TARGET_ID.to_string(),
            name: plugin.manifest.name.clone(),
            mode: Some("default".to_string()),
            subtitle: None,
            server_id: None,
            known_scopes: Vec::new(),
        }]);
    }
    let outcome = host.call_plugin(db, pool, redact_secrets, &plugin.id, "ai.listTargets", json!({}))?;
    let arr = outcome
        .result
        .get("targets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut targets = Vec::new();
    for item in arr {
        if let Ok(target) = serde_json::from_value::<PluginAgentTarget>(item) {
            targets.push(target);
        }
    }
    Ok(targets)
}

fn redact_value_if_needed(value: Value, redact_secrets: bool) -> (Value, usize) {
    let mut encoded = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string());
    let mut truncated = false;
    if encoded.len() > MAX_PLUGIN_MCP_OUTPUT_BYTES {
        let mut cut = MAX_PLUGIN_MCP_OUTPUT_BYTES;
        while cut > 0 && !encoded.is_char_boundary(cut) {
            cut -= 1;
        }
        encoded.truncate(cut);
        truncated = true;
    }
    let mut redaction_count = 0usize;
    if redact_secrets {
        let redacted = redact_text(&encoded);
        redaction_count = redacted.summary.count;
        encoded = redacted.text;
    }
    if truncated {
        return (
            json!({
                "truncated": true,
                "output": encoded,
                "redactionCount": redaction_count
            }),
            redaction_count,
        );
    }
    let parsed = serde_json::from_str::<Value>(&encoded).unwrap_or_else(|_| json!({ "output": encoded }));
    (parsed, redaction_count)
}

fn build_tool_summaries(manifest: &PluginManifest) -> Vec<PluginAgentToolSummary> {
    let spec = manifest.contributes.ai_policy.as_ref();
    manifest
        .contributes
        .ai_tools
        .iter()
        .map(|t| PluginAgentToolSummary {
            id: t.id.clone(),
            mcp_name: t.effective_mcp_name(),
            title: t.title.clone().unwrap_or_else(|| t.effective_mcp_name()),
            description: t.description.clone(),
            mode: t.mode.clone(),
            default_enabled: t.is_default_enabled(spec),
            is_list_targets: t.policy_bindings.is_list_targets,
        })
        .collect()
}

pub fn handle_agent_request(
    host: &PluginHost,
    db: &Database,
    pool: &SessionPool,
    redact_secrets: bool,
    action: &str,
    args: Value,
) -> Result<Value> {
    match action {
        "plugins.agent_overview" => {
            let catalog = host.list_catalog(db)?;
            let all_policies = db.list_plugin_agent_policies(None)?;
            let mut items = Vec::new();
            for plugin in catalog.installed {
                if plugin.load_error.is_some()
                    || plugin.manifest.contributes.ai_tools.is_empty()
                    || !plugin.manifest.has_permission("ai.tool")
                {
                    continue;
                }
                let mut target_error = None;
                let targets = if plugin.enabled {
                    match list_plugin_targets(host, db, pool, redact_secrets, &plugin) {
                        Ok(list) => list,
                        Err(err) => {
                            target_error = Some(err.to_string());
                            Vec::new()
                        }
                    }
                } else {
                    Vec::new()
                };
                let target_views = targets
                    .into_iter()
                    .map(|target| {
                        let row = all_policies
                            .iter()
                            .find(|p| p.plugin_id == plugin.id && p.target_id == target.id);
                        let policy = merge_policy_row(&plugin.manifest, row, &target.id);
                        PluginAgentTargetOverview { target, policy }
                    })
                    .collect();
                items.push(PluginAgentOverviewItem {
                    plugin_id: plugin.id.clone(),
                    plugin_name: plugin.manifest.name.clone(),
                    enabled: plugin.enabled,
                    ai_policy: plugin.manifest.contributes.ai_policy.clone(),
                    tools: build_tool_summaries(&plugin.manifest),
                    targets: target_views,
                    target_error,
                });
            }
            Ok(json!({ "plugins": items }))
        }
        "plugins.agent_save_policy" => {
            let plugin_id = args
                .get("pluginId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("缺少 pluginId"))?;
            let target_id = args
                .get("targetId")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow!("缺少 targetId"))?;
            let catalog = host.list_catalog(db)?;
            let plugin = catalog
                .installed
                .into_iter()
                .find(|p| p.id == plugin_id)
                .ok_or_else(|| anyhow!("未找到插件: {}", plugin_id))?;
            let enabled = args.get("enabled").and_then(Value::as_bool).unwrap_or(false);
            let access_mode = match args.get("accessMode").and_then(Value::as_str) {
                Some("write_with_approval") => "write_with_approval".to_string(),
                _ => "read_only".to_string(),
            };
            let parse_list = |key: &str, fallback: Vec<String>| -> Vec<String> {
                args.get(key)
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or(fallback)
            };
            let defaults = default_policy_for_manifest(&plugin.manifest, target_id);
            let allowed_scopes = parse_list("allowedScopes", defaults.allowed_scopes.clone());
            let denied_scopes = parse_list("deniedScopes", defaults.denied_scopes.clone());
            let denied_read_resources = parse_list(
                "deniedReadResources",
                defaults.denied_read_resources.clone(),
            )
            .into_iter()
            .map(|s| normalize_single_kind(&s))
            .filter(|s| !s.is_empty())
            .collect();
            let denied_write_resources = parse_list(
                "deniedWriteResources",
                defaults.denied_write_resources.clone(),
            )
            .into_iter()
            .map(|s| normalize_single_kind(&s))
            .filter(|s| !s.is_empty())
            .collect();

            let mut disabled_tools = Vec::new();
            let mut enabled_tools = Vec::new();
            if let Some(selected_arr) = args.get("enabledTools").and_then(Value::as_array) {
                let selected: HashSet<String> = selected_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.trim().to_string())
                    .collect();
                let spec = plugin.manifest.contributes.ai_policy.as_ref();
                for tool in &plugin.manifest.contributes.ai_tools {
                    let mcp = tool.effective_mcp_name();
                    let checked = selected.contains(&mcp) || selected.contains(&tool.id);
                    let default_on = tool.is_default_enabled(spec);
                    if checked && !default_on {
                        enabled_tools.push(mcp);
                    } else if !checked && default_on {
                        disabled_tools.push(mcp);
                    }
                }
            } else {
                disabled_tools = parse_list("disabledTools", Vec::new());
                enabled_tools = parse_list("enabledTools", Vec::new());
            }

            let saved = db.upsert_plugin_agent_policy(&PluginAgentPolicyRow {
                plugin_id: plugin_id.to_string(),
                target_id: target_id.to_string(),
                enabled,
                access_mode,
                allowed_scopes,
                denied_scopes,
                disabled_tools,
                enabled_tools,
                denied_read_resources,
                denied_write_resources,
                updated_at: String::new(),
            })?;
            Ok(serde_json::to_value(merge_policy_row(
                &plugin.manifest,
                Some(&saved),
                target_id,
            ))?)
        }
        "plugins.agent_is_target_exposed" => {
            let plugin_id = args.get("pluginId").and_then(Value::as_str).unwrap_or("");
            let target_id = args.get("targetId").and_then(Value::as_str).unwrap_or("");
            let catalog = host.list_catalog(db)?;
            let plugin_enabled = catalog
                .installed
                .iter()
                .any(|p| p.id == plugin_id && p.enabled && p.load_error.is_none());
            if !plugin_enabled {
                return Ok(json!({ "exposed": false, "allowWrite": false }));
            }
            let row = db.get_plugin_agent_policy(plugin_id, target_id)?;
            let (exposed, allow_write) = match row {
                Some(r) => (r.enabled, r.enabled && r.access_mode == "write_with_approval"),
                None => (false, false),
            };
            Ok(json!({ "exposed": exposed, "allowWrite": allow_write }))
        }
        "plugins.agent_mcp_tools" => {
            let catalog = host.list_catalog(db)?;
            let policies = db.list_plugin_agent_policies(None)?;
            let tools = collect_exposed_mcp_tools(&catalog.installed, &policies);
            Ok(json!({ "tools": tools }))
        }
        "plugins.agent_evaluate_call" => {
            let tool_name = args.get("tool").and_then(Value::as_str).unwrap_or("");
            let tool_args = args.get("args").cloned().unwrap_or_else(|| json!({}));
            let catalog = host.list_catalog(db)?;
            let Some((plugin, tool)) = find_plugin_tool(&catalog.installed, tool_name) else {
                return Ok(json!({ "matched": false }));
            };
            let targets = if tool.policy_bindings.is_list_targets {
                Vec::new()
            } else {
                list_plugin_targets(host, db, pool, redact_secrets, plugin)?
            };
            let target_id_hint = resolve_target_id_hint(plugin, tool, &tool_args, &targets);
            let policy_row = if let Some(tid) = target_id_hint.as_deref() {
                db.get_plugin_agent_policy(&plugin.id, tid)?
            } else {
                None
            };
            match evaluate_plugin_tool_call(plugin, tool, &tool_args, policy_row.as_ref(), &targets)
            {
                Ok(eval) => Ok(json!({
                    "matched": true,
                    "allowed": true,
                    "evaluation": eval
                })),
                Err(violation) => Ok(json!({
                    "matched": true,
                    "allowed": false,
                    "code": violation.code,
                    "message": violation.message
                })),
            }
        }
        "plugins.agent_execute_call" => {
            let tool_name = args.get("tool").and_then(Value::as_str).unwrap_or("");
            let tool_args = args.get("args").cloned().unwrap_or_else(|| json!({}));
            let catalog = host.list_catalog(db)?;
            let Some((plugin, tool)) = find_plugin_tool(&catalog.installed, tool_name) else {
                bail!("未找到已启用的插件工具: {}", tool_name);
            };
            let targets = list_plugin_targets(host, db, pool, redact_secrets, plugin)?;
            if tool.policy_bindings.is_list_targets {
                let rows = db.list_plugin_agent_policies(Some(&plugin.id))?;
                let mut exposed_targets = Vec::new();
                for target in targets {
                    let row = rows.iter().find(|r| r.target_id == target.id);
                    let policy = merge_policy_row(&plugin.manifest, row, &target.id);
                    if !policy.enabled {
                        continue;
                    }
                    exposed_targets.push(json!({
                        "id": target.id,
                        "name": target.name,
                        "mode": target.mode,
                        "subtitle": target.subtitle,
                        "accessMode": policy.access_mode,
                        "allowedNamespaces": policy.allowed_scopes,
                        "deniedNamespaces": policy.denied_scopes,
                        "deniedReadResources": policy.denied_read_resources,
                        "deniedWriteResources": policy.denied_write_resources,
                        "enabledTools": policy.effective_enabled_tools
                    }));
                }
                let payload = json!({ "clusters": exposed_targets, "targets": exposed_targets });
                let (safe_payload, redaction_count) =
                    redact_value_if_needed(payload, redact_secrets);
                return Ok(json!({
                    "result": safe_payload,
                    "redactionCount": redaction_count,
                    "targetId": "",
                    "targetName": plugin.manifest.name,
                    "mode": "read",
                    "summary": tool_name
                }));
            }

            let target_id_hint = resolve_target_id_hint(plugin, tool, &tool_args, &targets);
            let policy_row = if let Some(tid) = target_id_hint.as_deref() {
                db.get_plugin_agent_policy(&plugin.id, tid)?
            } else {
                None
            };
            let eval = evaluate_plugin_tool_call(
                plugin,
                tool,
                &tool_args,
                policy_row.as_ref(),
                &targets,
            )
            .map_err(|v| anyhow!("{}: {}", v.code, v.message))?;

            let outcome = host.call_plugin(
                db,
                pool,
                redact_secrets,
                &plugin.id,
                "ai.invokeTool",
                json!({
                    "toolId": tool.id,
                    "mcpName": eval.mcp_name,
                    "arguments": eval.resolved_args,
                    "policyContext": eval.policy_context
                }),
            )?;

            let mut result_val = outcome.result;
            if tool.id == "k8s.listNamespaces" {
                let policy = merge_policy_row(&plugin.manifest, policy_row.as_ref(), &eval.target_id);
                if let Some(obj) = result_val.as_object_mut() {
                    if let Some(ns_arr) = obj.get("namespaces").and_then(Value::as_array) {
                        let filtered: Vec<Value> = ns_arr
                            .iter()
                            .filter(|item| {
                                let name = item
                                    .as_str()
                                    .or_else(|| item.get("name").and_then(Value::as_str))
                                    .unwrap_or("");
                                is_scope_permitted(name, &policy.allowed_scopes, &policy.denied_scopes)
                            })
                            .cloned()
                            .collect();
                        let mut next = Map::new();
                        for (k, v) in obj.iter() {
                            if k == "namespaces" {
                                next.insert(k.clone(), Value::Array(filtered.clone()));
                            } else {
                                next.insert(k.clone(), v.clone());
                            }
                        }
                        result_val = Value::Object(next);
                    }
                }
            }

            let (safe_result, redaction_count) =
                redact_value_if_needed(result_val, redact_secrets);
            Ok(json!({
                "result": safe_result,
                "redactionCount": redaction_count,
                "targetId": eval.target_id,
                "targetName": eval.target_name,
                "mode": eval.mode,
                "summary": eval.summary
            }))
        }
        other => bail!("不支持的插件 Agent 操作: {}", other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::manifest::{
        PluginAIToolPolicyBindings, PluginContributes, PluginRuntime,
    };

    fn sample_k8s_plugin() -> InstalledPluginView {
        let ai_policy = PluginAIPolicySpec {
            target_label: "K8s 集群".to_string(),
            scope_label: "Namespace".to_string(),
            supports_targets: true,
            supports_scope_allowlist: true,
            supports_resource_denylist: true,
            default_allowed_scopes: vec!["default".to_string()],
            default_denied_scopes: vec!["kube-system".to_string(), "kube-node-lease".to_string()],
            default_denied_read_resources: vec!["secret".to_string()],
            default_denied_write_resources: vec![
                "secret".to_string(),
                "role".to_string(),
                "rolebinding".to_string(),
                "clusterrole".to_string(),
                "clusterrolebinding".to_string(),
                "node".to_string(),
                "persistentvolume".to_string(),
            ],
            default_disabled_tools: vec![
                "orbit_k8s_exec".to_string(),
                "orbit_k8s_delete".to_string(),
                "orbit_k8s_apply".to_string(),
            ],
        };
        let manifest = PluginManifest {
            api_version: "orbit.plugin/v1".to_string(),
            id: "com.orbit.k8s".to_string(),
            name: "Kubernetes".to_string(),
            version: "1.0.0".to_string(),
            min_orbit_version: None,
            author: "Orbit".to_string(),
            description: "K8s".to_string(),
            homepage: None,
            runtime: PluginRuntime::default(),
            config_schema: Vec::new(),
            secrets: Vec::new(),
            permissions: vec!["ai.tool".to_string()],
            contributes: PluginContributes {
                ai_policy: Some(ai_policy),
                ai_tools: vec![
                    PluginAIToolContribution {
                        id: "k8s.get".to_string(),
                        mcp_name: Some("orbit_k8s_get".to_string()),
                        title: Some("Get".to_string()),
                        description: "get".to_string(),
                        mode: "read".to_string(),
                        default_enabled: None,
                        input_schema: None,
                        policy_bindings: PluginAIToolPolicyBindings {
                            target_param: Some("cluster".to_string()),
                            scope_param: Some("namespace".to_string()),
                            all_scopes_param: Some("allNamespaces".to_string()),
                            requires_scope: true,
                            resource_kind_param: Some("kind".to_string()),
                            ..Default::default()
                        },
                    },
                    PluginAIToolContribution {
                        id: "k8s.rollout".to_string(),
                        mcp_name: Some("orbit_k8s_rollout".to_string()),
                        title: Some("Rollout".to_string()),
                        description: "rollout".to_string(),
                        mode: "write".to_string(),
                        default_enabled: None,
                        input_schema: None,
                        policy_bindings: PluginAIToolPolicyBindings {
                            target_param: Some("cluster".to_string()),
                            scope_param: Some("namespace".to_string()),
                            requires_scope: true,
                            resource_kind_param: Some("kind".to_string()),
                            action_param: Some("action".to_string()),
                            read_actions: vec!["status".to_string(), "history".to_string()],
                            ..Default::default()
                        },
                    },
                    PluginAIToolContribution {
                        id: "k8s.exec".to_string(),
                        mcp_name: Some("orbit_k8s_exec".to_string()),
                        title: Some("Exec".to_string()),
                        description: "exec".to_string(),
                        mode: "high_risk".to_string(),
                        default_enabled: Some(false),
                        input_schema: None,
                        policy_bindings: PluginAIToolPolicyBindings {
                            target_param: Some("cluster".to_string()),
                            scope_param: Some("namespace".to_string()),
                            requires_scope: true,
                            fixed_resource_kind: Some("pod".to_string()),
                            ..Default::default()
                        },
                    },
                    PluginAIToolContribution {
                        id: "k8s.apply".to_string(),
                        mcp_name: Some("orbit_k8s_apply".to_string()),
                        title: Some("Apply".to_string()),
                        description: "apply".to_string(),
                        mode: "high_risk".to_string(),
                        default_enabled: Some(false),
                        input_schema: None,
                        policy_bindings: PluginAIToolPolicyBindings {
                            target_param: Some("cluster".to_string()),
                            scope_param: Some("namespace".to_string()),
                            requires_scope: true,
                            manifest_param: Some("manifestYaml".to_string()),
                            ..Default::default()
                        },
                    },
                ],
                ..Default::default()
            },
        };
        InstalledPluginView {
            id: "com.orbit.k8s".to_string(),
            manifest,
            path: "/tmp".to_string(),
            enabled: true,
            pinned: false,
            pin_order: 0,
            config: json!({}),
            configured_secrets: Vec::new(),
            load_error: None,
        }
    }

    fn targets() -> Vec<PluginAgentTarget> {
        vec![PluginAgentTarget {
            id: "cls-1".to_string(),
            name: "prod".to_string(),
            mode: Some("ssh_kubectl".to_string()),
            subtitle: None,
            server_id: Some("srv-1".to_string()),
            known_scopes: vec!["default".to_string(), "app-web".to_string(), "kube-system".to_string()],
        }]
    }

    fn row(enabled: bool, access_mode: &str, allowed: &[&str], enabled_tools: &[&str]) -> PluginAgentPolicyRow {
        PluginAgentPolicyRow {
            plugin_id: "com.orbit.k8s".to_string(),
            target_id: "cls-1".to_string(),
            enabled,
            access_mode: access_mode.to_string(),
            allowed_scopes: allowed.iter().map(|s| s.to_string()).collect(),
            denied_scopes: vec!["kube-system".to_string()],
            disabled_tools: Vec::new(),
            enabled_tools: enabled_tools.iter().map(|s| s.to_string()).collect(),
            denied_read_resources: vec!["secret".to_string()],
            denied_write_resources: vec!["secret".to_string(), "clusterrole".to_string(), "node".to_string()],
            updated_at: String::new(),
        }
    }

    #[test]
    fn normalizes_k8s_resource_aliases_and_multi_kinds() {
        assert_eq!(normalize_resource_kinds("sec"), vec!["secret"]);
        assert_eq!(normalize_resource_kinds("v1/Secret"), vec!["secret"]);
        assert_eq!(normalize_resource_kinds("secrets.v1"), vec!["secret"]);
        assert_eq!(normalize_resource_kinds("secret/db-pass"), vec!["db-pass", "secret"]);
        assert_eq!(normalize_resource_kinds("pod,sec"), vec!["pod", "secret"]);
        assert_eq!(normalize_resource_kinds("apps/v1/Deployments"), vec!["deployment"]);
        assert_eq!(normalize_resource_kinds("crb"), vec!["clusterrolebinding"]);
    }

    #[test]
    fn enforces_all_four_boundary_layers() {
        let plugin = sample_k8s_plugin();
        let get_tool = &plugin.manifest.contributes.ai_tools[0];
        let rollout_tool = &plugin.manifest.contributes.ai_tools[1];
        let exec_tool = &plugin.manifest.contributes.ai_tools[2];
        let apply_tool = &plugin.manifest.contributes.ai_tools[3];

        assert_eq!(
            evaluate_plugin_tool_call(&plugin, get_tool, &json!({"cluster":"cls-1","namespace":"app-web","kind":"pod"}), None, &targets())
                .unwrap_err()
                .code,
            "target_not_exposed"
        );

        let ro_policy = row(true, "read_only", &["app-*"], &[]);
        assert!(evaluate_plugin_tool_call(&plugin, get_tool, &json!({"cluster":"prod","namespace":"app-web","kind":"pod"}), Some(&ro_policy), &targets()).is_ok());

        for bad_args in [
            json!({"cluster":"cls-1","namespace":"kube-system","kind":"pod"}),
            json!({"cluster":"cls-1","namespace":"other","kind":"pod"}),
            json!({"cluster":"cls-1","kind":"pod"}),
            json!({"cluster":"cls-1","allNamespaces":true,"kind":"pod"}),
            json!({"cluster":"cls-1","namespace":"app-web","kind":"node"}),
        ] {
            assert_eq!(
                evaluate_plugin_tool_call(&plugin, get_tool, &bad_args, Some(&ro_policy), &targets())
                    .unwrap_err()
                    .code,
                "namespace_out_of_scope",
                "args: {bad_args}"
            );
        }

        for secret_kind in ["secret", "sec", "secrets", "v1/Secret", "pod,sec"] {
            assert_eq!(
                evaluate_plugin_tool_call(&plugin, get_tool, &json!({"cluster":"cls-1","namespace":"app-web","kind":secret_kind}), Some(&ro_policy), &targets())
                    .unwrap_err()
                    .code,
                "resource_denied",
                "kind: {secret_kind}"
            );
        }

        assert_eq!(
            evaluate_plugin_tool_call(&plugin, rollout_tool, &json!({"cluster":"cls-1","namespace":"app-web","kind":"deployment","action":"status"}), Some(&ro_policy), &targets())
                .unwrap()
                .approval,
            "none"
        );
        assert_eq!(
            evaluate_plugin_tool_call(&plugin, rollout_tool, &json!({"cluster":"cls-1","namespace":"app-web","kind":"deployment","action":"restart"}), Some(&ro_policy), &targets())
                .unwrap_err()
                .code,
            "read_only_policy"
        );

        let rw_default = row(true, "write_with_approval", &["app-*"], &[]);
        assert_eq!(
            evaluate_plugin_tool_call(&plugin, rollout_tool, &json!({"cluster":"cls-1","namespace":"app-web","kind":"deployment","action":"restart"}), Some(&rw_default), &targets())
                .unwrap()
                .approval,
            "sessionWrite"
        );
        assert_eq!(
            evaluate_plugin_tool_call(&plugin, exec_tool, &json!({"cluster":"cls-1","namespace":"app-web","pod":"p1","command":"id"}), Some(&rw_default), &targets())
                .unwrap_err()
                .code,
            "tool_disabled"
        );

        let exposed_default = collect_exposed_mcp_tools(&[plugin.clone()], &[rw_default]);
        assert!(exposed_default.iter().any(|t| t.name == "orbit_k8s_get"));
        assert!(!exposed_default.iter().any(|t| t.name == "orbit_k8s_exec"));
        assert!(!exposed_default.iter().any(|t| t.name == "orbit_k8s_apply"));

        let rw_high = row(true, "write_with_approval", &["app-*"], &["orbit_k8s_exec", "orbit_k8s_apply"]);
        let eval_exec = evaluate_plugin_tool_call(&plugin, exec_tool, &json!({"cluster":"cls-1","namespace":"app-web","pod":"p1","command":"id"}), Some(&rw_high), &targets()).unwrap();
        assert_eq!(eval_exec.approval, "perCallHighRisk");

        let bad_ns_yaml = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  namespace: other\n";
        assert_eq!(
            evaluate_plugin_tool_call(&plugin, apply_tool, &json!({"cluster":"cls-1","namespace":"app-web","manifestYaml":bad_ns_yaml}), Some(&rw_high), &targets())
                .unwrap_err()
                .code,
            "namespace_out_of_scope"
        );

        let multi_doc_secret = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: cfg\n  namespace: app-web\n---\napiVersion: v1\nkind: Secret\nmetadata:\n  name: leak\n  namespace: app-web\n";
        assert_eq!(
            evaluate_plugin_tool_call(&plugin, apply_tool, &json!({"cluster":"cls-1","namespace":"app-web","manifestYaml":multi_doc_secret}), Some(&rw_high), &targets())
                .unwrap_err()
                .code,
            "resource_denied"
        );

        let good_yaml = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: cfg\n  namespace: app-web\n";
        let eval_apply = evaluate_plugin_tool_call(&plugin, apply_tool, &json!({"cluster":"cls-1","namespace":"app-web","manifestYaml":good_yaml}), Some(&rw_high), &targets()).unwrap();
        assert_eq!(eval_apply.approval, "perCallHighRisk");
    }

    #[test]
    fn loads_repo_k8s_plugin_manifest_with_12_tools() {
        let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("plugins")
            .join("com.orbit.k8s");
        let manifest = crate::plugins::manifest::load_manifest_from_dir(&manifest_dir).unwrap();
        assert_eq!(manifest.id, "com.orbit.k8s");
        assert_eq!(manifest.contributes.ai_tools.len(), 12);
        let policy = manifest.contributes.ai_policy.as_ref().unwrap();
        assert!(policy.supports_targets);
        assert!(policy.default_denied_read_resources.contains(&"secret".to_string()));
        assert!(policy.default_disabled_tools.contains(&"orbit_k8s_exec".to_string()));
        assert!(policy.default_disabled_tools.contains(&"orbit_k8s_delete".to_string()));
        assert!(policy.default_disabled_tools.contains(&"orbit_k8s_apply".to_string()));
    }
}
