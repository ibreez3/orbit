use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::transport;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TunnelRule {
    pub id: String,
    pub name: String,
    pub server_id: String,
    pub kind: String,
    pub bind_host: String,
    pub bind_port: u16,
    pub target_host: String,
    pub target_port: u16,
    pub lifecycle: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelRuleInput {
    pub id: Option<String>,
    pub name: String,
    pub server_id: String,
    pub kind: String,
    pub bind_host: Option<String>,
    pub bind_port: u16,
    pub target_host: Option<String>,
    pub target_port: Option<u16>,
    pub lifecycle: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TunnelRuntimeStatus {
    pub id: String,
    pub server_id: String,
    pub owner_session: Option<String>,
    pub kind: String,
    pub bind_host: String,
    pub actual_bind_port: u16,
    pub target_host: String,
    pub target_port: u16,
    pub lifecycle: String,
    pub active_connections: usize,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub last_error: Option<String>,
}

struct TunnelRuntime {
    id: String,
    server_id: String,
    owner_session: Option<String>,
    kind: String,
    bind_host: String,
    actual_bind_port: u16,
    target_host: String,
    target_port: u16,
    lifecycle: String,
    active_connections: AtomicUsize,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
    last_error: Mutex<Option<String>>,
    stop_flag: Arc<AtomicBool>,
}

impl TunnelRuntime {
    fn snapshot(&self) -> TunnelRuntimeStatus {
        TunnelRuntimeStatus {
            id: self.id.clone(),
            server_id: self.server_id.clone(),
            owner_session: self.owner_session.clone(),
            kind: self.kind.clone(),
            bind_host: self.bind_host.clone(),
            actual_bind_port: self.actual_bind_port,
            target_host: self.target_host.clone(),
            target_port: self.target_port,
            lifecycle: self.lifecycle.clone(),
            active_connections: self.active_connections.load(Ordering::Relaxed),
            bytes_in: self.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.bytes_out.load(Ordering::Relaxed),
            last_error: self.last_error.lock().ok().and_then(|e| e.clone()),
        }
    }

    fn set_error(&self, message: impl Into<String>) {
        if let Ok(mut err) = self.last_error.lock() {
            *err = Some(message.into());
        }
    }
}

#[derive(Default)]
pub struct TunnelRegistry {
    active: Mutex<HashMap<String, Arc<TunnelRuntime>>>,
}

impl TunnelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn list_rules(db: &Database, server_id: Option<&str>) -> Result<Vec<TunnelRule>> {
        let conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
        let mut rules = Vec::new();
        if let Some(sid) = server_id.filter(|s| !s.is_empty()) {
            let mut stmt = conn.prepare(
                "SELECT id, name, server_id, kind, bind_host, bind_port, target_host, target_port, lifecycle, created_at, updated_at
                 FROM tunnel_rules WHERE server_id = ?1 ORDER BY created_at ASC",
            )?;
            let rows = stmt.query_map([sid], map_tunnel_row)?;
            for row in rows {
                rules.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, name, server_id, kind, bind_host, bind_port, target_host, target_port, lifecycle, created_at, updated_at
                 FROM tunnel_rules ORDER BY created_at ASC",
            )?;
            let rows = stmt.query_map([], map_tunnel_row)?;
            for row in rows {
                rules.push(row?);
            }
        }
        Ok(rules)
    }

    pub fn get_rule(db: &Database, id: &str) -> Result<TunnelRule> {
        let conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
        conn.query_row(
            "SELECT id, name, server_id, kind, bind_host, bind_port, target_host, target_port, lifecycle, created_at, updated_at
             FROM tunnel_rules WHERE id = ?1",
            [id],
            map_tunnel_row,
        )
        .map_err(|_| anyhow!("找不到隧道规则: {}", id))
    }

    pub fn save_rule(db: &Database, input: &TunnelRuleInput) -> Result<TunnelRule> {
        let name = input.name.trim();
        if name.is_empty() {
            bail!("隧道名称不能为空");
        }
        if !matches!(input.kind.as_str(), "local" | "remote" | "dynamic_socks5") {
            bail!("不支持的隧道类型: {}", input.kind);
        }
        let lifecycle = input
            .lifecycle
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or("manual");
        if !matches!(lifecycle, "manual" | "FollowSession") {
            bail!("不支持的隧道生命周期: {}", lifecycle);
        }
        let bind_host = input
            .bind_host
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("127.0.0.1");
        let target_host = input.target_host.as_deref().map(str::trim).unwrap_or("");
        let target_port = input.target_port.unwrap_or(0);

        if input.kind != "dynamic_socks5" && (target_host.is_empty() || target_port == 0) {
            bail!("本地或远程转发必须填写目标主机和有效目标端口");
        }

        let _ = db.get_server(&input.server_id)?;
        let id = input
            .id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let now = chrono::Utc::now().to_rfc3339();

        let conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
        conn.execute(
            "INSERT INTO tunnel_rules (id, name, server_id, kind, bind_host, bind_port, target_host, target_port, lifecycle, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               server_id = excluded.server_id,
               kind = excluded.kind,
               bind_host = excluded.bind_host,
               bind_port = excluded.bind_port,
               target_host = excluded.target_host,
               target_port = excluded.target_port,
               lifecycle = excluded.lifecycle,
               updated_at = excluded.updated_at",
            rusqlite::params![
                id,
                name,
                input.server_id,
                input.kind,
                bind_host,
                input.bind_port,
                target_host,
                target_port,
                lifecycle,
                now,
                now,
            ],
        )?;
        drop(conn);
        Self::get_rule(db, &id)
    }

    pub fn delete_rule(&self, db: &Database, id: &str) -> Result<()> {
        self.stop_tunnel(id);
        let mut conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
        let tx = conn.transaction()?;
        if tx.execute("DELETE FROM tunnel_rules WHERE id = ?1", [id])? > 0 {
            let now = crate::sync::merge::monotonic_timestamp(None);
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('tunnel_rule', ?1, ?2)
                 ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
                rusqlite::params![id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_active(&self) -> Vec<TunnelRuntimeStatus> {
        let Ok(map) = self.active.lock() else {
            return Vec::new();
        };
        let mut items: Vec<TunnelRuntimeStatus> = map
            .values()
            .filter(|rt| !rt.stop_flag.load(Ordering::Relaxed))
            .map(|rt| rt.snapshot())
            .collect();
        items.sort_by(|a, b| a.id.cmp(&b.id));
        items
    }

    pub fn stop_tunnel(&self, id: &str) {
        if let Ok(mut map) = self.active.lock() {
            if let Some(rt) = map.remove(id) {
                rt.stop_flag.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn stop_tunnels_for_session(&self, owner_session: &str) -> usize {
        let Ok(mut map) = self.active.lock() else {
            return 0;
        };
        let to_stop: Vec<String> = map
            .iter()
            .filter(|(_, rt)| {
                rt.lifecycle == "FollowSession"
                    && rt.owner_session.as_deref() == Some(owner_session)
            })
            .map(|(k, _)| k.clone())
            .collect();
        let count = to_stop.len();
        for id in to_stop {
            if let Some(rt) = map.remove(&id) {
                rt.stop_flag.store(true, Ordering::SeqCst);
            }
        }
        count
    }

    pub fn stop_follow_session_for_server(&self, server_id: &str) -> usize {
        let Ok(mut map) = self.active.lock() else {
            return 0;
        };
        let to_stop: Vec<String> = map
            .iter()
            .filter(|(_, rt)| rt.lifecycle == "FollowSession" && rt.server_id == server_id)
            .map(|(k, _)| k.clone())
            .collect();
        let count = to_stop.len();
        for id in to_stop {
            if let Some(rt) = map.remove(&id) {
                rt.stop_flag.store(true, Ordering::SeqCst);
            }
        }
        count
    }

    pub fn stop_all(&self) {
        if let Ok(mut map) = self.active.lock() {
            for (_, rt) in map.drain() {
                rt.stop_flag.store(true, Ordering::SeqCst);
            }
        }
    }

    fn find_reusable_socks5<'a>(
        map: &'a HashMap<String, Arc<TunnelRuntime>>,
        server_id: &str,
        owner_session: &str,
    ) -> Option<&'a Arc<TunnelRuntime>> {
        map.values().find(|rt| {
            !rt.stop_flag.load(Ordering::Relaxed)
                && rt.kind == "dynamic_socks5"
                && rt.server_id == server_id
                && rt.owner_session.as_deref() == Some(owner_session)
        })
    }

    pub fn ensure_ephemeral_socks5(
        &self,
        db: &Database,
        server_id: &str,
        owner_session: &str,
    ) -> Result<TunnelRuntimeStatus> {
        if let Ok(map) = self.active.lock() {
            if let Some(rt) = Self::find_reusable_socks5(&map, server_id, owner_session) {
                return Ok(rt.snapshot());
            }
        }
        let server = db.get_server(server_id)?;
        let guard = transport::create_session(&server, db)?;
        let id = format!("ephemeral-socks5-{}-{}", owner_session, server_id);
        let stop_flag = Arc::new(AtomicBool::new(false));
        self.spawn_socks5_runtime(
            id,
            server_id.to_string(),
            Some(owner_session.to_string()),
            "127.0.0.1".to_string(),
            0,
            "FollowSession".to_string(),
            guard,
            stop_flag,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_socks5_runtime(
        &self,
        id: String,
        server_id: String,
        owner_session: Option<String>,
        bind_host: String,
        bind_port: u16,
        lifecycle: String,
        guard: transport::SessionGuard,
        stop_flag: Arc<AtomicBool>,
        reuse_existing_for_owner: bool,
    ) -> Result<TunnelRuntimeStatus> {
        let listener = TcpListener::bind((bind_host.as_str(), bind_port))
            .map_err(|e| anyhow!("绑定 SOCKS5 端口 {}:{} 失败: {}", bind_host, bind_port, e))?;
        let actual_port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;

        let runtime = Arc::new(TunnelRuntime {
            id: id.clone(),
            server_id: server_id.clone(),
            owner_session: owner_session.clone(),
            kind: "dynamic_socks5".to_string(),
            bind_host,
            actual_bind_port: actual_port,
            target_host: String::new(),
            target_port: 0,
            lifecycle,
            active_connections: AtomicUsize::new(0),
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            last_error: Mutex::new(None),
            stop_flag: stop_flag.clone(),
        });
        let status = runtime.snapshot();
        {
            let mut map = self
                .active
                .lock()
                .map_err(|_| anyhow!("隧道注册表锁定失败"))?;
            if reuse_existing_for_owner {
                if let Some(owner) = owner_session.as_deref() {
                    if let Some(existing) = Self::find_reusable_socks5(&map, &server_id, owner) {
                        stop_flag.store(true, Ordering::SeqCst);
                        return Ok(existing.snapshot());
                    }
                }
            }
            if let Some(prev) = map.insert(id, runtime.clone()) {
                prev.stop_flag.store(true, Ordering::SeqCst);
            }
        }

        let session_guard = Arc::new(Mutex::new(guard));
        std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut tcp, _)) => {
                        let rt = runtime.clone();
                        let sg = session_guard.clone();
                        let stop = stop_flag.clone();
                        std::thread::spawn(move || {
                            rt.active_connections.fetch_add(1, Ordering::Relaxed);
                            let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
                            match socks5_read_connect_request(&mut tcp) {
                                Ok((dst_host, dst_port)) => {
                                    match open_direct_channel(&sg, &dst_host, dst_port, &stop) {
                                        Ok(channel) => {
                                            if socks5_write_reply(&mut tcp, 0x00).is_ok() {
                                                let _ = tcp.set_read_timeout(None);
                                                let _ = tcp.set_write_timeout(None);
                                                pump_tcp_and_channel(tcp, channel, &stop, &rt);
                                            }
                                        }
                                        Err(e) => {
                                            rt.set_error(e.to_string());
                                            let _ = socks5_write_reply(&mut tcp, 0x05);
                                        }
                                    }
                                }
                                Err(e) => {
                                    rt.set_error(e.to_string());
                                }
                            }
                            rt.active_connections.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    Err(e) => {
                        runtime.set_error(format!("SOCKS5 接受连接失败: {e}"));
                        break;
                    }
                }
            }
            stop_flag.store(true, Ordering::SeqCst);
        });

        Ok(status)
    }

    pub fn start_tunnel(
        &self,
        db: &Database,
        rule_id: &str,
        owner_session: Option<String>,
    ) -> Result<TunnelRuntimeStatus> {
        let rule = Self::get_rule(db, rule_id)?;
        let server = db.get_server(&rule.server_id)?;
        self.stop_tunnel(&rule.id);

        let guard = transport::create_session(&server, db)?;
        let stop_flag = Arc::new(AtomicBool::new(false));

        match rule.kind.as_str() {
            "local" => {
                let listener = TcpListener::bind((rule.bind_host.as_str(), rule.bind_port))
                    .map_err(|e| anyhow!("绑定本地端口 {}:{} 失败: {}", rule.bind_host, rule.bind_port, e))?;
                let actual_port = listener.local_addr()?.port();
                listener.set_nonblocking(true)?;

                let runtime = Arc::new(TunnelRuntime {
                    id: rule.id.clone(),
                    server_id: rule.server_id.clone(),
                    owner_session,
                    kind: rule.kind.clone(),
                    bind_host: rule.bind_host.clone(),
                    actual_bind_port: actual_port,
                    target_host: rule.target_host.clone(),
                    target_port: rule.target_port,
                    lifecycle: rule.lifecycle.clone(),
                    active_connections: AtomicUsize::new(0),
                    bytes_in: AtomicU64::new(0),
                    bytes_out: AtomicU64::new(0),
                    last_error: Mutex::new(None),
                    stop_flag: stop_flag.clone(),
                });
                let status = runtime.snapshot();
                self.active
                    .lock()
                    .map_err(|_| anyhow!("隧道注册表锁定失败"))?
                    .insert(rule.id.clone(), runtime.clone());

                let session_guard = Arc::new(Mutex::new(guard));
                let target_host = rule.target_host.clone();
                let target_port = rule.target_port;
                std::thread::spawn(move || {
                    while !stop_flag.load(Ordering::Relaxed) {
                        match listener.accept() {
                            Ok((tcp, _)) => {
                                let rt = runtime.clone();
                                let sg = session_guard.clone();
                                let host = target_host.clone();
                                let stop = stop_flag.clone();
                                std::thread::spawn(move || {
                                    rt.active_connections.fetch_add(1, Ordering::Relaxed);
                                    let chan = open_direct_channel(&sg, &host, target_port, &stop);
                                    match chan {
                                        Ok(channel) => {
                                            pump_tcp_and_channel(tcp, channel, &stop, &rt);
                                        }
                                        Err(e) => {
                                            rt.set_error(e.to_string());
                                        }
                                    }
                                    rt.active_connections.fetch_sub(1, Ordering::Relaxed);
                                });
                            }
                            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                                std::thread::sleep(Duration::from_millis(20));
                            }
                            Err(e) => {
                                runtime.set_error(format!("接受连接失败: {e}"));
                                break;
                            }
                        }
                    }
                    stop_flag.store(true, Ordering::SeqCst);
                });

                Ok(status)
            }
            "dynamic_socks5" => self.spawn_socks5_runtime(
                rule.id,
                rule.server_id,
                owner_session,
                rule.bind_host,
                rule.bind_port,
                rule.lifecycle,
                guard,
                stop_flag,
                false,
            ),
            "remote" => {
                let (mut ssh_listener, bound_port) = guard
                    .session
                    .channel_forward_listen(rule.bind_port, Some(rule.bind_host.as_str()), None)
                    .map_err(|e| {
                        anyhow!(
                            "远端端口监听 {}:{} 失败（请检查远端 sshd_config 的 AllowTcpForwarding 配置）: {}",
                            rule.bind_host,
                            rule.bind_port,
                            e
                        )
                    })?;
                let _ = guard.session.set_blocking(false);

                let runtime = Arc::new(TunnelRuntime {
                    id: rule.id.clone(),
                    server_id: rule.server_id.clone(),
                    owner_session,
                    kind: rule.kind.clone(),
                    bind_host: rule.bind_host.clone(),
                    actual_bind_port: bound_port,
                    target_host: rule.target_host.clone(),
                    target_port: rule.target_port,
                    lifecycle: rule.lifecycle.clone(),
                    active_connections: AtomicUsize::new(0),
                    bytes_in: AtomicU64::new(0),
                    bytes_out: AtomicU64::new(0),
                    last_error: Mutex::new(None),
                    stop_flag: stop_flag.clone(),
                });
                let status = runtime.snapshot();
                self.active
                    .lock()
                    .map_err(|_| anyhow!("隧道注册表锁定失败"))?
                    .insert(rule.id.clone(), runtime.clone());

                let target_host = rule.target_host.clone();
                let target_port = rule.target_port;
                std::thread::spawn(move || {
                    let _keep_guard = guard;
                    while !stop_flag.load(Ordering::Relaxed) {
                        match ssh_listener.accept() {
                            Ok(channel) => {
                                let rt = runtime.clone();
                                let host = target_host.clone();
                                let stop = stop_flag.clone();
                                std::thread::spawn(move || {
                                    rt.active_connections.fetch_add(1, Ordering::Relaxed);
                                    match connect_local_target(&host, target_port) {
                                        Ok(tcp) => {
                                            pump_tcp_and_channel(tcp, channel, &stop, &rt);
                                        }
                                        Err(e) => {
                                            rt.set_error(format!("连接本地目标 {}:{} 失败: {}", host, target_port, e));
                                        }
                                    }
                                    rt.active_connections.fetch_sub(1, Ordering::Relaxed);
                                });
                            }
                            Err(e) if e.code() == ssh2::ErrorCode::Session(-37) => {
                                std::thread::sleep(Duration::from_millis(20));
                            }
                            Err(e) => {
                                runtime.set_error(format!("远端转发接收失败: {e}"));
                                break;
                            }
                        }
                    }
                    stop_flag.store(true, Ordering::SeqCst);
                });

                Ok(status)
            }
            other => bail!("不支持的隧道类型: {}", other),
        }
    }
}

fn map_tunnel_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TunnelRule> {
    Ok(TunnelRule {
        id: row.get(0)?,
        name: row.get(1)?,
        server_id: row.get(2)?,
        kind: row.get(3)?,
        bind_host: row.get(4)?,
        bind_port: row.get::<_, u16>(5)?,
        target_host: row.get(6)?,
        target_port: row.get::<_, u16>(7)?,
        lifecycle: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

fn connect_local_target(host: &str, port: u16) -> Result<TcpStream> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()?
        .collect();
    let addr = addrs
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("无法解析目标地址 {}:{}", host, port))?;
    Ok(TcpStream::connect_timeout(&addr, Duration::from_secs(5))?)
}

fn open_direct_channel(
    session_guard: &Arc<Mutex<transport::SessionGuard>>,
    host: &str,
    port: u16,
    stop: &Arc<AtomicBool>,
) -> Result<ssh2::Channel> {
    let guard = session_guard
        .lock()
        .map_err(|_| anyhow!("SSH 隧道会话锁定失败"))?;
    let _ = guard.session.set_blocking(true);
    let mut attempts = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            bail!("隧道已停止");
        }
        match guard.session.channel_direct_tcpip(host, port, None) {
            Ok(ch) => return Ok(ch),
            Err(e) if e.code() == ssh2::ErrorCode::Session(-37) && attempts < 20 => {
                attempts += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(anyhow!("打开远端目标 {}:{} 失败: {}", host, port, e)),
        }
    }
}

fn pump_tcp_and_channel(
    mut tcp: TcpStream,
    mut channel: ssh2::Channel,
    stop: &Arc<AtomicBool>,
    runtime: &Arc<TunnelRuntime>,
) {
    let _ = tcp.set_nonblocking(true);
    let mut buf = [0u8; 16 * 1024];

    while !stop.load(Ordering::Relaxed) {
        let mut active = false;

        match tcp.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if write_all_nonblocking(&mut channel, &buf[..n], stop).is_err() {
                    break;
                }
                runtime.bytes_out.fetch_add(n as u64, Ordering::Relaxed);
                active = true;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => break,
        }

        match channel.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if write_all_tcp(&mut tcp, &buf[..n], stop).is_err() {
                    break;
                }
                runtime.bytes_in.fetch_add(n as u64, Ordering::Relaxed);
                active = true;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => break,
        }

        if channel.eof() {
            break;
        }
        if !active {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    let _ = channel.close();
    let _ = tcp.shutdown(Shutdown::Both);
}

fn write_all_nonblocking(writer: &mut impl Write, data: &[u8], stop: &Arc<AtomicBool>) -> io::Result<()> {
    let mut offset = 0;
    while offset < data.len() {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
        }
        match writer.write(&data[offset..]) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "eof")),
            Ok(n) => offset += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn write_all_tcp(tcp: &mut TcpStream, data: &[u8], stop: &Arc<AtomicBool>) -> io::Result<()> {
    write_all_nonblocking(tcp, data, stop)
}

pub fn socks5_read_connect_request<S: Read + Write>(stream: &mut S) -> Result<(String, u16)> {
    let mut header = [0u8; 2];
    stream.read_exact(&mut header)?;
    if header[0] != 0x05 {
        let _ = stream.write_all(&[0x05, 0xFF]);
        bail!("不支持的 SOCKS 版本: {}", header[0]);
    }
    let nmethods = header[1] as usize;
    let mut methods = vec![0u8; nmethods];
    stream.read_exact(&mut methods)?;
    if !methods.contains(&0x00) {
        let _ = stream.write_all(&[0x05, 0xFF]);
        bail!("SOCKS5 客户端不支持无认证模式");
    }
    stream.write_all(&[0x05, 0x00])?;
    stream.flush()?;

    let mut req = [0u8; 4];
    stream.read_exact(&mut req)?;
    if req[0] != 0x05 {
        let _ = socks5_write_reply(stream, 0x01);
        bail!("SOCKS5 请求头版本无效: {}", req[0]);
    }
    if req[1] != 0x01 {
        let _ = socks5_write_reply(stream, 0x07);
        bail!("仅支持 SOCKS5 CONNECT 命令，收到: {}", req[1]);
    }

    let dst_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            stream.read_exact(&mut ip)?;
            Ipv4Addr::from(ip).to_string()
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len)?;
            let mut domain = vec![0u8; len[0] as usize];
            stream.read_exact(&mut domain)?;
            String::from_utf8(domain).map_err(|_| anyhow!("SOCKS5 域名不是有效 UTF-8"))?
        }
        0x04 => {
            let mut ip = [0u8; 16];
            stream.read_exact(&mut ip)?;
            Ipv6Addr::from(ip).to_string()
        }
        atyp => {
            let _ = socks5_write_reply(stream, 0x08);
            bail!("不支持的 SOCKS5 地址类型: {}", atyp);
        }
    };

    let mut port_bytes = [0u8; 2];
    stream.read_exact(&mut port_bytes)?;
    let dst_port = u16::from_be_bytes(port_bytes);
    if dst_port == 0 {
        let _ = socks5_write_reply(stream, 0x01);
        bail!("SOCKS5 目标端口不能为 0");
    }

    Ok((dst_host, dst_port))
}

pub fn socks5_write_reply<W: Write>(writer: &mut W, rep: u8) -> io::Result<()> {
    writer.write_all(&[0x05, rep, 0x00, 0x01, 0, 0, 0, 0, 0, 0])?;
    writer.flush()
}

#[cfg(test)]
impl TunnelRegistry {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert_test_runtime(
        &self,
        id: &str,
        server_id: &str,
        owner_session: Option<&str>,
        kind: &str,
        lifecycle: &str,
        actual_bind_port: u16,
        last_error: Option<&str>,
    ) -> Arc<AtomicBool> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let runtime = Arc::new(TunnelRuntime {
            id: id.to_string(),
            server_id: server_id.to_string(),
            owner_session: owner_session.map(str::to_string),
            kind: kind.to_string(),
            bind_host: "127.0.0.1".to_string(),
            actual_bind_port,
            target_host: String::new(),
            target_port: 0,
            lifecycle: lifecycle.to_string(),
            active_connections: AtomicUsize::new(0),
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            last_error: Mutex::new(last_error.map(str::to_string)),
            stop_flag: stop_flag.clone(),
        });
        if let Some(prev) = self.active.lock().unwrap().insert(id.to_string(), runtime) {
            prev.stop_flag.store(true, Ordering::SeqCst);
        }
        stop_flag
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ephemeral_socks5_reuses_despite_last_error_and_stops_replaced_runtime() {
        let db = Database::new(":memory:").unwrap();
        let registry = TunnelRegistry::new();
        let server_id = "srv-ephemeral";
        let owner = "plugin:com.test.socks";
        let id = format!("ephemeral-socks5-{}-{}", owner, server_id);

        // 1. Reuse ignores last_error when stop_flag is false.
        let old_stop_flag = registry.insert_test_runtime(
            &id,
            server_id,
            Some(owner),
            "dynamic_socks5",
            "FollowSession",
            19001,
            Some("transient error"),
        );
        let reused = registry
            .ensure_ephemeral_socks5(&db, server_id, owner)
            .unwrap();
        assert_eq!(reused.id, id);
        assert_eq!(reused.actual_bind_port, 19001);
        assert!(!old_stop_flag.load(Ordering::SeqCst));

        // 2. Check-and-insert under the same lock reuses the existing runtime
        //    and marks the discarded candidate stop_flag true.
        let candidate_stop_flag = Arc::new(AtomicBool::new(false));
        let reused_in_spawn = registry
            .spawn_socks5_runtime(
                id.clone(),
                server_id.to_string(),
                Some(owner.to_string()),
                "127.0.0.1".to_string(),
                0,
                "FollowSession".to_string(),
                transport::SessionGuard::dummy_for_test(),
                candidate_stop_flag.clone(),
                true,
            )
            .unwrap();
        assert_eq!(reused_in_spawn.actual_bind_port, 19001);
        assert!(candidate_stop_flag.load(Ordering::SeqCst));
        assert!(!old_stop_flag.load(Ordering::SeqCst));

        // 3. Same-ID replacement sets stop_flag on the previous runtime via insert().
        let replacement_stop_flag = Arc::new(AtomicBool::new(false));
        let replaced = registry
            .spawn_socks5_runtime(
                id.clone(),
                server_id.to_string(),
                Some(owner.to_string()),
                "127.0.0.1".to_string(),
                0,
                "FollowSession".to_string(),
                transport::SessionGuard::dummy_for_test(),
                replacement_stop_flag.clone(),
                false,
            )
            .unwrap();
        assert_ne!(replaced.actual_bind_port, 19001);
        assert!(old_stop_flag.load(Ordering::SeqCst));
        assert!(!replacement_stop_flag.load(Ordering::SeqCst));

        registry.stop_all();
    }
}
