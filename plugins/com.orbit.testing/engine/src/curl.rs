use crate::models::{ApiRequestSpec, KeyValueItem};
use anyhow::{anyhow, bail, Result};
use std::collections::HashMap;
use url::Url;
use uuid::Uuid;

pub fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

pub fn is_sensitive_header(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "set-cookie" | "x-api-key"
    ) || lower.contains("token")
        || lower.contains("secret")
}

pub fn replace_secrets(input: &str, secrets: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for val in secrets.values() {
        if !val.is_empty() {
            out = out.replace(val, "***");
        }
    }
    out
}

pub fn redact_header_value(name: &str, value: &str, secrets: &HashMap<String, String>) -> String {
    if is_sensitive_header(name) {
        if let Some((scheme, _)) = value.split_once(' ') {
            if matches!(scheme.to_ascii_lowercase().as_str(), "bearer" | "basic" | "digest" | "token") {
                return format!("{} ***", scheme);
            }
        }
        return "***".to_string();
    }
    replace_secrets(value, secrets)
}

fn is_sensitive_query_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "sign"
        || lower == "signature"
        || lower == "api_key"
        || lower == "apikey"
        || lower == "passwd"
        || lower.contains("token")
        || lower.contains("secret")
        || lower.contains("password")
}

pub fn redact_url_query(raw_url: &str, secrets: &HashMap<String, String>) -> String {
    let cleaned = replace_secrets(raw_url, secrets);
    if let Ok(parsed) = Url::parse(&cleaned) {
        let mut rebuilt = parsed.clone();
        if parsed.password().is_some() {
            let _ = rebuilt.set_password(Some("***"));
        }
        if parsed.query().is_some() {
            let mut pairs = rebuilt.query_pairs_mut();
            pairs.clear();
            for (k, v) in parsed.query_pairs() {
                if is_sensitive_query_key(&k) {
                    pairs.append_pair(&k, "***");
                } else {
                    pairs.append_pair(&k, &v);
                }
            }
        }
        return rebuilt.to_string();
    }
    if let Some((prefix, rest)) = cleaned.split_once('?') {
        let (query_part, frag_part) = match rest.split_once('#') {
            Some((q, f)) => (q, Some(f)),
            None => (rest, None),
        };
        let redacted_query = query_part
            .split('&')
            .map(|pair| {
                if let Some((k, _)) = pair.split_once('=') {
                    if is_sensitive_query_key(k) {
                        return format!("{}=***", k);
                    }
                }
                pair.to_string()
            })
            .collect::<Vec<_>>()
            .join("&");
        return match frag_part {
            Some(f) => format!("{}?{}#{}", prefix, redacted_query, f),
            None => format!("{}?{}", prefix, redacted_query),
        };
    }
    cleaned
}

pub fn redact_urls_in_text(input: &str, secrets: &HashMap<String, String>) -> String {
    let cleaned = replace_secrets(input, secrets);
    const PREFIXES: &[&str] = &[
        "http://",
        "https://",
        "mysql://",
        "postgres://",
        "postgresql://",
    ];
    let bytes = cleaned.as_bytes();
    let mut out = String::with_capacity(cleaned.len());
    let mut i = 0usize;
    while i < cleaned.len() {
        let rest = &cleaned[i..];
        let matched_prefix = PREFIXES.iter().find(|p| {
            rest.len() >= p.len()
                && rest.as_bytes()[..p.len()].eq_ignore_ascii_case(p.as_bytes())
        });
        if matched_prefix.is_some() {
            let mut end = i;
            while end < bytes.len() {
                let ch = cleaned[end..].chars().next().unwrap();
                if ch.is_whitespace()
                    || matches!(
                        ch,
                        ')' | ']' | '}' | '>' | '"' | '\'' | ',' | ';' | '）' | '，' | '。'
                    )
                {
                    break;
                }
                end += ch.len_utf8();
            }
            let url_slice = &cleaned[i..end];
            out.push_str(&redact_url_query(url_slice, secrets));
            i = end;
        } else {
            let ch = rest.chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn build_curl_command(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body_mode: &str,
    body_text: &str,
    form_items: &[(String, String)],
    verify_tls: bool,
    follow_redirects: bool,
    redact: bool,
    secrets: &HashMap<String, String>,
) -> String {
    let mut parts = vec![format!("curl -X {}", method.trim().to_uppercase())];
    if follow_redirects {
        parts.push("  -L".to_string());
    }
    if !verify_tls {
        parts.push("  -k".to_string());
    }
    for (k, v) in headers {
        let display_val = if redact {
            redact_header_value(k, v, secrets)
        } else {
            v.clone()
        };
        parts.push(format!("  -H {}", shell_single_quote(&format!("{}: {}", k, display_val))));
    }
    if body_mode == "formdata" {
        for (k, v) in form_items {
            let val = if redact { replace_secrets(v, secrets) } else { v.clone() };
            parts.push(format!("  -F {}", shell_single_quote(&format!("{}={}", k, val))));
        }
    } else if body_mode != "none" && !body_text.is_empty() {
        let body_val = if redact {
            replace_secrets(body_text, secrets)
        } else {
            body_text.to_string()
        };
        parts.push(format!("  --data-raw {}", shell_single_quote(&body_val)));
    }
    let final_url = if redact {
        redact_url_query(url, secrets)
    } else {
        url.to_string()
    };
    parts.push(format!("  {}", shell_single_quote(&final_url)));
    parts.join(" \\\n")
}

pub fn parse_curl(raw: &str) -> Result<ApiRequestSpec> {
    let normalized = raw
        .replace("\\\r\n", " ")
        .replace("\\\n", " ")
        .replace("\r\n", " ")
        .replace('\n', " ");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        bail!("cURL 内容为空");
    }
    let tokens = shell_words::split(trimmed).map_err(|e| anyhow!("解析 cURL 参数失败: {}", e))?;
    if tokens.is_empty() {
        bail!("cURL 内容为空");
    }
    let start_idx = if tokens[0].eq_ignore_ascii_case("curl") {
        1
    } else {
        0
    };

    let mut spec = ApiRequestSpec::default_with_id(format!("req-{}", Uuid::new_v4()), "导入的 cURL");
    let mut explicit_method: Option<String> = None;
    let mut raw_url: Option<String> = None;
    let mut data_parts: Vec<String> = vec![];
    let mut form_parts: Vec<KeyValueItem> = vec![];
    let mut has_form = false;
    let mut has_urlencode = false;

    let mut i = start_idx;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        match tok {
            "-X" | "--request" => {
                if let Some(m) = tokens.get(i + 1) {
                    explicit_method = Some(m.to_uppercase());
                    i += 1;
                }
            }
            "-H" | "--header" => {
                if let Some(h) = tokens.get(i + 1) {
                    if let Some((k, v)) = h.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        if key.eq_ignore_ascii_case("authorization") {
                            if let Some(bearer) = val.strip_prefix("Bearer ").or_else(|| val.strip_prefix("bearer ")) {
                                spec.auth.kind = "bearer".to_string();
                                spec.auth.token = bearer.trim().to_string();
                            } else {
                                spec.headers.push(kv(key, val));
                            }
                        } else {
                            spec.headers.push(kv(key, val));
                        }
                    }
                    i += 1;
                }
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--data-ascii" => {
                if let Some(d) = tokens.get(i + 1) {
                    data_parts.push(d.clone());
                    i += 1;
                }
            }
            "--data-urlencode" => {
                if let Some(d) = tokens.get(i + 1) {
                    has_urlencode = true;
                    data_parts.push(d.clone());
                    i += 1;
                }
            }
            "-F" | "--form" => {
                if let Some(f) = tokens.get(i + 1) {
                    has_form = true;
                    if let Some((k, v)) = f.split_once('=') {
                        form_parts.push(kv(k.trim(), v.trim()));
                    }
                    i += 1;
                }
            }
            "-u" | "--user" => {
                if let Some(creds) = tokens.get(i + 1) {
                    let (u, p) = creds.split_once(':').unwrap_or((creds.as_str(), ""));
                    spec.auth.kind = "basic".to_string();
                    spec.auth.username = u.to_string();
                    spec.auth.password = p.to_string();
                    i += 1;
                }
            }
            "-k" | "--insecure" => spec.settings.verify_tls = false,
            "-L" | "--location" => spec.settings.follow_redirects = true,
            "--url" => {
                if let Some(u) = tokens.get(i + 1) {
                    raw_url = Some(u.clone());
                    i += 1;
                }
            }
            other if other.starts_with("-X") && other.len() > 2 => {
                explicit_method = Some(other[2..].to_uppercase());
            }
            other if other.starts_with("http://") || other.starts_with("https://") => {
                if raw_url.is_none() {
                    raw_url = Some(other.to_string());
                }
            }
            other if other.starts_with("--compressed") || other == "-s" || other == "--silent" || other == "-i" || other == "-v" => {}
            other if other.starts_with('-') => {
                if matches!(other, "-o" | "--output" | "-A" | "--user-agent" | "-b" | "--cookie" | "-e" | "--referer" | "--connect-timeout" | "-m" | "--max-time") {
                    i += 1;
                }
            }
            other => {
                if raw_url.is_none() {
                    raw_url = Some(other.to_string());
                }
            }
        }
        i += 1;
    }

    let url_str = raw_url.ok_or_else(|| anyhow!("未在 cURL 中找到 URL"))?;
    if let Ok(mut parsed) = Url::parse(&url_str) {
        for (k, v) in parsed.query_pairs() {
            spec.params.push(kv(&k, &v));
        }
        parsed.set_query(None);
        spec.url = parsed.to_string();
        if let Some(seg) = parsed.path_segments().and_then(|s| s.filter(|p| !p.is_empty()).last()) {
            spec.name = seg.to_string();
        }
    } else {
        spec.url = url_str;
    }

    if has_form {
        spec.body_mode = "formdata".to_string();
        spec.body_form = form_parts;
    } else if !data_parts.is_empty() {
        let joined = data_parts.join("&");
        let content_type = spec
            .headers
            .iter()
            .find(|h| h.key.eq_ignore_ascii_case("content-type"))
            .map(|h| h.value.to_lowercase())
            .unwrap_or_default();
        if has_urlencode || content_type.contains("application/x-www-form-urlencoded") {
            spec.body_mode = "urlencoded".to_string();
            for pair in joined.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    spec.body_form.push(kv(k, v));
                }
            }
        } else if content_type.contains("json") || serde_json::from_str::<serde_json::Value>(&joined).is_ok() {
            spec.body_mode = "json".to_string();
            spec.body_text = serde_json::from_str::<serde_json::Value>(&joined)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok())
                .unwrap_or(joined);
        } else {
            spec.body_mode = "raw".to_string();
            spec.body_text = joined;
        }
    }

    spec.method = explicit_method.unwrap_or_else(|| {
        if has_form || !data_parts.is_empty() {
            "POST".to_string()
        } else {
            "GET".to_string()
        }
    });

    Ok(spec)
}

fn kv(key: &str, value: &str) -> KeyValueItem {
    KeyValueItem {
        id: format!("kv-{}", Uuid::new_v4()),
        enabled: true,
        key: key.to_string(),
        value: value.to_string(),
        description: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_curl_command_quotes_and_redacts_secrets() {
        let mut secrets = HashMap::new();
        secrets.insert("tok".to_string(), "super-secret-xyz".to_string());
        let headers = vec![
            ("Authorization".to_string(), "Bearer super-secret-xyz".to_string()),
            ("Content-Type".to_string(), "application/json".to_string()),
        ];
        let raw_cmd = build_curl_command(
            "POST",
            "https://example.com/api?sign=abc123&name=it's",
            &headers,
            "json",
            r#"{"msg":"it's super-secret-xyz"}"#,
            &[],
            false,
            true,
            false,
            &secrets,
        );
        assert!(raw_cmd.contains("curl -X POST"));
        assert!(raw_cmd.contains("-L"));
        assert!(raw_cmd.contains("-k"));
        assert!(raw_cmd.contains("Bearer super-secret-xyz"));
        assert!(raw_cmd.contains("'\\''"));
        assert!(raw_cmd.contains("sign=abc123"));

        let safe_cmd = build_curl_command(
            "POST",
            "https://example.com/api?sign=abc123&name=ok",
            &headers,
            "json",
            r#"{"msg":"super-secret-xyz"}"#,
            &[],
            false,
            true,
            true,
            &secrets,
        );
        assert!(!safe_cmd.contains("super-secret-xyz"));
        assert!(safe_cmd.contains("Authorization: Bearer ***"));
        assert!(safe_cmd.contains("sign=%2A%2A%2A") || safe_cmd.contains("sign=***"));
        assert!(safe_cmd.contains(r#"{"msg":"***"}"#));
    }

    #[test]
    fn redact_urls_in_text_strips_tokens_passwords_and_secrets() {
        let mut secrets = HashMap::new();
        secrets.insert("apiKey".to_string(), "RAW_SECRET_VALUE".to_string());

        let req_err = "error sending request for url (http://127.0.0.1:9/hook?access_token=SECRET&x=1): connection refused";
        let redacted = redact_urls_in_text(req_err, &secrets);
        assert!(!redacted.contains("SECRET"));
        assert!(redacted.contains("x=1"));
        assert!(redacted.contains("connection refused"));

        let malformed = "failed calling http://[bad-url/hook?access_token=SECRET&ok=yes#frag RAW_SECRET_VALUE";
        let redacted_bad = redact_urls_in_text(malformed, &secrets);
        assert!(!redacted_bad.contains("SECRET"));
        assert!(!redacted_bad.contains("RAW_SECRET_VALUE"));
        assert!(redacted_bad.contains("access_token=***"));
        assert!(redacted_bad.contains("ok=yes#frag"));

        let db_err = "dial postgres://admin:dbpass@127.0.0.1:5432/prod?password=pw2 failed";
        let redacted_db = redact_urls_in_text(db_err, &secrets);
        assert!(!redacted_db.contains("dbpass"));
        assert!(!redacted_db.contains("pw2"));
    }
}
