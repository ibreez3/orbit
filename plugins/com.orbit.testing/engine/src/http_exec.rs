use crate::curl::{build_curl_command, is_sensitive_header};
use crate::js_engine::{
    eval_js_script, eval_post_hook, eval_pre_hook, PostHookRespInput, PreHookReqInput,
};
use crate::models::{
    expand_folder_prefixes, normalize_folder_path, ApiRequestSpec, AuthConfig, FlowContext,
    JsScriptSpec, SentRequestSnapshot, StepOutput, TestProject,
};
use crate::template::{
    detect_unreplaced_vars, evaluate_assertions, extract_referenced_js_keys, lookup_json_path,
    render_json_body, render_string,
};
use anyhow::{anyhow, Result};
use base64::Engine;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE, COOKIE, SET_COOKIE};
use reqwest::{Client, Method, Proxy};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct SessionCookieJar {
    inner: Arc<Mutex<HashMap<String, HashMap<String, String>>>>,
}

impl SessionCookieJar {
    pub fn clear(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.clear();
        }
    }

    pub fn apply_to_headers(
        &self,
        url: &url::Url,
        headers: &mut HeaderMap,
        header_pairs: &mut Vec<(String, String)>,
    ) {
        if headers.contains_key(COOKIE) {
            return;
        }
        let Some(host) = url.host_str().map(|s| s.to_ascii_lowercase()) else {
            return;
        };
        let Ok(store) = self.inner.lock() else {
            return;
        };
        let mut merged: HashMap<String, String> = HashMap::new();
        for (domain, kvs) in store.iter() {
            let clean = domain.trim_start_matches('.').to_ascii_lowercase();
            let matched = host == clean
                || (domain.starts_with('.') && host.ends_with(&format!(".{}", clean)));
            if matched {
                for (k, v) in kvs {
                    merged.insert(k.clone(), v.clone());
                }
            }
        }
        if merged.is_empty() {
            return;
        }
        let mut items: Vec<(String, String)> = merged.into_iter().collect();
        items.sort_by(|a, b| a.0.cmp(&b.0));
        let cookie_val = items
            .into_iter()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect::<Vec<_>>()
            .join("; ");
        if let Ok(val) = HeaderValue::from_str(&cookie_val) {
            headers.insert(COOKIE, val);
            header_pairs.push(("Cookie".to_string(), cookie_val));
        }
    }

    pub fn ingest_response_headers(&self, url: &url::Url, headers: &HeaderMap) -> Vec<String> {
        let Some(req_host) = url.host_str().map(|s| s.to_ascii_lowercase()) else {
            return vec![];
        };
        let mut saved = Vec::new();
        let Ok(mut store) = self.inner.lock() else {
            return vec![];
        };
        for raw in headers.get_all(SET_COOKIE).iter() {
            let Ok(text) = raw.to_str() else {
                continue;
            };
            let mut parts = text.split(';').map(str::trim);
            let Some(nv) = parts.next() else {
                continue;
            };
            let Some((name, value)) = nv.split_once('=') else {
                continue;
            };
            let cookie_name = name.trim();
            if cookie_name.is_empty() {
                continue;
            }
            let mut domain_key = req_host.clone();
            let mut expired = false;
            for attr in parts {
                if let Some((ak, av)) = attr.split_once('=') {
                    let ak_l = ak.trim().to_ascii_lowercase();
                    let av_t = av.trim();
                    if ak_l == "domain" && !av_t.is_empty() {
                        let d = av_t.trim_start_matches('.').to_ascii_lowercase();
                        if req_host == d || req_host.ends_with(&format!(".{}", d)) {
                            domain_key = format!(".{}", d);
                        }
                    } else if ak_l == "max-age" {
                        if av_t.parse::<i64>().unwrap_or(1) <= 0 {
                            expired = true;
                        }
                    }
                }
            }
            if value.is_empty() && expired {
                if let Some(bucket) = store.get_mut(&domain_key) {
                    bucket.remove(cookie_name);
                }
            } else if expired {
                if let Some(bucket) = store.get_mut(&domain_key) {
                    bucket.remove(cookie_name);
                }
            } else {
                store
                    .entry(domain_key)
                    .or_default()
                    .insert(cookie_name.to_string(), value.trim().to_string());
                if !saved.iter().any(|s| s == cookie_name) {
                    saved.push(cookie_name.to_string());
                }
            }
        }
        saved
    }
}

pub fn resolve_inherited_request(
    spec: &ApiRequestSpec,
    fallback_folder: Option<&str>,
    project: &TestProject,
) -> (ApiRequestSpec, Vec<String>, Vec<String>) {
    let mut effective = spec.clone();
    let folder = if !spec.folder.trim().is_empty() {
        normalize_folder_path(&spec.folder)
    } else {
        fallback_folder.map(normalize_folder_path).unwrap_or_default()
    };
    let prefixes = expand_folder_prefixes(&folder);

    let mut merged_headers: Vec<crate::models::KeyValueItem> = Vec::new();
    let push_headers = |dest: &mut Vec<crate::models::KeyValueItem>, src: &[crate::models::KeyValueItem]| {
        for item in src {
            if !item.enabled || item.key.trim().is_empty() {
                continue;
            }
            let lower = item.key.trim().to_ascii_lowercase();
            if let Some(slot) = dest.iter_mut().find(|h| h.key.trim().to_ascii_lowercase() == lower) {
                *slot = item.clone();
            } else {
                dest.push(item.clone());
            }
        }
    };

    push_headers(&mut merged_headers, &project.shared_headers);
    let mut effective_auth: AuthConfig = if project.shared_auth.kind != "inherit" {
        project.shared_auth.clone()
    } else {
        AuthConfig::default()
    };
    let mut pre_scripts: Vec<String> = Vec::new();
    let mut post_scripts: Vec<String> = Vec::new();
    if !project.shared_pre_script.trim().is_empty() {
        pre_scripts.push(project.shared_pre_script.clone());
    }
    if !project.shared_post_script.trim().is_empty() {
        post_scripts.push(project.shared_post_script.clone());
    }

    for prefix in &prefixes {
        if let Some(cfg) = project
            .folder_configs
            .iter()
            .find(|c| normalize_folder_path(&c.folder) == *prefix)
        {
            push_headers(&mut merged_headers, &cfg.headers);
            if cfg.auth.kind != "inherit" {
                effective_auth = cfg.auth.clone();
            }
            if !cfg.pre_script.trim().is_empty() {
                pre_scripts.push(cfg.pre_script.clone());
            }
            if !cfg.post_script.trim().is_empty() {
                post_scripts.push(cfg.post_script.clone());
            }
        }
    }

    push_headers(&mut merged_headers, &spec.headers);
    if spec.auth.kind != "inherit" {
        effective_auth = spec.auth.clone();
    }
    if !spec.pre_script.trim().is_empty() {
        pre_scripts.push(spec.pre_script.clone());
    }
    if !spec.post_script.trim().is_empty() {
        post_scripts.push(spec.post_script.clone());
    }

    effective.headers = merged_headers;
    effective.auth = effective_auth;
    (effective, pre_scripts, post_scripts)
}

#[derive(Debug)]
pub struct HttpExecFailure {
    pub error: anyhow::Error,
    pub sent_request: Option<SentRequestSnapshot>,
}

impl fmt::Display for HttpExecFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.error)
    }
}

impl std::error::Error for HttpExecFailure {}

impl HttpExecFailure {
    pub fn plain(error: anyhow::Error) -> Self {
        Self {
            error,
            sent_request: None,
        }
    }

    pub fn with_sent(error: anyhow::Error, sent_request: SentRequestSnapshot) -> Self {
        Self {
            error,
            sent_request: Some(sent_request),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedFormItem {
    pub key: String,
    pub value: String,
    pub is_file: bool,
}

pub struct ResolvedHttpRequest {
    pub method: Method,
    pub url: url::Url,
    pub headers: HeaderMap,
    pub body_mode: String,
    pub body_text: String,
    pub form_pairs: Vec<(String, String)>,
    pub form_items: Vec<ResolvedFormItem>,
    pub egress_server_id: Option<String>,
    pub egress_label: String,
    pub sent_request: SentRequestSnapshot,
    pub pre_logs: Vec<String>,
    pub env_updates: HashMap<String, Option<String>>,
}

pub fn resolve_allowed_upload_path(raw_path: &str, allowed_dirs: &[PathBuf]) -> Result<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("上传文件路径不能为空"));
    }
    if allowed_dirs.is_empty() {
        return Err(anyhow!("未配置允许上传的文件目录，拒绝读取本地文件"));
    }
    let expanded = if let Some(rest) = trimmed.strip_prefix("~/") {
        let home = std::env::var("HOME").unwrap_or_default();
        PathBuf::from(format!("{}/{}", home, rest))
    } else {
        let p = PathBuf::from(trimmed);
        if p.is_absolute() {
            p
        } else {
            allowed_dirs[0].join(p)
        }
    };
    let canonical = std::fs::canonicalize(&expanded)
        .map_err(|e| anyhow!("无法定位上传文件 ({}): {}", trimmed, e))?;
    if !canonical.is_file() {
        return Err(anyhow!("上传路径不是普通文件: {}", trimmed));
    }
    let allowed = allowed_dirs
        .iter()
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .any(|root| canonical.starts_with(&root));
    if !allowed {
        return Err(anyhow!("拒绝上传受限目录之外的文件: {}", trimmed));
    }
    Ok(canonical)
}

#[derive(Clone, Default)]
pub struct JsSingleflight {
    cache: Arc<Mutex<HashMap<String, Value>>>,
    locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

impl fmt::Debug for JsSingleflight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JsSingleflight")
    }
}

impl JsSingleflight {
    pub fn from_existing(existing: &HashMap<String, Value>) -> Self {
        Self {
            cache: Arc::new(Mutex::new(existing.clone())),
            locks: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn get_cached(&self, key: &str) -> Option<Value> {
        self.cache.lock().ok()?.get(key).cloned()
    }

    pub fn put_cached(&self, key: String, val: Value) {
        if let Ok(mut g) = self.cache.lock() {
            g.insert(key, val);
        }
    }

    pub fn invalidate(&self, key: &str) {
        if let Ok(mut g) = self.cache.lock() {
            g.remove(key);
        }
    }

    pub fn lock_for(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut g = self.locks.lock().unwrap();
        g.entry(key.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}

#[derive(Clone, Copy)]
pub struct ScriptCatalog<'a> {
    pub project_scripts: &'a [JsScriptSpec],
    pub global_scripts: &'a [JsScriptSpec],
    pub singleflight: Option<&'a JsSingleflight>,
}

impl<'a> ScriptCatalog<'a> {
    pub fn find(&self, key: &str) -> Option<&'a JsScriptSpec> {
        self.project_scripts
            .iter()
            .find(|s| s.key == key)
            .or_else(|| self.global_scripts.iter().find(|s| s.key == key))
    }

    pub async fn eval_or_get(&self, js_key: &str, scoped_ctx: &mut FlowContext) -> Result<Value> {
        let Some(script) = self.find(js_key) else {
            return Err(anyhow!("未找到引用的 JS 脚本: {}", js_key));
        };
        let use_cache = script.cache_policy != "per_request";
        if use_cache {
            if let Some(existing) = scoped_ctx.js.get(js_key) {
                return Ok(existing.clone());
            }
            if let Some(sf) = self.singleflight {
                if let Some(cached) = sf.get_cached(js_key) {
                    scoped_ctx.js.insert(js_key.to_string(), cached.clone());
                    return Ok(cached);
                }
                let key_lock = sf.lock_for(js_key);
                let _guard = key_lock.lock().await;
                if let Some(cached) = sf.get_cached(js_key) {
                    scoped_ctx.js.insert(js_key.to_string(), cached.clone());
                    return Ok(cached);
                }
                let code = script.code.clone();
                let env_snap = scoped_ctx.env.clone();
                let nodes_snap = if !scoped_ctx.nodes.is_empty() {
                    scoped_ctx.nodes.clone()
                } else {
                    scoped_ctx.steps.clone()
                };
                let key_owned = js_key.to_string();
                let outcome = tokio::task::spawn_blocking(move || {
                    eval_js_script(&code, &env_snap, &nodes_snap)
                })
                .await
                .map_err(|e| anyhow!("JS 任务调度失败 ({}): {}", key_owned, e))?
                .map_err(|e| anyhow!("JS 脚本「{}」执行失败: {}", key_owned, e))?;
                sf.put_cached(js_key.to_string(), outcome.value.clone());
                scoped_ctx.js.insert(js_key.to_string(), outcome.value.clone());
                return Ok(outcome.value);
            }
        }
        let code = script.code.clone();
        let env_snap = scoped_ctx.env.clone();
        let nodes_snap = if !scoped_ctx.nodes.is_empty() {
            scoped_ctx.nodes.clone()
        } else {
            scoped_ctx.steps.clone()
        };
        let key_owned = js_key.to_string();
        let outcome = tokio::task::spawn_blocking(move || eval_js_script(&code, &env_snap, &nodes_snap))
            .await
            .map_err(|e| anyhow!("JS 任务调度失败 ({}): {}", key_owned, e))?
            .map_err(|e| anyhow!("JS 脚本「{}」执行失败: {}", key_owned, e))?;
        scoped_ctx.js.insert(js_key.to_string(), outcome.value.clone());
        Ok(outcome.value)
    }
}

pub fn build_client(
    verify_tls: bool,
    follow_redirects: bool,
    timeout_ms: u64,
    socks5_port: Option<u16>,
) -> Result<Client> {
    let mut builder = Client::builder()
        .timeout(Duration::from_millis(timeout_ms.clamp(1_000, 180_000)))
        .danger_accept_invalid_certs(!verify_tls);
    if !follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if let Some(port) = socks5_port {
        let proxy = Proxy::all(format!("socks5h://127.0.0.1:{}", port))
            .map_err(|e| anyhow!("构建 SSH SOCKS5 代理失败: {}", e))?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| anyhow!("初始化 HTTP 客户端失败: {}", e))
}

#[allow(dead_code)]
pub async fn prepare_resolved_request(
    spec: &ApiRequestSpec,
    ctx: &FlowContext,
    default_egress_server_id: Option<&str>,
    scripts: ScriptCatalog<'_>,
    allowed_upstream: Option<&HashSet<String>>,
) -> Result<(ResolvedHttpRequest, HashMap<String, Value>)> {
    prepare_resolved_request_with_hooks(
        spec,
        ctx,
        default_egress_server_id,
        scripts,
        allowed_upstream,
        &[],
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn prepare_resolved_request_with_hooks(
    spec: &ApiRequestSpec,
    ctx: &FlowContext,
    default_egress_server_id: Option<&str>,
    scripts: ScriptCatalog<'_>,
    allowed_upstream: Option<&HashSet<String>>,
    pre_scripts: &[String],
    cookie_jar: Option<&SessionCookieJar>,
) -> Result<(ResolvedHttpRequest, HashMap<String, Value>)> {
    let mut scoped_ctx = ctx.clone();
    if let Some(allowed) = allowed_upstream {
        scoped_ctx.nodes.retain(|k, _| allowed.contains(k));
        scoped_ctx.steps.retain(|k, _| allowed.contains(k));
    }
    let mut evaluated_js = HashMap::new();
    for js_key in extract_referenced_js_keys(spec) {
        let val = scripts.eval_or_get(&js_key, &mut scoped_ctx).await?;
        evaluated_js.insert(js_key, val);
    }
    let ctx = &scoped_ctx;
    let raw_url = render_string(spec.url.trim(), ctx);
    if raw_url.is_empty() {
        return Err(anyhow!("请求 URL 不能为空"));
    }
    let egress_server_id = spec
        .settings
        .egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            default_egress_server_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .map(str::to_string);
    let egress_label = egress_server_id
        .as_deref()
        .map(|sid| format!("ssh:{}", sid))
        .unwrap_or_else(|| "local".to_string());

    let method = Method::from_str(&spec.method.trim().to_uppercase())
        .map_err(|_| anyhow!("不支持的 HTTP 方法: {}", spec.method))?;

    let mut url = url::Url::parse(&raw_url).map_err(|e| {
        anyhow!(
            "无效的 URL ({}): {}",
            crate::curl::redact_url_query(&raw_url, &ctx.secrets),
            e
        )
    })?;
    let mut raw_check_texts = vec![raw_url.clone()];
    {
        let mut pairs = url.query_pairs_mut();
        for p in &spec.params {
            if p.enabled && !p.key.trim().is_empty() {
                let k = render_string(p.key.trim(), ctx);
                let v = render_string(&p.value, ctx);
                raw_check_texts.push(k.clone());
                raw_check_texts.push(v.clone());
                pairs.append_pair(&k, &v);
            }
        }
        if spec.auth.kind == "apikey"
            && spec.auth.api_key_in == "query"
            && !spec.auth.api_key_name.trim().is_empty()
        {
            let k = render_string(spec.auth.api_key_name.trim(), ctx);
            let v = render_string(&spec.auth.api_key_value, ctx);
            raw_check_texts.push(k.clone());
            raw_check_texts.push(v.clone());
            pairs.append_pair(&k, &v);
        }
    }

    let mut headers = HeaderMap::new();
    let mut header_pairs: Vec<(String, String)> = Vec::new();
    let upsert_header = |headers: &mut HeaderMap, header_pairs: &mut Vec<(String, String)>, k: String, v: String| {
        if let (Ok(name), Ok(val)) = (HeaderName::from_str(&k), HeaderValue::from_str(&v)) {
            headers.insert(name, val);
            let lower = k.to_ascii_lowercase();
            if let Some(slot) = header_pairs.iter_mut().find(|(ek, _)| ek.to_ascii_lowercase() == lower) {
                *slot = (k, v);
            } else {
                header_pairs.push((k, v));
            }
        }
    };
    for h in &spec.headers {
        if !h.enabled || h.key.trim().is_empty() {
            continue;
        }
        let k = render_string(h.key.trim(), ctx);
        let v = render_string(&h.value, ctx);
        raw_check_texts.push(k.clone());
        raw_check_texts.push(v.clone());
        upsert_header(&mut headers, &mut header_pairs, k, v);
    }

    match spec.auth.kind.as_str() {
        "bearer" => {
            let tok = render_string(spec.auth.token.trim(), ctx);
            if !tok.is_empty() {
                raw_check_texts.push(tok.clone());
                upsert_header(
                    &mut headers,
                    &mut header_pairs,
                    "Authorization".to_string(),
                    format!("Bearer {}", tok),
                );
            }
        }
        "basic" => {
            let user = render_string(&spec.auth.username, ctx);
            let pass = render_string(&spec.auth.password, ctx);
            raw_check_texts.push(user.clone());
            raw_check_texts.push(pass.clone());
            let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", user, pass));
            upsert_header(
                &mut headers,
                &mut header_pairs,
                "Authorization".to_string(),
                format!("Basic {}", encoded),
            );
        }
        "apikey" if spec.auth.api_key_in != "query" => {
            let k = render_string(spec.auth.api_key_name.trim(), ctx);
            let v = render_string(&spec.auth.api_key_value, ctx);
            if !k.is_empty() {
                raw_check_texts.push(k.clone());
                raw_check_texts.push(v.clone());
                upsert_header(&mut headers, &mut header_pairs, k, v);
            }
        }
        _ => {}
    }

    let body_mode = spec.body_mode.clone();
    let mut body_text = String::new();
    let mut form_pairs: Vec<(String, String)> = Vec::new();
    let mut form_items: Vec<ResolvedFormItem> = Vec::new();
    match body_mode.as_str() {
        "json" => {
            let rendered = render_json_body(&spec.body_text, ctx);
            if !headers.contains_key(CONTENT_TYPE) {
                upsert_header(
                    &mut headers,
                    &mut header_pairs,
                    "Content-Type".to_string(),
                    "application/json".to_string(),
                );
            }
            raw_check_texts.push(rendered.clone());
            body_text = rendered;
        }
        "raw" => {
            let rendered = render_string(&spec.body_text, ctx);
            raw_check_texts.push(rendered.clone());
            body_text = rendered;
        }
        "urlencoded" => {
            let mut ser = url::form_urlencoded::Serializer::new(String::new());
            for item in &spec.body_form {
                if item.enabled && !item.key.trim().is_empty() {
                    let k = render_string(item.key.trim(), ctx);
                    let v = render_string(&item.value, ctx);
                    raw_check_texts.push(k.clone());
                    raw_check_texts.push(v.clone());
                    ser.append_pair(&k, &v);
                    form_pairs.push((k, v));
                }
            }
            body_text = ser.finish();
            if !headers.contains_key(CONTENT_TYPE) {
                upsert_header(
                    &mut headers,
                    &mut header_pairs,
                    "Content-Type".to_string(),
                    "application/x-www-form-urlencoded".to_string(),
                );
            }
        }
        "formdata" => {
            let mut lines = Vec::new();
            for item in &spec.body_form {
                if !item.enabled || item.key.trim().is_empty() {
                    continue;
                }
                let k = render_string(item.key.trim(), ctx);
                // Inspect '@' only on the raw pre-render template so upstream values
                // starting with '@' can never trigger local file reads.
                if let Some(raw_path_tpl) = item.value.trim().strip_prefix('@') {
                    let rendered_path = render_string(raw_path_tpl, ctx);
                    let display_val = format!("@{}", rendered_path);
                    raw_check_texts.push(k.clone());
                    raw_check_texts.push(rendered_path.clone());
                    lines.push(format!("{}={}", k, display_val));
                    form_pairs.push((k.clone(), display_val));
                    form_items.push(ResolvedFormItem {
                        key: k,
                        value: rendered_path,
                        is_file: true,
                    });
                } else {
                    let v = render_string(&item.value, ctx);
                    raw_check_texts.push(k.clone());
                    raw_check_texts.push(v.clone());
                    lines.push(format!("{}={}", k, v));
                    form_pairs.push((k.clone(), v.clone()));
                    form_items.push(ResolvedFormItem {
                        key: k,
                        value: v,
                        is_file: false,
                    });
                }
            }
            body_text = lines.join("\n");
        }
        _ => {}
    }

    let mut pre_logs = Vec::new();
    let mut env_updates: HashMap<String, Option<String>> = HashMap::new();
    let has_pre = pre_scripts.iter().any(|s| !s.trim().is_empty());
    if has_pre {
        let pre_input = PreHookReqInput {
            method: method.as_str().to_string(),
            url: url.to_string(),
            headers: header_pairs.clone(),
            query: url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect(),
            body_text: body_text.clone(),
        };
        let scripts_owned = pre_scripts.to_vec();
        let env_snap = ctx.env.clone();
        let nodes_snap = if !ctx.nodes.is_empty() {
            ctx.nodes.clone()
        } else {
            ctx.steps.clone()
        };
        let pre_outcome = tokio::task::spawn_blocking(move || {
            eval_pre_hook(&scripts_owned, &env_snap, &nodes_snap, &pre_input)
        })
        .await
        .map_err(|e| anyhow!("前置脚本调度失败: {}", e))?
        .map_err(|e| anyhow!("前置脚本执行失败: {}", e))?;
        pre_logs = pre_outcome.logs;
        env_updates = pre_outcome.env_updates;
        for rem in pre_outcome.header_removes {
            if let Ok(name) = HeaderName::from_str(&rem) {
                headers.remove(&name);
            }
            let lower = rem.to_ascii_lowercase();
            header_pairs.retain(|(ek, _)| ek.to_ascii_lowercase() != lower);
        }
        for (k, v) in pre_outcome.header_sets {
            raw_check_texts.push(v.clone());
            upsert_header(&mut headers, &mut header_pairs, k, v);
        }
        if !pre_outcome.query_sets.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in pre_outcome.query_sets {
                raw_check_texts.push(v.clone());
                pairs.append_pair(&k, &v);
            }
        }
        if let Some(new_body) = pre_outcome.body_override {
            raw_check_texts.push(new_body.clone());
            body_text = new_body;
        }
    }

    if let Some(jar) = cookie_jar {
        jar.apply_to_headers(&url, &mut headers, &mut header_pairs);
    }

    let check_refs: Vec<&str> = raw_check_texts.iter().map(String::as_str).collect();
    let unreplaced_vars = detect_unreplaced_vars(&check_refs);
    let url_str = url.to_string();
    let curl = build_curl_command(
        method.as_str(),
        &url_str,
        &header_pairs,
        &body_mode,
        &body_text,
        &form_pairs,
        spec.settings.verify_tls,
        spec.settings.follow_redirects,
        false,
        &ctx.secrets,
    );
    let curl_redacted = build_curl_command(
        method.as_str(),
        &url_str,
        &header_pairs,
        &body_mode,
        &body_text,
        &form_pairs,
        spec.settings.verify_tls,
        spec.settings.follow_redirects,
        true,
        &ctx.secrets,
    );
    let sent_request = SentRequestSnapshot {
        method: method.as_str().to_string(),
        url: url_str,
        headers: header_pairs,
        body_mode: body_mode.clone(),
        body_text: body_text.clone(),
        egress: egress_label.clone(),
        curl,
        curl_redacted,
        unreplaced_vars,
    };
    let _ = is_sensitive_header;
    Ok((
        ResolvedHttpRequest {
            method,
            url,
            headers,
            body_mode,
            body_text,
            form_pairs,
            form_items,
            egress_server_id,
            egress_label,
            sent_request,
            pre_logs,
            env_updates,
        },
        evaluated_js,
    ))
}

#[allow(dead_code, clippy::too_many_arguments)]
pub async fn execute_request(
    spec: &ApiRequestSpec,
    ctx: &FlowContext,
    tunnel_ports: &HashMap<String, u16>,
    default_egress_server_id: Option<&str>,
    scripts: ScriptCatalog<'_>,
    allowed_upstream: Option<&HashSet<String>>,
    allowed_upload_dirs: &[PathBuf],
) -> std::result::Result<(StepOutput, HashMap<String, Value>), HttpExecFailure> {
    execute_request_with_hooks(
        spec,
        ctx,
        tunnel_ports,
        default_egress_server_id,
        scripts,
        allowed_upstream,
        &[],
        &[],
        None,
        allowed_upload_dirs,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn execute_request_with_hooks(
    spec: &ApiRequestSpec,
    ctx: &FlowContext,
    tunnel_ports: &HashMap<String, u16>,
    default_egress_server_id: Option<&str>,
    scripts: ScriptCatalog<'_>,
    allowed_upstream: Option<&HashSet<String>>,
    pre_scripts: &[String],
    post_scripts: &[String],
    cookie_jar: Option<&SessionCookieJar>,
    allowed_upload_dirs: &[PathBuf],
) -> std::result::Result<(StepOutput, HashMap<String, Value>), HttpExecFailure> {
    let (resolved, evaluated_js) = prepare_resolved_request_with_hooks(
        spec,
        ctx,
        default_egress_server_id,
        scripts,
        allowed_upstream,
        pre_scripts,
        cookie_jar,
    )
    .await
    .map_err(HttpExecFailure::plain)?;
    let sent_request = resolved.sent_request.clone();
    let mut script_logs = resolved.pre_logs.clone();
    let mut env_updates = resolved.env_updates.clone();

    let socks5_port = match resolved.egress_server_id.as_deref() {
        Some(sid) => Some(
            *tunnel_ports
                .get(sid)
                .ok_or_else(|| {
                    HttpExecFailure::with_sent(
                        anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid),
                        sent_request.clone(),
                    )
                })?,
        ),
        None => None,
    };

    let client = build_client(
        spec.settings.verify_tls,
        spec.settings.follow_redirects,
        spec.settings.timeout_ms,
        socks5_port,
    )
    .map_err(|e| HttpExecFailure::with_sent(e, sent_request.clone()))?;

    let resp_url = resolved.url.clone();
    let mut req_builder = client.request(resolved.method, resolved.url).headers(resolved.headers);

    match resolved.body_mode.as_str() {
        "json" | "raw" => {
            req_builder = req_builder.body(resolved.body_text);
        }
        "urlencoded" => {
            req_builder = req_builder.form(&resolved.form_pairs);
        }
        "formdata" => {
            let mut form = reqwest::multipart::Form::new();
            for item in resolved.form_items {
                if item.is_file {
                    let canonical = resolve_allowed_upload_path(&item.value, allowed_upload_dirs)
                        .map_err(|e| HttpExecFailure::with_sent(e, sent_request.clone()))?;
                    let bytes = std::fs::read(&canonical).map_err(|e| {
                        HttpExecFailure::with_sent(
                            anyhow!("读取上传文件失败 ({}): {}", item.value, e),
                            sent_request.clone(),
                        )
                    })?;
                    let filename = canonical
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file")
                        .to_string();
                    let part = reqwest::multipart::Part::bytes(bytes).file_name(filename);
                    form = form.part(item.key, part);
                } else {
                    form = form.text(item.key, item.value);
                }
            }
            req_builder = req_builder.multipart(form);
        }
        _ => {}
    }

    let started = Instant::now();
    let resp = req_builder.send().await.map_err(|e| {
        HttpExecFailure::with_sent(
            anyhow!(
                "请求发送失败: {}",
                crate::curl::redact_urls_in_text(&e.without_url().to_string(), &ctx.secrets)
            ),
            sent_request.clone(),
        )
    })?;
    let status = resp.status().as_u16();
    let cookies_saved = cookie_jar
        .map(|jar| jar.ingest_response_headers(&resp_url, resp.headers()))
        .unwrap_or_default();
    let mut resp_headers = HashMap::new();
    for (k, v) in resp.headers() {
        if let Ok(val) = v.to_str() {
            resp_headers.insert(k.to_string(), val.to_string());
        }
    }
    let bytes = resp.bytes().await.map_err(|e| {
        HttpExecFailure::with_sent(
            anyhow!(
                "读取响应体失败: {}",
                crate::curl::redact_urls_in_text(&e.without_url().to_string(), &ctx.secrets)
            ),
            sent_request.clone(),
        )
    })?;
    let duration_ms = started.elapsed().as_millis() as u64;
    let size_bytes = bytes.len();

    let (body, body_text, body_is_base64) = match std::str::from_utf8(&bytes) {
        Ok(text) => {
            let json_val = serde_json::from_str::<Value>(text).unwrap_or(Value::Null);
            (json_val, text.to_string(), false)
        }
        Err(_) => (
            Value::Null,
            base64::engine::general_purpose::STANDARD.encode(&bytes),
            true,
        ),
    };

    let mut output = StepOutput {
        status,
        duration_ms,
        size_bytes,
        egress: resolved.egress_label,
        headers: resp_headers,
        body,
        body_text,
        body_is_base64,
        extracted: HashMap::new(),
        assertions: vec![],
        sent_request: Some(sent_request.clone()),
        script_logs: vec![],
        env_updates: HashMap::new(),
        cookies_saved,
    };

    for ext in &spec.extractors {
        let var = ext.var_name.trim();
        if var.is_empty() {
            continue;
        }
        let val = match ext.source.as_str() {
            "status" => Some(Value::Number(output.status.into())),
            "body" => Some(Value::String(output.body_text.clone())),
            "header" => {
                let lower = ext.path.to_lowercase();
                output
                    .headers
                    .iter()
                    .find(|(k, _)| k.to_lowercase() == lower)
                    .map(|(_, v)| Value::String(v.clone()))
            }
            _ => lookup_json_path(&output.body, &ext.path),
        };
        if let Some(v) = val {
            output.extracted.insert(var.to_string(), v);
        }
    }

    output.assertions = evaluate_assertions(&spec.assertions, &output);
    let has_post = post_scripts.iter().any(|s| !s.trim().is_empty());
    if has_post {
        let resp_input = PostHookRespInput {
            status: output.status,
            duration_ms: output.duration_ms,
            headers: output.headers.clone(),
            body_text: output.body_text.clone(),
        };
        let scripts_owned = post_scripts.to_vec();
        let mut env_snap = ctx.env.clone();
        for (k, v) in &env_updates {
            if let Some(val) = v {
                env_snap.insert(k.clone(), val.clone());
            } else {
                env_snap.remove(k);
            }
        }
        let nodes_snap = if !ctx.nodes.is_empty() {
            ctx.nodes.clone()
        } else {
            ctx.steps.clone()
        };
        let post_outcome = tokio::task::spawn_blocking(move || {
            eval_post_hook(&scripts_owned, &env_snap, &nodes_snap, &resp_input)
        })
        .await
        .map_err(|e| HttpExecFailure::with_sent(anyhow!("后置脚本调度失败: {}", e), sent_request.clone()))?
        .map_err(|e| HttpExecFailure::with_sent(anyhow!("后置脚本执行失败: {}", e), sent_request.clone()))?;
        script_logs.extend(post_outcome.logs);
        for (k, v) in post_outcome.env_updates {
            env_updates.insert(k, v);
        }
        for (k, v) in post_outcome.extracted {
            output.extracted.insert(k, v);
        }
        output.assertions.extend(post_outcome.assertions);
    }
    output.script_logs = script_logs;
    output.env_updates = env_updates;
    Ok((output, evaluated_js))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn execute_request_retains_sent_request_and_unreplaced_vars_on_failure() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let mut ctx = FlowContext::default();
        ctx.secrets.insert("tok".to_string(), "secret-abc-999".to_string());
        let spec = ApiRequestSpec {
            id: "r-fail".to_string(),
            name: "fail".to_string(),
            method: "POST".to_string(),
            url: format!("http://127.0.0.1:{}/api/{{{{inputs.missing.path}}}}", port),
            body_mode: "json".to_string(),
            body_text: r#"{"v":"{{inputs.env.nope}}"}"#.to_string(),
            auth: crate::models::AuthConfig {
                kind: "bearer".to_string(),
                token: "secret-abc-999".to_string(),
                ..Default::default()
            },
            ..ApiRequestSpec::default_with_id("r-fail".to_string(), "fail")
        };
        let err = execute_request(
            &spec,
            &ctx,
            &HashMap::new(),
            None,
            ScriptCatalog {
                project_scripts: &[],
                global_scripts: &[],
                singleflight: None,
            },
            None,
            &[],
        )
        .await
        .unwrap_err();
        let sent = err.sent_request.expect("sent_request must be captured on failure");
        assert!(sent.curl.contains("secret-abc-999"));
        assert!(!sent.curl_redacted.contains("secret-abc-999"));
        assert!(sent.curl_redacted.contains("Bearer ***"));
        assert_eq!(sent.unreplaced_vars.len(), 2);
    }

    #[test]
    fn resolve_inherited_request_merges_project_and_folder_defaults() {
        let project = TestProject {
            shared_headers: vec![
                crate::models::KeyValueItem {
                    id: "h1".to_string(),
                    enabled: true,
                    key: "X-App".to_string(),
                    value: "root".to_string(),
                    description: String::new(),
                },
                crate::models::KeyValueItem {
                    id: "h2".to_string(),
                    enabled: true,
                    key: "X-Env".to_string(),
                    value: "prod".to_string(),
                    description: String::new(),
                },
            ],
            shared_auth: AuthConfig {
                kind: "bearer".to_string(),
                token: "root-tok".to_string(),
                ..Default::default()
            },
            shared_pre_script: "root-pre".to_string(),
            folder_configs: vec![crate::models::FolderSharedConfig {
                folder: "01 鉴权".to_string(),
                headers: vec![crate::models::KeyValueItem {
                    id: "h3".to_string(),
                    enabled: true,
                    key: "X-App".to_string(),
                    value: "folder-override".to_string(),
                    description: String::new(),
                }],
                auth: AuthConfig {
                    kind: "apikey".to_string(),
                    api_key_name: "Authorization".to_string(),
                    api_key_value: "folder-key".to_string(),
                    api_key_in: "header".to_string(),
                    ..Default::default()
                },
                pre_script: "folder-pre".to_string(),
                post_script: "folder-post".to_string(),
            }],
            ..Default::default()
        };
        let req = ApiRequestSpec {
            folder: "01 鉴权/登录".to_string(),
            auth: AuthConfig::inherit(),
            pre_script: "req-pre".to_string(),
            ..ApiRequestSpec::default_with_id("r1".to_string(), "login")
        };
        let (eff, pre, post) = resolve_inherited_request(&req, None, &project);
        assert_eq!(eff.auth.kind, "apikey");
        assert_eq!(eff.auth.api_key_value, "folder-key");
        assert_eq!(eff.headers.len(), 2);
        assert_eq!(eff.headers.iter().find(|h| h.key == "X-App").unwrap().value, "folder-override");
        assert_eq!(pre, vec!["root-pre", "folder-pre", "req-pre"]);
        assert_eq!(post, vec!["folder-post"]);
    }

    #[tokio::test]
    async fn session_cookie_jar_persists_set_cookie_across_requests() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for i in 0..2 {
                let Ok((mut stream, _)) = listener.accept().await else { break };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let resp = if i == 0 {
                    "HTTP/1.1 200 OK\r\nSet-Cookie: SID=abc123; Path=/\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_string()
                } else {
                    let has_cookie = req.to_lowercase().contains("cookie: sid=abc123");
                    let body = if has_cookie { r#"{"ok":true}"# } else { r#"{"ok":false}"# };
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body)
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            }
        });
        let jar = SessionCookieJar::default();
        let catalog = ScriptCatalog { project_scripts: &[], global_scripts: &[], singleflight: None };
        let r1 = ApiRequestSpec {
            url: format!("http://127.0.0.1:{}/login", addr.port()),
            ..ApiRequestSpec::default_with_id("c1".to_string(), "login")
        };
        let (out1, _) = execute_request_with_hooks(&r1, &FlowContext::default(), &HashMap::new(), None, catalog, None, &[], &[], Some(&jar), &[])
            .await
            .unwrap();
        assert_eq!(out1.cookies_saved, vec!["SID"]);
        let r2 = ApiRequestSpec {
            url: format!("http://127.0.0.1:{}/me", addr.port()),
            ..ApiRequestSpec::default_with_id("c2".to_string(), "me")
        };
        let (out2, _) = execute_request_with_hooks(&r2, &FlowContext::default(), &HashMap::new(), None, catalog, None, &[], &[], Some(&jar), &[])
            .await
            .unwrap();
        assert_eq!(out2.body["ok"], serde_json::json!(true));
    }

    #[tokio::test]
    async fn formdata_rendered_at_value_is_sent_as_text_not_file() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = vec![0u8; 65536];
                let mut total = 0usize;
                loop {
                    let n = stream.read(&mut buf[total..]).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    total += n;
                    let s = String::from_utf8_lossy(&buf[..total]);
                    if let Some(pos) = s.find("\r\n\r\n") {
                        let cl = s[..pos]
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if total >= pos + 4 + cl {
                            break;
                        }
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]).to_string();
                let resp = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = tx.send(raw);
            }
        });

        let mut ctx = FlowContext::default();
        ctx.insert_node_output(
            "up".to_string(),
            StepOutput {
                status: 200,
                body: serde_json::json!({ "val": "@/etc/hosts" }),
                ..Default::default()
            },
        );
        let req = ApiRequestSpec {
            method: "POST".to_string(),
            url: format!("http://127.0.0.1:{}/upload", addr.port()),
            body_mode: "formdata".to_string(),
            body_form: vec![crate::models::KeyValueItem {
                id: "f1".to_string(),
                enabled: true,
                key: "note".to_string(),
                value: "{{inputs.nodes.up.val}}".to_string(),
                description: String::new(),
            }],
            ..ApiRequestSpec::default_with_id("r-fd".to_string(), "fd")
        };
        let allowed_dir = std::env::temp_dir().join(format!("hw-upload-dir-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&allowed_dir).unwrap();
        let (out, _) = execute_request(
            &req,
            &ctx,
            &HashMap::new(),
            None,
            ScriptCatalog {
                project_scripts: &[],
                global_scripts: &[],
                singleflight: None,
            },
            None,
            &[allowed_dir.clone()],
        )
        .await
        .unwrap();
        assert_eq!(out.status, 200);
        let raw_req = rx.await.unwrap();
        assert!(raw_req.contains("@/etc/hosts"), "literal text value should be preserved");
        assert!(
            !raw_req.contains("filename="),
            "rendered '@' value must not be uploaded as a file part: {}",
            raw_req
        );
        if let Ok(hosts_content) = std::fs::read_to_string("/etc/hosts") {
            let marker = hosts_content
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#'))
                .unwrap_or("127.0.0.1 localhost");
            assert!(!raw_req.contains(marker), "must not leak /etc/hosts content");
        }
        let _ = std::fs::remove_dir_all(&allowed_dir);
    }

    #[test]
    fn formdata_file_upload_enforces_canonical_allowed_dir_boundary() {
        let base = std::env::temp_dir().join(format!("hw-upload-bound-{}", uuid::Uuid::new_v4()));
        let allowed = base.join("allowed");
        let outside = base.join("outside");
        std::fs::create_dir_all(&allowed).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let ok_file = allowed.join("ok.txt");
        let bad_file = outside.join("secret.txt");
        std::fs::write(&ok_file, b"ok").unwrap();
        std::fs::write(&bad_file, b"secret").unwrap();

        assert!(resolve_allowed_upload_path(&ok_file.to_string_lossy(), &[allowed.clone()]).is_ok());
        assert!(resolve_allowed_upload_path("ok.txt", &[allowed.clone()]).is_ok());
        assert!(resolve_allowed_upload_path(&ok_file.to_string_lossy(), &[]).is_err());
        assert!(resolve_allowed_upload_path(&bad_file.to_string_lossy(), &[allowed.clone()]).is_err());
        assert!(resolve_allowed_upload_path("../outside/secret.txt", &[allowed.clone()]).is_err());
        assert!(resolve_allowed_upload_path("/etc/hosts", &[allowed.clone()]).is_err());

        #[cfg(unix)]
        {
            let link = allowed.join("escape.txt");
            std::os::unix::fs::symlink(&bad_file, &link).unwrap();
            assert!(resolve_allowed_upload_path(&link.to_string_lossy(), &[allowed.clone()]).is_err());
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn execute_request_redacts_url_token_in_network_error() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let req = ApiRequestSpec {
            method: "GET".to_string(),
            url: format!("http://127.0.0.1:{}/api?access_token=SECRET", port),
            ..ApiRequestSpec::default_with_id("r-net".to_string(), "net")
        };
        let err = execute_request(
            &req,
            &FlowContext::default(),
            &HashMap::new(),
            None,
            ScriptCatalog {
                project_scripts: &[],
                global_scripts: &[],
                singleflight: None,
            },
            None,
            &[],
        )
        .await
        .unwrap_err();
        assert!(!err.error.to_string().contains("SECRET"));
        if let Some(sent) = err.sent_request {
            assert!(!sent.curl_redacted.contains("SECRET"));
        }
    }
}
