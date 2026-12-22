use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    #[serde(default = "default_api_version")]
    pub api_version: String,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub min_orbit_version: Option<String>,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub runtime: PluginRuntime,
    #[serde(default)]
    pub config_schema: Vec<PluginConfigField>,
    #[serde(default)]
    pub secrets: Vec<PluginSecretField>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub contributes: PluginContributes,
}

fn default_api_version() -> String {
    "orbit.plugin/v1".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRuntime {
    #[serde(rename = "type", default = "default_runtime_type")]
    pub kind: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub platforms: HashMap<String, PluginPlatformExec>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

impl Default for PluginRuntime {
    fn default() -> Self {
        Self {
            kind: default_runtime_type(),
            command: None,
            args: Vec::new(),
            platforms: HashMap::new(),
            timeout_ms: default_timeout_ms(),
        }
    }
}

fn default_runtime_type() -> String {
    "declarative".to_string()
}

fn default_timeout_ms() -> u64 {
    15_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPlatformExec {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginConfigOption {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginConfigField {
    pub key: String,
    pub label: String,
    #[serde(rename = "type", default = "default_field_type")]
    pub field_type: String,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub options: Vec<PluginConfigOption>,
    #[serde(default)]
    pub required: bool,
}

fn default_field_type() -> String {
    "text".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSecretField {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub required: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginContributes {
    #[serde(default)]
    pub inventory_provider: Option<PluginInventoryProvider>,
    #[serde(default)]
    pub panels: Vec<PluginPanelContribution>,
    #[serde(default)]
    pub commands: Vec<PluginCommandContribution>,
    #[serde(default)]
    pub sftp_actions: Vec<PluginSftpActionContribution>,
    #[serde(default)]
    pub ai_policy: Option<PluginAIPolicySpec>,
    #[serde(default)]
    pub ai_tools: Vec<PluginAIToolContribution>,
    #[serde(default)]
    pub highlights: Vec<PluginHighlightRule>,
    #[serde(default)]
    pub snippets: Vec<PluginSnippetItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAIPolicySpec {
    #[serde(default = "default_target_label")]
    pub target_label: String,
    #[serde(default = "default_scope_label")]
    pub scope_label: String,
    #[serde(default)]
    pub supports_targets: bool,
    #[serde(default)]
    pub supports_scope_allowlist: bool,
    #[serde(default)]
    pub supports_resource_denylist: bool,
    #[serde(default)]
    pub default_allowed_scopes: Vec<String>,
    #[serde(default)]
    pub default_denied_scopes: Vec<String>,
    #[serde(default)]
    pub default_denied_read_resources: Vec<String>,
    #[serde(default)]
    pub default_denied_write_resources: Vec<String>,
    #[serde(default)]
    pub default_disabled_tools: Vec<String>,
}

fn default_target_label() -> String {
    "目标".to_string()
}

fn default_scope_label() -> String {
    "作用域".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInventoryProvider {
    pub id: String,
    pub title: String,
    #[serde(default = "default_cloud_icon")]
    pub icon: String,
    #[serde(default)]
    pub sync_interval_sec: u64,
}

fn default_cloud_icon() -> String {
    "cloud".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginPanelContribution {
    pub id: String,
    pub title: String,
    #[serde(default = "default_panel_icon")]
    pub icon: String,
    #[serde(default = "default_panel_location")]
    pub location: String,
    #[serde(default = "default_panel_scope")]
    pub scope: String,
}

fn default_panel_icon() -> String {
    "puzzlepiece.extension".to_string()
}

fn default_panel_location() -> String {
    "right_dock".to_string()
}

fn default_panel_scope() -> String {
    "any".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommandContribution {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_risk")]
    pub risk: String,
}

fn default_risk() -> String {
    "read".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSftpActionContribution {
    pub id: String,
    pub title: String,
    #[serde(default = "default_sftp_target")]
    pub target: String,
}

fn default_sftp_target() -> String {
    "both".to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAIToolPolicyBindings {
    #[serde(default)]
    pub is_list_targets: bool,
    #[serde(default)]
    pub target_param: Option<String>,
    #[serde(default)]
    pub scope_param: Option<String>,
    #[serde(default)]
    pub all_scopes_param: Option<String>,
    #[serde(default)]
    pub requires_scope: bool,
    #[serde(default)]
    pub cluster_scoped: bool,
    #[serde(default)]
    pub resource_kind_param: Option<String>,
    #[serde(default)]
    pub fixed_resource_kind: Option<String>,
    #[serde(default)]
    pub manifest_param: Option<String>,
    #[serde(default)]
    pub action_param: Option<String>,
    #[serde(default)]
    pub read_actions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAIToolContribution {
    pub id: String,
    #[serde(default)]
    pub mcp_name: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    pub description: String,
    #[serde(default = "default_risk")]
    pub mode: String,
    #[serde(default)]
    pub default_enabled: Option<bool>,
    #[serde(default)]
    pub input_schema: Option<Value>,
    #[serde(default)]
    pub policy_bindings: PluginAIToolPolicyBindings,
}

impl PluginAIToolContribution {
    pub fn effective_mcp_name(&self) -> String {
        if let Some(name) = self.mcp_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return name.to_string();
        }
        let sanitized: String = self
            .id
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect();
        format!("orbit_plugin_{}", sanitized.to_lowercase())
    }

    pub fn is_default_enabled(&self, ai_policy: Option<&PluginAIPolicySpec>) -> bool {
        let mcp = self.effective_mcp_name();
        if let Some(policy) = ai_policy {
            if policy
                .default_disabled_tools
                .iter()
                .any(|item| item == &self.id || item == &mcp)
            {
                return false;
            }
        }
        self.default_enabled.unwrap_or_else(|| self.mode != "high_risk")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginHighlightRule {
    pub id: String,
    pub pattern: String,
    pub color_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSnippetItem {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginView {
    pub id: String,
    pub manifest: PluginManifest,
    pub path: String,
    pub enabled: bool,
    pub pinned: bool,
    pub pin_order: i64,
    pub config: Value,
    pub configured_secrets: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load_error: Option<String>,
}

impl PluginManifest {
    pub fn validate(&self) -> Result<()> {
        if self.api_version != "orbit.plugin/v1" {
            bail!("不支持的插件协议版本: {}", self.api_version);
        }
        let id = self.id.trim();
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
        {
            bail!("无效的插件 ID: {}", self.id);
        }
        if self.name.trim().is_empty() {
            bail!("插件名称不能为空");
        }
        if self.version.trim().is_empty() {
            bail!("插件版本不能为空");
        }
        match self.runtime.kind.as_str() {
            "declarative" => {}
            "process" => {
                if self.runtime.command.as_deref().unwrap_or("").trim().is_empty()
                    && self.runtime.platforms.is_empty()
                {
                    bail!("process 类型插件必须声明 runtime.command");
                }
                for arg in &self.runtime.args {
                    if arg.contains("..") {
                        bail!("runtime.args 不允许包含路径穿越片段: {}", arg);
                    }
                }
            }
            other => bail!("不支持的 runtime.type: {}", other),
        }
        let mut seen_mcp_names = std::collections::HashSet::new();
        for tool in &self.contributes.ai_tools {
            if !matches!(tool.mode.as_str(), "read" | "write" | "high_risk") {
                bail!("aiTools.mode 无效: {} ({})", tool.mode, tool.id);
            }
            let mcp = tool.effective_mcp_name();
            if !seen_mcp_names.insert(mcp.clone()) {
                bail!("aiTools 存在重复的 MCP 工具名: {}", mcp);
            }
        }
        Ok(())
    }

    pub fn has_permission(&self, required: &str) -> bool {
        self.permissions.iter().any(|perm| {
            perm == required
                || perm == "*"
                || perm
                    .split(':')
                    .next()
                    .map(|head| head.trim() == required)
                    .unwrap_or(false)
        })
    }
}

pub fn load_manifest_from_dir(dir: &Path) -> Result<PluginManifest> {
    let json_path = dir.join("manifest.json");
    if json_path.is_file() {
        let raw = std::fs::read_to_string(&json_path)?;
        let manifest: PluginManifest = serde_json::from_str(&raw)
            .map_err(|e| anyhow!("manifest.json 解析失败: {}", e))?;
        manifest.validate()?;
        return Ok(manifest);
    }

    let yaml_path = if dir.join("manifest.yaml").is_file() {
        dir.join("manifest.yaml")
    } else if dir.join("manifest.yml").is_file() {
        dir.join("manifest.yml")
    } else {
        bail!("目录中缺少 manifest.yaml 或 manifest.json");
    };

    let raw = std::fs::read_to_string(&yaml_path)?;
    let value = parse_yaml_document(&raw)
        .map_err(|e| anyhow!("{} 解析失败: {}", yaml_path.display(), e))?;
    let manifest: PluginManifest = serde_json::from_value(value)
        .map_err(|e| anyhow!("manifest 结构校验失败: {}", e))?;
    manifest.validate()?;
    Ok(manifest)
}

#[derive(Debug, Clone)]
struct YamlLine {
    indent: usize,
    content: String,
    line_no: usize,
}

pub fn parse_yaml_document(input: &str) -> Result<Value> {
    let mut lines = Vec::new();
    for (idx, raw_line) in input.replace("\r\n", "\n").lines().enumerate() {
        let cleaned = strip_yaml_comment(raw_line);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = cleaned.chars().take_while(|c| *c == ' ').count();
        lines.push(YamlLine {
            indent,
            content: trimmed.to_string(),
            line_no: idx + 1,
        });
    }
    if lines.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    let mut pos = 0;
    parse_yaml_node(&lines, &mut pos, lines[0].indent)
}

fn parse_yaml_node(lines: &[YamlLine], pos: &mut usize, min_indent: usize) -> Result<Value> {
    if *pos >= lines.len() {
        return Ok(Value::Null);
    }
    if lines[*pos].content.starts_with("- ") || lines[*pos].content == "-" {
        parse_yaml_seq(lines, pos, lines[*pos].indent)
    } else {
        parse_yaml_map(lines, pos, min_indent)
    }
}

fn parse_yaml_seq(lines: &[YamlLine], pos: &mut usize, seq_indent: usize) -> Result<Value> {
    let mut items = Vec::new();
    while *pos < lines.len() {
        let line = &lines[*pos];
        if line.indent < seq_indent {
            break;
        }
        if line.indent != seq_indent
            || !(line.content.starts_with("- ") || line.content == "-")
        {
            break;
        }
        let rest = if line.content == "-" {
            ""
        } else {
            line.content[2..].trim()
        };
        let item_line_no = line.line_no;
        *pos += 1;

        if rest.is_empty() {
            if *pos < lines.len() && lines[*pos].indent > seq_indent {
                items.push(parse_yaml_node(lines, pos, lines[*pos].indent)?);
            } else {
                items.push(Value::Null);
            }
            continue;
        }

        if let Some((k, v)) = split_key_value(rest) {
            let mut map = Map::new();
            let first_val = if v.is_empty() {
                if *pos < lines.len() && lines[*pos].indent > seq_indent + 2 {
                    parse_yaml_node(lines, pos, lines[*pos].indent)?
                } else if *pos < lines.len()
                    && lines[*pos].indent > seq_indent
                    && (lines[*pos].content.starts_with("- ") || lines[*pos].content == "-")
                {
                    parse_yaml_seq(lines, pos, lines[*pos].indent)?
                } else {
                    Value::Null
                }
            } else {
                parse_yaml_scalar(v, item_line_no)?
            };
            map.insert(k.to_string(), first_val);

            if *pos < lines.len() && lines[*pos].indent > seq_indent {
                let child_indent = lines[*pos].indent;
                if let Value::Object(extra) = parse_yaml_map(lines, pos, child_indent)? {
                    for (ek, ev) in extra {
                        map.insert(ek, ev);
                    }
                }
            }
            items.push(Value::Object(map));
        } else {
            items.push(parse_yaml_scalar(rest, item_line_no)?);
        }
    }
    Ok(Value::Array(items))
}

fn parse_yaml_map(lines: &[YamlLine], pos: &mut usize, map_indent: usize) -> Result<Value> {
    let mut map = Map::new();
    while *pos < lines.len() {
        let line = &lines[*pos];
        if line.indent < map_indent {
            break;
        }
        if line.indent > map_indent {
            bail!("第 {} 行缩进异常: {}", line.line_no, line.content);
        }
        if line.content.starts_with("- ") || line.content == "-" {
            break;
        }
        let Some((key, val_part)) = split_key_value(&line.content) else {
            bail!("第 {} 行无法解析键值对: {}", line.line_no, line.content);
        };
        let key_str = unquote_scalar(key);
        let line_no = line.line_no;
        *pos += 1;

        let value = if val_part.is_empty() {
            if *pos < lines.len() && lines[*pos].indent > map_indent {
                parse_yaml_node(lines, pos, lines[*pos].indent)?
            } else if *pos < lines.len()
                && lines[*pos].indent == map_indent
                && (lines[*pos].content.starts_with("- ") || lines[*pos].content == "-")
            {
                parse_yaml_seq(lines, pos, lines[*pos].indent)?
            } else {
                Value::Null
            }
        } else {
            parse_yaml_scalar(val_part, line_no)?
        };
        map.insert(key_str, value);
    }
    Ok(Value::Object(map))
}

fn split_key_value(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\'' && !in_double {
            in_single = !in_single;
        } else if b == b'"' && !in_single {
            in_double = !in_double;
        } else if b == b':' && !in_single && !in_double {
            let at_end = i + 1 == bytes.len();
            let followed_by_space = !at_end && (bytes[i + 1] == b' ' || bytes[i + 1] == b'\t');
            if at_end || followed_by_space {
                let k = s[..i].trim();
                let v = if at_end { "" } else { s[i + 1..].trim() };
                if !k.is_empty() {
                    return Some((k, v));
                }
            }
        }
        i += 1;
    }
    None
}

fn strip_yaml_comment(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_space = true;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
            prev_space = false;
            continue;
        }
        if ch == '\\' && in_double {
            out.push(ch);
            escaped = true;
            prev_space = false;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            out.push(ch);
            prev_space = false;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            out.push(ch);
            prev_space = false;
            continue;
        }
        if ch == '#' && !in_single && !in_double && prev_space {
            break;
        }
        prev_space = ch == ' ' || ch == '\t';
        out.push(ch);
    }
    out
}

fn unquote_scalar(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    trimmed.to_string()
}

fn parse_yaml_scalar(raw: &str, line_no: usize) -> Result<Value> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(json_val) = serde_json::from_str::<Value>(trimmed) {
            return Ok(json_val);
        }
        return parse_yaml_inline_collection(trimmed, line_no);
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        if let Ok(s) = serde_json::from_str::<String>(trimmed) {
            return Ok(Value::String(s));
        }
        return Ok(Value::String(trimmed[1..trimmed.len() - 1].to_string()));
    }
    if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        return Ok(Value::String(
            trimmed[1..trimmed.len() - 1].replace("''", "'"),
        ));
    }
    match trimmed {
        "true" | "True" | "TRUE" => Ok(Value::Bool(true)),
        "false" | "False" | "FALSE" => Ok(Value::Bool(false)),
        "null" | "Null" | "NULL" | "~" => Ok(Value::Null),
        _ => {
            if let Ok(int_val) = trimmed.parse::<i64>() {
                return Ok(Value::Number(int_val.into()));
            }
            if let Ok(float_val) = trimmed.parse::<f64>() {
                if let Some(num) = serde_json::Number::from_f64(float_val) {
                    return Ok(Value::Number(num));
                }
            }
            Ok(Value::String(trimmed.to_string()))
        }
    }
}

fn parse_yaml_inline_collection(raw: &str, line_no: usize) -> Result<Value> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Value::Array(Vec::new()));
        }
        let mut items = Vec::new();
        for part in split_inline_items(inner) {
            items.push(parse_yaml_scalar(part.trim(), line_no)?);
        }
        return Ok(Value::Array(items));
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let mut map = Map::new();
        for part in split_inline_items(inner) {
            let Some((k, v)) = split_key_value(part.trim()) else {
                bail!("第 {} 行内联对象语法无效: {}", line_no, part);
            };
            map.insert(unquote_scalar(k), parse_yaml_scalar(v, line_no)?);
        }
        return Ok(Value::Object(map));
    }
    bail!("第 {} 行内联集合语法无效: {}", line_no, raw)
}

fn split_inline_items(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut depth = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth = depth.saturating_sub(1),
            ',' if !in_single && !in_double && depth == 0 => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start <= s.len() {
        parts.push(&s[start..]);
    }
    parts
}
