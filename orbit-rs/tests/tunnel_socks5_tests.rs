use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;

use orbit_core::db::Database;
use orbit_core::models::ServerInput;
use orbit_core::tunnel::{
    socks5_read_connect_request, socks5_write_reply, TunnelRegistry, TunnelRuleInput,
};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "orbit-tunnel-test-{}-{}",
        label,
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn socks5_handshake_parses_ipv4_domain_and_ipv6() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    // 1. Domain name CONNECT
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let target = socks5_read_connect_request(&mut sock).unwrap();
        socks5_write_reply(&mut sock, 0x00).unwrap();
        target
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client.write_all(&[0x05, 0x01, 0x00]).unwrap();
    let mut auth = [0u8; 2];
    client.read_exact(&mut auth).unwrap();
    assert_eq!(auth, [0x05, 0x00]);
    let domain = b"internal.api.local";
    let mut req = vec![0x05, 0x01, 0x00, 0x03, domain.len() as u8];
    req.extend_from_slice(domain);
    req.extend_from_slice(&8080u16.to_be_bytes());
    client.write_all(&req).unwrap();
    let mut rep = [0u8; 10];
    client.read_exact(&mut rep).unwrap();
    assert_eq!(rep[0..2], [0x05, 0x00]);
    let (host, port) = server.join().unwrap();
    assert_eq!(host, "internal.api.local");
    assert_eq!(port, 8080);

    // 2. IPv4 CONNECT
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let target = socks5_read_connect_request(&mut sock).unwrap();
        socks5_write_reply(&mut sock, 0x00).unwrap();
        target
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client.write_all(&[0x05, 0x01, 0x00]).unwrap();
    client.read_exact(&mut auth).unwrap();
    client.write_all(&[0x05, 0x01, 0x00, 0x01, 10, 0, 1, 25, 0x15, 0x38]).unwrap();
    client.read_exact(&mut rep).unwrap();
    assert_eq!(server.join().unwrap(), ("10.0.1.25".to_string(), 5432));

    // 3. IPv6 CONNECT
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let target = socks5_read_connect_request(&mut sock).unwrap();
        socks5_write_reply(&mut sock, 0x00).unwrap();
        target
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client.write_all(&[0x05, 0x01, 0x00]).unwrap();
    client.read_exact(&mut auth).unwrap();
    let mut req6 = vec![0x05, 0x01, 0x00, 0x04];
    req6.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    req6.extend_from_slice(&443u16.to_be_bytes());
    client.write_all(&req6).unwrap();
    client.read_exact(&mut rep).unwrap();
    assert_eq!(server.join().unwrap(), ("::1".to_string(), 443));
}

#[test]
fn socks5_rejects_invalid_version_and_unsupported_command() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        socks5_read_connect_request(&mut sock)
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client.write_all(&[0x04, 0x01, 0x00]).unwrap();
    assert!(server.join().unwrap().is_err());

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        socks5_read_connect_request(&mut sock)
    });
    let mut client = TcpStream::connect(addr).unwrap();
    client.write_all(&[0x05, 0x01, 0x00]).unwrap();
    let mut auth = [0u8; 2];
    client.read_exact(&mut auth).unwrap();
    // CMD = 0x02 (BIND) unsupported
    client.write_all(&[0x05, 0x02, 0x00, 0x01, 127, 0, 0, 1, 0, 80]).unwrap();
    let mut rep = [0u8; 10];
    client.read_exact(&mut rep).unwrap();
    assert_eq!(rep[1], 0x07);
    assert!(server.join().unwrap().is_err());
}

#[test]
fn tunnel_rules_crud_and_cascade_delete_in_sqlite() {
    let dir = temp_dir("db");
    let db = Database::new(dir.join("orbit.db").to_str().unwrap()).unwrap();
    let server = db
        .add_server(&ServerInput {
            name: "bastion".into(),
            host: "10.0.0.1".into(),
            port: Some(22),
            group_name: None,
            auth_type: Some("password".into()),
            username: "ops".into(),
            password: Some("pw".into()),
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

    let socks = TunnelRegistry::save_rule(
        &db,
        &TunnelRuleInput {
            id: None,
            name: "内网 SOCKS5".into(),
            server_id: server.id.clone(),
            kind: "dynamic_socks5".into(),
            bind_host: None,
            bind_port: 1080,
            target_host: None,
            target_port: None,
            lifecycle: Some("FollowSession".into()),
        },
    )
    .unwrap();
    assert_eq!(socks.bind_host, "127.0.0.1");
    assert_eq!(socks.lifecycle, "FollowSession");

    let remote = TunnelRegistry::save_rule(
        &db,
        &TunnelRuleInput {
            id: None,
            name: "回连本地调试".into(),
            server_id: server.id.clone(),
            kind: "remote".into(),
            bind_host: Some("127.0.0.1".into()),
            bind_port: 9000,
            target_host: Some("127.0.0.1".into()),
            target_port: Some(3000),
            lifecycle: Some("manual".into()),
        },
    )
    .unwrap();
    assert_eq!(remote.kind, "remote");

    let rules = TunnelRegistry::list_rules(&db, Some(&server.id)).unwrap();
    assert_eq!(rules.len(), 2);

    let reg = TunnelRegistry::new();
    reg.delete_rule(&db, &remote.id).unwrap();
    assert_eq!(TunnelRegistry::list_rules(&db, Some(&server.id)).unwrap().len(), 1);

    db.delete_server(&server.id).unwrap();
    assert!(TunnelRegistry::list_rules(&db, None).unwrap().is_empty());

    let _ = fs::remove_dir_all(&dir);
}
