use crate::models::{AssertionResult, StepOutput};
use crate::template::aes128_cbc_pkcs7_hex;
use anyhow::Result;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreHookReqInput {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub query: Vec<(String, String)>,
    pub body_text: String,
}

#[derive(Debug, Clone, Default)]
pub struct PreHookOutcome {
    pub header_sets: Vec<(String, String)>,
    pub header_removes: Vec<String>,
    pub query_sets: Vec<(String, String)>,
    pub body_override: Option<String>,
    pub env_updates: HashMap<String, Option<String>>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostHookRespInput {
    pub status: u16,
    pub duration_ms: u64,
    pub headers: HashMap<String, String>,
    pub body_text: String,
}

#[derive(Debug, Clone, Default)]
pub struct PostHookOutcome {
    pub env_updates: HashMap<String, Option<String>>,
    pub extracted: HashMap<String, Value>,
    pub assertions: Vec<AssertionResult>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct JsRunOutcome {
    pub value: Value,
    pub logs: Vec<String>,
    pub duration_ms: u64,
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex_lower(&hasher.finalize())
}

pub fn hmac_sha256_hex(key: &str, message: &str) -> String {
    let mut key_block = [0u8; 64];
    let raw = key.as_bytes();
    if raw.len() > 64 {
        let mut h = Sha256::new();
        h.update(raw);
        let d = h.finalize();
        key_block[..d.len()].copy_from_slice(&d);
    } else {
        key_block[..raw.len()].copy_from_slice(raw);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message.as_bytes());
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    hex_lower(&outer.finalize())
}

pub fn md5_hex(input: &str) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let bytes = input.as_bytes();
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut msg = bytes.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    hex_lower(&digest)
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

pub fn b64_encode(input: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(input.as_bytes())
}

pub fn b64_decode(input: &str) -> String {
    base64::engine::general_purpose::STANDARD
        .decode(input.trim().as_bytes())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default()
}

pub fn build_js_nodes_object(nodes: &HashMap<String, StepOutput>) -> Value {
    let mut map = Map::new();
    for (k, out) in nodes {
        let entry = match &out.body {
            Value::Object(obj) => {
                let mut cloned = obj.clone();
                for (ek, ev) in &out.extracted {
                    cloned.entry(ek.clone()).or_insert_with(|| ev.clone());
                }
                cloned.insert("$status".to_string(), json!(out.status));
                cloned.insert("$headers".to_string(), json!(out.headers));
                cloned.insert("$extracted".to_string(), json!(out.extracted));
                cloned.insert("$raw".to_string(), json!(out.body_text));
                Value::Object(cloned)
            }
            Value::Null => json!({
                "$status": out.status,
                "$headers": out.headers,
                "$extracted": out.extracted,
                "$raw": out.body_text
            }),
            other => other.clone(),
        };
        map.insert(k.clone(), entry);
    }
    Value::Object(map)
}

pub fn eval_js_script(
    code: &str,
    env: &HashMap<String, String>,
    nodes: &HashMap<String, StepOutput>,
) -> Result<JsRunOutcome> {
    eval_js_script_with_timeout(code, env, nodes, Duration::from_millis(1500))
}

pub fn eval_js_script_with_timeout(
    code: &str,
    env: &HashMap<String, String>,
    nodes: &HashMap<String, StepOutput>,
    timeout: Duration,
) -> Result<JsRunOutcome> {
    let env_val = serde_json::to_value(env).unwrap_or_else(|_| json!({}));
    let nodes_val = build_js_nodes_object(nodes);
    let env_json = serde_json::to_string(&env_val)?;
    let nodes_json = serde_json::to_string(&nodes_val)?;
    let started = Instant::now();
    let (value, logs) = eval_inner(code, &env_json, &nodes_json, timeout)?;
    Ok(JsRunOutcome {
        value,
        logs,
        duration_ms: started.elapsed().as_millis() as u64,
    })
}

pub fn eval_pre_hook(
    scripts: &[String],
    env: &HashMap<String, String>,
    nodes: &HashMap<String, StepOutput>,
    req_snapshot: &PreHookReqInput,
) -> Result<PreHookOutcome> {
    let active: Vec<&str> = scripts.iter().map(String::as_str).filter(|s| !s.trim().is_empty()).collect();
    if active.is_empty() {
        return Ok(PreHookOutcome::default());
    }
    let req_json = serde_json::to_string(req_snapshot)?;
    let body_chain = active
        .iter()
        .enumerate()
        .map(|(i, code)| format!("(function __pre_{}() {{\n\"use strict\";\n{}\n}})();", i, code))
        .collect::<Vec<_>>()
        .join("\n");
    let combined = format!(
        r#"
const __req = {req_json};
const __envMap = Object.assign({{}}, env);
const __envUpdates = {{}};
const __headerSets = [];
const __headerRemoves = [];
const __querySets = [];
let __bodyOverride = null;
const __setEnv = (k, v) => {{ const ks = String(k ?? ''); if (!ks) return; const vs = String(v ?? ''); __envMap[ks] = vs; __envUpdates[ks] = vs; }};
const __unsetEnv = (k) => {{ const ks = String(k ?? ''); if (!ks) return; delete __envMap[ks]; __envUpdates[ks] = null; }};
const __getEnv = (k) => __envMap[String(k ?? '')];
const __setHeader = (k, v) => {{ const ks = String(k ?? ''); if (!ks) return; __headerSets.push([ks, String(v ?? '')]); }};
const __removeHeader = (k) => {{ const ks = String(k ?? ''); if (!ks) return; __headerRemoves.push(ks); }};
const __setQuery = (k, v) => {{ const ks = String(k ?? ''); if (!ks) return; __querySets.push([ks, String(v ?? '')]); }};
const __setBody = (v) => {{ __bodyOverride = typeof v === 'string' ? v : JSON.stringify(v); }};
const hw = Object.freeze({{
  env: Object.freeze({{ get: __getEnv, set: __setEnv, unset: __unsetEnv }}),
  request: Object.freeze({{
    method: __req.method,
    url: __req.url,
    headers: __req.headers,
    query: __req.query,
    bodyText: __req.bodyText,
    setHeader: __setHeader,
    removeHeader: __removeHeader,
    setQuery: __setQuery,
    setBody: __setBody,
  }}),
}});
const pm = Object.freeze({{
  environment: hw.env,
  variables: hw.env,
  request: Object.freeze({{
    method: __req.method,
    url: __req.url,
    headers: Object.freeze({{
      add: (item) => {{ if (item && item.key) __setHeader(item.key, item.value); }},
      upsert: (item) => {{ if (item && item.key) __setHeader(item.key, item.value); }},
      remove: (key) => __removeHeader(key),
    }}),
  }}),
}});
{body_chain}
return {{
  headerSets: __headerSets,
  headerRemoves: __headerRemoves,
  querySets: __querySets,
  bodyOverride: __bodyOverride,
  envUpdates: __envUpdates,
}};
"#
    );
    let outcome = eval_js_script_with_timeout(&combined, env, nodes, Duration::from_millis(2000))?;
    let mut parsed = PreHookOutcome {
        logs: outcome.logs,
        ..Default::default()
    };
    if let Some(arr) = outcome.value.get("headerSets").and_then(Value::as_array) {
        for pair in arr {
            if let Some(p) = pair.as_array() {
                if let (Some(k), Some(v)) = (p.first().and_then(Value::as_str), p.get(1).and_then(Value::as_str)) {
                    parsed.header_sets.push((k.to_string(), v.to_string()));
                }
            }
        }
    }
    if let Some(arr) = outcome.value.get("headerRemoves").and_then(Value::as_array) {
        for item in arr {
            if let Some(k) = item.as_str() {
                parsed.header_removes.push(k.to_string());
            }
        }
    }
    if let Some(arr) = outcome.value.get("querySets").and_then(Value::as_array) {
        for pair in arr {
            if let Some(p) = pair.as_array() {
                if let (Some(k), Some(v)) = (p.first().and_then(Value::as_str), p.get(1).and_then(Value::as_str)) {
                    parsed.query_sets.push((k.to_string(), v.to_string()));
                }
            }
        }
    }
    parsed.body_override = outcome
        .value
        .get("bodyOverride")
        .and_then(Value::as_str)
        .map(str::to_string);
    if let Some(obj) = outcome.value.get("envUpdates").and_then(Value::as_object) {
        for (k, v) in obj {
            let opt = if v.is_null() {
                None
            } else if let Some(s) = v.as_str() {
                Some(s.to_string())
            } else {
                Some(v.to_string())
            };
            parsed.env_updates.insert(k.clone(), opt);
        }
    }
    Ok(parsed)
}

pub fn eval_post_hook(
    scripts: &[String],
    env: &HashMap<String, String>,
    nodes: &HashMap<String, StepOutput>,
    resp_snapshot: &PostHookRespInput,
) -> Result<PostHookOutcome> {
    let active: Vec<&str> = scripts.iter().map(String::as_str).filter(|s| !s.trim().is_empty()).collect();
    if active.is_empty() {
        return Ok(PostHookOutcome::default());
    }
    let resp_json = serde_json::to_string(resp_snapshot)?;
    let body_chain = active
        .iter()
        .enumerate()
        .map(|(i, code)| format!("(function __post_{}() {{\n\"use strict\";\n{}\n}})();", i, code))
        .collect::<Vec<_>>()
        .join("\n");
    let combined = format!(
        r#"
const __resp = {resp_json};
const __envMap = Object.assign({{}}, env);
const __envUpdates = {{}};
const __extracted = {{}};
const __assertions = [];
const __setEnv = (k, v) => {{ const ks = String(k ?? ''); if (!ks) return; const vs = typeof v === 'string' ? v : JSON.stringify(v); __envMap[ks] = vs; __envUpdates[ks] = vs; }};
const __unsetEnv = (k) => {{ const ks = String(k ?? ''); if (!ks) return; delete __envMap[ks]; __envUpdates[ks] = null; }};
const __getEnv = (k) => __envMap[String(k ?? '')];
const __parseJson = () => {{ try {{ return JSON.parse(__resp.bodyText); }} catch (_e) {{ return null; }} }};
const __assert = (cond, msg) => {{
  const ok = Boolean(cond);
  const label = String(msg ?? '脚本断言');
  __assertions.push({{
    ruleId: 'script-' + __assertions.length,
    passed: ok,
    source: 'script',
    path: '',
    operator: 'script',
    expected: 'true',
    actual: ok ? 'true' : 'false',
    message: ok ? label : ('断言失败: ' + label),
  }});
}};
const __test = (name, fn) => {{
  try {{
    fn();
    __assertions.push({{
      ruleId: 'script-' + __assertions.length,
      passed: true,
      source: 'script',
      path: '',
      operator: 'script',
      expected: 'pass',
      actual: 'pass',
      message: String(name ?? '测试通过'),
    }});
  }} catch (err) {{
    __assertions.push({{
      ruleId: 'script-' + __assertions.length,
      passed: false,
      source: 'script',
      path: '',
      operator: 'script',
      expected: 'pass',
      actual: 'error',
      message: '断言失败: ' + String(name ?? '脚本测试') + ' - ' + String(err && err.message ? err.message : err),
    }});
  }}
}};
const __expect = (actual) => ({{
  to: {{
    eql: (exp) => {{ if (JSON.stringify(actual) !== JSON.stringify(exp)) throw new Error('expected ' + JSON.stringify(actual) + ' to equal ' + JSON.stringify(exp)); }},
    equal: (exp) => {{ if (actual !== exp) throw new Error('expected ' + String(actual) + ' to equal ' + String(exp)); }},
    include: (sub) => {{ if (!String(actual ?? '').includes(String(sub ?? ''))) throw new Error('expected ' + String(actual) + ' to include ' + String(sub)); }},
  }},
}});
const hw = Object.freeze({{
  env: Object.freeze({{ get: __getEnv, set: __setEnv, unset: __unsetEnv }}),
  response: Object.freeze({{
    status: __resp.status,
    durationMs: __resp.durationMs,
    headers: __resp.headers,
    text: __resp.bodyText,
    json: __parseJson,
  }}),
  extract: (k, v) => {{ const ks = String(k ?? ''); if (ks) __extracted[ks] = v; }},
  assert: __assert,
}});
const pm = Object.freeze({{
  environment: hw.env,
  variables: hw.env,
  response: Object.freeze({{
    code: __resp.status,
    responseTime: __resp.durationMs,
    headers: __resp.headers,
    text: () => __resp.bodyText,
    json: __parseJson,
  }}),
  test: __test,
  expect: __expect,
}});
{body_chain}
return {{
  envUpdates: __envUpdates,
  extracted: __extracted,
  assertions: __assertions,
}};
"#
    );
    let outcome = eval_js_script_with_timeout(&combined, env, nodes, Duration::from_millis(2000))?;
    let mut parsed = PostHookOutcome {
        logs: outcome.logs,
        ..Default::default()
    };
    if let Some(obj) = outcome.value.get("envUpdates").and_then(Value::as_object) {
        for (k, v) in obj {
            let opt = if v.is_null() {
                None
            } else if let Some(s) = v.as_str() {
                Some(s.to_string())
            } else {
                Some(v.to_string())
            };
            parsed.env_updates.insert(k.clone(), opt);
        }
    }
    if let Some(obj) = outcome.value.get("extracted").and_then(Value::as_object) {
        for (k, v) in obj {
            parsed.extracted.insert(k.clone(), v.clone());
        }
    }
    if let Some(arr) = outcome.value.get("assertions").and_then(Value::as_array) {
        for item in arr {
            if let Ok(rule_res) = serde_json::from_value::<AssertionResult>(item.clone()) {
                parsed.assertions.push(rule_res);
            }
        }
    }
    Ok(parsed)
}

#[cfg(target_os = "macos")]
mod jsc {
    use super::{aes128_cbc_pkcs7_hex, b64_decode, b64_encode, hmac_sha256_hex, md5_hex, sha256_hex};
    use anyhow::{anyhow, Result};
    use serde_json::Value;
    use std::cell::RefCell;
    use std::ffi::{c_char, c_void, CString};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    pub(super) static ACTIVE_EVALS: AtomicUsize = AtomicUsize::new(0);

    struct ActiveEvalGuard;
    impl ActiveEvalGuard {
        fn new() -> Self {
            ACTIVE_EVALS.fetch_add(1, Ordering::SeqCst);
            Self
        }
    }
    impl Drop for ActiveEvalGuard {
        fn drop(&mut self) {
            ACTIVE_EVALS.fetch_sub(1, Ordering::SeqCst);
        }
    }

    type JSContextGroupRef = *mut c_void;
    type JSGlobalContextRef = *mut c_void;
    type JSContextRef = *const c_void;
    type JSObjectRef = *mut c_void;
    type JSValueRef = *const c_void;
    type JSStringRef = *mut c_void;
    type JSClassRef = *mut c_void;
    type JSPropertyAttributes = u32;
    type JSShouldTerminateCallback =
        Option<extern "C" fn(ctx: JSContextRef, context: *mut c_void) -> bool>;
    type JSObjectCallAsFunctionCallback = extern "C" fn(
        ctx: JSContextRef,
        function: JSObjectRef,
        this_object: JSObjectRef,
        argument_count: usize,
        arguments: *const JSValueRef,
        exception: *mut JSValueRef,
    ) -> JSValueRef;

    #[link(name = "JavaScriptCore", kind = "framework")]
    extern "C" {
        fn JSContextGroupCreate() -> JSContextGroupRef;
        fn JSContextGroupRelease(group: JSContextGroupRef);
        fn JSGlobalContextCreateInGroup(
            group: JSContextGroupRef,
            global_object_class: JSClassRef,
        ) -> JSGlobalContextRef;
        fn JSContextGroupSetExecutionTimeLimit(
            group: JSContextGroupRef,
            limit: f64,
            callback: JSShouldTerminateCallback,
            context: *mut c_void,
        );
        fn JSContextGroupClearExecutionTimeLimit(group: JSContextGroupRef);
        fn JSGlobalContextRelease(ctx: JSGlobalContextRef);
        fn JSContextGetGlobalObject(ctx: JSContextRef) -> JSObjectRef;
        fn JSStringCreateWithUTF8CString(string: *const c_char) -> JSStringRef;
        fn JSStringRelease(string: JSStringRef);
        fn JSStringGetMaximumUTF8CStringSize(string: JSStringRef) -> usize;
        fn JSStringGetUTF8CString(string: JSStringRef, buffer: *mut c_char, buffer_size: usize) -> usize;
        fn JSValueMakeFromJSONString(ctx: JSContextRef, string: JSStringRef) -> JSValueRef;
        fn JSValueCreateJSONString(
            ctx: JSContextRef,
            value: JSValueRef,
            indent: u32,
            exception: *mut JSValueRef,
        ) -> JSStringRef;
        fn JSValueToStringCopy(
            ctx: JSContextRef,
            value: JSValueRef,
            exception: *mut JSValueRef,
        ) -> JSStringRef;
        fn JSValueIsUndefined(ctx: JSContextRef, value: JSValueRef) -> bool;
        fn JSValueMakeUndefined(ctx: JSContextRef) -> JSValueRef;
        fn JSValueMakeString(ctx: JSContextRef, string: JSStringRef) -> JSValueRef;
        fn JSObjectSetProperty(
            ctx: JSContextRef,
            object: JSObjectRef,
            property_name: JSStringRef,
            value: JSValueRef,
            attributes: JSPropertyAttributes,
            exception: *mut JSValueRef,
        );
        fn JSObjectMakeFunctionWithCallback(
            ctx: JSContextRef,
            name: JSStringRef,
            call_as_function: JSObjectCallAsFunctionCallback,
        ) -> JSObjectRef;
        fn JSEvaluateScript(
            ctx: JSContextRef,
            script: JSStringRef,
            this_object: JSObjectRef,
            source_url: JSStringRef,
            starting_line_number: i32,
            exception: *mut JSValueRef,
        ) -> JSValueRef;
    }

    thread_local! {
        static LOGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    unsafe fn js_str_to_rust(js_str: JSStringRef) -> String {
        if js_str.is_null() {
            return String::new();
        }
        let max_len = JSStringGetMaximumUTF8CStringSize(js_str);
        if max_len == 0 {
            return String::new();
        }
        let mut buf = vec![0u8; max_len];
        let written = JSStringGetUTF8CString(js_str, buf.as_mut_ptr() as *mut c_char, max_len);
        if written == 0 {
            return String::new();
        }
        let slice = &buf[..written.saturating_sub(1)];
        String::from_utf8_lossy(slice).into_owned()
    }

    unsafe fn js_val_to_rust_string(ctx: JSContextRef, val: JSValueRef) -> String {
        if val.is_null() {
            return String::new();
        }
        let mut exc: JSValueRef = ptr::null();
        let js_str = JSValueToStringCopy(ctx, val, &mut exc);
        if js_str.is_null() {
            return String::new();
        }
        let out = js_str_to_rust(js_str);
        JSStringRelease(js_str);
        out
    }

    unsafe fn make_js_string_val(ctx: JSContextRef, s: &str) -> JSValueRef {
        let c = CString::new(s.replace('\0', "")).unwrap_or_else(|_| CString::new("").unwrap());
        let js_str = JSStringCreateWithUTF8CString(c.as_ptr());
        let val = JSValueMakeString(ctx, js_str);
        JSStringRelease(js_str);
        val
    }

    unsafe fn arg_string(ctx: JSContextRef, count: usize, args: *const JSValueRef, idx: usize) -> String {
        if idx >= count || args.is_null() {
            return String::new();
        }
        js_val_to_rust_string(ctx, *args.add(idx))
    }

    extern "C" fn cb_aes128_cbc_hex(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe {
            let plain = arg_string(ctx, count, args, 0);
            let key = arg_string(ctx, count, args, 1);
            make_js_string_val(ctx, &aes128_cbc_pkcs7_hex(&plain, &key))
        }
    }

    extern "C" fn cb_sha256_hex(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe { make_js_string_val(ctx, &sha256_hex(&arg_string(ctx, count, args, 0))) }
    }

    extern "C" fn cb_hmac_sha256_hex(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe {
            let key = arg_string(ctx, count, args, 0);
            let msg = arg_string(ctx, count, args, 1);
            make_js_string_val(ctx, &hmac_sha256_hex(&key, &msg))
        }
    }

    extern "C" fn cb_md5_hex(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe { make_js_string_val(ctx, &md5_hex(&arg_string(ctx, count, args, 0))) }
    }

    extern "C" fn cb_uuid_v4(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        _count: usize,
        _args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe { make_js_string_val(ctx, &uuid::Uuid::new_v4().to_string()) }
    }

    extern "C" fn cb_b64_encode(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe { make_js_string_val(ctx, &b64_encode(&arg_string(ctx, count, args, 0))) }
    }

    extern "C" fn cb_b64_decode(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe { make_js_string_val(ctx, &b64_decode(&arg_string(ctx, count, args, 0))) }
    }

    extern "C" fn cb_log(
        ctx: JSContextRef,
        _func: JSObjectRef,
        _this_obj: JSObjectRef,
        count: usize,
        args: *const JSValueRef,
        _exc: *mut JSValueRef,
    ) -> JSValueRef {
        unsafe {
            let mut parts = Vec::with_capacity(count);
            for i in 0..count {
                parts.push(arg_string(ctx, count, args, i));
            }
            LOGS.with(|logs| {
                let mut vec = logs.borrow_mut();
                if vec.len() < 120 {
                    vec.push(parts.join(" "));
                }
            });
            JSValueMakeUndefined(ctx)
        }
    }

    unsafe fn register_fn(
        ctx: JSContextRef,
        global: JSObjectRef,
        name: &str,
        cb: JSObjectCallAsFunctionCallback,
    ) {
        let c_name = CString::new(name).unwrap();
        let js_name = JSStringCreateWithUTF8CString(c_name.as_ptr());
        let fn_obj = JSObjectMakeFunctionWithCallback(ctx, js_name, cb);
        let mut exc: JSValueRef = ptr::null();
        JSObjectSetProperty(ctx, global, js_name, fn_obj as JSValueRef, 0, &mut exc);
        JSStringRelease(js_name);
    }

    unsafe fn set_json_prop(ctx: JSContextRef, global: JSObjectRef, name: &str, json_text: &str) -> Result<()> {
        let c_name = CString::new(name).unwrap();
        let js_name = JSStringCreateWithUTF8CString(c_name.as_ptr());
        let c_json = CString::new(json_text.replace('\0', "")).map_err(|e| anyhow!("JSON 编码异常: {}", e))?;
        let js_json = JSStringCreateWithUTF8CString(c_json.as_ptr());
        let val = JSValueMakeFromJSONString(ctx, js_json);
        JSStringRelease(js_json);
        if val.is_null() {
            JSStringRelease(js_name);
            return Err(anyhow!("无法解析注入到 JS 的上下文 JSON: {}", name));
        }
        let mut exc: JSValueRef = ptr::null();
        JSObjectSetProperty(ctx, global, js_name, val, 0, &mut exc);
        JSStringRelease(js_name);
        Ok(())
    }

    extern "C" fn cb_should_terminate(_ctx: JSContextRef, context: *mut c_void) -> bool {
        if !context.is_null() {
            unsafe {
                (*(context as *const AtomicBool)).store(true, Ordering::SeqCst);
            }
        }
        true
    }

    pub fn eval_inner(
        code: &str,
        env_json: &str,
        nodes_json: &str,
        timeout: Duration,
    ) -> Result<(Value, Vec<String>)> {
        let _active_guard = ActiveEvalGuard::new();
        LOGS.with(|logs| logs.borrow_mut().clear());
        unsafe {
            let group = JSContextGroupCreate();
            if group.is_null() {
                return Err(anyhow!("初始化 JavaScriptCore ContextGroup 失败"));
            }
            let ctx = JSGlobalContextCreateInGroup(group, ptr::null_mut());
            if ctx.is_null() {
                JSContextGroupRelease(group);
                return Err(anyhow!("初始化 JavaScriptCore 沙箱失败"));
            }
            let timed_out = AtomicBool::new(false);
            JSContextGroupSetExecutionTimeLimit(
                group,
                timeout.as_secs_f64().max(0.001),
                Some(cb_should_terminate),
                &timed_out as *const AtomicBool as *mut c_void,
            );
            let result = (|| -> Result<Value> {
                let global = JSContextGetGlobalObject(ctx as JSContextRef);
                set_json_prop(ctx as JSContextRef, global, "__raw_env", env_json)?;
                set_json_prop(ctx as JSContextRef, global, "__raw_nodes", nodes_json)?;
                register_fn(ctx as JSContextRef, global, "__host_aes128_cbc_hex", cb_aes128_cbc_hex);
                register_fn(ctx as JSContextRef, global, "__host_sha256_hex", cb_sha256_hex);
                register_fn(ctx as JSContextRef, global, "__host_hmac_sha256_hex", cb_hmac_sha256_hex);
                register_fn(ctx as JSContextRef, global, "__host_md5_hex", cb_md5_hex);
                register_fn(ctx as JSContextRef, global, "__host_uuid_v4", cb_uuid_v4);
                register_fn(ctx as JSContextRef, global, "__host_b64_encode", cb_b64_encode);
                register_fn(ctx as JSContextRef, global, "__host_b64_decode", cb_b64_decode);
                register_fn(ctx as JSContextRef, global, "__host_log", cb_log);

                let wrapper = format!(
                    r#"(function() {{
const __env = Object.freeze(__raw_env || {{}});
const __nodes = Object.freeze(__raw_nodes || {{}});
const __inputs = Object.freeze({{ env: __env, nodes: __nodes }});
const __crypto = Object.freeze({{
  aes128CbcHex: (plain, key) => __host_aes128_cbc_hex(String(plain ?? ''), String(key ?? '')),
  sha256: (text) => __host_sha256_hex(String(text ?? '')),
  hmacSha256: (key, text) => __host_hmac_sha256_hex(String(key ?? ''), String(text ?? '')),
  md5: (text) => __host_md5_hex(String(text ?? '')),
}});
const __uuid = () => __host_uuid_v4();
const __btoa = (text) => __host_b64_encode(String(text ?? ''));
const __atob = (text) => __host_b64_decode(String(text ?? ''));
const __console = Object.freeze({{
  log: (...args) => __host_log(...args.map((a) => typeof a === 'object' ? JSON.stringify(a) : String(a))),
  info: (...args) => __host_log(...args.map((a) => typeof a === 'object' ? JSON.stringify(a) : String(a))),
  warn: (...args) => __host_log('[WARN]', ...args.map((a) => typeof a === 'object' ? JSON.stringify(a) : String(a))),
  error: (...args) => __host_log('[ERROR]', ...args.map((a) => typeof a === 'object' ? JSON.stringify(a) : String(a))),
}});
return (function(inputs, env, nodes, crypto, uuid, btoa, atob, console) {{
"use strict";
{}
}})(__inputs, __env, __nodes, __crypto, __uuid, __btoa, __atob, __console);
}})()"#,
                    code
                );
                let c_script = CString::new(wrapper.replace('\0', "")).map_err(|e| anyhow!("脚本编码错误: {}", e))?;
                let js_script = JSStringCreateWithUTF8CString(c_script.as_ptr());
                let mut exc: JSValueRef = ptr::null();
                let res_val = JSEvaluateScript(ctx as JSContextRef, js_script, ptr::null_mut(), ptr::null_mut(), 1, &mut exc);
                JSStringRelease(js_script);

                if timed_out.load(Ordering::SeqCst) {
                    return Err(anyhow!(
                        "JS 脚本执行超时（超过 {}ms，请检查是否存在死循环）",
                        timeout.as_millis()
                    ));
                }
                if !exc.is_null() {
                    let msg = js_val_to_rust_string(ctx as JSContextRef, exc);
                    return Err(anyhow!("JS 执行报错: {}", msg));
                }
                if res_val.is_null() || JSValueIsUndefined(ctx as JSContextRef, res_val) {
                    return Ok(Value::Null);
                }
                let mut ser_exc: JSValueRef = ptr::null();
                let json_str = JSValueCreateJSONString(ctx as JSContextRef, res_val, 0, &mut ser_exc);
                if timed_out.load(Ordering::SeqCst) {
                    if !json_str.is_null() {
                        JSStringRelease(json_str);
                    }
                    return Err(anyhow!(
                        "JS 脚本执行超时（超过 {}ms，请检查是否存在死循环）",
                        timeout.as_millis()
                    ));
                }
                if !ser_exc.is_null() || json_str.is_null() {
                    let fallback = js_val_to_rust_string(ctx as JSContextRef, res_val);
                    return Ok(Value::String(fallback));
                }
                let text = js_str_to_rust(json_str);
                JSStringRelease(json_str);
                Ok(serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text)))
            })();
            JSContextGroupClearExecutionTimeLimit(group);
            JSGlobalContextRelease(ctx);
            JSContextGroupRelease(group);
            let logs = LOGS.with(|l| std::mem::take(&mut *l.borrow_mut()));
            result.map(|v| (v, logs))
        }
    }
}

#[cfg(target_os = "macos")]
fn eval_inner(
    code: &str,
    env_json: &str,
    nodes_json: &str,
    timeout: Duration,
) -> Result<(Value, Vec<String>)> {
    jsc::eval_inner(code, env_json, nodes_json, timeout)
}

#[cfg(any(not(target_os = "macos"), test))]
mod node_vm {
    use anyhow::{anyhow, Result};
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    pub(super) static ACTIVE_PIPE_THREADS: AtomicUsize = AtomicUsize::new(0);

    struct PipeThreadGuard;
    impl PipeThreadGuard {
        fn new() -> Self {
            ACTIVE_PIPE_THREADS.fetch_add(1, Ordering::SeqCst);
            Self
        }
    }
    impl Drop for PipeThreadGuard {
        fn drop(&mut self) {
            ACTIVE_PIPE_THREADS.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub(super) fn eval_inner_with_pid(
        code: &str,
        env_json: &str,
        nodes_json: &str,
        timeout: Duration,
    ) -> (Result<(Value, Vec<String>)>, Option<u32>) {
        let timeout_ms = timeout.as_millis().clamp(1, u64::MAX as u128) as u64;
        let payload = json!({
            "code": code,
            "env": serde_json::from_str::<Value>(env_json).unwrap_or_else(|_| json!({})),
            "nodes": serde_json::from_str::<Value>(nodes_json).unwrap_or_else(|_| json!({})),
            "timeoutMs": timeout_ms,
        });
        let runner = r#"
const fs = require('node:fs');
const nodeCrypto = require('node:crypto');
const vm = require('node:vm');
const payload = JSON.parse(fs.readFileSync(0, 'utf8'));
const logs = [];
const cryptoObj = Object.freeze({
  aes128CbcHex: (plain, key) => {
    let kb = Buffer.from(String(key ?? ''), 'utf8');
    if (kb.length < 16) kb = Buffer.concat([Buffer.alloc(16 - kb.length, 0x30), kb]);
    kb = kb.subarray(0, 16);
    const cipher = nodeCrypto.createCipheriv('aes-128-cbc', kb, kb);
    return Buffer.concat([cipher.update(String(plain ?? ''), 'utf8'), cipher.final()]).toString('hex');
  },
  sha256: (s) => nodeCrypto.createHash('sha256').update(String(s ?? '')).digest('hex'),
  hmacSha256: (k, s) => nodeCrypto.createHmac('sha256', String(k ?? '')).update(String(s ?? '')).digest('hex'),
  md5: (s) => nodeCrypto.createHash('md5').update(String(s ?? '')).digest('hex'),
});
const uuidFn = () => nodeCrypto.randomUUID();
const btoaFn = (s) => Buffer.from(String(s ?? ''), 'utf8').toString('base64');
const atobFn = (s) => Buffer.from(String(s ?? ''), 'base64').toString('utf8');
const pushLog = (prefix, args) => {
  if (logs.length >= 120) return;
  const parts = args.map((x) => typeof x === 'object' ? JSON.stringify(x) : String(x));
  logs.push((prefix ? [prefix, ...parts] : parts).join(' '));
};
const consoleObj = Object.freeze({
  log: (...a) => pushLog('', a),
  info: (...a) => pushLog('', a),
  warn: (...a) => pushLog('[WARN]', a),
  error: (...a) => pushLog('[ERROR]', a),
});
const sandbox = Object.assign(Object.create(null), {
  __envJson: JSON.stringify(payload.env || {}),
  __nodesJson: JSON.stringify(payload.nodes || {}),
  crypto: cryptoObj,
  uuid: uuidFn,
  btoa: btoaFn,
  atob: atobFn,
  console: consoleObj,
});
const wrapped = `(function() {
const __env = Object.freeze(JSON.parse(__envJson));
const __nodes = Object.freeze(JSON.parse(__nodesJson));
delete globalThis.__envJson;
delete globalThis.__nodesJson;
const __inputs = Object.freeze({ env: __env, nodes: __nodes });
const __out = (function(inputs, env, nodes, crypto, uuid, btoa, atob, console) {
"use strict";
${payload.code}
})(__inputs, __env, __nodes, crypto, uuid, btoa, atob, console);
return __out === undefined ? null : JSON.stringify(__out);
})()`;
const timeoutMs = Math.max(1, Number(payload.timeoutMs) || 1500);
const serialized = vm.runInNewContext(wrapped, sandbox, { timeout: timeoutMs });
const value = serialized === null || serialized === undefined ? null : JSON.parse(serialized);
process.stdout.write(JSON.stringify({ value, logs }));
"#;
        let payload_bytes = match serde_json::to_vec(&payload) {
            Ok(b) => b,
            Err(e) => return (Err(e.into()), None),
        };
        let mut child = match Command::new("node")
            .arg("-e")
            .arg(runner)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                return (
                    Err(anyhow!("当前平台未内置 JavaScriptCore，且调用 node 失败: {}", e)),
                    None,
                )
            }
        };
        let pid = child.id();
        let mut stdout_pipe = child.stdout.take();
        let mut stderr_pipe = child.stderr.take();
        let stdout_reader = std::thread::spawn(move || {
            let _guard = PipeThreadGuard::new();
            let mut buf = Vec::new();
            if let Some(ref mut out) = stdout_pipe {
                let _ = out.read_to_end(&mut buf);
            }
            buf
        });
        let stderr_reader = std::thread::spawn(move || {
            let _guard = PipeThreadGuard::new();
            let mut buf = Vec::new();
            if let Some(ref mut err) = stderr_pipe {
                let _ = err.read_to_end(&mut buf);
            }
            buf
        });

        if let Some(mut stdin) = child.stdin.take() {
            if let Err(e) = stdin.write_all(&payload_bytes) {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return (Err(e.into()), Some(pid));
            }
        }

        let deadline = Instant::now() + timeout;
        let mut timed_out = false;
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        timed_out = true;
                        let _ = child.kill();
                        match child.wait() {
                            Ok(s) => break s,
                            Err(e) => {
                                let _ = stdout_reader.join();
                                let _ = stderr_reader.join();
                                return (Err(e.into()), Some(pid));
                            }
                        }
                    }
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    std::thread::sleep(remaining.min(Duration::from_millis(10)));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return (Err(e.into()), Some(pid));
                }
            }
        };

        let stdout_bytes = stdout_reader.join().unwrap_or_default();
        let stderr_bytes = stderr_reader.join().unwrap_or_default();

        if timed_out {
            return (
                Err(anyhow!(
                    "JS 脚本执行超时（超过 {}ms，请检查是否存在死循环）",
                    timeout.as_millis()
                )),
                Some(pid),
            );
        }
        if !status.success() {
            let stderr_text = String::from_utf8_lossy(&stderr_bytes);
            if stderr_text.contains("ERR_SCRIPT_EXECUTION_TIMEOUT")
                || stderr_text.contains("Script execution timed out")
            {
                return (
                    Err(anyhow!(
                        "JS 脚本执行超时（超过 {}ms，请检查是否存在死循环）",
                        timeout.as_millis()
                    )),
                    Some(pid),
                );
            }
            return (Err(anyhow!("JS 执行报错: {}", stderr_text)), Some(pid));
        }
        let parsed: Value = match serde_json::from_slice(&stdout_bytes) {
            Ok(v) => v,
            Err(e) => return (Err(e.into()), Some(pid)),
        };
        let value = parsed.get("value").cloned().unwrap_or(Value::Null);
        let logs = parsed
            .get("logs")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        (Ok((value, logs)), Some(pid))
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn eval_inner(
        code: &str,
        env_json: &str,
        nodes_json: &str,
        timeout: Duration,
    ) -> Result<(Value, Vec<String>)> {
        eval_inner_with_pid(code, env_json, nodes_json, timeout).0
    }
}

#[cfg(not(target_os = "macos"))]
fn eval_inner(
    code: &str,
    env_json: &str,
    nodes_json: &str,
    timeout: Duration,
) -> Result<(Value, Vec<String>)> {
    node_vm::eval_inner(code, env_json, nodes_json, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypto_helpers_match_standard_vectors() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hmac_sha256_hex("key", "The quick brown fox jumps over the lazy dog"),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        assert_eq!(b64_encode("hostwren"), "aG9zdHdyZW4=");
        assert_eq!(b64_decode("aG9zdHdyZW4="), "hostwren");
    }

    #[test]
    fn jsc_sandbox_executes_crypto_logs_and_timeout() {
        let mut env = HashMap::new();
        env.insert("adminPassword".to_string(), "admin123".to_string());
        env.insert("publicKey".to_string(), "87b9ddee32d99330".to_string());
        let mut nodes = HashMap::new();
        nodes.insert(
            "pub_key".to_string(),
            StepOutput {
                status: 200,
                body: json!({ "data": { "publicKey": "87b9ddee32d99330" } }),
                ..Default::default()
            },
        );
        let outcome = eval_js_script(
            r#"
console.log("pk", inputs.nodes.pub_key.data.publicKey);
return {
  cipher: crypto.aes128CbcHex(inputs.env.adminPassword, inputs.nodes.pub_key.data.publicKey),
  sha: crypto.sha256("abc"),
  md5: crypto.md5("abc"),
  hmac: crypto.hmacSha256("key", "The quick brown fox jumps over the lazy dog"),
  id: uuid(),
  b64: atob(btoa("hello")),
  status: inputs.nodes.pub_key.$status,
};
"#,
            &env,
            &nodes,
        )
        .expect("js eval ok");
        assert_eq!(outcome.value["cipher"], "4400dc8447f9a4306faf1e6c740847fc");
        assert_eq!(outcome.value["sha"], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(outcome.value["md5"], "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(outcome.value["b64"], "hello");
        assert_eq!(outcome.value["status"], 200);
        assert!(outcome.logs.iter().any(|l| l.contains("87b9ddee32d99330")));

        let timed_out = eval_js_script_with_timeout(
            "while (true) {}",
            &env,
            &nodes,
            Duration::from_millis(120),
        );
        assert!(timed_out.is_err());
    }

    #[test]
    fn pre_and_post_hooks_support_hw_and_pm_apis() {
        let mut env = HashMap::new();
        env.insert("appKey".to_string(), "demo-key".to_string());
        let pre = eval_pre_hook(
            &[
                r#"hw.request.setHeader("X-Sig", crypto.sha256(hw.env.get("appKey")));"#.to_string(),
                r#"pm.request.headers.upsert({ key: "X-PM", value: "ok" }); hw.request.setQuery("trace", "t1"); hw.env.set("nonce", "n42");"#.to_string(),
            ],
            &env,
            &HashMap::new(),
            &PreHookReqInput {
                method: "POST".to_string(),
                url: "http://example.com/api".to_string(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(pre.header_sets.len(), 2);
        assert_eq!(pre.query_sets, vec![("trace".to_string(), "t1".to_string())]);
        assert_eq!(pre.env_updates.get("nonce").and_then(|v| v.as_deref()), Some("n42"));

        let post = eval_post_hook(
            &[r#"
const data = pm.response.json();
hw.extract("token", data.token);
pm.environment.set("lastToken", data.token);
hw.assert(hw.response.status === 200, "HTTP 状态应为 200");
pm.test("token 字段正确", () => { pm.expect(data.token).to.equal("tok-9"); });
pm.test("故意失败测试", () => { pm.expect(1).to.equal(2); });
"#
            .to_string()],
            &env,
            &HashMap::new(),
            &PostHookRespInput {
                status: 200,
                duration_ms: 15,
                headers: HashMap::new(),
                body_text: r#"{"token":"tok-9"}"#.to_string(),
            },
        )
        .unwrap();
        assert_eq!(post.extracted.get("token"), Some(&json!("tok-9")));
        assert_eq!(post.env_updates.get("lastToken").and_then(|v| v.as_deref()), Some("tok-9"));
        assert_eq!(post.assertions.len(), 3);
        assert!(post.assertions[0].passed);
        assert!(post.assertions[1].passed);
        assert!(!post.assertions[2].passed);
    }

    #[test]
    fn three_consecutive_infinite_loops_timeout_without_leaking_threads_or_children() {
        let env = HashMap::new();
        let nodes = HashMap::new();
        let started = Instant::now();
        for i in 0..3 {
            let res = eval_js_script_with_timeout(
                "while (true) {}",
                &env,
                &nodes,
                Duration::from_millis(120),
            );
            let err = res.expect_err(&format!("iteration {} must time out", i));
            assert!(err.to_string().contains("超时"), "unexpected error: {}", err);
        }
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "3 timeouts took too long: {:?}",
            started.elapsed()
        );
        #[cfg(target_os = "macos")]
        assert_eq!(
            jsc::ACTIVE_EVALS.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        let ok = eval_js_script("return 40 + 2;", &env, &nodes).expect("post-timeout eval ok");
        assert_eq!(ok.value, json!(42));
    }

    #[test]
    fn node_vm_sandbox_hides_require_and_process_and_reaps_children_after_three_timeouts() {
        let node_check = std::process::Command::new("node").arg("-v").output();
        assert!(node_check.is_ok(), "node must be installed to run node_vm test");

        let env_json = serde_json::to_string(&json!({
            "adminPassword": "demo-password",
            "publicKey": "87b9ddee32d99330"
        }))
        .unwrap();
        let nodes_json = serde_json::to_string(&json!({
            "pub_key": { "$status": 200, "data": { "publicKey": "87b9ddee32d99330" } }
        }))
        .unwrap();

        let (res, _) = node_vm::eval_inner_with_pid(
            r#"
console.log("node_vm", inputs.nodes.pub_key.data.publicKey);
return {
  req: typeof require,
  proc: typeof process,
  mod: typeof module,
  buf: typeof Buffer,
  glob: typeof global,
  sha: crypto.sha256("abc"),
  md5: crypto.md5("abc"),
  hmac: crypto.hmacSha256("key", "The quick brown fox jumps over the lazy dog"),
  b64: atob(btoa("hello")),
  id: uuid(),
  status: inputs.nodes.pub_key.$status,
};
"#,
            &env_json,
            &nodes_json,
            Duration::from_millis(1500),
        );
        let (val, logs) = res.expect("node_vm eval ok");
        assert_eq!(val["req"], "undefined");
        assert_eq!(val["proc"], "undefined");
        assert_eq!(val["mod"], "undefined");
        assert_eq!(val["buf"], "undefined");
        assert_eq!(val["glob"], "undefined");
        assert_eq!(
            val["sha"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(val["md5"], "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            val["hmac"],
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        assert_eq!(val["b64"], "hello");
        assert_eq!(val["status"], 200);
        assert!(logs.iter().any(|l| l.contains("87b9ddee32d99330")));

        let mut pids = Vec::new();
        for i in 0..3 {
            let (loop_res, pid) = node_vm::eval_inner_with_pid(
                "while (true) {}",
                "{}",
                "{}",
                Duration::from_millis(200),
            );
            let err = loop_res.expect_err(&format!("node_vm loop {} should time out", i));
            assert!(err.to_string().contains("超时"), "unexpected error: {}", err);
            if let Some(p) = pid {
                pids.push(p);
            }
        }
        assert_eq!(pids.len(), 3);
        assert_eq!(
            node_vm::ACTIVE_PIPE_THREADS.load(std::sync::atomic::Ordering::SeqCst),
            0
        );
        #[cfg(unix)]
        for pid in pids {
            let alive = std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            assert!(!alive, "node child pid {} should be reaped", pid);
        }

        let (after_res, _) = node_vm::eval_inner_with_pid(
            "return 20 + 22;",
            "{}",
            "{}",
            Duration::from_millis(1500),
        );
        let (after_val, _) = after_res.expect("node_vm post-timeout eval ok");
        assert_eq!(after_val, json!(42));
    }
}
