use std::fs;
use std::path::PathBuf;

use orbit_core::db::Database;
use orbit_core::models::ServerInput;
use orbit_core::ssh_import::{
    apply_ssh_import, apply_xshell_import, preview_ssh_config, preview_xshell_import,
    ConflictAction, SshCandidateStatus, SshImportApplyRequest, SshImportSelectionItem,
};
use orbit_core::sync::merge::{extract_snapshot, list_tombstones, merge_snapshot};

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
            ..Default::default()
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
            tag_names: vec![],
            preserve_folders: None,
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
            tag_names: vec![],
            preserve_folders: None,
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("循环引用"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ssh_import_reattach_tag_sets_updated_at_and_clears_obsolete_tombstone() {
    let dir = temp_dir("tag-reattach");
    let dev_a = Database::new(dir.join("a.db").to_str().unwrap()).unwrap();
    let dev_b = Database::new(dir.join("b.db").to_str().unwrap()).unwrap();

    let srv = dev_a
        .add_server(&ServerInput {
            name: "web-1".into(),
            host: "10.9.0.1".into(),
            port: Some(22),
            auth_type: Some("password".into()),
            username: "ops".into(),
            password: Some("pw".into()),
            ..Default::default()
        })
        .unwrap();
    let tag = dev_a.create_server_tag("ssh-reattach").unwrap();
    dev_a.set_server_tags(&srv.id, &[tag.id.clone()]).unwrap();
    merge_snapshot(&dev_b, &extract_snapshot(&dev_a).unwrap()).unwrap();

    // Remove the tag on dev_a (writes server_tag_link tombstone) and sync to dev_b
    dev_a.set_server_tags(&srv.id, &[]).unwrap();
    merge_snapshot(&dev_b, &extract_snapshot(&dev_a).unwrap()).unwrap();
    assert!(dev_b.server_tag_ids(&srv.id).unwrap().is_empty());

    // Re-import the same host with UpdateNonSecretFields and the same tag name
    let config_path = dir.join("config");
    fs::write(
        &config_path,
        "Host web-1\n  HostName 10.9.0.1\n  User ops\n  Port 22\n",
    )
    .unwrap();
    let applied = apply_ssh_import(
        &dev_a,
        &SshImportApplyRequest {
            source_path: Some(config_path.to_string_lossy().to_string()),
            selections: vec![SshImportSelectionItem {
                candidate_key: "alias:web-1".into(),
                selected: true,
                conflict_action: ConflictAction::UpdateNonSecretFields,
            }],
            folder_id: None,
            create_folder_name: None,
            tag_name: Some("ssh-reattach".into()),
            tag_names: vec![],
            preserve_folders: None,
        },
    )
    .unwrap();
    assert_eq!(applied.updated_count, 1);

    let org = dev_a.server_organization().unwrap();
    let link = org
        .tag_links
        .iter()
        .find(|l| l.server_id == srv.id && l.tag_id == tag.id)
        .expect("re-imported tag link must exist");
    assert!(!link.updated_at.is_empty(), "ssh_import must stamp updated_at on server_tag_links");
    assert!(
        !list_tombstones(&dev_a)
            .unwrap()
            .iter()
            .any(|t| t.entity_type == "server_tag_link" && t.entity_id == format!("{}:{}", srv.id, tag.id)),
        "ssh_import must clear obsolete server_tag_link tombstone"
    );

    // Sync to dev_b: the re-attached tag must survive and propagate to dev_b
    merge_snapshot(&dev_b, &extract_snapshot(&dev_a).unwrap()).unwrap();
    assert_eq!(dev_b.server_tag_ids(&srv.id).unwrap(), vec![tag.id]);

    let _ = fs::remove_dir_all(&dir);
}

fn encode_utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

fn build_stored_and_deflated_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;

    let mut archive = Vec::new();
    let mut central_dir = Vec::new();

    for (name, data, deflate) in entries {
        let lfh_offset = archive.len() as u32;
        let (method, compressed): (u16, Vec<u8>) = if *deflate {
            let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
            enc.write_all(data).unwrap();
            (8, enc.finish().unwrap())
        } else {
            (0, data.to_vec())
        };
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;
        let comp_len = compressed.len() as u32;
        let uncomp_len = data.len() as u32;

        // Local File Header
        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&method.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&comp_len.to_le_bytes());
        archive.extend_from_slice(&uncomp_len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(&compressed);

        // Central Directory Header
        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&method.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes());
        central_dir.extend_from_slice(&comp_len.to_le_bytes());
        central_dir.extend_from_slice(&uncomp_len.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes());
        central_dir.extend_from_slice(&lfh_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }

    let cd_offset = archive.len() as u32;
    let cd_size = central_dir.len() as u32;
    archive.extend_from_slice(&central_dir);

    let count = entries.len() as u16;
    archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&count.to_le_bytes());
    archive.extend_from_slice(&count.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive
}

#[test]
fn imports_xshell_utf16_directory_preserving_hierarchy_within_three_levels() {
    let dir = temp_dir("xshell-dir");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let sessions = dir.join("Sessions");
    let deep_dir = sessions.join("Prod").join("East").join("ClusterA");
    fs::create_dir_all(&deep_dir).unwrap();

    let key_file = dir.join("prod.pem");
    fs::write(&key_file, "PRIVATE KEY").unwrap();

    let ssh_xsh = format!(
        "[CONNECTION]\r\nProtocol=SSH\r\nHost=10.10.1.20\r\nPort=2202\r\n[CONNECTION:AUTHENTICATION]\r\nMethod=PublicKey\r\nUserName=ops\r\nUserKey={}\r\n",
        key_file.display()
    );
    fs::write(deep_dir.join("prod-api.xsh"), encode_utf16le_with_bom(&ssh_xsh)).unwrap();

    let telnet_xsh = "[CONNECTION]\nProtocol=TELNET\nHost=192.168.1.99\nPort=23\n";
    fs::write(sessions.join("switch-telnet.xsh"), telnet_xsh).unwrap();

    let preview = preview_xshell_import(&db, Some(&sessions)).unwrap();
    assert_eq!(preview.candidates.len(), 2);

    let api = preview.candidates.iter().find(|c| c.alias == "prod-api").unwrap();
    assert_eq!(api.host, "10.10.1.20");
    assert_eq!(api.port, 2202);
    assert_eq!(api.username, "ops");
    assert_eq!(api.auth_type, "key");
    assert_eq!(api.relative_folder.as_deref(), Some("Prod/East/ClusterA"));
    assert_eq!(api.status, SshCandidateStatus::New);

    let telnet = preview.candidates.iter().find(|c| c.alias == "switch-telnet").unwrap();
    assert_eq!(telnet.status, SshCandidateStatus::Unsupported);
    assert!(!telnet.default_selected);

    let selections = preview
        .candidates
        .iter()
        .map(|c| SshImportSelectionItem {
            candidate_key: c.candidate_key.clone(),
            selected: c.default_selected,
            conflict_action: ConflictAction::Skip,
        })
        .collect();

    let res = apply_xshell_import(
        &db,
        &SshImportApplyRequest {
            source_path: Some(sessions.to_string_lossy().to_string()),
            selections,
            folder_id: None,
            create_folder_name: Some("Xshell 导入".into()),
            tag_name: Some("xshell".into()),
            tag_names: vec![],
            preserve_folders: Some(true),
        },
    )
    .unwrap();

    assert_eq!(res.imported_count, 1);
    let org = db.server_organization().unwrap();
    assert!(org.folders.iter().any(|f| f.name == "Xshell 导入"));
    assert!(org.folders.iter().any(|f| f.name == "Prod"));
    assert!(org.folders.iter().any(|f| f.name == "East / ClusterA"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn imports_xshell_xts_zip_archive() {
    let dir = temp_dir("xshell-xts");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let xts_path = dir.join("export.xts");

    let node1 = encode_utf16le_with_bom(
        "[CONNECTION]\nProtocol=SSH\nHost=172.16.0.10\nPort=22\n[CONNECTION:AUTHENTICATION]\nMethod=Password\nUserName=deploy\nPassword=encrypted_placeholder\n",
    );
    let archive = build_stored_and_deflated_zip(&[
        ("Sessions/Core/db-node.xsh", &node1, true),
        ("Sessions/readme.txt", b"ignored", false),
    ]);
    fs::write(&xts_path, archive).unwrap();

    let preview = preview_xshell_import(&db, Some(&xts_path)).unwrap();
    assert_eq!(preview.candidates.len(), 1);
    let cand = &preview.candidates[0];
    assert_eq!(cand.alias, "db-node");
    assert_eq!(cand.host, "172.16.0.10");
    assert_eq!(cand.username, "deploy");
    assert_eq!(cand.relative_folder.as_deref(), Some("Core"));
    assert!(cand.warnings.iter().any(|w| w.contains("密码")));

    let res = apply_xshell_import(
        &db,
        &SshImportApplyRequest {
            source_path: Some(xts_path.to_string_lossy().to_string()),
            selections: vec![SshImportSelectionItem {
                candidate_key: cand.candidate_key.clone(),
                selected: true,
                conflict_action: ConflictAction::Skip,
            }],
            folder_id: None,
            create_folder_name: None,
            tag_name: Some("xshell".into()),
            tag_names: vec![],
            preserve_folders: Some(true),
        },
    )
    .unwrap();
    assert_eq!(res.imported_count, 1);

    let servers = db.list_servers().unwrap();
    assert_eq!(servers.len(), 1);
    assert_eq!(servers[0].name, "db-node");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn decodes_gbk_xshell_8_xts_entries_and_respects_auth_method_list() {
    let dir = temp_dir("xshell8-gbk");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let xts_path = dir.join("backup.xts");

    // Raw GBK bytes for "Xshell/乾元线上环境/浙江大学节点.xsh" (2-byte GBK pairs like C7 AC D4 AA are also valid UTF-8!)
    let gbk_entry: &[u8] = &[
        b'X', b's', b'h', b'e', b'l', b'l', b'/',
        0xC7, 0xAC, 0xD4, 0xAA, 0xCF, 0xDF, 0xC9, 0xCF, 0xBB, 0xB7, 0xBE, 0xB3, b'/',
        0xD5, 0xE3, 0xBD, 0xAD, 0xB4, 0xF3, 0xD1, 0xA7, 0xBD, 0xDA, 0xB5, 0xE3,
        b'.', b'x', b's', b'h',
    ];
    let zju_xsh = encode_utf16le_with_bom(
        "[CONNECTION]\nProtocol=SSH\nHost=120.26.1.10\nPort=22\n[CONNECTION:AUTHENTICATION]\nAuthMethodList=00,11,20,30\nUserName=root\nUserKey=missing_key\n",
    );
    let pw_xsh = encode_utf16le_with_bom(
        "[CONNECTION]\nProtocol=SSH\nHost=10.1.2.174\nPort=22\n[CONNECTION:AUTHENTICATION]\nAuthMethodList=01,10,20,30\nUserName=root\nUserKey=stale_key\n",
    );

    let mut archive = Vec::new();
    let mut central_dir = Vec::new();
    for (name_bytes, data) in [
        (gbk_entry, zju_xsh.as_slice()),
        (b"Xshell/10.1.2.174.xsh".as_slice(), pw_xsh.as_slice()),
    ] {
        let lfh_offset = archive.len() as u32;
        let name_len = name_bytes.len() as u16;
        let data_len = data.len() as u32;

        archive.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        archive.extend_from_slice(&20u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(&0u32.to_le_bytes());
        archive.extend_from_slice(&data_len.to_le_bytes());
        archive.extend_from_slice(&data_len.to_le_bytes());
        archive.extend_from_slice(&name_len.to_le_bytes());
        archive.extend_from_slice(&0u16.to_le_bytes());
        archive.extend_from_slice(name_bytes);
        archive.extend_from_slice(data);

        central_dir.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes());
        central_dir.extend_from_slice(&20u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes());
        central_dir.extend_from_slice(&data_len.to_le_bytes());
        central_dir.extend_from_slice(&data_len.to_le_bytes());
        central_dir.extend_from_slice(&name_len.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u16.to_le_bytes());
        central_dir.extend_from_slice(&0u32.to_le_bytes());
        central_dir.extend_from_slice(&lfh_offset.to_le_bytes());
        central_dir.extend_from_slice(name_bytes);
    }
    let cd_offset = archive.len() as u32;
    let cd_size = central_dir.len() as u32;
    archive.extend_from_slice(&central_dir);
    archive.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    archive.extend_from_slice(&2u16.to_le_bytes());
    archive.extend_from_slice(&2u16.to_le_bytes());
    archive.extend_from_slice(&cd_size.to_le_bytes());
    archive.extend_from_slice(&cd_offset.to_le_bytes());
    archive.extend_from_slice(&0u16.to_le_bytes());
    fs::write(&xts_path, archive).unwrap();

    let preview = preview_xshell_import(&db, Some(&xts_path)).unwrap();
    assert_eq!(preview.candidates.len(), 2);

    let zju = preview.candidates.iter().find(|c| c.alias == "浙江大学节点").unwrap();
    assert_eq!(zju.relative_folder.as_deref(), Some("乾元线上环境"));
    assert!(zju.warnings.iter().any(|w| w.contains("missing_key")));

    let pw = preview.candidates.iter().find(|c| c.alias == "10.1.2.174").unwrap();
    assert_eq!(pw.relative_folder, None);
    assert_eq!(pw.auth_type, "password");
    assert!(pw.warnings.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "Uses local user Downloads fixture when available"]
fn real_xshell_xts_smoke_from_env_or_downloads() {
    let path = std::env::var("ORBIT_TEST_XTS")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/Users/sunyang/Downloads/xbackup20261124.xts"));
    if !path.is_file() {
        return;
    }
    let dir = temp_dir("xshell-real");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();

    let preview = preview_xshell_import(&db, Some(&path)).unwrap();
    assert_eq!(preview.candidates.len(), 146);
    assert!(preview.candidates.iter().all(|c| c.status != SshCandidateStatus::Unsupported));
    assert!(!preview.candidates.iter().any(|c| c.alias.contains('\u{FFFD}') || c.relative_folder.as_deref().unwrap_or("").contains('\u{FFFD}')));

    let selections = preview
        .candidates
        .iter()
        .map(|c| SshImportSelectionItem {
            candidate_key: c.candidate_key.clone(),
            selected: c.default_selected,
            conflict_action: ConflictAction::Skip,
        })
        .collect();

    let res = apply_xshell_import(
        &db,
        &SshImportApplyRequest {
            source_path: Some(path.to_string_lossy().to_string()),
            selections,
            folder_id: None,
            create_folder_name: Some("Xshell 导入".into()),
            tag_name: Some("xshell".into()),
            tag_names: vec![],
            preserve_folders: Some(true),
        },
    )
    .unwrap();
    assert_eq!(res.imported_count, 146);

    let servers = db.list_servers().unwrap();
    assert_eq!(servers.len(), 146);
    let org = db.server_organization().unwrap();
    assert!(org.folders.iter().any(|f| f.name == "乾元线上环境"));
    assert!(org.folders.iter().any(|f| f.name == "广东省区块链项目"));
    assert!(org.folders.iter().any(|f| f.name == "公有云环境"));
    assert!(org.folders.iter().any(|f| f.name == "实验室环境"));
    assert!(org.folders.iter().any(|f| f.name == "物理机"));
    println!(
        "real_xshell_xts_smoke: imported={}, folders={}, key_auth={}",
        res.imported_count,
        org.folders.len(),
        servers.iter().filter(|s| s.auth_type == "key").count()
    );

    let _ = fs::remove_dir_all(&dir);
}
