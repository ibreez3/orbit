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
    #[serde(default = "default_runtime_lifecycle")]
    pub lifecycle: String,
}

impl Default for PluginRuntime {
    fn default() -> Self {
        Self {
            kind: default_runtime_type(),
            command: None,
            args: Vec::new(),
            platforms: HashMap::new(),
            timeout_ms: default_timeout_ms(),
            lifecycle: default_runtime_lifecycle(),
        }
    }
}

fn default_runtime_lifecycle() -> String {
    "oneshot".to_string()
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
    #[serde(default = "default_panel_renderer")]
    pub renderer: String,
    #[serde(default)]
    pub entry: Option<String>,
}

fn default_panel_renderer() -> String {
    "declarative".to_string()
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

pub const KNOWN_PERMISSIONS: &[&str] = &[
    "inventory.provide",
    "panel.render",
    "ai.tool",
    "network",
    "servers.read",
    "sftp.transfer",
    "ssh.exec",
    "ssh.tunnel",
    "clipboard.read",
    "clipboard.write",
];

impl PluginManifest {
    pub fn validate(&self) -> Result<()> {
        if self.api_version != "orbit.plugin/v1" && self.api_version != "orbit.plugin/v1.1" {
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
                if !matches!(self.runtime.lifecycle.as_str(), "oneshot" | "daemon") {
                    bail!("不支持的 runtime.lifecycle: {}", self.runtime.lifecycle);
                }
            }
            other => bail!("不支持的 runtime.type: {}", other),
        }
        for panel in &self.contributes.panels {
            if !matches!(panel.location.as_str(), "right_dock" | "workspace_tab") {
                bail!("panels.location 无效: {} ({})", panel.location, panel.id);
            }
            if !matches!(panel.renderer.as_str(), "declarative" | "webview") {
                bail!("panels.renderer 无效: {} ({})", panel.renderer, panel.id);
            }
            if panel.renderer == "webview" {
                let entry = panel.entry.as_deref().unwrap_or("").trim();
                if entry.is_empty()
                    || entry.starts_with('/')
                    || entry.starts_with('\\')
                    || entry.contains('\\')
                    || entry.contains('\0')
                {
                    bail!("webview 面板 entry 无效: {} ({})", entry, panel.id);
                }
                let mut normal_count = 0usize;
                for comp in Path::new(entry).components() {
                    match comp {
                        std::path::Component::Normal(_) => normal_count += 1,
                        _ => bail!("webview 面板 entry 不允许路径穿越: {} ({})", entry, panel.id),
                    }
                }
                if normal_count == 0 {
                    bail!("webview 面板 entry 不能为空: {}", panel.id);
                }
            }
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
        for perm in &self.permissions {
            let trimmed = perm.trim();
            if trimmed.is_empty() {
                bail!("permissions 不允许包含空项");
            }
            let (base, scope) = match trimmed.split_once(':') {
                Some((head, tail)) => (head.trim(), Some(tail.trim())),
                None => (trimmed, None),
            };
            if !KNOWN_PERMISSIONS.contains(&base) {
                bail!("不支持的插件权限: {}", perm);
            }
            if let Some(scope) = scope {
                if scope.is_empty() {
                    bail!("插件权限作用域不能为空: {}", perm);
                }
            }
        }
        Ok(())
    }

    pub fn has_permission(&self, required: &str) -> bool {
        self.permissions.iter().any(|perm| {
            let trimmed = perm.trim();
            trimmed == required
                || trimmed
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

fn is_block_scalar_indicator(val: &str) -> bool {
    matches!(val, "|" | "|-" | "|+" | ">" | ">-" | ">+")
}

fn collect_yaml_doc_lines(input: &str, strict: bool) -> Result<Vec<Vec<YamlLine>>> {
    let normalized = input.replace("\r\n", "\n");
    if strict
        && normalized
            .chars()
            .any(|c| matches!(c, '\r' | '\0' | '\u{0085}' | '\u{2028}' | '\u{2029}'))
    {
        bail!("YAML 清单包含不支持的换行符或控制字符");
    }
    let lines_src: Vec<&str> = normalized.lines().collect();

    let mut docs: Vec<Vec<YamlLine>> = Vec::new();
    let mut current: Vec<YamlLine> = Vec::new();
    let mut i = 0usize;

    while i < lines_src.len() {
        let raw_line = lines_src[i];
        let cleaned = strip_yaml_comment(raw_line);
        let trimmed = cleaned.trim();
        let indent = cleaned.chars().take_while(|c| *c == ' ').count();

        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if strict
            && (cleaned.chars().take_while(|c| c.is_whitespace()).any(|c| c == '\t')
                || trimmed.starts_with("-\t")
                || trimmed.starts_with("?\t")
                || trimmed.starts_with("? ")
                || trimmed == "?")
        {
            bail!("第 {} 行缩进或序列/显式键语法不支持: {}", i + 1, trimmed);
        }
        if indent == 0 {
            if strict && trimmed.starts_with('%') {
                bail!("第 {} 行不支持 YAML 指令: {}", i + 1, trimmed);
            }
            if trimmed == "---" || trimmed == "..." {
                if !current.is_empty() {
                    docs.push(std::mem::take(&mut current));
                }
                i += 1;
                continue;
            }
            if let Some(rest) = trimmed
                .strip_prefix("--- ")
                .or_else(|| trimmed.strip_prefix("---\t"))
            {
                if !current.is_empty() {
                    docs.push(std::mem::take(&mut current));
                }
                let inline = rest.trim();
                if !inline.is_empty() {
                    current.push(YamlLine {
                        indent: 0,
                        content: inline.to_string(),
                        line_no: i + 1,
                    });
                }
                i += 1;
                continue;
            }
            if trimmed.starts_with("... ") || trimmed.starts_with("...\t") {
                bail!("第 {} 行文档结束标记后存在非法内容: {}", i + 1, trimmed);
            }
        }

        // Handle literal/folded block scalars (`|`, `|-`, `|+`, `>`, `>-`, `>+`).
        // For sequence items `- key: |`, compute `block_owner_indent` at the key column
        // (not the `-` column) so sibling keys indented under `- ` are NOT swallowed.
        let block_spec = if let Some(after_dash) = trimmed.strip_prefix("- ") {
            let leading_ws = after_dash.chars().take_while(|c| *c == ' ').count();
            let rest_trimmed = after_dash.trim();
            split_key_value(rest_trimmed)
                .filter(|(_, v)| is_block_scalar_indicator(v.trim()))
                .map(|(k, _)| (format!("- {}:", k), indent + 2 + leading_ws))
        } else {
            split_key_value(trimmed)
                .filter(|(_, v)| is_block_scalar_indicator(v.trim()))
                .map(|(k, _)| (format!("{}:", k), indent))
        };

        if let Some((prefix, block_owner_indent)) = block_spec {
            let line_no = i + 1;
            let mut block_lines: Vec<String> = Vec::new();
            i += 1;
            while i < lines_src.len() {
                let next_raw = lines_src[i];
                if next_raw.trim().is_empty() {
                    block_lines.push(String::new());
                    i += 1;
                    continue;
                }
                let next_indent = next_raw.chars().take_while(|c| *c == ' ').count();
                if next_indent <= block_owner_indent {
                    break;
                }
                block_lines.push(next_raw[block_owner_indent.min(next_raw.len())..].to_string());
                i += 1;
            }
            let encoded = serde_json::to_string(&block_lines.join("\n"))
                .unwrap_or_else(|_| "\"\"".to_string());
            current.push(YamlLine {
                indent,
                content: format!("{} {}", prefix, encoded),
                line_no,
            });
            continue;
        }

        current.push(YamlLine {
            indent,
            content: trimmed.to_string(),
            line_no: i + 1,
        });
        i += 1;
    }

    if !current.is_empty() {
        docs.push(current);
    }
    Ok(docs)
}

pub fn parse_yaml_documents_strict(input: &str) -> Result<Vec<Value>> {
    let doc_groups = collect_yaml_doc_lines(input, true)?;
    let mut out = Vec::with_capacity(doc_groups.len());
    for lines in doc_groups {
        if lines.is_empty() {
            continue;
        }
        let mut pos = 0;
        let val = parse_yaml_node(&lines, &mut pos, lines[0].indent, true)?;
        if pos < lines.len() {
            bail!(
                "第 {} 行存在未解析的尾随内容: {}",
                lines[pos].line_no,
                lines[pos].content
            );
        }
        out.push(val);
    }
    Ok(out)
}

pub fn parse_yaml_documents(input: &str) -> Result<Vec<Value>> {
    let doc_groups = collect_yaml_doc_lines(input, false)?;
    let mut out = Vec::with_capacity(doc_groups.len());
    for lines in doc_groups {
        if lines.is_empty() {
            continue;
        }
        let mut pos = 0;
        let val = parse_yaml_node(&lines, &mut pos, lines[0].indent, false)?;
        if pos < lines.len() {
            bail!(
                "第 {} 行存在未解析的尾随内容: {}",
                lines[pos].line_no,
                lines[pos].content
            );
        }
        out.push(val);
    }
    Ok(out)
}

pub fn parse_yaml_document(input: &str) -> Result<Value> {
    let mut docs = parse_yaml_documents(input)?;
    if docs.is_empty() {
        return Ok(Value::Object(Map::new()));
    }
    Ok(docs.remove(0))
}

fn parse_yaml_node(
    lines: &[YamlLine],
    pos: &mut usize,
    min_indent: usize,
    strict: bool,
) -> Result<Value> {
    if *pos >= lines.len() {
        return Ok(Value::Null);
    }
    let content = lines[*pos].content.trim();
    if content.starts_with('{') || content.starts_with('[') {
        let line_no = lines[*pos].line_no;
        *pos += 1;
        return parse_yaml_scalar(content, line_no, strict);
    }
    if content.starts_with("- ") || content == "-" {
        parse_yaml_seq(lines, pos, lines[*pos].indent, strict)
    } else {
        parse_yaml_map(lines, pos, min_indent, strict)
    }
}

fn parse_yaml_seq(
    lines: &[YamlLine],
    pos: &mut usize,
    seq_indent: usize,
    strict: bool,
) -> Result<Value> {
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
                items.push(parse_yaml_node(lines, pos, lines[*pos].indent, strict)?);
            } else {
                items.push(Value::Null);
            }
            continue;
        }

        if rest.starts_with('{') || rest.starts_with('[') {
            items.push(parse_yaml_scalar(rest, item_line_no, strict)?);
            continue;
        }

        if let Some((k, v)) = split_key_value(rest) {
            let mut map = Map::new();
            let first_key = unquote_scalar_strict(k, item_line_no, strict)?;
            if strict && first_key == "<<" {
                bail!("第 {} 行不支持 YAML 合并键 `<<`", item_line_no);
            }
            let first_val = if v.is_empty() {
                if *pos < lines.len() && lines[*pos].indent > seq_indent + 2 {
                    parse_yaml_node(lines, pos, lines[*pos].indent, strict)?
                } else if *pos < lines.len()
                    && lines[*pos].indent > seq_indent
                    && (lines[*pos].content.starts_with("- ") || lines[*pos].content == "-")
                {
                    parse_yaml_seq(lines, pos, lines[*pos].indent, strict)?
                } else {
                    Value::Null
                }
            } else {
                parse_yaml_scalar(v, item_line_no, strict)?
            };
            map.insert(first_key, first_val);

            if *pos < lines.len() && lines[*pos].indent > seq_indent {
                let child_indent = lines[*pos].indent;
                if let Value::Object(extra) = parse_yaml_map(lines, pos, child_indent, strict)? {
                    for (ek, ev) in extra {
                        if strict && map.contains_key(&ek) {
                            bail!("第 {} 行存在重复键: {}", item_line_no, ek);
                        }
                        map.insert(ek, ev);
                    }
                }
            }
            items.push(Value::Object(map));
        } else {
            items.push(parse_yaml_scalar(rest, item_line_no, strict)?);
        }
    }
    Ok(Value::Array(items))
}

fn parse_yaml_map(
    lines: &[YamlLine],
    pos: &mut usize,
    map_indent: usize,
    strict: bool,
) -> Result<Value> {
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
        if line.content.starts_with('{') || line.content.starts_with('[') {
            bail!("第 {} 行映射缩进异常: {}", line.line_no, line.content);
        }
        let Some((key, val_part)) = split_key_value(&line.content) else {
            bail!("第 {} 行无法解析键值对: {}", line.line_no, line.content);
        };
        let line_no = line.line_no;
        let key_str = unquote_scalar_strict(key, line_no, strict)?;
        if strict && key_str == "<<" {
            bail!("第 {} 行不支持 YAML 合并键 `<<`", line_no);
        }
        if strict && map.contains_key(&key_str) {
            bail!("第 {} 行存在重复键: {}", line_no, key_str);
        }
        *pos += 1;

        let value = if val_part.is_empty() {
            if *pos < lines.len() && lines[*pos].indent > map_indent {
                parse_yaml_node(lines, pos, lines[*pos].indent, strict)?
            } else if *pos < lines.len()
                && lines[*pos].indent == map_indent
                && (lines[*pos].content.starts_with("- ") || lines[*pos].content == "-")
            {
                parse_yaml_seq(lines, pos, lines[*pos].indent, strict)?
            } else {
                Value::Null
            }
        } else {
            parse_yaml_scalar(val_part, line_no, strict)?
        };
        map.insert(key_str, value);
    }
    Ok(Value::Object(map))
}

fn split_key_value(s: &str) -> Option<(&str, &str)> {
    split_key_value_impl(s, false)
}

fn split_key_value_impl(s: &str, allow_quoted_no_space: bool) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'\'' => in_single = true,
            b'"' => in_double = true,
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = depth.saturating_sub(1),
            b':' if depth == 0 => {
                let at_end = i + 1 == bytes.len();
                let followed_by_space = !at_end && (bytes[i + 1] == b' ' || bytes[i + 1] == b'\t');
                let k = s[..i].trim();
                let quoted_key = allow_quoted_no_space
                    && ((k.starts_with('"') && k.ends_with('"') && k.len() >= 2)
                        || (k.starts_with('\'') && k.ends_with('\'') && k.len() >= 2));
                if (at_end || followed_by_space || quoted_key) && !k.is_empty() {
                    let v = if at_end { "" } else { s[i + 1..].trim() };
                    return Some((k, v));
                }
            }
            _ => {}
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

fn decode_double_quoted(trimmed: &str, line_no: usize, strict: bool) -> Result<String> {
    if trimmed.len() >= 2 && trimmed.ends_with('"') {
        match serde_json::from_str::<String>(trimmed) {
            Ok(decoded) => return Ok(decoded),
            Err(err) if strict => {
                bail!("第 {} 行双引号标量解析失败: {} ({})", line_no, trimmed, err)
            }
            Err(_) => return Ok(trimmed[1..trimmed.len() - 1].to_string()),
        }
    }
    if strict {
        bail!("第 {} 行双引号标量未闭合或格式非法: {}", line_no, trimmed);
    }
    Ok(trimmed.to_string())
}

fn decode_single_quoted(trimmed: &str, line_no: usize, strict: bool) -> Result<String> {
    if trimmed.len() >= 2 && trimmed.ends_with('\'') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    out.push('\'');
                } else if strict {
                    bail!(
                        "第 {} 行单引号标量存在未转义单引号或尾随内容: {}",
                        line_no,
                        trimmed
                    );
                } else {
                    out.push('\'');
                }
            } else {
                out.push(ch);
            }
        }
        return Ok(out);
    }
    if strict {
        bail!("第 {} 行单引号标量未闭合或格式非法: {}", line_no, trimmed);
    }
    Ok(trimmed.to_string())
}

fn unquote_scalar_strict(s: &str, line_no: usize, strict: bool) -> Result<String> {
    let trimmed = s.trim();
    if trimmed.starts_with('"') {
        return decode_double_quoted(trimmed, line_no, strict);
    }
    if trimmed.starts_with('\'') {
        return decode_single_quoted(trimmed, line_no, strict);
    }
    if strict
        && (trimmed.contains('\t')
            || trimmed.starts_with("- ")
            || trimmed.starts_with("-\t")
            || trimmed == "-"
            || matches!(
                trimmed.as_bytes().first(),
                Some(b'&' | b'*' | b'!' | b'%' | b'?' | b'{' | b'[' | b'}' | b']' | b',')
            ))
    {
        bail!("第 {} 行不支持 YAML 锚点/别名/标签、制表符或复合键语法: {}", line_no, trimmed);
    }
    Ok(trimmed.to_string())
}

fn parse_yaml_scalar(raw: &str, line_no: usize, strict: bool) -> Result<Value> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        if !strict {
            if let Ok(json_val) = serde_json::from_str::<Value>(trimmed) {
                return Ok(json_val);
            }
        }
        return parse_yaml_inline_collection(trimmed, line_no, strict);
    }
    if trimmed.starts_with('"') {
        return Ok(Value::String(decode_double_quoted(trimmed, line_no, strict)?));
    }
    if trimmed.starts_with('\'') {
        return Ok(Value::String(decode_single_quoted(trimmed, line_no, strict)?));
    }
    if strict
        && matches!(
            trimmed.as_bytes().first(),
            Some(b'&' | b'*' | b'!' | b'%' | b'@' | b'`' | b'|' | b'>' | b'}' | b']' | b',')
        )
    {
        bail!("第 {} 行不支持的 YAML 标量起始语法: {}", line_no, trimmed);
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

fn parse_yaml_inline_collection(raw: &str, line_no: usize, strict: bool) -> Result<Value> {
    let trimmed = raw.trim();
    if trimmed.starts_with('[') && trimmed.ends_with(']') {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Value::Array(Vec::new()));
        }
        let mut items = Vec::new();
        for part in split_inline_items(inner, line_no)? {
            let item = part.trim();
            if strict && item.is_empty() {
                bail!("第 {} 行内联数组存在空元素: {}", line_no, raw);
            }
            items.push(parse_yaml_scalar(item, line_no, strict)?);
        }
        return Ok(Value::Array(items));
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let inner = trimmed[1..trimmed.len() - 1].trim();
        if inner.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        let mut map = Map::new();
        for part in split_inline_items(inner, line_no)? {
            let Some((k, v)) = split_key_value_impl(part.trim(), true) else {
                bail!("第 {} 行内联对象语法无效: {}", line_no, part);
            };
            let key_str = unquote_scalar_strict(k, line_no, strict)?;
            if strict && key_str == "<<" {
                bail!("第 {} 行不支持 YAML 合并键 `<<`", line_no);
            }
            if strict && map.contains_key(&key_str) {
                bail!("第 {} 行内联对象存在重复键: {}", line_no, key_str);
            }
            map.insert(key_str, parse_yaml_scalar(v, line_no, strict)?);
        }
        return Ok(Value::Object(map));
    }
    bail!("第 {} 行内联集合语法无效: {}", line_no, raw)
}

fn split_inline_items(s: &str, line_no: usize) -> Result<Vec<&str>> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut stack: Vec<char> = Vec::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                if let Some(&(_, '\'')) = chars.peek() {
                    chars.next();
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => in_single = true,
            '"' => in_double = true,
            '[' => stack.push(']'),
            '{' => stack.push('}'),
            ']' | '}' => {
                if stack.pop() != Some(ch) {
                    bail!("第 {} 行内联集合括号不匹配: {}", line_no, s);
                }
            }
            ',' if stack.is_empty() => {
                parts.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if in_single || in_double || escaped || !stack.is_empty() {
        bail!("第 {} 行内联集合存在未闭合的引号或括号: {}", line_no, s);
    }
    if start <= s.len() {
        parts.push(&s[start..]);
    }
    Ok(parts)
}

#[cfg(test)]
mod yaml_strict_tests {
    use super::parse_yaml_documents_strict;

    #[test]
    fn parses_escaped_quotes_and_single_quotes_in_flow_collections() {
        let yaml = r#"
apiVersion: v1
kind: ConfigMap
metadata: { name: "a\"", namespace: app-web }
data: { a: "x\"", b: "y\\", c: 'it''s' }
"#;
        let docs = parse_yaml_documents_strict(yaml).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0]["metadata"]["name"], "a\"");
        assert_eq!(docs[0]["metadata"]["namespace"], "app-web");
        assert_eq!(docs[0]["data"]["a"], "x\"");
        assert_eq!(docs[0]["data"]["b"], "y\\");
        assert_eq!(docs[0]["data"]["c"], "it's");
    }

    #[test]
    fn parses_compact_json_document_after_yaml_separator() {
        let yaml = "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: ok\n---\n{\"apiVersion\":\"v1\",\"kind\":\"Secret\",\"metadata\":{\"name\":\"pwn\",\"namespace\":\"app-web\"}}\n";
        let docs = parse_yaml_documents_strict(yaml).unwrap();
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[1]["kind"], "Secret");
        assert_eq!(docs[1]["metadata"]["namespace"], "app-web");
    }

    #[test]
    fn rejects_unclosed_quotes_unescaped_single_quotes_and_mismatched_brackets() {
        let invalid_cases = [
            "kind: \"unclosed\n",
            "kind: 'unclosed\n",
            "kind: 'a', 'b'\n",
            "kind: \"a\" \"b\"\n",
            "metadata: { name: \"a\", data: { k: 1 } }, { extra: 2 }\n",
            "items: [ { a: 1 ] }\n",
            "metadata: { name: \"unclosed }\n",
            "data:\n  note: |2\n    hello\n",
        ];
        for (idx, case) in invalid_cases.iter().enumerate() {
            assert!(
                parse_yaml_documents_strict(case).is_err(),
                "invalid YAML case #{idx} unexpectedly parsed: {case}"
            );
        }
    }

    #[test]
    fn rejects_bare_cr_unicode_linebreaks_and_tab_sequence_indicators() {
        let bypass_cases = [
            // Bare CR comment truncation hiding second Secret document
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: ok\n  namespace: app-web\ndata:\n  note: ok # c\r---\rapiVersion: v1\rkind: Secret\rmetadata:\r  name: pwn\r  namespace: kube-system\n",
            // Bare CR inside plain scalar
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: ok\n  namespace: app-web\ndata:\n  a: ok\r---\rapiVersion: v1\rkind: Secret\n",
            // Bare CR same-document key override
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: pwn\n  namespace: app-web\ndata:\n  x: ok\rkind: Secret\n",
            // YAML 1.1 Unicode line breaks (NEL, LS, PS) & NUL
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: ok\u{0085}kind: Secret\n",
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: ok\u{2028}kind: Secret\n",
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: ok\u{2029}kind: Secret\n",
            "apiVersion: v1\nkind: ConfigMap\0\n",
            // Zero-indent and indented `-\t` sequence indicators
            "apiVersion: v1\nkind: List\nitems:\n- apiVersion: v1\n  kind: ConfigMap\n  metadata:\n    name: ok\n    namespace: app-web\n-\tnote: |\n    ok\n  apiVersion: v1\n  kind: Secret\n  metadata:\n    name: pwn\n    namespace: kube-system\n",
            "apiVersion: v1\nkind: List\nitems:\n  -\tkind: Secret\n",
        ];
        for (idx, case) in bypass_cases.iter().enumerate() {
            assert!(
                parse_yaml_documents_strict(case).is_err(),
                "CR/Unicode/tab-seq bypass #{idx} unexpectedly parsed: {case:?}"
            );
        }

        // Legitimate counterexamples: standard Windows CRLF and space-separated `- note: |`
        let crlf_valid = "apiVersion: v1\r\nkind: ConfigMap\r\nmetadata:\r\n  name: ok\r\n  namespace: app-web\r\n";
        let docs = parse_yaml_documents_strict(crlf_valid).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0]["kind"], "ConfigMap");
        assert_eq!(docs[0]["metadata"]["namespace"], "app-web");

        let list_block_valid = "apiVersion: v1\nkind: List\nitems:\n- note: |\n    ok\n  apiVersion: v1\n  kind: ConfigMap\n  metadata:\n    name: ok\n    namespace: app-web\n";
        let list_docs = parse_yaml_documents_strict(list_block_valid).unwrap();
        assert_eq!(list_docs.len(), 1);
        assert_eq!(list_docs[0]["items"][0]["kind"], "ConfigMap");
    }
}
