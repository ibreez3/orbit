use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::Result;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use chrono::Utc;
use orbit_core::db::Database;
use orbit_core::models::ServerInput;
use orbit_core::sync::envelope::{open_payload, seal_payload, EncryptedEnvelope};
use orbit_core::sync::merge::{extract_snapshot, merge_snapshot};
use orbit_core::sync::providers::{
    build_signed_request, HttpRequestSpec, HttpResponseData, SyncEndpointConfig, SyncTransport,
};
use orbit_core::sync::{
    export_encrypted_backup, import_encrypted_backup, run_remote_sync_with_iterations,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "orbit-sync-test-{}-{}",
        label,
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_server(name: &str, host: &str, pw: &str) -> ServerInput {
    ServerInput {
        name: name.into(),
        host: host.into(),
        port: Some(22),
        group_name: None,
        auth_type: Some("password".into()),
        username: "ops".into(),
        password: Some(pw.into()),
        private_key: None,
        key_source: None,
        key_file_path: None,
        key_passphrase: None,
        credential_group_id: None,
        jump_server_id: None,
        folder_id: None,
        ..Default::default()
    }
}

#[test]
fn orbsync1_envelope_encrypts_detects_wrong_passphrase_and_tampering() {
    let plaintext = b"{\"servers\":[{\"id\":\"1\",\"password\":\"s3cr3t\"}]}";
    let sealed = seal_payload(plaintext, "correct-horse-battery-staple").unwrap();

    let decrypted = open_payload(&sealed, "correct-horse-battery-staple").unwrap();
    assert_eq!(decrypted, plaintext);

    // Wrong passphrase must fail
    assert!(open_payload(&sealed, "wrong-passphrase").is_err());

    // Tampered ciphertext must fail
    let mut env: EncryptedEnvelope = serde_json::from_slice(&sealed).unwrap();
    let mut ct = BASE64.decode(&env.ciphertext_b64).unwrap();
    ct[0] ^= 0xff;
    env.ciphertext_b64 = BASE64.encode(ct);
    let tampered_ct = serde_json::to_vec(&env).unwrap();
    assert!(open_payload(&tampered_ct, "correct-horse-battery-staple").is_err());

    // Tampered AAD (schemaVersion / iterations) must fail
    let mut env2: EncryptedEnvelope = serde_json::from_slice(&sealed).unwrap();
    env2.iterations += 1;
    let tampered_aad = serde_json::to_vec(&env2).unwrap();
    assert!(open_payload(&tampered_aad, "correct-horse-battery-staple").is_err());
}

#[test]
fn offline_backup_and_two_device_tombstone_merge_converge() {
    let dir = temp_dir("merge");
    let db_a = Database::new(dir.join("a.db").to_str().unwrap()).unwrap();
    let db_b = Database::new(dir.join("b.db").to_str().unwrap()).unwrap();

    let s1 = db_a.add_server(&sample_server("prod-1", "10.0.0.1", "pw1")).unwrap();
    let s2 = db_a.add_server(&sample_server("prod-2", "10.0.0.2", "pw2")).unwrap();

    let bak = dir.join("vault.hostwrenbak");
    let count = export_encrypted_backup(&db_a, &bak, "sync-pass-123").unwrap();
    assert_eq!(count, 2);

    let r_b = import_encrypted_backup(&db_b, &bak, "sync-pass-123").unwrap();
    assert_eq!(r_b.applied_upserts, 2);
    assert_eq!(db_b.get_server(&s1.id).unwrap().password, "pw1");
    assert_eq!(db_b.get_server(&s2.id).unwrap().password, "pw2");

    // Device A deletes s2 (writes tombstone), Device B adds s3
    std::thread::sleep(std::time::Duration::from_millis(10));
    db_a.delete_server(&s2.id).unwrap();
    let s3 = db_b.add_server(&sample_server("prod-3", "10.0.0.3", "pw3")).unwrap();

    let snap_a = extract_snapshot(&db_a).unwrap();
    let rep_b = merge_snapshot(&db_b, &snap_a).unwrap();
    assert_eq!(rep_b.applied_deletes, 1);
    assert!(rep_b.needs_push);

    let snap_b = extract_snapshot(&db_b).unwrap();
    let rep_a = merge_snapshot(&db_a, &snap_b).unwrap();
    assert_eq!(rep_a.applied_upserts, 1);

    let list_a: Vec<String> = db_a.list_servers().unwrap().into_iter().map(|s| s.id).collect();
    let list_b: Vec<String> = db_b.list_servers().unwrap().into_iter().map(|s| s.id).collect();
    assert_eq!(list_a.len(), 2);
    assert_eq!(list_b.len(), 2);
    assert!(list_a.contains(&s1.id) && list_a.contains(&s3.id) && !list_a.contains(&s2.id));
    assert!(list_b.contains(&s1.id) && list_b.contains(&s3.id) && !list_b.contains(&s2.id));

    let _ = fs::remove_dir_all(&dir);
}

struct MockTransport {
    state: Mutex<(Option<Vec<u8>>, Option<String>, bool)>, // (body, etag, inject_once_412)
}

impl SyncTransport for MockTransport {
    fn send(&self, req: &HttpRequestSpec) -> Result<HttpResponseData> {
        let mut guard = self.state.lock().unwrap();
        match req.method.as_str() {
            "GET" => {
                if let Some(ref body) = guard.0 {
                    Ok(HttpResponseData {
                        status: 200,
                        etag: guard.1.clone(),
                        body: body.clone(),
                    })
                } else {
                    Ok(HttpResponseData {
                        status: 404,
                        etag: None,
                        body: Vec::new(),
                    })
                }
            }
            "PUT" => {
                if guard.2 {
                    guard.2 = false;
                    return Ok(HttpResponseData {
                        status: 412,
                        etag: guard.1.clone(),
                        body: Vec::new(),
                    });
                }
                let body = BASE64.decode(req.body_b64.as_deref().unwrap_or("")).unwrap();
                let next_etag = format!("\"v{}\"", body.len());
                guard.0 = Some(body);
                guard.1 = Some(next_etag.clone());
                Ok(HttpResponseData {
                    status: 200,
                    etag: Some(next_etag),
                    body: Vec::new(),
                })
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn enforces_https_generates_s3_sigv4_and_retries_on_etag_412() {
    let insecure_cfg = SyncEndpointConfig {
        provider: "webdav".into(),
        endpoint_url: "http://nas.local/dav".into(),
        remote_path: "sync-vault.orbsync".into(),
        username: "u".into(),
        password_or_secret: "p".into(),
        access_key: String::new(),
        region: String::new(),
        bucket: String::new(),
        allow_insecure_http: false,
    };
    assert!(build_signed_request(&insecure_cfg, "GET", None, None, false, Utc::now()).is_err());

    let s3_cfg = SyncEndpointConfig {
        provider: "s3".into(),
        endpoint_url: "https://s3.us-east-1.amazonaws.com".into(),
        remote_path: "hostwren/vault.orbsync".into(),
        username: String::new(),
        password_or_secret: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY".into(),
        access_key: "AKIAIOSFODNN7EXAMPLE".into(),
        region: "us-east-1".into(),
        bucket: "my-bucket".into(),
        allow_insecure_http: false,
    };
    let signed = build_signed_request(&s3_cfg, "PUT", Some(b"hello"), None, true, Utc::now()).unwrap();
    let auth = signed
        .headers
        .iter()
        .find(|(k, _)| k == "Authorization")
        .map(|(_, v)| v.as_str())
        .unwrap();
    assert!(auth.starts_with("AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/"));
    assert!(auth.contains("Signature="));

    let dir = temp_dir("etag");
    let db = Database::new(dir.join("sync.db").to_str().unwrap()).unwrap();
    db.add_server(&sample_server("srv-retry", "10.0.0.8", "pw8")).unwrap();

    let transport = MockTransport {
        state: Mutex::new((None, None, true)),
    };
    let res = run_remote_sync_with_iterations(&db, &s3_cfg, "pass-xyz", &transport, 2_000).unwrap();
    assert!(res.pushed);
    assert_eq!(res.retries, 1);
    assert!(res.remote_etag.is_some());

    let _ = fs::remove_dir_all(&dir);
}
