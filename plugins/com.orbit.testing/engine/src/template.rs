use crate::models::{ApiRequestSpec, AssertionResult, AssertionRule, FlowContext, StepOutput};
use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use aes::Aes128;
use chrono::{Local, Utc};
use serde_json::Value;
use std::collections::VecDeque;
use uuid::Uuid;

fn random_u64() -> u64 {
    let b = *Uuid::new_v4().as_bytes();
    u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

pub fn resolve_builtin_var(raw_name: &str) -> Option<String> {
    let clean = raw_name.trim().trim_start_matches('$');
    let (name, arg) = clean
        .split_once(':')
        .map(|(n, a)| (n.trim(), Some(a.trim())))
        .unwrap_or((clean, None));
    match name {
        "timestamp" => Some(Utc::now().timestamp().to_string()),
        "timestampMs" => Some(Utc::now().timestamp_millis().to_string()),
        "isoTimestamp" => Some(Utc::now().to_rfc3339()),
        "date" => Some(Local::now().format("%Y-%m-%d").to_string()),
        "uuid" | "guid" => Some(Uuid::new_v4().to_string()),
        "shortId" => Some(Uuid::new_v4().simple().to_string()[..8].to_string()),
        "randomInt" => {
            let (min, max) = if let Some(spec) = arg {
                let (lo_s, hi_s) = spec.split_once(',').unwrap_or(("0", spec));
                let lo = lo_s.trim().parse::<i64>().unwrap_or(0);
                let hi = hi_s.trim().parse::<i64>().unwrap_or(1000);
                if hi >= lo { (lo, hi) } else { (hi, lo) }
            } else {
                (0, 1000)
            };
            let span = (i128::from(max) - i128::from(min) + 1) as u128;
            let offset = (u128::from(random_u64()) % span) as i128;
            let value = (i128::from(min) + offset) as i64;
            Some(value.to_string())
        }
        "randomString" => {
            const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
            let len = arg
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(8)
                .clamp(1, 128);
            let mut out = String::with_capacity(len);
            let mut pool = Vec::new();
            while pool.len() < len {
                pool.extend_from_slice(Uuid::new_v4().as_bytes());
            }
            for i in 0..len {
                out.push(ALPHABET[(pool[i] as usize) % ALPHABET.len()] as char);
            }
            Some(out)
        }
        "randomIp" => {
            let b = *Uuid::new_v4().as_bytes();
            Some(format!("10.{}.{}.{}", b[0], b[1], (b[2] % 250) + 1))
        }
        "randomEmail" => {
            let hex = &Uuid::new_v4().simple().to_string()[..6];
            Some(format!("user_{}@example.com", hex))
        }
        _ => None,
    }
}

pub fn aes128_cbc_pkcs7_hex(plaintext: &str, key: &str) -> String {
    let mut key_bytes = key.as_bytes().to_vec();
    while key_bytes.len() < 16 {
        key_bytes.insert(0, b'0');
    }
    key_bytes.truncate(16);
    let cipher = Aes128::new(GenericArray::from_slice(&key_bytes));

    let mut data = plaintext.as_bytes().to_vec();
    let pad_len = 16 - (data.len() % 16);
    data.resize(data.len() + pad_len, pad_len as u8);

    let mut prev = [0u8; 16];
    prev.copy_from_slice(&key_bytes);
    let mut out = String::with_capacity(data.len() * 2);
    for chunk in data.chunks(16) {
        let mut block = [0u8; 16];
        for i in 0..16 {
            block[i] = chunk[i] ^ prev[i];
        }
        let ga = GenericArray::from_mut_slice(&mut block);
        cipher.encrypt_block(ga);
        prev.copy_from_slice(&block);
        for b in block {
            out.push_str(&format!("{:02x}", b));
        }
    }
    out
}

fn resolve_crypto_arg(arg: &str, ctx: &FlowContext) -> Option<String> {
    let trimmed = arg.trim();
    if trimmed.starts_with("env.")
        || trimmed.starts_with("inputs.")
        || trimmed.starts_with("secret.")
        || trimmed.starts_with("steps.")
    {
        return resolve_expr(trimmed, ctx).map(|v| value_to_inline_string(&v));
    }
    Some(
        trimmed
            .trim_matches('"')
            .trim_matches('\'')
            .to_string(),
    )
}

const AUTO_LEAF_LOW_PRIORITY: &[&str] = &[
    "success",
    "errorCode",
    "errorMessage",
    "code",
    "msg",
    "message",
    "current",
    "pageIndex",
    "pageSize",
    "total",
];

fn bfs_find_leaf(start: &Value, key: &str, skip_low_priority: bool) -> Option<Value> {
    if skip_low_priority && AUTO_LEAF_LOW_PRIORITY.contains(&key) {
        return None;
    }
    let mut queue = VecDeque::new();
    queue.push_back((start, 0usize));
    while let Some((val, depth)) = queue.pop_front() {
        match val {
            Value::Object(map) => {
                if let Some(hit) = map.get(key) {
                    if matches!(hit, Value::String(_) | Value::Number(_) | Value::Bool(_)) {
                        return Some(hit.clone());
                    }
                }
                if depth < 6 {
                    for child in map.values() {
                        if matches!(child, Value::Object(_) | Value::Array(_)) {
                            queue.push_back((child, depth + 1));
                        }
                    }
                }
            }
            Value::Array(arr) if depth < 6 => {
                for item in arr.iter().take(3) {
                    if matches!(item, Value::Object(_) | Value::Array(_)) {
                        queue.push_back((item, depth + 1));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn find_auto_leaf_by_name(root: &Value, target_key: &str) -> Option<Value> {
    if target_key.is_empty() || target_key.contains('.') || target_key.contains('[') {
        return None;
    }
    if let Some(data_sub) = root.get("data") {
        if let Some(v) = bfs_find_leaf(data_sub, target_key, true) {
            return Some(v);
        }
        if let Some(v) = bfs_find_leaf(data_sub, target_key, false) {
            return Some(v);
        }
    }
    bfs_find_leaf(root, target_key, true).or_else(|| bfs_find_leaf(root, target_key, false))
}

fn lookup_step_tail(step: &StepOutput, tail: &str) -> Option<Value> {
    if tail == "$status" || tail == "status" {
        return Some(Value::Number(step.status.into()));
    }
    if tail == "$durationMs" || tail == "durationMs" {
        return Some(Value::Number(step.duration_ms.into()));
    }
    if tail == "$raw" || tail == "bodyText" {
        return Some(Value::String(step.body_text.clone()));
    }
    if tail == "body" {
        return Some(step.body.clone());
    }
    if let Some(header_name) = tail
        .strip_prefix("$headers.")
        .or_else(|| tail.strip_prefix("headers."))
    {
        let lower = header_name.to_lowercase();
        return step
            .headers
            .iter()
            .find(|(k, _)| k.to_lowercase() == lower)
            .map(|(_, v)| Value::String(v.clone()));
    }
    if let Some(ext_path) = tail
        .strip_prefix("$extracted.")
        .or_else(|| tail.strip_prefix("extracted."))
    {
        return lookup_in_map(&step.extracted, ext_path);
    }
    if let Some(v) = lookup_json_path(&step.body, tail) {
        return Some(v);
    }
    if let Some(body_path) = tail.strip_prefix("body.") {
        if let Some(v) = lookup_json_path(&step.body, body_path) {
            return Some(v);
        }
    }
    lookup_in_map(&step.extracted, tail).or_else(|| find_auto_leaf_by_name(&step.body, tail))
}

fn split_key_tail(path: &str) -> (&str, Option<&str>) {
    let dot_idx = path.find('.');
    let bracket_idx = path.find('[');
    match (dot_idx, bracket_idx) {
        (Some(d), Some(b)) if b < d => (&path[..b], Some(&path[b..])),
        (Some(d), _) => (&path[..d], Some(&path[d + 1..])),
        (None, Some(b)) => (&path[..b], Some(&path[b..])),
        (None, None) => (path, None),
    }
}

pub fn resolve_expr(expr: &str, ctx: &FlowContext) -> Option<Value> {
    let clean = expr.trim();
    if let Some(rest) = clean.strip_prefix("inputs.builtin.") {
        return resolve_builtin_var(rest).map(Value::String);
    }
    if clean.starts_with('$') {
        return resolve_builtin_var(clean).map(Value::String);
    }
    if let Some(args) = clean.strip_prefix("aes128cbc_hex:") {
        let (plain_arg, key_arg) = args.split_once(',')?;
        let plain = resolve_crypto_arg(plain_arg, ctx)?;
        let key = resolve_crypto_arg(key_arg, ctx)?;
        if key.is_empty() {
            return None;
        }
        return Some(Value::String(aes128_cbc_pkcs7_hex(&plain, &key)));
    }
    if let Some(key) = clean.strip_prefix("inputs.env.") {
        return ctx.env.get(key.trim()).map(|v| Value::String(v.clone()));
    }
    if let Some(rest) = clean.strip_prefix("inputs.nodes.") {
        let (node_key, tail_opt) = split_key_tail(rest.trim());
        let step = ctx
            .nodes
            .get(node_key)
            .or_else(|| ctx.steps.get(node_key))?;
        return match tail_opt {
            None => Some(step.body.clone()),
            Some(tail) => lookup_step_tail(step, tail),
        };
    }
    if let Some(rest) = clean.strip_prefix("inputs.js.") {
        let (script_key, tail_opt) = split_key_tail(rest.trim());
        let val = ctx.js.get(script_key)?;
        return match tail_opt {
            None => Some(val.clone()),
            Some(tail) => lookup_json_path(val, tail),
        };
    }
    if let Some(key) = clean.strip_prefix("env.") {
        return ctx.env.get(key).map(|v| Value::String(v.clone()));
    }
    if let Some(key) = clean.strip_prefix("secret.") {
        return ctx.secrets.get(key).map(|v| Value::String(v.clone()));
    }
    if let Some(key) = clean.strip_prefix("inputs.") {
        return lookup_in_map(&ctx.inputs, key);
    }
    if let Some(rest) = clean.strip_prefix("steps.") {
        let (step_key, tail_opt) = split_key_tail(rest.trim());
        let step = ctx
            .nodes
            .get(step_key)
            .or_else(|| ctx.steps.get(step_key))?;
        return match tail_opt {
            None => Some(step.body.clone()),
            Some(tail) => lookup_step_tail(step, tail),
        };
    }
    lookup_in_map(&ctx.inputs, clean)
}

fn collect_template_exprs(input: &str, out: &mut Vec<String>) {
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let expr = after[..end].trim();
            let normalized = expr.strip_prefix("json:").map(str::trim).unwrap_or(expr);
            if !normalized.is_empty() {
                out.push(normalized.to_string());
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }
}

pub fn collect_spec_expressions(spec: &ApiRequestSpec) -> Vec<String> {
    let mut out = Vec::new();
    collect_template_exprs(&spec.url, &mut out);
    for p in &spec.params {
        if p.enabled {
            collect_template_exprs(&p.key, &mut out);
            collect_template_exprs(&p.value, &mut out);
        }
    }
    for h in &spec.headers {
        if h.enabled {
            collect_template_exprs(&h.key, &mut out);
            collect_template_exprs(&h.value, &mut out);
        }
    }
    collect_template_exprs(&spec.body_text, &mut out);
    for f in &spec.body_form {
        if f.enabled {
            collect_template_exprs(&f.key, &mut out);
            collect_template_exprs(&f.value, &mut out);
        }
    }
    collect_template_exprs(&spec.auth.token, &mut out);
    collect_template_exprs(&spec.auth.username, &mut out);
    collect_template_exprs(&spec.auth.password, &mut out);
    collect_template_exprs(&spec.auth.api_key_name, &mut out);
    collect_template_exprs(&spec.auth.api_key_value, &mut out);
    out
}

pub fn collect_text_expressions(texts: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for text in texts {
        collect_template_exprs(text, &mut out);
    }
    out
}

pub fn extract_referenced_js_keys_from_texts(texts: &[&str]) -> Vec<String> {
    let mut keys = Vec::new();
    for expr in collect_text_expressions(texts) {
        if let Some(rest) = expr.strip_prefix("inputs.js.") {
            let (script_key, _) = split_key_tail(rest.trim());
            let clean = script_key.trim();
            if !clean.is_empty() && !keys.iter().any(|k| k == clean) {
                keys.push(clean.to_string());
            }
        }
    }
    keys
}

pub fn extract_referenced_node_keys_from_texts(texts: &[&str]) -> Vec<String> {
    let mut keys = Vec::new();
    for expr in collect_text_expressions(texts) {
        let node_key = if let Some(rest) = expr.strip_prefix("inputs.nodes.") {
            let (k, _) = split_key_tail(rest.trim());
            Some(k.trim())
        } else if let Some(rest) = expr.strip_prefix("steps.") {
            rest.split_once('.').map(|(k, _)| k.trim())
        } else {
            None
        };
        if let Some(clean) = node_key {
            if !clean.is_empty() && !keys.iter().any(|k| k == clean) {
                keys.push(clean.to_string());
            }
        }
    }
    keys
}

pub fn extract_referenced_js_keys(spec: &ApiRequestSpec) -> Vec<String> {
    let mut keys = Vec::new();
    for expr in collect_spec_expressions(spec) {
        if let Some(rest) = expr.strip_prefix("inputs.js.") {
            let (script_key, _) = split_key_tail(rest.trim());
            let clean = script_key.trim();
            if !clean.is_empty() && !keys.iter().any(|k| k == clean) {
                keys.push(clean.to_string());
            }
        }
    }
    keys
}

pub fn extract_referenced_node_keys(spec: &ApiRequestSpec) -> Vec<String> {
    let mut keys = Vec::new();
    for expr in collect_spec_expressions(spec) {
        let node_key = if let Some(rest) = expr.strip_prefix("inputs.nodes.") {
            let (k, _) = split_key_tail(rest.trim());
            Some(k.trim())
        } else if let Some(rest) = expr.strip_prefix("steps.") {
            let (k, _) = split_key_tail(rest.trim());
            Some(k.trim())
        } else {
            None
        };
        if let Some(clean) = node_key {
            if !clean.is_empty() && !keys.iter().any(|k| k == clean) {
                keys.push(clean.to_string());
            }
        }
    }
    keys
}

pub fn extract_referenced_js_keys_any(raw: &str) -> Vec<String> {
    let mut keys = extract_referenced_js_keys_from_texts(&[raw]);
    if !raw.contains("{{") {
        let clean = raw
            .trim()
            .strip_prefix("json:")
            .map(str::trim)
            .unwrap_or_else(|| raw.trim());
        if let Some(rest) = clean.strip_prefix("inputs.js.") {
            let (script_key, _) = split_key_tail(rest.trim());
            let k = script_key.trim();
            if !k.is_empty() && !keys.iter().any(|x| x == k) {
                keys.push(k.to_string());
            }
        }
    }
    keys
}

pub fn extract_referenced_node_keys_any(raw: &str) -> Vec<String> {
    let mut keys = extract_referenced_node_keys_from_texts(&[raw]);
    if !raw.contains("{{") {
        let clean = raw
            .trim()
            .strip_prefix("json:")
            .map(str::trim)
            .unwrap_or_else(|| raw.trim());
        let node_key = if let Some(rest) = clean.strip_prefix("inputs.nodes.") {
            let (k, _) = split_key_tail(rest.trim());
            Some(k.trim())
        } else if let Some(rest) = clean.strip_prefix("steps.") {
            let (k, _) = split_key_tail(rest.trim());
            Some(k.trim())
        } else {
            None
        };
        if let Some(k) = node_key {
            if !k.is_empty() && !keys.iter().any(|x| x == k) {
                keys.push(k.to_string());
            }
        }
    }
    keys
}

fn lookup_in_map(map: &std::collections::HashMap<String, Value>, path: &str) -> Option<Value> {
    if let Some(v) = map.get(path) {
        return Some(v.clone());
    }
    let (head, tail) = split_key_tail(path);
    let root = map.get(head)?;
    match tail {
        Some(t) => lookup_json_path(root, t),
        None => Some(root.clone()),
    }
}

pub fn lookup_json_path(root: &Value, raw_path: &str) -> Option<Value> {
    let path = raw_path.trim().trim_start_matches("$.").trim_start_matches('$');
    if path.is_empty() {
        return Some(root.clone());
    }
    let mut cur = root;
    for seg in path.split('.') {
        if seg.is_empty() {
            continue;
        }
        let mut rest = seg;
        while !rest.is_empty() {
            if let Some(bracket) = rest.find('[') {
                let field = &rest[..bracket];
                if !field.is_empty() {
                    cur = cur.get(field)?;
                }
                let after = &rest[bracket + 1..];
                let end = after.find(']')?;
                let idx_str = &after[..end];
                let idx: usize = idx_str.parse().ok()?;
                cur = cur.as_array()?.get(idx)?;
                rest = &after[end + 1..];
            } else {
                cur = cur.get(rest)?;
                break;
            }
        }
    }
    Some(cur.clone())
}

pub fn value_to_inline_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

pub fn detect_unreplaced_vars(texts: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for text in texts {
        let mut rest = *text;
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            if let Some(end) = after.find("}}") {
                if end <= 120 {
                    let token = &rest[start..start + 2 + end + 2];
                    if !token.contains('\n') && !found.iter().any(|t| t == token) {
                        found.push(token.to_string());
                    }
                }
                rest = &after[end + 2..];
            } else {
                break;
            }
        }
    }
    found
}

pub fn render_string(input: &str, ctx: &FlowContext) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let expr = after[..end].trim();
            if let Some(val) = resolve_expr(expr, ctx) {
                out.push_str(&value_to_inline_string(&val));
            } else {
                out.push_str(&rest[start..start + 2 + end + 2]);
            }
            rest = &after[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShellQuoteState {
    Normal,
    InSingleQuote,
    InDoubleQuote,
}

fn advance_shell_quote_state(state: &mut ShellQuoteState, escaped: &mut bool, segment: &str) {
    for ch in segment.chars() {
        if *escaped {
            *escaped = false;
            continue;
        }
        match *state {
            ShellQuoteState::Normal => match ch {
                '\\' => *escaped = true,
                '\'' => *state = ShellQuoteState::InSingleQuote,
                '"' => *state = ShellQuoteState::InDoubleQuote,
                _ => {}
            },
            ShellQuoteState::InSingleQuote => {
                if ch == '\'' {
                    *state = ShellQuoteState::Normal;
                }
            }
            ShellQuoteState::InDoubleQuote => match ch {
                '\\' => *escaped = true,
                '"' => *state = ShellQuoteState::Normal,
                _ => {}
            },
        }
    }
}

pub fn render_string_shell_quoted(input: &str, ctx: &FlowContext) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut state = ShellQuoteState::Normal;
    let mut escaped = false;
    while let Some(start) = rest.find("{{") {
        let static_seg = &rest[..start];
        out.push_str(static_seg);
        advance_shell_quote_state(&mut state, &mut escaped, static_seg);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let expr = after[..end].trim();
            if let Some(val) = resolve_expr(expr, ctx) {
                let raw = value_to_inline_string(&val);
                match state {
                    ShellQuoteState::Normal => {
                        out.push_str(&crate::curl::shell_single_quote(&raw));
                    }
                    ShellQuoteState::InSingleQuote => {
                        out.push_str(&raw.replace('\'', "'\\''"));
                    }
                    ShellQuoteState::InDoubleQuote => {
                        out.push('"');
                        out.push_str(&crate::curl::shell_single_quote(&raw));
                        out.push('"');
                    }
                }
            } else {
                out.push_str(&rest[start..start + 2 + end + 2]);
            }
            rest = &after[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn is_valid_secret_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

pub fn extract_secret_keys_from_text(input: &str, out: &mut std::collections::BTreeSet<String>) {
    let mut rest = input;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let expr = after[..end].trim();
            let normalized = expr.strip_prefix("json:").map(str::trim).unwrap_or(expr);
            if let Some(k) = normalized.strip_prefix("secret.") {
                let key = k.trim();
                if is_valid_secret_key(key) {
                    out.insert(key.to_string());
                }
            } else if let Some(args) = normalized.strip_prefix("aes128cbc_hex:") {
                for part in args.split(',').take(2) {
                    if let Some(k) = part.trim().strip_prefix("secret.") {
                        let key = k.trim();
                        if is_valid_secret_key(key) {
                            out.insert(key.to_string());
                        }
                    }
                }
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }
}

pub fn render_json_body(raw: &str, ctx: &FlowContext) -> String {
    if let Ok(parsed) = serde_json::from_str::<Value>(raw) {
        let rendered = interpolate_json_value(parsed, ctx);
        return serde_json::to_string(&rendered).unwrap_or_else(|_| render_string(raw, ctx));
    }
    render_string(raw, ctx)
}

fn interpolate_json_value(value: Value, ctx: &FlowContext) -> Value {
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(inner) = trimmed.strip_prefix("{{json:").and_then(|r| r.strip_suffix("}}")) {
                let expr = inner.trim();
                if let Some(resolved) = resolve_expr(expr, ctx) {
                    if expr.starts_with("inputs.env.") || expr.starts_with("env.") || expr.starts_with("inputs.") {
                        if let Value::String(ref raw) = resolved {
                            if let Ok(parsed) = serde_json::from_str::<Value>(raw.trim()) {
                                return parsed;
                            }
                        }
                    }
                    return resolved;
                }
            }
            Value::String(render_string(&s, ctx))
        }
        Value::Array(arr) => Value::Array(arr.into_iter().map(|v| interpolate_json_value(v, ctx)).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (render_string(&k, ctx), interpolate_json_value(v, ctx)))
                .collect(),
        ),
        other => other,
    }
}

pub fn evaluate_assertions(rules: &[AssertionRule], output: &StepOutput) -> Vec<AssertionResult> {
    let mut results = vec![];
    for rule in rules {
        if !rule.enabled {
            continue;
        }
        let actual_val: Option<Value> = match rule.source.as_str() {
            "status" => Some(Value::Number(output.status.into())),
            "duration_ms" => Some(Value::Number(output.duration_ms.into())),
            "body" => Some(Value::String(output.body_text.clone())),
            "header" => {
                let lower = rule.path.to_lowercase();
                output
                    .headers
                    .iter()
                    .find(|(k, _)| k.to_lowercase() == lower)
                    .map(|(_, v)| Value::String(v.clone()))
            }
            _ => lookup_json_path(&output.body, &rule.path),
        };
        let actual_str = actual_val
            .as_ref()
            .map(value_to_inline_string)
            .unwrap_or_default();
        let expected = rule.expected.trim();

        let passed = match rule.operator.as_str() {
            "exists" => actual_val.is_some() && !matches!(actual_val, Some(Value::Null)),
            "not_empty" => match &actual_val {
                Some(Value::String(s)) => !s.trim().is_empty(),
                Some(Value::Array(a)) => !a.is_empty(),
                Some(Value::Object(o)) => !o.is_empty(),
                Some(Value::Null) | None => false,
                Some(_) => true,
            },
            "eq" => actual_val.is_some() && compare_eq(&actual_str, expected),
            "ne" => actual_val.is_none() || !compare_eq(&actual_str, expected),
            "contains" => actual_str.contains(expected),
            "not_contains" => !actual_str.contains(expected),
            "gt" => match (actual_str.parse::<f64>(), expected.parse::<f64>()) {
                (Ok(a), Ok(b)) => a > b,
                _ => false,
            },
            "lt" => match (actual_str.parse::<f64>(), expected.parse::<f64>()) {
                (Ok(a), Ok(b)) => a < b,
                _ => false,
            },
            _ => false,
        };
        let label = if rule.path.is_empty() {
            rule.source.clone()
        } else {
            format!("{}.{}", rule.source, rule.path)
        };
        let message = if passed {
            format!("{} {} {} (实际: {})", label, rule.operator, expected, actual_str)
        } else {
            format!("断言失败: {} {} {}，实际为 {}", label, rule.operator, expected, if actual_val.is_none() { "<缺失>" } else { &actual_str })
        };
        results.push(AssertionResult {
            rule_id: rule.id.clone(),
            passed,
            source: rule.source.clone(),
            path: rule.path.clone(),
            operator: rule.operator.clone(),
            expected: expected.to_string(),
            actual: actual_str,
            message,
        });
    }
    results
}

fn compare_eq(actual: &str, expected: &str) -> bool {
    if actual == expected {
        return true;
    }
    if let (Ok(a), Ok(b)) = (actual.parse::<f64>(), expected.parse::<f64>()) {
        return (a - b).abs() < 1e-9;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn auto_leaf_lookup_resolves_nested_business_fields_without_extractors() {
        let mut nodes = HashMap::new();
        nodes.insert(
            "step_3".to_string(),
            StepOutput {
                status: 200,
                body: json!({
                    "success": true,
                    "errorCode": 0,
                    "errorMessage": "",
                    "data": {
                        "current": 1,
                        "list": [
                            {
                                "chainVersion": "v2.0.0",
                                "packageId": "pkg-1"
                            }
                        ],
                        "total": 1
                    }
                }),
                extracted: HashMap::new(),
                ..Default::default()
            },
        );
        let ctx = FlowContext {
            nodes,
            ..Default::default()
        };
        assert_eq!(
            render_string("{{inputs.nodes.step_3.data.list[0].chainVersion}}", &ctx),
            "v2.0.0"
        );
        assert_eq!(
            render_string("{{inputs.nodes.step_3.chainVersion}}", &ctx),
            "v2.0.0"
        );
        assert_eq!(
            render_string("{{inputs.nodes.step_3.packageId}}", &ctx),
            "pkg-1"
        );
    }

    #[test]
    fn auto_leaf_lookup_prefers_data_business_field_over_top_envelope() {
        let body = json!({
            "code": "TOP_OK",
            "data": {
                "item": {
                    "code": "BIZ_42"
                }
            }
        });
        assert_eq!(find_auto_leaf_by_name(&body, "code"), Some(json!("BIZ_42")));

        let mut nodes = HashMap::new();
        nodes.insert(
            "step_x".to_string(),
            StepOutput {
                status: 200,
                body,
                extracted: HashMap::new(),
                ..Default::default()
            },
        );
        let ctx = FlowContext {
            nodes,
            ..Default::default()
        };
        assert_eq!(render_string("{{inputs.nodes.step_x.code}}", &ctx), "TOP_OK");
        assert_eq!(
            render_string("{{inputs.nodes.step_x.data.item.code}}", &ctx),
            "BIZ_42"
        );
    }

    #[test]
    fn detect_unreplaced_vars_collects_unique_tokens_in_order() {
        let vars = detect_unreplaced_vars(&[
            "http://example.com/{{inputs.step_3.chainVersion}}/{{inputs.env.missing}}",
            "Bearer {{inputs.env.missing}} {{inputs.nodes.a.id}}",
            "plain text without tokens",
        ]);
        assert_eq!(
            vars,
            vec![
                "{{inputs.step_3.chainVersion}}",
                "{{inputs.env.missing}}",
                "{{inputs.nodes.a.id}}",
            ]
        );
    }

    #[test]
    fn builtin_dynamic_variables_render_expected_formats() {
        let ctx = FlowContext::default();
        let ts = render_string("{{$timestamp}}", &ctx);
        assert!(ts.parse::<i64>().is_ok());
        let ts_ms = render_string("{{inputs.builtin.timestampMs}}", &ctx);
        assert!(ts_ms.parse::<i64>().unwrap() > 1_000_000_000_000);
        let id = render_string("{{$uuid}}", &ctx);
        assert_eq!(id.len(), 36);
        let r_int = render_string("{{$randomInt:10,20}}", &ctx).parse::<i64>().unwrap();
        assert!((10..=20).contains(&r_int));
        let r_str = render_string("{{$randomString:12}}", &ctx);
        assert_eq!(r_str.len(), 12);
        assert!(r_str.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(render_string("{{$randomIp}}", &ctx).starts_with("10."));
        assert!(render_string("{{$randomEmail}}", &ctx).ends_with("@example.com"));
        assert_eq!(render_string("{{$date}}", &ctx).len(), 10);
        assert_eq!(render_string("{{$shortId}}", &ctx).len(), 8);
    }

    #[test]
    fn bracket_indexing_on_extracted_and_foreach_item_vars_resolve() {
        let mut extracted = HashMap::new();
        extracted.insert(
            "picked".to_string(),
            json!([
                { "hostId": "host-n1", "nodename": "k8s-node1" },
                { "hostId": "host-n2", "nodename": "k8s-node2" }
            ]),
        );
        let mut nodes = HashMap::new();
        nodes.insert(
            "step_6".to_string(),
            StepOutput {
                status: 200,
                extracted,
                ..Default::default()
            },
        );
        let mut inputs = HashMap::new();
        inputs.insert(
            "item".to_string(),
            json!({ "hostId": "host-n9", "role": "VP" }),
        );
        inputs.insert("itemIndex".to_string(), json!(2));
        let ctx = FlowContext {
            nodes,
            inputs,
            ..Default::default()
        };
        assert_eq!(
            render_string("{{inputs.nodes.step_6.picked[0].hostId}}", &ctx),
            "host-n1"
        );
        assert_eq!(
            render_string("{{inputs.nodes.step_6.picked[1].nodename}}", &ctx),
            "k8s-node2"
        );
        assert_eq!(render_string("{{inputs.item.hostId}}", &ctx), "host-n9");
        assert_eq!(render_string("{{item.hostId}}", &ctx), "host-n9");
        assert_eq!(render_string("{{itemIndex}}", &ctx), "2");
        let rendered_json = render_json_body(r#"{"node":"{{json:item}}","idx":"{{json:itemIndex}}"}"#, &ctx);
        let val: Value = serde_json::from_str(&rendered_json).unwrap();
        assert_eq!(val["node"], json!({ "hostId": "host-n9", "role": "VP" }));
        assert_eq!(val["idx"], json!(2));
        assert_eq!(
            extract_referenced_js_keys_any("inputs.js.baas_random_k8s_hosts.items"),
            vec!["baas_random_k8s_hosts"]
        );
        assert_eq!(
            extract_referenced_node_keys_any("{{json:inputs.nodes.step_6.data.list}}"),
            vec!["step_6"]
        );
    }

    #[test]
    fn render_string_shell_quoted_escapes_interpolations_without_touching_static_shell() {
        let mut nodes = HashMap::new();
        nodes.insert(
            "s1".to_string(),
            StepOutput {
                status: 200,
                body: json!({
                    "arg": "a;id",
                    "quoted": "a'b;id",
                    "dollar": "$(id);x"
                }),
                ..Default::default()
            },
        );
        let ctx = FlowContext {
            nodes,
            ..Default::default()
        };

        let plain = render_string_shell_quoted("echo {{inputs.nodes.s1.arg}}", &ctx);
        assert_eq!(plain, "echo 'a;id'");
        assert_eq!(shell_words::split(&plain).unwrap(), vec!["echo", "a;id"]);

        let piped = render_string_shell_quoted("ls /tmp | grep {{inputs.nodes.s1.arg}}", &ctx);
        assert_eq!(piped, "ls /tmp | grep 'a;id'");

        let emb_sq = render_string_shell_quoted("echo {{inputs.nodes.s1.quoted}}", &ctx);
        assert_eq!(shell_words::split(&emb_sq).unwrap(), vec!["echo", "a'b;id"]);

        let in_sq = render_string_shell_quoted("echo '{{inputs.nodes.s1.arg}}'", &ctx);
        assert_eq!(shell_words::split(&in_sq).unwrap(), vec!["echo", "a;id"]);

        let in_sq_q = render_string_shell_quoted("echo '{{inputs.nodes.s1.quoted}}'", &ctx);
        assert_eq!(shell_words::split(&in_sq_q).unwrap(), vec!["echo", "a'b;id"]);

        let in_dq = render_string_shell_quoted("echo \"{{inputs.nodes.s1.dollar}}\"", &ctx);
        assert_eq!(in_dq, "echo \"\"'$(id);x'\"\"");
        assert_eq!(shell_words::split(&in_dq).unwrap(), vec!["echo", "$(id);x"]);

        let unreplaced = render_string_shell_quoted("echo {{inputs.missing.x}}", &ctx);
        assert_eq!(unreplaced, "echo {{inputs.missing.x}}");
    }

    #[test]
    fn extract_secret_keys_from_text_finds_direct_json_and_crypto_refs() {
        let mut keys = std::collections::BTreeSet::new();
        extract_secret_keys_from_text(
            "Bearer {{secret.apiToken}} {{ json: secret.cfg }} {{aes128cbc_hex:secret.adminPwd,env.pubKey}} {{secret.bad key}}",
            &mut keys,
        );
        let collected: Vec<String> = keys.into_iter().collect();
        assert_eq!(collected, vec!["adminPwd", "apiToken", "cfg"]);
    }

    #[test]
    fn random_int_handles_full_i64_range_without_overflow() {
        let cases = [
            (i64::MIN, i64::MAX),
            (i64::MAX, i64::MIN),
            (i64::MIN, i64::MIN),
            (i64::MAX, i64::MAX),
        ];
        for (a, b) in cases {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let raw = resolve_builtin_var(&format!("$randomInt:{},{}", a, b))
                .expect("randomInt should return a value");
            let parsed: i64 = raw.parse().expect("randomInt should parse as i64");
            assert!(
                (lo..=hi).contains(&parsed),
                "value {} out of bounds [{}, {}]",
                parsed,
                lo,
                hi
            );
        }
    }
}
