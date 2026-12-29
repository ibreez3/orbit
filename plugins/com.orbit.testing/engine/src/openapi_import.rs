use crate::models::{
    expand_folder_prefixes, normalize_folder_path, ApiRequestSpec, AuthConfig, KeyValueItem,
    TestProject,
};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportedCollection {
    pub detected_format: String,
    pub title: String,
    pub base_url: String,
    pub folders: Vec<String>,
    pub requests: Vec<ApiRequestSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub detected_format: String,
    pub title: String,
    pub base_url: String,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub total_parsed: usize,
    pub folders_added: usize,
}

pub fn parse_spec_text(raw: &str) -> Result<Value> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(anyhow!("接口文档内容为空"));
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return serde_json::from_str(trimmed).map_err(|e| anyhow!("JSON 解析失败: {}", e));
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let mut parser = YamlParser { lines, idx: 0 };
    parser.skip_ignored();
    if parser.idx >= parser.lines.len() {
        return Err(anyhow!("YAML 文档内容为空"));
    }
    let (indent, _) = split_indent(parser.lines[parser.idx]);
    parser.parse_block(indent)
}

struct YamlParser<'a> {
    lines: Vec<&'a str>,
    idx: usize,
}

impl<'a> YamlParser<'a> {
    fn skip_ignored(&mut self) {
        while self.idx < self.lines.len() {
            let stripped = strip_yaml_comment(self.lines[self.idx]);
            let trimmed = stripped.trim();
            if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
                self.idx += 1;
            } else {
                break;
            }
        }
    }

    fn peek_line(&mut self) -> Option<(usize, String)> {
        self.skip_ignored();
        if self.idx >= self.lines.len() {
            return None;
        }
        let line = self.lines[self.idx];
        let (indent, rest) = split_indent(line);
        let cleaned = strip_yaml_comment(rest).trim_end().to_string();
        Some((indent, cleaned))
    }

    fn parse_block(&mut self, min_indent: usize) -> Result<Value> {
        let Some((indent, content)) = self.peek_line() else {
            return Ok(Value::Null);
        };
        if indent < min_indent {
            return Ok(Value::Null);
        }
        if is_seq_item(&content) {
            self.parse_sequence(indent)
        } else if split_yaml_mapping(&content).is_some() {
            self.parse_mapping(indent)
        } else {
            self.idx += 1;
            if is_block_scalar_header(&content) {
                self.parse_block_scalar(&content, indent)
            } else {
                parse_inline_value(&content)
            }
        }
    }

    fn parse_sequence(&mut self, seq_indent: usize) -> Result<Value> {
        let mut items = Vec::new();
        while let Some((indent, content)) = self.peek_line() {
            if indent != seq_indent || !is_seq_item(&content) {
                break;
            }
            let raw_line = self.lines[self.idx];
            self.idx += 1;
            let (raw_indent, raw_after) = split_indent(raw_line);
            let after_dash_raw = raw_after.strip_prefix('-').unwrap_or("");
            let extra_spaces = after_dash_raw.bytes().take_while(|b| *b == b' ').count();
            let item_col = raw_indent + 1 + extra_spaces;
            let rest = content.strip_prefix('-').unwrap_or("").trim_start();
            if rest.is_empty() {
                if let Some((next_indent, _)) = self.peek_line() {
                    if next_indent > seq_indent {
                        items.push(self.parse_block(next_indent)?);
                        continue;
                    }
                }
                items.push(Value::Null);
            } else if is_block_scalar_header(rest) {
                items.push(self.parse_block_scalar(rest, seq_indent)?);
            } else if let Some((k, v_rest)) = split_yaml_mapping(rest) {
                let mut map = Map::new();
                let val = self.parse_mapping_value(v_rest, item_col)?;
                map.insert(k, val);
                self.collect_mapping_entries(&mut map, item_col)?;
                items.push(Value::Object(map));
            } else {
                items.push(parse_inline_value(rest)?);
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_mapping(&mut self, map_indent: usize) -> Result<Value> {
        let mut map = Map::new();
        self.collect_mapping_entries(&mut map, map_indent)?;
        Ok(Value::Object(map))
    }

    fn collect_mapping_entries(&mut self, map: &mut Map<String, Value>, map_indent: usize) -> Result<()> {
        while let Some((indent, content)) = self.peek_line() {
            if indent != map_indent || is_seq_item(&content) {
                break;
            }
            let Some((key, v_rest)) = split_yaml_mapping(&content) else {
                break;
            };
            self.idx += 1;
            let val = self.parse_mapping_value(v_rest, map_indent)?;
            map.insert(key, val);
        }
        Ok(())
    }

    fn parse_mapping_value(&mut self, v_rest: &str, key_indent: usize) -> Result<Value> {
        let trimmed = v_rest.trim();
        if trimmed.is_empty() {
            let Some((next_indent, next_content)) = self.peek_line() else {
                return Ok(Value::Null);
            };
            if is_seq_item(&next_content) && next_indent >= key_indent {
                self.parse_sequence(next_indent)
            } else if next_indent > key_indent {
                self.parse_block(next_indent)
            } else {
                Ok(Value::Null)
            }
        } else if is_block_scalar_header(trimmed) {
            self.parse_block_scalar(trimmed, key_indent)
        } else {
            parse_inline_value(trimmed)
        }
    }

    fn parse_block_scalar(&mut self, header: &str, parent_indent: usize) -> Result<Value> {
        let mut chars = header.chars();
        let style = chars.next().unwrap_or('|');
        let mut chomp = 'c';
        let mut explicit_indent: Option<usize> = None;
        for ch in chars {
            match ch {
                '-' | '+' => chomp = ch,
                '1'..='9' => explicit_indent = ch.to_digit(10).map(|d| d as usize),
                _ => {}
            }
        }
        let mut content_indent = explicit_indent.map(|d| parent_indent + d);
        let mut collected: Vec<(bool, String)> = Vec::new();
        while self.idx < self.lines.len() {
            let line = self.lines[self.idx];
            if line.trim().is_empty() {
                if let Some(ci) = content_indent {
                    let (ind, _) = split_indent(line);
                    let suffix = if ind > ci {
                        line.chars().skip(ci).collect::<String>()
                    } else {
                        String::new()
                    };
                    collected.push((true, suffix));
                } else {
                    collected.push((true, String::new()));
                }
                self.idx += 1;
                continue;
            }
            let (ind, _) = split_indent(line);
            if content_indent.is_none() {
                if ind > parent_indent || (parent_indent == 0 && self.idx == 0) {
                    content_indent = Some(ind);
                } else {
                    break;
                }
            }
            let ci = content_indent.unwrap_or(parent_indent + 1);
            if ind < ci {
                break;
            }
            let sliced = slice_indent(line, ci);
            collected.push((false, sliced.to_string()));
            self.idx += 1;
        }
        let mut trailing_blanks = 0usize;
        while collected.last().is_some_and(|(blank, text)| *blank && text.is_empty()) {
            collected.pop();
            trailing_blanks += 1;
        }
        let mut out = String::new();
        if style == '|' {
            for (i, (_, text)) in collected.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(text);
            }
        } else {
            let mut prev_blank = false;
            let mut prev_indented = false;
            for (i, (is_blank, text)) in collected.iter().enumerate() {
                let is_indented = !*is_blank && text.starts_with(' ');
                if i > 0 {
                    if *is_blank || prev_blank || is_indented || prev_indented {
                        out.push('\n');
                    } else {
                        out.push(' ');
                    }
                }
                out.push_str(text);
                prev_blank = *is_blank;
                prev_indented = is_indented;
            }
        }
        match chomp {
            '-' => {}
            '+' => {
                if !collected.is_empty() || trailing_blanks > 0 {
                    out.push('\n');
                }
                for _ in 0..trailing_blanks {
                    out.push('\n');
                }
            }
            _ => {
                if !collected.is_empty() {
                    out.push('\n');
                }
            }
        }
        Ok(Value::String(out))
    }
}

fn split_indent(line: &str) -> (usize, &str) {
    let mut cols = 0usize;
    let mut byte_idx = 0usize;
    for ch in line.chars() {
        match ch {
            ' ' => {
                cols += 1;
                byte_idx += 1;
            }
            '\t' => {
                cols += 2;
                byte_idx += 1;
            }
            _ => break,
        }
    }
    (cols, &line[byte_idx..])
}

fn slice_indent(line: &str, target_cols: usize) -> &str {
    let mut cols = 0usize;
    let mut byte_idx = 0usize;
    for ch in line.chars() {
        if cols >= target_cols {
            break;
        }
        match ch {
            ' ' => {
                cols += 1;
                byte_idx += 1;
            }
            '\t' => {
                cols += 2;
                byte_idx += 1;
            }
            _ => break,
        }
    }
    &line[byte_idx..]
}

fn is_seq_item(trimmed: &str) -> bool {
    trimmed == "-" || trimmed.starts_with("- ") || trimmed.starts_with("-\t")
}

fn is_block_scalar_header(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first != '|' && first != '>' {
        return false;
    }
    let mut seen_chomp = false;
    let mut seen_digit = false;
    for ch in chars {
        match ch {
            '-' | '+' if !seen_chomp => seen_chomp = true,
            '1'..='9' if !seen_digit => seen_digit = true,
            _ => return false,
        }
    }
    true
}

fn strip_yaml_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_single {
            if b == b'\'' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 2;
                    continue;
                }
                in_single = false;
            }
        } else if in_double {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
        } else {
            match b {
                b'\'' => in_single = true,
                b'"' => in_double = true,
                b'#' => {
                    if i == 0 || bytes[i - 1] == b' ' || bytes[i - 1] == b'\t' {
                        return &line[..i];
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    line
}

fn split_yaml_mapping(s: &str) -> Option<(String, &str)> {
    let trimmed = s.trim_start();
    if trimmed.starts_with('"') {
        let (key, rest) = parse_double_quoted_prefix(trimmed).ok()?;
        let after = rest.trim_start();
        if let Some(val) = after.strip_prefix(':') {
            if val.is_empty() || val.starts_with(' ') || val.starts_with('\t') {
                return Some((key, val));
            }
        }
        return None;
    }
    if trimmed.starts_with('\'') {
        let (key, rest) = parse_single_quoted_prefix(trimmed).ok()?;
        let after = rest.trim_start();
        if let Some(val) = after.strip_prefix(':') {
            if val.is_empty() || val.starts_with(' ') || val.starts_with('\t') {
                return Some((key, val));
            }
        }
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let next_ok = i + 1 == bytes.len() || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t';
            if next_ok {
                let key = trimmed[..i].trim_end().to_string();
                if key.is_empty() {
                    return None;
                }
                return Some((key, &trimmed[i + 1..]));
            }
        }
        i += 1;
    }
    None
}

fn parse_inline_value(s: &str) -> Result<Value> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Ok(Value::Null);
    }
    if trimmed.starts_with('[') || trimmed.starts_with('{') {
        let mut rest = trimmed;
        return parse_flow_value(&mut rest, 0);
    }
    if trimmed.starts_with('"') {
        let (text, rest) = parse_double_quoted_prefix(trimmed)?;
        if rest.trim().is_empty() {
            return Ok(Value::String(text));
        }
    }
    if trimmed.starts_with('\'') {
        let (text, rest) = parse_single_quoted_prefix(trimmed)?;
        if rest.trim().is_empty() {
            return Ok(Value::String(text));
        }
    }
    Ok(parse_unquoted_scalar(trimmed))
}

fn parse_double_quoted_prefix(s: &str) -> Result<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    let Some((_, '"')) = chars.next() else {
        return Err(anyhow!("无效的双引号字符串"));
    };
    while let Some((i, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &s[i + 1..])),
            '\\' => {
                let Some((_, esc)) = chars.next() else {
                    return Err(anyhow!("双引号字符串转义未结束"));
                };
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    '0' => out.push('\0'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000c}'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            if let Some((_, h)) = chars.next() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex, 16) {
                            if let Some(decoded) = char::from_u32(code) {
                                out.push(decoded);
                            }
                        }
                    }
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    Err(anyhow!("双引号字符串未闭合"))
}

fn parse_single_quoted_prefix(s: &str) -> Result<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices().peekable();
    let Some((_, '\'')) = chars.next() else {
        return Err(anyhow!("无效的单引号字符串"));
    };
    while let Some((i, ch)) = chars.next() {
        if ch == '\'' {
            if let Some((_, '\'')) = chars.peek().copied() {
                chars.next();
                out.push('\'');
                continue;
            }
            return Ok((out, &s[i + 1..]));
        }
        out.push(ch);
    }
    Err(anyhow!("单引号字符串未闭合"))
}

fn parse_unquoted_scalar(s: &str) -> Value {
    match s {
        "" | "null" | "Null" | "NULL" | "~" => Value::Null,
        "true" | "True" | "TRUE" => Value::Bool(true),
        "false" | "False" | "FALSE" => Value::Bool(false),
        _ => {
            let digits_part = s.strip_prefix('-').or_else(|| s.strip_prefix('+')).unwrap_or(s);
            let is_leading_zero = digits_part.len() > 1 && digits_part.starts_with('0');
            if !is_leading_zero && !digits_part.is_empty() && digits_part.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(n) = s.parse::<i64>() {
                    return Value::Number(Number::from(n));
                }
            }
            if (s.contains('.') || s.contains('e') || s.contains('E')) && !s.ends_with('.') {
                if let Ok(f) = s.parse::<f64>() {
                    if f.is_finite() {
                        if let Some(num) = Number::from_f64(f) {
                            return Value::Number(num);
                        }
                    }
                }
            }
            Value::String(s.to_string())
        }
    }
}

const MAX_FLOW_DEPTH: usize = 64;

fn skip_flow_ws(rest: &mut &str) {
    *rest = rest.trim_start();
}

fn parse_flow_value(rest: &mut &str, depth: usize) -> Result<Value> {
    skip_flow_ws(rest);
    let Some(first) = rest.chars().next() else {
        return Ok(Value::Null);
    };
    match first {
        '[' => {
            if depth >= MAX_FLOW_DEPTH {
                return Err(anyhow!("YAML 行内数组嵌套深度超过上限 ({})", MAX_FLOW_DEPTH));
            }
            *rest = &rest[1..];
            let mut arr = Vec::new();
            loop {
                skip_flow_ws(rest);
                if rest.is_empty() {
                    return Err(anyhow!("YAML 行内数组未闭合"));
                }
                if let Some(after) = rest.strip_prefix(']') {
                    *rest = after;
                    break;
                }
                arr.push(parse_flow_value(rest, depth + 1)?);
                skip_flow_ws(rest);
                if let Some(after) = rest.strip_prefix(',') {
                    *rest = after;
                } else if let Some(after) = rest.strip_prefix(']') {
                    *rest = after;
                    break;
                } else {
                    return Err(anyhow!("YAML 行内数组语法错误"));
                }
            }
            Ok(Value::Array(arr))
        }
        '{' => {
            if depth >= MAX_FLOW_DEPTH {
                return Err(anyhow!("YAML 行内对象嵌套深度超过上限 ({})", MAX_FLOW_DEPTH));
            }
            *rest = &rest[1..];
            let mut map = Map::new();
            loop {
                skip_flow_ws(rest);
                if rest.is_empty() {
                    return Err(anyhow!("YAML 行内对象未闭合"));
                }
                if let Some(after) = rest.strip_prefix('}') {
                    *rest = after;
                    break;
                }
                let key = parse_flow_key(rest)?;
                skip_flow_ws(rest);
                let val = if let Some(after) = rest.strip_prefix(':') {
                    *rest = after;
                    skip_flow_ws(rest);
                    if rest.starts_with(',') || rest.starts_with('}') {
                        Value::Null
                    } else {
                        parse_flow_value(rest, depth + 1)?
                    }
                } else {
                    Value::Null
                };
                map.insert(key, val);
                skip_flow_ws(rest);
                if let Some(after) = rest.strip_prefix(',') {
                    *rest = after;
                } else if let Some(after) = rest.strip_prefix('}') {
                    *rest = after;
                    break;
                } else {
                    return Err(anyhow!("YAML 行内对象语法错误"));
                }
            }
            Ok(Value::Object(map))
        }
        '"' => {
            let (text, next) = parse_double_quoted_prefix(*rest)?;
            *rest = next;
            Ok(Value::String(text))
        }
        '\'' => {
            let (text, next) = parse_single_quoted_prefix(*rest)?;
            *rest = next;
            Ok(Value::String(text))
        }
        _ => {
            let end = rest.find([',', ']', '}']).unwrap_or(rest.len());
            let raw = &rest[..end];
            *rest = &rest[end..];
            Ok(parse_unquoted_scalar(raw.trim()))
        }
    }
}

fn parse_flow_key(rest: &mut &str) -> Result<String> {
    skip_flow_ws(rest);
    let Some(first) = rest.chars().next() else {
        return Err(anyhow!("YAML 行内对象键缺失"));
    };
    match first {
        '"' => {
            let (text, next) = parse_double_quoted_prefix(*rest)?;
            *rest = next;
            Ok(text)
        }
        '\'' => {
            let (text, next) = parse_single_quoted_prefix(*rest)?;
            *rest = next;
            Ok(text)
        }
        _ => {
            let mut end = rest.len();
            let mut iter = rest.char_indices().peekable();
            while let Some((i, ch)) = iter.next() {
                if ch == ':' {
                    let next = iter.peek().map(|&(_, c)| c);
                    if next.is_none() || next.is_some_and(|c| c.is_whitespace() || matches!(c, ',' | '}' | ']')) {
                        end = i;
                        break;
                    }
                    if next != Some('/') {
                        end = i;
                        break;
                    }
                }
                if matches!(ch, ',' | '}') {
                    end = i;
                    break;
                }
            }
            let raw = &rest[..end];
            *rest = &rest[end..];
            Ok(raw.trim().to_string())
        }
    }
}

pub fn parse_imported_collection(raw: &str) -> Result<ImportedCollection> {
    let doc = parse_spec_text(raw)?;
    let Some(obj) = doc.as_object() else {
        return Err(anyhow!("不支持的接口文档格式：根节点必须是对象"));
    };
    if obj.get("openapi").and_then(Value::as_str).is_some() {
        parse_openapi_like(&doc, "openapi3")
    } else if obj.get("swagger").and_then(Value::as_str).is_some() {
        parse_openapi_like(&doc, "swagger2")
    } else if obj.get("item").and_then(Value::as_array).is_some()
        && obj.get("info").and_then(Value::as_object).is_some()
    {
        parse_postman_collection(&doc)
    } else {
        Err(anyhow!(
            "无法识别的接口文档格式：仅支持 OpenAPI 3.0/3.1、Swagger 2.0、Postman Collection v2.1"
        ))
    }
}

fn parse_openapi_like(doc: &Value, format: &str) -> Result<ImportedCollection> {
    let is_oas3 = format == "openapi3";
    let title = doc
        .pointer("/info/title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let base_url = if is_oas3 {
        resolve_oas3_base_url(doc)
    } else {
        resolve_swagger2_base_url(doc)
    };
    let security_schemes = if is_oas3 {
        doc.pointer("/components/securitySchemes").and_then(Value::as_object)
    } else {
        doc.get("securityDefinitions").and_then(Value::as_object)
    };
    let global_security = doc.get("security").and_then(Value::as_array);
    let global_consumes: Vec<String> = doc
        .get("consumes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default();

    let mut folders = Vec::new();
    let mut folder_seen = HashSet::new();
    let mut requests = Vec::new();
    let methods = ["get", "post", "put", "patch", "delete", "head", "options"];

    if let Some(paths) = doc.get("paths").and_then(Value::as_object) {
        for (raw_path, path_item) in paths {
            let Some(path_obj) = path_item.as_object() else {
                continue;
            };
            let path_params = path_obj.get("parameters").and_then(Value::as_array);
            for verb in methods {
                let Some(op) = path_obj.get(verb).and_then(Value::as_object) else {
                    continue;
                };
                let method_upper = verb.to_ascii_uppercase();
                let folder = op
                    .get("tags")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(Value::as_str)
                    .map(normalize_folder_path)
                    .unwrap_or_default();
                record_folder(&mut folders, &mut folder_seen, &folder);

                let name = op
                    .get("summary")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        op.get("operationId")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                    })
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("{} {}", method_upper, raw_path));

                let url = build_openapi_url(&base_url, raw_path);
                let merged_params = merge_openapi_parameters(
                    doc,
                    path_params,
                    op.get("parameters").and_then(Value::as_array),
                );

                let mut params = Vec::new();
                let mut headers = Vec::new();
                let mut swagger_body_schema: Option<&Value> = None;
                let mut swagger_body_example: Option<&Value> = None;
                let mut swagger_form_items = Vec::new();
                let mut swagger_has_file = false;

                for param in &merged_params {
                    let location = param.get("in").and_then(Value::as_str).unwrap_or("");
                    let key = param
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let description = param
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    match location {
                        "query" if !key.is_empty() => {
                            params.push(KeyValueItem {
                                id: new_kv_id(),
                                enabled: true,
                                key,
                                value: extract_param_value(param),
                                description,
                            });
                        }
                        "header" if !key.is_empty() => {
                            headers.push(KeyValueItem {
                                id: new_kv_id(),
                                enabled: true,
                                key,
                                value: extract_param_value(param),
                                description,
                            });
                        }
                        "body" if !is_oas3 => {
                            swagger_body_schema = param.get("schema");
                            swagger_body_example = param.get("x-example").or_else(|| param.get("example"));
                        }
                        "formData" if !is_oas3 && !key.is_empty() => {
                            if param.get("type").and_then(Value::as_str) == Some("file") {
                                swagger_has_file = true;
                            }
                            swagger_form_items.push(KeyValueItem {
                                id: new_kv_id(),
                                enabled: true,
                                key,
                                value: extract_param_value(param),
                                description,
                            });
                        }
                        _ => {}
                    }
                }

                let mut body_mode = "none".to_string();
                let mut body_text = String::new();
                let mut body_form = Vec::new();

                if is_oas3 {
                    if let Some(rb) = op.get("requestBody") {
                        let resolved_rb = resolve_ref_value(doc, rb);
                        if let Some(content) = resolved_rb.get("content").and_then(Value::as_object) {
                            let json_media = content.get("application/json").or_else(|| {
                                content
                                    .iter()
                                    .find(|(k, _)| k.to_ascii_lowercase().contains("json"))
                                    .map(|(_, v)| v)
                            });
                            if let Some(media) = json_media {
                                body_mode = "json".to_string();
                                body_text = extract_media_json_sample(doc, media);
                            } else if let Some(media) = content.get("application/x-www-form-urlencoded") {
                                body_mode = "urlencoded".to_string();
                                body_form = extract_schema_form_items(doc, media.get("schema"));
                            } else if let Some(media) = content.get("multipart/form-data") {
                                body_mode = "formdata".to_string();
                                body_form = extract_schema_form_items(doc, media.get("schema"));
                            } else if let Some((_, media)) = content.iter().next() {
                                if let Some(ex) = extract_media_example(media) {
                                    body_mode = "raw".to_string();
                                    body_text = value_to_string(ex);
                                }
                            }
                        }
                    }
                } else if let Some(ex) = swagger_body_example {
                    body_mode = "json".to_string();
                    body_text = serde_json::to_string_pretty(ex).unwrap_or_default();
                } else if let Some(schema) = swagger_body_schema {
                    body_mode = "json".to_string();
                    let mut visited = HashSet::new();
                    let sample = synthesize_schema_value(doc, schema, &mut visited, 0);
                    body_text = serde_json::to_string_pretty(&sample).unwrap_or_default();
                } else if !swagger_form_items.is_empty() {
                    let op_consumes: Vec<String> = op
                        .get("consumes")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.to_ascii_lowercase())
                                .collect()
                        })
                        .unwrap_or_default();
                    let consumes = if op_consumes.is_empty() {
                        &global_consumes
                    } else {
                        &op_consumes
                    };
                    let is_multipart = swagger_has_file
                        || consumes.iter().any(|c| c.contains("multipart/form-data"));
                    body_mode = if is_multipart {
                        "formdata".to_string()
                    } else {
                        "urlencoded".to_string()
                    };
                    body_form = swagger_form_items;
                }

                let auth = resolve_openapi_auth(
                    op.get("security").and_then(Value::as_array),
                    global_security,
                    security_schemes,
                );

                let mut spec = ApiRequestSpec::default_with_id(new_req_id(), name);
                spec.folder = folder;
                spec.method = method_upper.clone();
                spec.url = url;
                spec.params = params;
                spec.headers = headers;
                spec.body_mode = body_mode;
                spec.body_text = body_text;
                spec.body_form = body_form;
                spec.auth = auth;
                spec.source_key = Some(format!("{} {}", method_upper, raw_path));
                requests.push(spec);
            }
        }
    }

    Ok(ImportedCollection {
        detected_format: format.to_string(),
        title,
        base_url,
        folders,
        requests,
    })
}

fn resolve_oas3_base_url(doc: &Value) -> String {
    let Some(server) = doc
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    else {
        return String::new();
    };
    let Some(raw_url) = server.get("url").and_then(Value::as_str) else {
        return String::new();
    };
    let mut url = raw_url.trim().to_string();
    if let Some(vars) = server.get("variables").and_then(Value::as_object) {
        for (k, v) in vars {
            let replacement = v
                .get("default")
                .and_then(Value::as_str)
                .or_else(|| {
                    v.get("enum")
                        .and_then(Value::as_array)
                        .and_then(|e| e.first())
                        .and_then(Value::as_str)
                })
                .unwrap_or("");
            let needle = format!("{{{}}}", k);
            url = url.replace(&needle, replacement);
        }
    }
    url.trim_end_matches('/').to_string()
}

fn resolve_swagger2_base_url(doc: &Value) -> String {
    let host = doc.get("host").and_then(Value::as_str).unwrap_or("").trim();
    if host.is_empty() {
        return String::new();
    }
    let scheme = doc
        .get("schemes")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .unwrap_or("https")
        .trim();
    let raw_base_path = doc.get("basePath").and_then(Value::as_str).unwrap_or("").trim();
    let base_path = if raw_base_path.is_empty() || raw_base_path == "/" {
        String::new()
    } else if raw_base_path.starts_with('/') {
        raw_base_path.trim_end_matches('/').to_string()
    } else {
        format!("/{}", raw_base_path.trim_end_matches('/'))
    };
    format!("{}://{}{}", scheme, host.trim_end_matches('/'), base_path)
}

fn build_openapi_url(base_url: &str, raw_path: &str) -> String {
    let trimmed = raw_path.trim();
    let converted = convert_single_braces_to_env(trimmed);
    if converted.starts_with("http://") || converted.starts_with("https://") {
        return converted;
    }
    if !base_url.is_empty() || converted.starts_with('/') {
        let suffix = if converted.starts_with('/') {
            converted
        } else {
            format!("/{}", converted)
        };
        format!("{{{{inputs.env.baseUrl}}}}{}", suffix)
    } else {
        converted
    }
}

fn convert_single_braces_to_env(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some(rel_end) = input[i + 2..].find("}}") {
                out.push_str(&input[i..i + 2 + rel_end + 2]);
                i += 2 + rel_end + 2;
                continue;
            }
        }
        if bytes[i] == b'{' {
            if let Some(rel_end) = input[i + 1..].find('}') {
                let name = input[i + 1..i + 1 + rel_end].trim();
                if !name.is_empty() && !name.contains('{') && !name.contains(' ') {
                    out.push_str("{{inputs.env.");
                    out.push_str(name);
                    out.push_str("}}");
                    i += rel_end + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn merge_openapi_parameters(
    doc: &Value,
    path_params: Option<&Vec<Value>>,
    op_params: Option<&Vec<Value>>,
) -> Vec<Value> {
    let mut merged: Vec<Value> = Vec::new();
    let mut index_by_key: HashMap<(String, String), usize> = HashMap::new();
    for src in [path_params, op_params].into_iter().flatten() {
        for item in src {
            let resolved = resolve_ref_value(doc, item);
            let loc = resolved
                .get("in")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let name = resolved
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let key = (loc, name);
            if !key.1.is_empty() {
                if let Some(&pos) = index_by_key.get(&key) {
                    merged[pos] = resolved;
                    continue;
                }
                index_by_key.insert(key, merged.len());
            }
            merged.push(resolved);
        }
    }
    merged
}

fn resolve_ref_value(doc: &Value, value: &Value) -> Value {
    let mut current = value;
    for _ in 0..8 {
        let Some(ref_str) = current.get("$ref").and_then(Value::as_str) else {
            break;
        };
        let Some(target) = resolve_json_pointer(doc, ref_str) else {
            break;
        };
        current = target;
    }
    current.clone()
}

fn resolve_json_pointer<'a>(doc: &'a Value, pointer: &str) -> Option<&'a Value> {
    let path = pointer.strip_prefix("#/")?;
    let mut cur = doc;
    for seg in path.split('/') {
        let decoded = seg.replace("~1", "/").replace("~0", "~");
        cur = cur.get(&decoded)?;
    }
    Some(cur)
}

fn extract_param_value(param: &Value) -> String {
    if let Some(v) = param.get("example") {
        return value_to_string(v);
    }
    if let Some(v) = first_examples_value(param.get("examples")) {
        return value_to_string(v);
    }
    if let Some(v) = param.pointer("/schema/example") {
        return value_to_string(v);
    }
    if let Some(v) = param.pointer("/schema/default") {
        return value_to_string(v);
    }
    if let Some(v) = param.get("default") {
        return value_to_string(v);
    }
    if let Some(v) = param.pointer("/schema/enum/0") {
        return value_to_string(v);
    }
    if let Some(v) = param.pointer("/enum/0") {
        return value_to_string(v);
    }
    String::new()
}

fn first_examples_value(examples: Option<&Value>) -> Option<&Value> {
    let map = examples?.as_object()?;
    map.values().find_map(|entry| entry.get("value"))
}

fn extract_media_example(media: &Value) -> Option<&Value> {
    media
        .get("example")
        .or_else(|| first_examples_value(media.get("examples")))
}

fn extract_media_json_sample(doc: &Value, media: &Value) -> String {
    if let Some(ex) = extract_media_example(media) {
        return serde_json::to_string_pretty(ex).unwrap_or_default();
    }
    if let Some(schema) = media.get("schema") {
        let mut visited = HashSet::new();
        let sample = synthesize_schema_value(doc, schema, &mut visited, 0);
        return serde_json::to_string_pretty(&sample).unwrap_or_default();
    }
    String::new()
}

fn extract_schema_form_items(doc: &Value, schema: Option<&Value>) -> Vec<KeyValueItem> {
    let Some(schema) = schema else {
        return Vec::new();
    };
    let resolved = resolve_ref_value(doc, schema);
    let Some(props) = resolved.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut visited = HashSet::new();
    let mut items = Vec::new();
    for (k, prop) in props {
        let prop_resolved = resolve_ref_value(doc, prop);
        let description = prop_resolved
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let value = if prop_resolved.get("format").and_then(Value::as_str) == Some("binary") {
            String::new()
        } else {
            let sample = synthesize_schema_value(doc, prop, &mut visited, 1);
            value_to_string(&sample)
        };
        items.push(KeyValueItem {
            id: new_kv_id(),
            enabled: true,
            key: k.clone(),
            value,
            description,
        });
    }
    items
}

fn synthesize_schema_value(
    doc: &Value,
    schema: &Value,
    visited: &mut HashSet<String>,
    depth: usize,
) -> Value {
    if depth > 5 {
        return Value::Null;
    }
    let Some(obj) = schema.as_object() else {
        return Value::Null;
    };
    if let Some(ref_str) = obj.get("$ref").and_then(Value::as_str) {
        if !visited.insert(ref_str.to_string()) {
            return Value::Object(Map::new());
        }
        let result = resolve_json_pointer(doc, ref_str)
            .map(|target| synthesize_schema_value(doc, target, visited, depth + 1))
            .unwrap_or_else(|| Value::Object(Map::new()));
        visited.remove(ref_str);
        return result;
    }
    if let Some(ex) = obj.get("example") {
        return ex.clone();
    }
    if let Some(def) = obj.get("default") {
        return def.clone();
    }
    if let Some(first_enum) = obj
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    {
        return first_enum.clone();
    }
    if let Some(all_of) = obj.get("allOf").and_then(Value::as_array) {
        let mut merged = Map::new();
        for sub in all_of {
            if let Value::Object(part) = synthesize_schema_value(doc, sub, visited, depth + 1) {
                for (k, v) in part {
                    merged.insert(k, v);
                }
            }
        }
        return Value::Object(merged);
    }
    for comb in ["oneOf", "anyOf"] {
        if let Some(alts) = obj.get(comb).and_then(Value::as_array) {
            if let Some(chosen) = alts
                .iter()
                .find(|s| s.get("type").and_then(Value::as_str) != Some("null"))
                .or_else(|| alts.first())
            {
                return synthesize_schema_value(doc, chosen, visited, depth + 1);
            }
        }
    }
    let schema_type = match obj.get("type") {
        Some(Value::String(s)) => Some(s.as_str()),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .find(|s| *s != "null"),
        _ => None,
    };
    if schema_type == Some("object") || obj.contains_key("properties") {
        let mut out = Map::new();
        if let Some(props) = obj.get("properties").and_then(Value::as_object) {
            for (k, prop) in props {
                out.insert(k.clone(), synthesize_schema_value(doc, prop, visited, depth + 1));
            }
        } else if let Some(addl) = obj.get("additionalProperties").filter(|v| v.is_object()) {
            out.insert("key".to_string(), synthesize_schema_value(doc, addl, visited, depth + 1));
        }
        return Value::Object(out);
    }
    match schema_type {
        Some("array") => {
            if let Some(items) = obj.get("items") {
                Value::Array(vec![synthesize_schema_value(doc, items, visited, depth + 1)])
            } else {
                Value::Array(Vec::new())
            }
        }
        Some("string") => {
            let sample = match obj.get("format").and_then(Value::as_str) {
                Some("date-time") => "2026-01-01T00:00:00Z",
                Some("date") => "2026-01-01",
                Some("email") => "user@example.com",
                Some("uuid") => "00000000-0000-0000-0000-000000000000",
                Some("uri") | Some("url") => "https://example.com",
                _ => "",
            };
            Value::String(sample.to_string())
        }
        Some("integer") => Value::Number(Number::from(0)),
        Some("number") => Number::from_f64(0.0).map(Value::Number).unwrap_or(Value::Null),
        Some("boolean") => Value::Bool(false),
        _ => Value::Null,
    }
}

fn resolve_openapi_auth(
    op_security: Option<&Vec<Value>>,
    global_security: Option<&Vec<Value>>,
    schemes: Option<&Map<String, Value>>,
) -> AuthConfig {
    let Some(schemes) = schemes else {
        return AuthConfig::default();
    };
    if let Some(op_sec) = op_security {
        if op_sec.is_empty() {
            return AuthConfig::default();
        }
        return build_auth_from_security_list(op_sec, schemes).unwrap_or_default();
    }
    if let Some(global_sec) = global_security {
        if build_auth_from_security_list(global_sec, schemes).is_some() {
            return AuthConfig::inherit();
        }
    }
    AuthConfig::default()
}

fn build_auth_from_security_list(
    sec_list: &[Value],
    schemes: &Map<String, Value>,
) -> Option<AuthConfig> {
    for req in sec_list {
        let Some(req_obj) = req.as_object() else {
            continue;
        };
        for scheme_name in req_obj.keys() {
            let Some(scheme) = schemes.get(scheme_name).and_then(Value::as_object) else {
                continue;
            };
            let kind = scheme
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            match kind.as_str() {
                "http" => {
                    let http_scheme = scheme
                        .get("scheme")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if http_scheme == "bearer" {
                        return Some(AuthConfig {
                            kind: "bearer".to_string(),
                            token: "{{inputs.env.token}}".to_string(),
                            ..AuthConfig::default()
                        });
                    }
                    if http_scheme == "basic" {
                        return Some(AuthConfig {
                            kind: "basic".to_string(),
                            username: "{{inputs.env.username}}".to_string(),
                            password: "{{inputs.env.password}}".to_string(),
                            ..AuthConfig::default()
                        });
                    }
                }
                "basic" => {
                    return Some(AuthConfig {
                        kind: "basic".to_string(),
                        username: "{{inputs.env.username}}".to_string(),
                        password: "{{inputs.env.password}}".to_string(),
                        ..AuthConfig::default()
                    });
                }
                "apikey" => {
                    let api_key_name = scheme
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("X-API-Key")
                        .to_string();
                    let api_key_in = match scheme.get("in").and_then(Value::as_str) {
                        Some("query") => "query".to_string(),
                        _ => "header".to_string(),
                    };
                    return Some(AuthConfig {
                        kind: "apikey".to_string(),
                        api_key_name,
                        api_key_value: "{{inputs.env.apiKey}}".to_string(),
                        api_key_in,
                        ..AuthConfig::default()
                    });
                }
                _ => {}
            }
        }
    }
    None
}

fn parse_postman_collection(doc: &Value) -> Result<ImportedCollection> {
    let title = doc
        .pointer("/info/name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let base_url = doc
        .get("variable")
        .and_then(Value::as_array)
        .and_then(|vars| {
            vars.iter().find_map(|v| {
                let key = v.get("key").and_then(Value::as_str)?;
                if key.eq_ignore_ascii_case("baseUrl") || key.eq_ignore_ascii_case("base_url") {
                    v.get("value")
                        .map(value_to_string)
                        .map(|s| s.trim().trim_end_matches('/').to_string())
                } else {
                    None
                }
            })
        })
        .unwrap_or_default();
    let has_root_auth = doc
        .get("auth")
        .and_then(Value::as_object)
        .and_then(|a| a.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|t| t != "noauth");
    let mut folders = Vec::new();
    let mut folder_seen = HashSet::new();
    let mut requests = Vec::new();
    if let Some(items) = doc.get("item").and_then(Value::as_array) {
        walk_postman_items(items, "", has_root_auth, &mut folders, &mut folder_seen, &mut requests);
    }
    Ok(ImportedCollection {
        detected_format: "postman".to_string(),
        title,
        base_url,
        folders,
        requests,
    })
}

fn walk_postman_items(
    items: &[Value],
    current_folder: &str,
    has_root_auth: bool,
    folders: &mut Vec<String>,
    folder_seen: &mut HashSet<String>,
    requests: &mut Vec<ApiRequestSpec>,
) {
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let item_name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if let Some(children) = obj.get("item").and_then(Value::as_array) {
            let next_folder = if current_folder.is_empty() {
                normalize_folder_path(item_name)
            } else {
                normalize_folder_path(&format!("{}/{}", current_folder, item_name))
            };
            record_folder(folders, folder_seen, &next_folder);
            walk_postman_items(children, &next_folder, has_root_auth, folders, folder_seen, requests);
            continue;
        }
        let Some(req) = obj.get("request").and_then(Value::as_object) else {
            continue;
        };
        let method = req
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("GET")
            .trim()
            .to_ascii_uppercase();
        let (url, mut params) = parse_postman_url(req.get("url"));
        let headers = req
            .get("header")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|h| {
                        let key = h.get("key").and_then(Value::as_str)?.trim().to_string();
                        if key.is_empty() {
                            return None;
                        }
                        let enabled = !h.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                        let value = h.get("value").map(value_to_string).unwrap_or_default();
                        let description = extract_text_field(h.get("description"));
                        Some(KeyValueItem {
                            id: new_kv_id(),
                            enabled,
                            key,
                            value,
                            description,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if params.is_empty() {
            params = extract_query_from_url(&url);
        }
        let (body_mode, body_text, body_form) = parse_postman_body(req.get("body"));
        let auth = match req.get("auth") {
            Some(a) => parse_postman_auth(a),
            None if has_root_auth => AuthConfig::inherit(),
            None => AuthConfig::default(),
        };
        let normalized_path = path_after_baseurl(&url);
        let name = if item_name.is_empty() {
            format!("{} {}", method, normalized_path)
        } else {
            item_name.to_string()
        };
        let mut spec = ApiRequestSpec::default_with_id(new_req_id(), name);
        spec.folder = normalize_folder_path(current_folder);
        spec.method = method.clone();
        spec.url = strip_url_query(&url);
        spec.params = params;
        spec.headers = headers;
        spec.body_mode = body_mode;
        spec.body_text = body_text;
        spec.body_form = body_form;
        spec.auth = auth;
        spec.source_key = Some(format!("{} {}", method, normalized_path));
        requests.push(spec);
    }
}

fn parse_postman_url(val: Option<&Value>) -> (String, Vec<KeyValueItem>) {
    let Some(val) = val else {
        return (String::new(), Vec::new());
    };
    if let Some(s) = val.as_str() {
        return (convert_postman_url_vars(s.trim()), Vec::new());
    }
    let Some(obj) = val.as_object() else {
        return (String::new(), Vec::new());
    };
    let raw = obj
        .get("raw")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| {
            let protocol = obj
                .get("protocol")
                .and_then(Value::as_str)
                .map(|p| format!("{}://", p))
                .unwrap_or_default();
            let host = match obj.get("host") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("."),
                _ => String::new(),
            };
            let port = obj
                .get("port")
                .map(value_to_string)
                .filter(|p| !p.is_empty())
                .map(|p| format!(":{}", p))
                .unwrap_or_default();
            let path = match obj.get("path") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("/"),
                _ => String::new(),
            };
            let path_part = if path.is_empty() {
                String::new()
            } else if path.starts_with('/') {
                path
            } else {
                format!("/{}", path)
            };
            format!("{}{}{}{}", protocol, host, port, path_part)
        });
    let params = obj
        .get("query")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|q| {
                    let key = q.get("key").and_then(Value::as_str)?.trim().to_string();
                    if key.is_empty() {
                        return None;
                    }
                    let enabled = !q.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                    let value = q.get("value").map(value_to_string).unwrap_or_default();
                    let description = extract_text_field(q.get("description"));
                    Some(KeyValueItem {
                        id: new_kv_id(),
                        enabled,
                        key,
                        value,
                        description,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    (convert_postman_url_vars(&raw), params)
}

fn convert_postman_url_vars(raw: &str) -> String {
    let mut after_mustache = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("{{") {
        after_mustache.push_str(&rest[..start]);
        if let Some(end_rel) = rest[start + 2..].find("}}") {
            let inner = rest[start + 2..start + 2 + end_rel].trim();
            if inner.eq_ignore_ascii_case("base_url") || inner.eq_ignore_ascii_case("baseUrl") {
                after_mustache.push_str("{{inputs.env.baseUrl}}");
            } else if !inner.is_empty() && !inner.contains('.') {
                after_mustache.push_str("{{inputs.env.");
                after_mustache.push_str(inner);
                after_mustache.push_str("}}");
            } else {
                after_mustache.push_str(&rest[start..start + 2 + end_rel + 2]);
            }
            rest = &rest[start + 2 + end_rel + 2..];
        } else {
            after_mustache.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    after_mustache.push_str(rest);
    convert_colon_path_params(&after_mustache)
}

fn convert_colon_path_params(url: &str) -> String {
    let (base, suffix) = match url.find(|c| c == '?' || c == '#') {
        Some(pos) => (&url[..pos], &url[pos..]),
        None => (url, ""),
    };
    let bytes = base.as_bytes();
    let mut out = String::with_capacity(url.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b':' && i > 0 && bytes[i - 1] == b'/' {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j].is_ascii_alphabetic() || bytes[j] == b'_') {
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                if j == bytes.len() || bytes[j] == b'/' {
                    out.push_str("{{inputs.env.");
                    out.push_str(&base[i + 1..j]);
                    out.push_str("}}");
                    i = j;
                    continue;
                }
            }
        }
        let ch = base[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out.push_str(suffix);
    out
}

fn strip_url_query(url: &str) -> String {
    match url.find('?') {
        Some(pos) => url[..pos].to_string(),
        None => url.to_string(),
    }
}

fn extract_query_from_url(url: &str) -> Vec<KeyValueItem> {
    let Some(q_start) = url.find('?') else {
        return Vec::new();
    };
    let q_end = url[q_start + 1..]
        .find('#')
        .map(|rel| q_start + 1 + rel)
        .unwrap_or(url.len());
    let query = &url[q_start + 1..q_end];
    query
        .split('&')
        .filter_map(|pair| {
            let pair = pair.trim();
            if pair.is_empty() {
                return None;
            }
            let (k, v) = match pair.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                None => (pair, ""),
            };
            if k.is_empty() {
                return None;
            }
            Some(KeyValueItem {
                id: new_kv_id(),
                enabled: true,
                key: k.to_string(),
                value: v.to_string(),
                description: String::new(),
            })
        })
        .collect()
}

fn parse_postman_body(body: Option<&Value>) -> (String, String, Vec<KeyValueItem>) {
    let Some(obj) = body.and_then(Value::as_object) else {
        return ("none".to_string(), String::new(), Vec::new());
    };
    let mode = obj.get("mode").and_then(Value::as_str).unwrap_or("");
    match mode {
        "raw" => {
            let raw = obj.get("raw").and_then(Value::as_str).unwrap_or("");
            if raw.trim().is_empty() {
                return ("none".to_string(), String::new(), Vec::new());
            }
            let lang = obj
                .get("options")
                .and_then(|v| v.pointer("/raw/language"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let is_json = lang.eq_ignore_ascii_case("json")
                || ((raw.trim_start().starts_with('{') || raw.trim_start().starts_with('['))
                    && serde_json::from_str::<Value>(raw).is_ok());
            if is_json {
                ("json".to_string(), raw.to_string(), Vec::new())
            } else {
                ("raw".to_string(), raw.to_string(), Vec::new())
            }
        }
        "urlencoded" => {
            let items = parse_postman_form_items(obj.get("urlencoded"));
            ("urlencoded".to_string(), String::new(), items)
        }
        "formdata" => {
            let items = parse_postman_form_items(obj.get("formdata"));
            ("formdata".to_string(), String::new(), items)
        }
        _ => ("none".to_string(), String::new(), Vec::new()),
    }
}

fn parse_postman_form_items(arr: Option<&Value>) -> Vec<KeyValueItem> {
    arr.and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let key = item.get("key").and_then(Value::as_str)?.trim().to_string();
                    if key.is_empty() {
                        return None;
                    }
                    let enabled = !item.get("disabled").and_then(Value::as_bool).unwrap_or(false);
                    let value = if item.get("type").and_then(Value::as_str) == Some("file") {
                        String::new()
                    } else {
                        item.get("value").map(value_to_string).unwrap_or_default()
                    };
                    let description = extract_text_field(item.get("description"));
                    Some(KeyValueItem {
                        id: new_kv_id(),
                        enabled,
                        key,
                        value,
                        description,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_postman_auth(auth: &Value) -> AuthConfig {
    let Some(obj) = auth.as_object() else {
        return AuthConfig::default();
    };
    let auth_type = obj.get("type").and_then(Value::as_str).unwrap_or("noauth");
    match auth_type {
        "bearer" => AuthConfig {
            kind: "bearer".to_string(),
            token: postman_auth_field(obj.get("bearer"), "token"),
            ..AuthConfig::default()
        },
        "basic" => AuthConfig {
            kind: "basic".to_string(),
            username: postman_auth_field(obj.get("basic"), "username"),
            password: postman_auth_field(obj.get("basic"), "password"),
            ..AuthConfig::default()
        },
        "apikey" => {
            let location = postman_auth_field(obj.get("apikey"), "in");
            AuthConfig {
                kind: "apikey".to_string(),
                api_key_name: postman_auth_field(obj.get("apikey"), "key"),
                api_key_value: postman_auth_field(obj.get("apikey"), "value"),
                api_key_in: if location == "query" {
                    "query".to_string()
                } else {
                    "header".to_string()
                },
                ..AuthConfig::default()
            }
        }
        _ => AuthConfig::default(),
    }
}

fn postman_auth_field(entries: Option<&Value>, target_key: &str) -> String {
    entries
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter().find_map(|entry| {
                let k = entry.get("key").and_then(Value::as_str)?;
                if k == target_key {
                    entry.get("value").map(value_to_string)
                } else {
                    None
                }
            })
        })
        .unwrap_or_default()
}

fn extract_text_field(val: Option<&Value>) -> String {
    match val {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Object(obj)) => obj
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
        _ => String::new(),
    }
}

fn value_to_string(val: &Value) -> String {
    match val {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn record_folder(folders: &mut Vec<String>, seen: &mut HashSet<String>, folder: &str) {
    for prefix in expand_folder_prefixes(folder) {
        if seen.insert(prefix.clone()) {
            folders.push(prefix);
        }
    }
}

fn new_req_id() -> String {
    format!("req-{}", Uuid::new_v4())
}

fn new_kv_id() -> String {
    format!("kv-{}", Uuid::new_v4())
}

fn path_after_baseurl(url: &str) -> String {
    let without_query = url
        .split('?')
        .next()
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("")
        .trim();
    if without_query.is_empty() {
        return String::new();
    }
    let stripped = if let Some(rest) = without_query.strip_prefix("{{inputs.env.baseUrl}}") {
        rest
    } else if let Some(rest) = without_query.strip_prefix("{{baseUrl}}") {
        rest
    } else if let Some(pos) = without_query.find("://") {
        let after_scheme = &without_query[pos + 3..];
        match after_scheme.find('/') {
            Some(slash) => &after_scheme[slash..],
            None => "/",
        }
    } else {
        without_query
    };
    let normalized = normalize_env_placeholders_to_braces(stripped);
    let trimmed = normalized.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{}", trimmed)
    }
}

fn normalize_env_placeholders_to_braces(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(start) = rest.find("{{inputs.env.") {
        out.push_str(&rest[..start]);
        let after_prefix = &rest[start + "{{inputs.env.".len()..];
        if let Some(end_rel) = after_prefix.find("}}") {
            let name = after_prefix[..end_rel].trim();
            out.push('{');
            out.push_str(name);
            out.push('}');
            rest = &after_prefix[end_rel + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

pub fn merge_imported_spec(
    project: &mut TestProject,
    imported: ImportedCollection,
    mode: &str,
    update_base_url: bool,
) -> ImportSummary {
    let total_parsed = imported.requests.len();
    let mut folder_seen: HashSet<String> = project
        .api_folders
        .iter()
        .map(|f| normalize_folder_path(f))
        .filter(|f| !f.is_empty())
        .collect();
    let mut folders_added = 0usize;
    for raw_folder in imported
        .folders
        .iter()
        .chain(imported.requests.iter().map(|r| &r.folder))
    {
        for prefix in expand_folder_prefixes(raw_folder) {
            if folder_seen.insert(prefix.clone()) {
                project.api_folders.push(prefix);
                folders_added += 1;
            }
        }
    }

    if update_base_url && !imported.base_url.is_empty() {
        let active_id = project.active_environment_id.clone();
        let target_env = active_id
            .as_deref()
            .and_then(|id| project.environments.iter().position(|e| e.id == id))
            .or_else(|| (!project.environments.is_empty()).then_some(0));
        if let Some(env_idx) = target_env {
            let env = &mut project.environments[env_idx];
            if let Some(var) = env.variables.iter_mut().find(|v| v.key == "baseUrl") {
                var.value = imported.base_url.clone();
                var.enabled = true;
            } else {
                env.variables.push(KeyValueItem {
                    id: new_kv_id(),
                    enabled: true,
                    key: "baseUrl".to_string(),
                    value: imported.base_url.clone(),
                    description: "自动导入的接口基础地址".to_string(),
                });
            }
        }
    }

    let mut added = 0usize;
    let mut updated = 0usize;
    let mut unchanged = 0usize;

    if mode == "incremental" {
        for incoming in imported.requests {
            let match_idx = find_matching_request(&project.requests, &incoming);
            if let Some(idx) = match_idx {
                let existing = &mut project.requests[idx];
                let mut changed = false;

                if existing.auth.kind == "none" && incoming.auth.kind == "inherit" {
                    existing.auth = AuthConfig::inherit();
                    changed = true;
                }

                if merge_kv_items(&mut existing.params, &incoming.params, false) {
                    changed = true;
                }
                if merge_kv_items(&mut existing.headers, &incoming.headers, true) {
                    changed = true;
                }

                let norm_folder = normalize_folder_path(&incoming.folder);
                if !norm_folder.is_empty() && existing.folder != norm_folder {
                    existing.folder = norm_folder;
                    changed = true;
                }

                if incoming.source_key.is_some() && existing.source_key != incoming.source_key {
                    existing.source_key = incoming.source_key.clone();
                    changed = true;
                }

                if existing.body_mode == "json" && incoming.body_mode == "json" {
                    if existing.body_text.trim().is_empty() && !incoming.body_text.trim().is_empty() {
                        existing.body_text = incoming.body_text.clone();
                        changed = true;
                    } else if let Some(merged_json) =
                        merge_json_object_fields(&existing.body_text, &incoming.body_text)
                    {
                        existing.body_text = merged_json;
                        changed = true;
                    }
                }

                if changed {
                    updated += 1;
                } else {
                    unchanged += 1;
                }
            } else {
                let mut created = incoming;
                created.id = new_req_id();
                created.folder = normalize_folder_path(&created.folder);
                project.requests.push(created);
                added += 1;
            }
        }
    } else {
        for mut incoming in imported.requests {
            incoming.id = new_req_id();
            incoming.folder = normalize_folder_path(&incoming.folder);
            project.requests.push(incoming);
            added += 1;
        }
    }

    ImportSummary {
        detected_format: imported.detected_format,
        title: imported.title,
        base_url: imported.base_url,
        added,
        updated,
        unchanged,
        total_parsed,
        folders_added,
    }
}

fn find_matching_request(existing: &[ApiRequestSpec], incoming: &ApiRequestSpec) -> Option<usize> {
    if let Some(ref key) = incoming.source_key {
        if let Some(idx) = existing
            .iter()
            .position(|r| r.source_key.as_deref() == Some(key.as_str()))
        {
            return Some(idx);
        }
    }
    let inc_method = incoming.method.to_ascii_uppercase();
    let inc_path = path_after_baseurl(&incoming.url);
    existing.iter().position(|r| {
        r.method.to_ascii_uppercase() == inc_method && path_after_baseurl(&r.url) == inc_path
    })
}

fn merge_kv_items(existing: &mut Vec<KeyValueItem>, incoming: &[KeyValueItem], case_insensitive: bool) -> bool {
    let mut changed = false;
    for item in incoming {
        let key_match = existing.iter_mut().find(|ex| {
            if case_insensitive {
                ex.key.eq_ignore_ascii_case(&item.key)
            } else {
                ex.key == item.key
            }
        });
        if let Some(ex) = key_match {
            if ex.description.trim().is_empty() && !item.description.trim().is_empty() {
                ex.description = item.description.clone();
                changed = true;
            }
        } else {
            let mut appended = item.clone();
            appended.id = new_kv_id();
            existing.push(appended);
            changed = true;
        }
    }
    changed
}

fn merge_json_object_fields(existing_raw: &str, incoming_raw: &str) -> Option<String> {
    let mut ex_val: Value = serde_json::from_str(existing_raw).ok()?;
    let inc_val: Value = serde_json::from_str(incoming_raw).ok()?;
    let ex_obj = ex_val.as_object_mut()?;
    let inc_obj = inc_val.as_object()?;
    let mut added_any = false;
    for (k, v) in inc_obj {
        if !ex_obj.contains_key(k) {
            ex_obj.insert(k.clone(), v.clone());
            added_any = true;
        }
    }
    if added_any {
        serde_json::to_string_pretty(&ex_val).ok()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AssertionRule, ResponseExtractor};

    #[test]
    fn parses_openapi3_json_with_refs_params_and_global_bearer() {
        let raw = r##"{
            "openapi": "3.0.3",
            "info": { "title": "Orders API" },
            "servers": [{
                "url": "https://{host}/v1/",
                "variables": { "host": { "default": "api.example.com" } }
            }],
            "security": [{ "bearerAuth": [] }],
            "paths": {
                "/orders/{orderId}": {
                    "parameters": [
                        { "name": "X-Tenant", "in": "header", "description": "Tenant ID", "example": "t1" }
                    ],
                    "post": {
                        "tags": ["Orders/Core"],
                        "summary": "Create Order",
                        "parameters": [
                            { "name": "dryRun", "in": "query", "description": "Validate only", "schema": { "type": "boolean", "default": true } }
                        ],
                        "requestBody": {
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/OrderInput" }
                                }
                            }
                        }
                    }
                }
            },
            "components": {
                "securitySchemes": {
                    "bearerAuth": { "type": "http", "scheme": "bearer" }
                },
                "schemas": {
                    "OrderInput": {
                        "type": "object",
                        "properties": {
                            "code": { "type": "string", "example": "ORD-1" },
                            "customer": { "$ref": "#/components/schemas/Customer" },
                            "selfRef": { "$ref": "#/components/schemas/OrderInput" }
                        }
                    },
                    "Customer": {
                        "type": "object",
                        "properties": {
                            "email": { "type": "string", "format": "email" },
                            "vip": { "type": "boolean" }
                        }
                    }
                }
            }
        }"##;

        let col = parse_imported_collection(raw).unwrap();
        assert_eq!(col.detected_format, "openapi3");
        assert_eq!(col.title, "Orders API");
        assert_eq!(col.base_url, "https://api.example.com/v1");
        assert_eq!(col.folders, vec!["Orders", "Orders/Core"]);
        assert_eq!(col.requests.len(), 1);
        let req = &col.requests[0];
        assert_eq!(req.method, "POST");
        assert_eq!(req.url, "{{inputs.env.baseUrl}}/orders/{{inputs.env.orderId}}");
        assert_eq!(req.folder, "Orders/Core");
        assert_eq!(req.source_key.as_deref(), Some("POST /orders/{orderId}"));
        assert_eq!(req.auth.kind, "inherit");
        assert_eq!(req.headers.len(), 1);
        assert_eq!(req.headers[0].key, "X-Tenant");
        assert_eq!(req.headers[0].value, "t1");
        assert_eq!(req.params.len(), 1);
        assert_eq!(req.params[0].key, "dryRun");
        assert_eq!(req.params[0].value, "true");
        assert_eq!(req.body_mode, "json");
        let body: Value = serde_json::from_str(&req.body_text).unwrap();
        assert_eq!(body["code"], "ORD-1");
        assert_eq!(body["customer"]["email"], "user@example.com");
        assert_eq!(body["customer"]["vip"], false);
        assert_eq!(body["selfRef"], serde_json::json!({}));
    }

    #[test]
    fn parses_openapi3_yaml_with_block_scalars_quotes_and_comments() {
        let raw = r#"
openapi: "3.0.1" # spec version
info:
  title: 'Demo # Service'
  description: |
    Line one
    Line two
  summary: >-
    Folded line
    continued here
servers:
- url: "https://demo.local/api/"
tags: [users, admin]
paths:
  /users/{id}:
    get:
      tags: [Users]
      summary: "Get \"User\""
      parameters:
        - name: verbose
          in: query
          description: "include # details"
          schema: { type: boolean, default: false }
      security:
        - apiKeyAuth: []
components:
  securitySchemes:
    apiKeyAuth:
      type: apiKey
      in: header
      name: X-API-KEY
"#;

        let parsed = parse_spec_text(raw).unwrap();
        assert_eq!(parsed["info"]["title"], "Demo # Service");
        assert_eq!(parsed["info"]["description"], "Line one\nLine two\n");
        assert_eq!(parsed["info"]["summary"], "Folded line continued here");
        assert_eq!(parsed["tags"], serde_json::json!(["users", "admin"]));

        let col = parse_imported_collection(raw).unwrap();
        assert_eq!(col.detected_format, "openapi3");
        assert_eq!(col.base_url, "https://demo.local/api");
        assert_eq!(col.requests.len(), 1);
        let req = &col.requests[0];
        assert_eq!(req.name, "Get \"User\"");
        assert_eq!(req.url, "{{inputs.env.baseUrl}}/users/{{inputs.env.id}}");
        assert_eq!(req.params[0].key, "verbose");
        assert_eq!(req.params[0].description, "include # details");
        assert_eq!(req.params[0].value, "false");
        assert_eq!(req.auth.kind, "apikey");
        assert_eq!(req.auth.api_key_name, "X-API-KEY");
        assert_eq!(req.auth.api_key_in, "header");
    }

    #[test]
    fn parses_swagger2_json_with_definitions_and_body() {
        let raw = r##"{
            "swagger": "2.0",
            "info": { "title": "Legacy API" },
            "schemes": ["http"],
            "host": "127.0.0.1:8080",
            "basePath": "/api/v2/",
            "paths": {
                "/items": {
                    "post": {
                        "tags": ["Inventory"],
                        "operationId": "createItem",
                        "parameters": [
                            {
                                "name": "body",
                                "in": "body",
                                "schema": { "$ref": "#/definitions/Item" }
                            }
                        ]
                    }
                }
            },
            "definitions": {
                "Item": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "example": "widget" },
                        "qty": { "type": "integer", "default": 5 }
                    }
                }
            }
        }"##;

        let col = parse_imported_collection(raw).unwrap();
        assert_eq!(col.detected_format, "swagger2");
        assert_eq!(col.base_url, "http://127.0.0.1:8080/api/v2");
        assert_eq!(col.requests.len(), 1);
        let req = &col.requests[0];
        assert_eq!(req.name, "createItem");
        assert_eq!(req.folder, "Inventory");
        assert_eq!(req.body_mode, "json");
        let body: Value = serde_json::from_str(&req.body_text).unwrap();
        assert_eq!(body["name"], "widget");
        assert_eq!(body["qty"], 5);
    }

    #[test]
    fn parses_postman_v21_nested_folders() {
        let raw = r#"{
            "info": {
                "name": "Postman Sample",
                "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
            },
            "variable": [
                { "key": "baseUrl", "value": "https://pm.example.com/" }
            ],
            "item": [
                {
                    "name": "V1",
                    "item": [
                        {
                            "name": "Users",
                            "item": [
                                {
                                    "name": "Update User",
                                    "request": {
                                        "method": "PUT",
                                        "header": [
                                            { "key": "X-Mode", "value": "strict", "description": "mode" }
                                        ],
                                        "url": {
                                            "raw": "{{baseUrl}}/users/:userId?notify=1",
                                            "query": [
                                                { "key": "notify", "value": "1", "description": "send email" }
                                            ]
                                        },
                                        "body": {
                                            "mode": "raw",
                                            "raw": "{\"name\":\"alice\"}",
                                            "options": { "raw": { "language": "json" } }
                                        },
                                        "auth": {
                                            "type": "bearer",
                                            "bearer": [{ "key": "token", "value": "tok123" }]
                                        }
                                    }
                                }
                            ]
                        }
                    ]
                }
            ]
        }"#;

        let col = parse_imported_collection(raw).unwrap();
        assert_eq!(col.detected_format, "postman");
        assert_eq!(col.base_url, "https://pm.example.com");
        assert_eq!(col.folders, vec!["V1", "V1/Users"]);
        assert_eq!(col.requests.len(), 1);
        let req = &col.requests[0];
        assert_eq!(req.folder, "V1/Users");
        assert_eq!(req.method, "PUT");
        assert_eq!(req.url, "{{inputs.env.baseUrl}}/users/{{inputs.env.userId}}");
        assert_eq!(req.source_key.as_deref(), Some("PUT /users/{userId}"));
        assert_eq!(req.params[0].key, "notify");
        assert_eq!(req.params[0].value, "1");
        assert_eq!(req.headers[0].key, "X-Mode");
        assert_eq!(req.body_mode, "json");
        assert_eq!(req.auth.kind, "bearer");
        assert_eq!(req.auth.token, "tok123");
    }

    #[test]
    fn incremental_sync_preserves_id_tests_and_values_while_appending_new_fields() {
        let mut project = TestProject::seed_default("proj-test", "Test");
        let mut existing = ApiRequestSpec::default_with_id("req-fixed-1".to_string(), "Create User");
        existing.method = "POST".to_string();
        existing.url = "{{inputs.env.baseUrl}}/users".to_string();
        existing.source_key = Some("POST /users".to_string());
        existing.params = vec![KeyValueItem {
            id: "kv-p1".to_string(),
            enabled: true,
            key: "region".to_string(),
            value: "cn-east".to_string(),
            description: String::new(),
        }];
        existing.body_mode = "json".to_string();
        existing.body_text = r#"{"name":"custom-alice"}"#.to_string();
        existing.assertions = vec![AssertionRule {
            id: "a1".to_string(),
            enabled: true,
            source: "status".to_string(),
            path: String::new(),
            operator: "eq".to_string(),
            expected: "200".to_string(),
        }];
        existing.extractors = vec![ResponseExtractor {
            id: "e1".to_string(),
            var_name: "userId".to_string(),
            source: "json".to_string(),
            path: "$.id".to_string(),
        }];
        project.requests = vec![existing];

        let raw_spec = r#"{
            "openapi": "3.0.3",
            "info": { "title": "Users API" },
            "servers": [{ "url": "https://users.example.com" }],
            "security": [{ "bearerAuth": [] }],
            "paths": {
                "/users": {
                    "post": {
                        "tags": ["Users"],
                        "summary": "Create User",
                        "parameters": [
                            { "name": "region", "in": "query", "description": "Region code", "example": "us-west" },
                            { "name": "dryRun", "in": "query", "description": "Dry run flag", "example": "true" }
                        ],
                        "requestBody": {
                            "content": {
                                "application/json": {
                                    "schema": {
                                        "type": "object",
                                        "properties": {
                                            "name": { "type": "string", "example": "default-bob" },
                                            "role": { "type": "string", "example": "member" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            "components": {
                "securitySchemes": {
                    "bearerAuth": { "type": "http", "scheme": "bearer" }
                }
            }
        }"#;

        let imported = parse_imported_collection(raw_spec).unwrap();
        let summary = merge_imported_spec(&mut project, imported, "incremental", true);
        assert_eq!(summary.updated, 1);
        assert_eq!(summary.added, 0);
        assert_eq!(summary.unchanged, 0);
        assert_eq!(summary.folders_added, 1);
        assert_eq!(project.api_folders, vec!["Users"]);

        let env_base = project.environments[0]
            .variables
            .iter()
            .find(|v| v.key == "baseUrl")
            .unwrap();
        assert_eq!(env_base.value, "https://users.example.com");

        let req = &project.requests[0];
        assert_eq!(req.id, "req-fixed-1");
        assert_eq!(req.assertions.len(), 1);
        assert_eq!(req.extractors.len(), 1);
        assert_eq!(req.auth.kind, "inherit");
        assert_eq!(req.params.len(), 2);
        assert_eq!(req.params[0].value, "cn-east");
        assert_eq!(req.params[0].description, "Region code");
        assert_eq!(req.params[1].key, "dryRun");
        assert_eq!(req.params[1].value, "true");
        let merged_body: Value = serde_json::from_str(&req.body_text).unwrap();
        assert_eq!(merged_body["name"], "custom-alice");
        assert_eq!(merged_body["role"], "member");

        let imported_again = parse_imported_collection(raw_spec).unwrap();
        let second_summary = merge_imported_spec(&mut project, imported_again, "incremental", true);
        assert_eq!(second_summary.updated, 0);
        assert_eq!(second_summary.unchanged, 1);
        assert_eq!(second_summary.added, 0);
    }

    #[test]
    fn parse_flow_value_enforces_depth_limit_and_handles_large_quoted_arrays() {
        let ok_nested = format!("{}1{}", "[".repeat(64), "]".repeat(64));
        let mut rest = ok_nested.as_str();
        assert!(parse_flow_value(&mut rest, 0).is_ok());

        let too_deep_arr = format!("{}{}", "[".repeat(65), "]".repeat(65));
        let mut rest = too_deep_arr.as_str();
        assert!(parse_flow_value(&mut rest, 0).is_err());

        let too_deep_obj = format!("{}1{}", "{a:".repeat(65), "}".repeat(65));
        let mut rest = too_deep_obj.as_str();
        assert!(parse_flow_value(&mut rest, 0).is_err());

        let mut items = Vec::with_capacity(3000);
        for i in 0..3000 {
            if i % 2 == 0 {
                items.push(format!("\"val-{}-\\\"你好\\\"\\n\"", i));
            } else {
                items.push(format!("'val-{}-it''s-中文'", i));
            }
        }
        let big = format!("[{}]", items.join(","));
        let mut rest = big.as_str();
        let parsed = parse_flow_value(&mut rest, 0).expect("large quoted array should parse");
        let arr = parsed.as_array().expect("expected array");
        assert_eq!(arr.len(), 3000);
        assert_eq!(arr[0], Value::String("val-0-\"你好\"\n".to_string()));
        assert_eq!(arr[1], Value::String("val-1-it's-中文".to_string()));
        assert_eq!(arr[2999], Value::String("val-2999-it's-中文".to_string()));
        assert!(rest.is_empty());
    }
}
