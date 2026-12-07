use anyhow::{anyhow, bail, Result};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::sync::envelope::hmac_sha256;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEndpointConfig {
    pub provider: String, // "webdav" | "s3"
    pub endpoint_url: String,
    pub remote_path: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password_or_secret: String,
    #[serde(default)]
    pub access_key: String,
    #[serde(default)]
    pub region: String,
    #[serde(default)]
    pub bucket: String,
    #[serde(default)]
    pub allow_insecure_http: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpRequestSpec {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponseData {
    pub status: u16,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

pub trait SyncTransport {
    fn send(&self, req: &HttpRequestSpec) -> Result<HttpResponseData>;
}

pub fn validate_endpoint_url(url: &str, allow_insecure_http: bool) -> Result<String> {
    let trimmed = url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        bail!("同步端点 URL 不能为空");
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(trimmed.to_string());
    }
    if lower.starts_with("http://") {
        if !allow_insecure_http {
            bail!("为保障传输安全，默认要求使用 HTTPS 端点；若确需访问局域网 HTTP，请显式勾选允许不安全 HTTP");
        }
        return Ok(trimmed.to_string());
    }
    bail!("同步端点必须以 https:// 或 http:// 开头");
}

fn normalized_object_path(remote_path: &str) -> String {
    let trimmed = remote_path.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        "sync-vault.orbsync".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sha256_hex_bytes(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    hex_encode(&digest)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn extract_host_and_path(full_url: &str) -> Result<(String, String)> {
    let after_scheme = full_url
        .split_once("://")
        .map(|(_, r)| r)
        .ok_or_else(|| anyhow!("无效的 URL: {full_url}"))?;
    if let Some((host, path)) = after_scheme.split_once('/') {
        Ok((host.to_string(), format!("/{path}")))
    } else {
        Ok((after_scheme.to_string(), "/".to_string()))
    }
}

pub fn build_signed_request(
    config: &SyncEndpointConfig,
    method: &str,
    body: Option<&[u8]>,
    if_match_etag: Option<&str>,
    if_none_match_star: bool,
    now: DateTime<Utc>,
) -> Result<HttpRequestSpec> {
    let base = validate_endpoint_url(&config.endpoint_url, config.allow_insecure_http)?;
    let object_path = normalized_object_path(&config.remote_path);

    match config.provider.as_str() {
        "webdav" => {
            let url = format!("{base}/{object_path}");
            let mut headers = Vec::new();
            if !config.username.is_empty() || !config.password_or_secret.is_empty() {
                let token = BASE64.encode(format!("{}:{}", config.username, config.password_or_secret));
                headers.push(("Authorization".to_string(), format!("Basic {token}")));
            }
            if method == "PUT" {
                headers.push(("Content-Type".to_string(), "application/octet-stream".to_string()));
                if let Some(etag) = if_match_etag {
                    headers.push(("If-Match".to_string(), etag.to_string()));
                } else if if_none_match_star {
                    headers.push(("If-None-Match".to_string(), "*".to_string()));
                }
            }
            Ok(HttpRequestSpec {
                method: method.to_string(),
                url,
                headers,
                body_b64: body.map(|b| BASE64.encode(b)),
            })
        }
        "s3" => {
            if config.access_key.trim().is_empty() || config.password_or_secret.trim().is_empty() {
                bail!("S3 同步必须填写 Access Key 与 Secret Key");
            }
            let region = if config.region.trim().is_empty() {
                "us-east-1"
            } else {
                config.region.trim()
            };
            let full_url = if config.bucket.trim().is_empty() {
                format!("{base}/{object_path}")
            } else {
                format!("{base}/{}/{}", config.bucket.trim().trim_matches('/'), object_path)
            };
            let (host, canonical_uri) = extract_host_and_path(&full_url)?;
            let payload_bytes = body.unwrap_or(&[]);
            let payload_hash = sha256_hex_bytes(payload_bytes);
            let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
            let date_stamp = now.format("%Y%m%d").to_string();

            let mut canonical_headers_vec = vec![
                ("host".to_string(), host.clone()),
                ("x-amz-content-sha256".to_string(), payload_hash.clone()),
                ("x-amz-date".to_string(), amz_date.clone()),
            ];
            if method == "PUT" {
                if let Some(etag) = if_match_etag {
                    canonical_headers_vec.push(("if-match".to_string(), etag.to_string()));
                } else if if_none_match_star {
                    canonical_headers_vec.push(("if-none-match".to_string(), "*".to_string()));
                }
            }
            canonical_headers_vec.sort_by(|a, b| a.0.cmp(&b.0));

            let canonical_headers: String = canonical_headers_vec
                .iter()
                .map(|(k, v)| format!("{k}:{v}\n"))
                .collect();
            let signed_headers: String = canonical_headers_vec
                .iter()
                .map(|(k, _)| k.as_str())
                .collect::<Vec<_>>()
                .join(";");

            let canonical_request = format!(
                "{method}\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}"
            );
            let scope = format!("{date_stamp}/{region}/s3/aws4_request");
            let string_to_sign = format!(
                "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
                sha256_hex_bytes(canonical_request.as_bytes())
            );

            let k_date = hmac_sha256(
                format!("AWS4{}", config.password_or_secret).as_bytes(),
                date_stamp.as_bytes(),
            );
            let k_region = hmac_sha256(&k_date, region.as_bytes());
            let k_service = hmac_sha256(&k_region, b"s3");
            let k_signing = hmac_sha256(&k_service, b"aws4_request");
            let signature = hex_encode(&hmac_sha256(&k_signing, string_to_sign.as_bytes()));

            let authorization = format!(
                "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
                config.access_key.trim(),
                scope,
                signed_headers,
                signature
            );

            let mut headers = vec![
                ("Host".to_string(), host),
                ("x-amz-date".to_string(), amz_date),
                ("x-amz-content-sha256".to_string(), payload_hash),
                ("Authorization".to_string(), authorization),
            ];
            if method == "PUT" {
                headers.push(("Content-Type".to_string(), "application/octet-stream".to_string()));
                if let Some(etag) = if_match_etag {
                    headers.push(("If-Match".to_string(), etag.to_string()));
                } else if if_none_match_star {
                    headers.push(("If-None-Match".to_string(), "*".to_string()));
                }
            }

            Ok(HttpRequestSpec {
                method: method.to_string(),
                url: full_url,
                headers,
                body_b64: body.map(|b| BASE64.encode(b)),
            })
        }
        other => bail!("不支持的同步存储类型: {other}"),
    }
}
