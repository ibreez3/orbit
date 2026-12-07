pub mod envelope;
pub mod merge;
pub mod providers;

use std::fs;
use std::path::Path;

use anyhow::{bail, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::db::Database;
use envelope::{open_payload, seal_payload, seal_payload_with_iterations, DEFAULT_KDF_ITERATIONS};
use merge::{extract_snapshot, merge_snapshot, SyncMergeReport, SyncSnapshot};
use providers::{build_signed_request, HttpRequestSpec, SyncEndpointConfig, SyncTransport};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunResult {
    pub report: SyncMergeReport,
    pub pushed: bool,
    pub retries: usize,
    pub remote_etag: Option<String>,
}

pub fn export_encrypted_backup(db: &Database, path: &Path, passphrase: &str) -> Result<usize> {
    let snapshot = extract_snapshot(db)?;
    let count = snapshot.servers.len()
        + snapshot.credential_groups.len()
        + snapshot.database_connections.len()
        + snapshot.tunnel_rules.len()
        + snapshot.snippets.len();
    let json = serde_json::to_vec(&snapshot)?;
    let sealed = seal_payload(&json, passphrase)?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(path, sealed)?;
    Ok(count)
}

pub fn import_encrypted_backup(
    db: &Database,
    path: &Path,
    passphrase: &str,
) -> Result<SyncMergeReport> {
    let bytes = fs::read(path)?;
    let plaintext = open_payload(&bytes, passphrase)?;
    let remote: SyncSnapshot = serde_json::from_slice(&plaintext)?;
    merge_snapshot(db, &remote)
}

pub fn run_remote_sync(
    db: &Database,
    config: &SyncEndpointConfig,
    passphrase: &str,
    transport: &dyn SyncTransport,
) -> Result<SyncRunResult> {
    run_remote_sync_with_iterations(db, config, passphrase, transport, DEFAULT_KDF_ITERATIONS)
}

pub fn run_remote_sync_with_iterations(
    db: &Database,
    config: &SyncEndpointConfig,
    passphrase: &str,
    transport: &dyn SyncTransport,
    kdf_iterations: u32,
) -> Result<SyncRunResult> {
    let max_attempts = 2;
    let mut retries = 0;

    for attempt in 0..max_attempts {
        let get_req = build_signed_request(config, "GET", None, None, false, Utc::now())?;
        let get_resp = transport.send(&get_req)?;

        let (remote_snapshot, remote_etag, remote_existed) = match get_resp.status {
            200..=299 => {
                let plain = open_payload(&get_resp.body, passphrase)?;
                let snap: SyncSnapshot = serde_json::from_slice(&plain)?;
                (snap, get_resp.etag, true)
            }
            404 => (SyncSnapshot::default(), None, false),
            401 | 403 => bail!("远端同步鉴权失败 (HTTP {})，请检查账号或密钥", get_resp.status),
            code => bail!("拉取远端同步包失败 (HTTP {})", code),
        };

        let report = merge_snapshot(db, &remote_snapshot)?;
        let should_push = report.needs_push || !remote_existed;

        if !should_push {
            return Ok(SyncRunResult {
                report,
                pushed: false,
                retries,
                remote_etag,
            });
        }

        let converged = extract_snapshot(db)?;
        let converged_json = serde_json::to_vec(&converged)?;
        let sealed = seal_payload_with_iterations(&converged_json, passphrase, kdf_iterations)?;
        let put_req = build_signed_request(
            config,
            "PUT",
            Some(&sealed),
            remote_etag.as_deref(),
            !remote_existed,
            Utc::now(),
        )?;
        let put_resp = transport.send(&put_req)?;

        match put_resp.status {
            200..=299 => {
                return Ok(SyncRunResult {
                    report,
                    pushed: true,
                    retries,
                    remote_etag: put_resp.etag.or(remote_etag),
                });
            }
            412 if attempt + 1 < max_attempts => {
                retries += 1;
                continue;
            }
            412 => bail!("远端同步包持续并发冲突 (HTTP 412)，请稍后重试"),
            code => bail!("上传加密同步包失败 (HTTP {})", code),
        }
    }

    unreachable!()
}

pub fn prepare_pull_request(config: &SyncEndpointConfig) -> Result<HttpRequestSpec> {
    build_signed_request(config, "GET", None, None, false, Utc::now())
}

pub fn apply_pulled_and_prepare_push(
    db: &Database,
    config: &SyncEndpointConfig,
    passphrase: &str,
    remote_status: u16,
    remote_body: &[u8],
    remote_etag: Option<&str>,
) -> Result<(SyncMergeReport, Option<HttpRequestSpec>)> {
    let (remote_snapshot, remote_existed) = match remote_status {
        200..=299 => {
            let plain = open_payload(remote_body, passphrase)?;
            let snap: SyncSnapshot = serde_json::from_slice(&plain)?;
            (snap, true)
        }
        404 => (SyncSnapshot::default(), false),
        401 | 403 => bail!("远端同步鉴权失败 (HTTP {})", remote_status),
        code => bail!("拉取远端同步包失败 (HTTP {})", code),
    };

    let report = merge_snapshot(db, &remote_snapshot)?;
    if !report.needs_push && remote_existed {
        return Ok((report, None));
    }

    let converged = extract_snapshot(db)?;
    let sealed = seal_payload(&serde_json::to_vec(&converged)?, passphrase)?;
    let put_req = build_signed_request(
        config,
        "PUT",
        Some(&sealed),
        remote_etag,
        !remote_existed,
        Utc::now(),
    )?;
    Ok((report, Some(put_req)))
}
