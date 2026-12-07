use std::fs;
use std::path::PathBuf;

use orbit_core::db::Database;
use orbit_core::models::ServerInput;
use orbit_core::ssh_import::{
    apply_ssh_import, preview_ssh_config, ConflictAction, SshCandidateStatus,
    SshImportApplyRequest, SshImportSelectionItem,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "orbit-ssh-import-test-{}-{}",
        label,
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn parses_first_match_wins_wildcards_negation_and_includes() {
    let dir = temp_dir("basic");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let conf_d = dir.join("conf.d");
    fs::create_dir_all(&conf_d).unwrap();

    let key_file = dir.join("id_ed25519");
    fs::write(&key_file, "dummy key").unwrap();

    fs::write(
        conf_d.join("prod.conf"),
        format!(
            "Host prod-web prod-api\n  HostName %h.internal.example\n  User deploy\n  Port 2222\n  IdentityFile {}\n",
            key_file.display()
        ),
    )
    .unwrap();

    let config_path = dir.join("config");
    fs::write(
        &config_path,
        "Include conf.d/*.conf\n\
         Match host *.dynamic exec \"true\"\n  User ignored\n\
         Host prod-*\n  User wrong_override\n  Port 9999\n\
         Host * !prod-api\n  Port 2200\n\
         Host legacy-proxy\n  HostName 10.1.1.9\n  ProxyCommand ssh -W %h:%p gw\n\
         Host *\n  User default_ops\n",
    )
    .unwrap();

    let preview = preview_ssh_config(&db, Some(&config_path)).unwrap();
    assert!(preview.warnings.iter().any(|w| w.contains("Match")));

    let web = preview.candidates.iter().find(|c| c.alias == "prod-web").unwrap();
    assert_eq!(web.host, "prod-web.internal.example");
    assert_eq!(web.username, "deploy");
    assert_eq!(web.port, 2222);
    assert_eq!(web.auth_type, "key");
    assert_eq!(web.key_file_path.as_deref(), Some(key_file.to_str().unwrap()));
    assert_eq!(web.status, SshCandidateStatus::New);
    assert!(web.default_selected);

    let legacy = preview.candidates.iter().find(|c| c.alias == "legacy-proxy").unwrap();
    assert_eq!(legacy.status, SshCandidateStatus::Unsupported);
    assert!(!legacy.default_selected);
    assert!(legacy.warnings.iter().any(|w| w.contains("ProxyCommand")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn stops_recursive_include_cycles_safely() {
    let dir = temp_dir("cycle");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let a = dir.join("a.conf");
    let b = dir.join("b.conf");
    fs::write(&a, format!("Include {}\nHost box-a\n  HostName 10.0.0.1\n", b.display())).unwrap();
    fs::write(&b, format!("Include {}\nHost box-b\n  HostName 10.0.0.2\n", a.display())).unwrap();

    let preview = preview_ssh_config(&db, Some(&a)).unwrap();
    assert_eq!(preview.candidates.len(), 2);
    assert!(preview.warnings.iter().any(|w| w.contains("循环引用")));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn links_three_hop_proxy_jump_and_preserves_existing_secrets() {
    let dir = temp_dir("proxyjump");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();

    let existing = db
        .add_server(&ServerInput {
            name: "existing-db".into(),
            host: "10.0.2.50".into(),
            port: Some(22),
            group_name: None,
            auth_type: Some("password".into()),
            username: "dba".into(),
            password: Some("SuperSecretDBPass!".into()),
            private_key: None,
            key_source: None,
            key_file_path: None,
            key_passphrase: None,
            credential_group_id: None,
            jump_server_id: None,
            folder_id: None,
        })
        .unwrap();

    let config_path = dir.join("config");
    fs::write(
        &config_path,
        "Host app-core\n  HostName 10.0.3.10\n  User app\n  ProxyJump hop2\n\
         Host hop2\n  HostName 10.0.2.2\n  User ops\n  ProxyJump hop1\n\
         Host hop1\n  HostName 192.0.2.10\n  User bastion\n  Port 2222\n\
         Host db-prod\n  HostName 10.0.2.50\n  User dba\n  Port 22\n  ProxyJump hop2\n",
    )
    .unwrap();

    let preview = preview_ssh_config(&db, Some(&config_path)).unwrap();
    let db_cand = preview.candidates.iter().find(|c| c.alias == "db-prod").unwrap();
    assert_eq!(db_cand.status, SshCandidateStatus::ConflictExisting);
    assert_eq!(db_cand.existing_server_id.as_deref(), Some(existing.id.as_str()));

    let selections = vec![
        SshImportSelectionItem {
            candidate_key: "alias:app-core".into(),
            selected: true,
            conflict_action: ConflictAction::Skip,
        },
        SshImportSelectionItem {
            candidate_key: "alias:db-prod".into(),
            selected: true,
            conflict_action: ConflictAction::UpdateNonSecretFields,
        },
    ];

    let applied = apply_ssh_import(
        &db,
        &SshImportApplyRequest {
            source_path: Some(config_path.to_string_lossy().to_string()),
            selections,
            folder_id: None,
            create_folder_name: Some("SSH Config 导入".into()),
            tag_name: Some("ssh-config".into()),
        },
    )
    .unwrap();

    assert_eq!(applied.imported_count, 3);
    assert_eq!(applied.updated_count, 1);

    let servers = db.list_servers().unwrap();
    let hop1 = servers.iter().find(|s| s.name == "hop1").unwrap();
    let hop2 = servers.iter().find(|s| s.name == "hop2").unwrap();
    let app = servers.iter().find(|s| s.name == "app-core").unwrap();
    let updated_db = db.get_server(&existing.id).unwrap();

    assert_eq!(hop1.jump_server_id, "");
    assert_eq!(hop2.jump_server_id, hop1.id);
    assert_eq!(app.jump_server_id, hop2.id);
    assert_eq!(updated_db.jump_server_id, hop2.id);
    assert_eq!(updated_db.password, "SuperSecretDBPass!");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_proxy_jump_cycle() {
    let dir = temp_dir("jumpcycle");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let config_path = dir.join("config");
    fs::write(
        &config_path,
        "Host node-a\n  HostName 10.0.0.1\n  ProxyJump node-b\n\
         Host node-b\n  HostName 10.0.0.2\n  ProxyJump node-a\n",
    )
    .unwrap();

    let err = apply_ssh_import(
        &db,
        &SshImportApplyRequest {
            source_path: Some(config_path.to_string_lossy().to_string()),
            selections: vec![
                SshImportSelectionItem {
                    candidate_key: "alias:node-a".into(),
                    selected: true,
                    conflict_action: ConflictAction::Skip,
                },
                SshImportSelectionItem {
                    candidate_key: "alias:node-b".into(),
                    selected: true,
                    conflict_action: ConflictAction::Skip,
                },
            ],
            folder_id: None,
            create_folder_name: None,
            tag_name: None,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("循环引用"));

    let _ = fs::remove_dir_all(&dir);
}
