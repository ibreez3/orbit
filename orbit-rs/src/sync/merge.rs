use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{anyhow, Result};
use chrono::{Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};

use crate::database::{DatabaseConnection, DatabaseStore};
use crate::db::Database;
use crate::models::{CredentialGroup, Server};
use crate::server_organization::{ServerFolder, ServerTag, ServerTagLink};
use crate::tunnel::{TunnelRegistry, TunnelRule};

pub const TOMBSTONE_RETENTION_DAYS: i64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncTombstone {
    pub entity_type: String,
    pub entity_id: String,
    pub deleted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnippet {
    pub id: String,
    pub name: String,
    pub command: String,
    pub group_name: String,
    pub description: String,
    pub tags_json: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshot {
    pub schema_version: u32,
    pub exported_at: String,
    pub servers: Vec<Server>,
    pub credential_groups: Vec<CredentialGroup>,
    pub folders: Vec<ServerFolder>,
    pub tags: Vec<ServerTag>,
    pub tag_links: Vec<ServerTagLink>,
    pub database_connections: Vec<DatabaseConnection>,
    pub tunnel_rules: Vec<TunnelRule>,
    pub snippets: Vec<SyncSnippet>,
    pub tombstones: Vec<SyncTombstone>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeReport {
    pub applied_upserts: usize,
    pub applied_deletes: usize,
    pub local_newer_count: usize,
    pub needs_push: bool,
    pub merged_at: String,
    pub warnings: Vec<String>,
}

pub fn monotonic_timestamp(previous: Option<&str>) -> String {
    let now_ms = chrono::DateTime::from_timestamp_millis(Utc::now().timestamp_millis())
        .unwrap_or_else(Utc::now);
    if let Some(prev_str) = previous {
        if let Ok(prev) = chrono::DateTime::parse_from_rfc3339(prev_str) {
            let prev_utc = prev.with_timezone(&Utc);
            if now_ms <= prev_utc {
                return (prev_utc + ChronoDuration::milliseconds(1))
                    .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            }
        }
    }
    now_ms.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn normalize_rfc3339_utc(ts: &str) -> String {
    match chrono::DateTime::parse_from_rfc3339(ts) {
        Ok(dt) => dt
            .with_timezone(&Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        Err(_) => ts.to_string(),
    }
}

pub(crate) fn is_newer(candidate: &str, baseline: &str) -> bool {
    if baseline.is_empty() {
        return !candidate.is_empty();
    }
    if candidate.is_empty() {
        return false;
    }
    match (
        chrono::DateTime::parse_from_rfc3339(candidate),
        chrono::DateTime::parse_from_rfc3339(baseline),
    ) {
        (Ok(a), Ok(b)) => a > b,
        _ => candidate > baseline,
    }
}

fn is_before(candidate: &str, cutoff: &str) -> bool {
    match (
        chrono::DateTime::parse_from_rfc3339(candidate),
        chrono::DateTime::parse_from_rfc3339(cutoff),
    ) {
        (Ok(a), Ok(b)) => a < b,
        _ => candidate < cutoff,
    }
}

fn tombstone_cutoff_rfc3339() -> String {
    (Utc::now() - ChronoDuration::days(TOMBSTONE_RETENTION_DAYS))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub fn prune_expired_tombstones(db: &Database) -> Result<usize> {
    let cutoff = tombstone_cutoff_rfc3339();
    let mut conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
    let tx = conn.transaction()?;
    let expired: Vec<(String, String)> = {
        let mut stmt =
            tx.prepare("SELECT entity_type, entity_id, deleted_at FROM sync_tombstones")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (etype, eid, deleted_at) = row?;
            if is_before(&deleted_at, &cutoff) {
                out.push((etype, eid));
            }
        }
        out
    };
    let mut removed = 0usize;
    for (etype, eid) in expired {
        removed += tx.execute(
            "DELETE FROM sync_tombstones WHERE entity_type = ?1 AND entity_id = ?2",
            rusqlite::params![etype, eid],
        )?;
    }
    tx.commit()?;
    Ok(removed)
}

pub fn list_tombstones(db: &Database) -> Result<Vec<SyncTombstone>> {
    let cutoff = tombstone_cutoff_rfc3339();
    let conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
    let mut stmt = conn.prepare(
        "SELECT entity_type, entity_id, deleted_at FROM sync_tombstones ORDER BY entity_type, entity_id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(SyncTombstone {
            entity_type: row.get(0)?,
            entity_id: row.get(1)?,
            deleted_at: row.get(2)?,
        })
    })?;
    let mut items = Vec::new();
    for row in rows {
        let item = row?;
        if !is_before(&item.deleted_at, &cutoff) {
            items.push(item);
        }
    }
    Ok(items)
}

pub fn list_snippets(db: &Database) -> Result<Vec<SyncSnippet>> {
    let conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
    let mut stmt = conn.prepare(
        "SELECT id, name, command, group_name, description, tags_json, created_at, updated_at FROM command_snippets ORDER BY created_at ASC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(SyncSnippet {
            id: row.get(0)?,
            name: row.get(1)?,
            command: row.get(2)?,
            group_name: row.get(3)?,
            description: row.get(4)?,
            tags_json: row.get(5)?,
            created_at: row.get(6)?,
            updated_at: row.get(7)?,
        })
    })?;
    let mut items = Vec::new();
    for row in rows {
        items.push(row?);
    }
    Ok(items)
}

pub fn extract_snapshot(db: &Database) -> Result<SyncSnapshot> {
    let _ = prune_expired_tombstones(db);
    let org = db.server_organization()?;
    let servers = db.list_servers()?;
    let credential_groups = db.list_credential_groups()?;
    let database_connections = DatabaseStore::list_connections(db)?;
    let tunnel_rules = TunnelRegistry::list_rules(db, None)?;
    let snippets = list_snippets(db)?;
    let tombstones = list_tombstones(db)?;

    Ok(SyncSnapshot {
        schema_version: 1,
        exported_at: monotonic_timestamp(None),
        servers,
        credential_groups,
        folders: org.folders,
        tags: org.tags,
        tag_links: org.tag_links,
        database_connections,
        tunnel_rules,
        snippets,
        tombstones,
    })
}

fn order_folders_topologically(folders: &[ServerFolder]) -> Vec<&ServerFolder> {
    let ids: HashSet<&str> = folders.iter().map(|f| f.id.as_str()).collect();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut ordered = Vec::with_capacity(folders.len());
    let mut remaining: Vec<&ServerFolder> = folders.iter().collect();

    for _ in 0..=folders.len() {
        let mut next_remaining = Vec::new();
        let mut progressed = false;
        for f in remaining {
            let parent_ready = match f.parent_id.as_deref() {
                None => true,
                Some(pid) => !ids.contains(pid) || placed.contains(pid),
            };
            if parent_ready {
                placed.insert(f.id.as_str());
                ordered.push(f);
                progressed = true;
            } else {
                next_remaining.push(f);
            }
        }
        remaining = next_remaining;
        if remaining.is_empty() || !progressed {
            break;
        }
    }
    ordered.extend(remaining);
    ordered
}

fn order_servers_topologically(servers: &[Server]) -> Vec<&Server> {
    let ids: HashSet<&str> = servers.iter().map(|s| s.id.as_str()).collect();
    let mut placed: HashSet<&str> = HashSet::new();
    let mut ordered = Vec::with_capacity(servers.len());
    let mut remaining: Vec<&Server> = servers.iter().collect();

    for _ in 0..=servers.len() {
        let mut next_remaining = Vec::new();
        let mut progressed = false;
        for s in remaining {
            let jump_ready = s.jump_server_id.is_empty()
                || !ids.contains(s.jump_server_id.as_str())
                || placed.contains(s.jump_server_id.as_str());
            if jump_ready {
                placed.insert(s.id.as_str());
                ordered.push(s);
                progressed = true;
            } else {
                next_remaining.push(s);
            }
        }
        remaining = next_remaining;
        if remaining.is_empty() || !progressed {
            break;
        }
    }
    ordered.extend(remaining);
    ordered
}

pub fn merge_snapshot(db: &Database, remote: &SyncSnapshot) -> Result<SyncMergeReport> {
    let local = extract_snapshot(db)?;
    let cutoff = tombstone_cutoff_rfc3339();

    let mut merged_tombstones: HashMap<(String, String), String> = HashMap::new();
    for t in local.tombstones.iter().chain(remote.tombstones.iter()) {
        if is_before(&t.deleted_at, &cutoff) {
            continue;
        }
        let normalized_deleted_at = normalize_rfc3339_utc(&t.deleted_at);
        let key = (t.entity_type.clone(), t.entity_id.clone());
        match merged_tombstones.get(&key) {
            Some(existing) if !is_newer(&normalized_deleted_at, existing) => {}
            _ => {
                merged_tombstones.insert(key, normalized_deleted_at);
            }
        }
    }

    let is_tombstoned = |entity_type: &str, id: &str, updated_at: &str| -> bool {
        merged_tombstones
            .get(&(entity_type.to_string(), id.to_string()))
            .map(|deleted_at| is_newer(deleted_at, updated_at))
            .unwrap_or(false)
    };

    let mut applied_upserts = 0usize;
    let mut applied_deletes = 0usize;
    let mut local_newer_count = 0usize;
    let mut warnings = Vec::new();

    let mut conn = db.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
    let tx = conn.transaction()?;

    // Persist merged tombstones using RFC3339 instant comparisons rather than SQLite string order
    let (expired_tombs, existing_tombs): (Vec<(String, String)>, HashMap<(String, String), String>) = {
        let mut stmt =
            tx.prepare("SELECT entity_type, entity_id, deleted_at FROM sync_tombstones")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut expired = Vec::new();
        let mut existing = HashMap::new();
        for row in rows {
            let (etype, eid, deleted_at) = row?;
            if is_before(&deleted_at, &cutoff) {
                expired.push((etype, eid));
            } else {
                existing.insert((etype, eid), deleted_at);
            }
        }
        (expired, existing)
    };
    for (etype, eid) in expired_tombs {
        tx.execute(
            "DELETE FROM sync_tombstones WHERE entity_type = ?1 AND entity_id = ?2",
            rusqlite::params![etype, eid],
        )?;
    }
    for ((etype, eid), deleted_at) in &merged_tombstones {
        let winner = match existing_tombs.get(&(etype.clone(), eid.clone())) {
            Some(prev) if is_newer(prev, deleted_at) => normalize_rfc3339_utc(prev),
            _ => deleted_at.clone(),
        };
        tx.execute(
            "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
            rusqlite::params![etype, eid, winner],
        )?;
    }

    // 1. Folders
    let local_folders: HashMap<&str, &ServerFolder> =
        local.folders.iter().map(|f| (f.id.as_str(), f)).collect();
    let remote_folders: HashMap<&str, &ServerFolder> =
        remote.folders.iter().map(|f| (f.id.as_str(), f)).collect();

    for f in order_folders_topologically(&remote.folders) {
        if is_tombstoned("server_folder", &f.id, &f.updated_at) {
            continue;
        }
        let should_apply = match local_folders.get(f.id.as_str()) {
            None => true,
            Some(lf) => is_newer(&f.updated_at, &lf.updated_at),
        };
        if should_apply {
            tx.execute(
                "INSERT INTO server_folders (id, name, normalized_name, parent_id, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, normalized_name=excluded.normalized_name, parent_id=excluded.parent_id, sort_order=excluded.sort_order, updated_at=excluded.updated_at",
                rusqlite::params![f.id, f.name, f.normalized_name, f.parent_id, f.sort_order, f.created_at, f.updated_at],
            )?;
            applied_upserts += 1;
        }
    }
    for lf in &local.folders {
        if is_tombstoned("server_folder", &lf.id, &lf.updated_at) {
            if tx.execute("DELETE FROM server_folders WHERE id = ?1", [&lf.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_folders.contains_key(lf.id.as_str())
            || remote_folders
                .get(lf.id.as_str())
                .map(|rf| is_newer(&lf.updated_at, &rf.updated_at))
                .unwrap_or(false)
        {
            local_newer_count += 1;
        }
    }

    // 2. Credential groups
    let local_cgs: HashMap<&str, &CredentialGroup> =
        local.credential_groups.iter().map(|c| (c.id.as_str(), c)).collect();
    let remote_cgs: HashMap<&str, &CredentialGroup> =
        remote.credential_groups.iter().map(|c| (c.id.as_str(), c)).collect();

    for cg in &remote.credential_groups {
        if is_tombstoned("credential_group", &cg.id, &cg.updated_at) {
            continue;
        }
        let should_apply = match local_cgs.get(cg.id.as_str()) {
            None => true,
            Some(lc) => is_newer(&cg.updated_at, &lc.updated_at),
        };
        if should_apply {
            let enc_pw = db.cipher.encrypt(&cg.password)?;
            let enc_pk = db.cipher.encrypt(&cg.private_key)?;
            let enc_pp = db.cipher.encrypt(&cg.key_passphrase)?;
            tx.execute(
                "INSERT INTO credential_groups (id, name, auth_type, username, password, private_key, key_source, key_file_path, key_passphrase, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, auth_type=excluded.auth_type, username=excluded.username, password=excluded.password, private_key=excluded.private_key, key_source=excluded.key_source, key_file_path=excluded.key_file_path, key_passphrase=excluded.key_passphrase, updated_at=excluded.updated_at",
                rusqlite::params![cg.id, cg.name, cg.auth_type, cg.username, enc_pw, enc_pk, cg.key_source, cg.key_file_path, enc_pp, cg.created_at, cg.updated_at],
            )?;
            applied_upserts += 1;
        }
    }
    for lc in &local.credential_groups {
        if is_tombstoned("credential_group", &lc.id, &lc.updated_at) {
            if tx.execute("DELETE FROM credential_groups WHERE id = ?1", [&lc.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_cgs.contains_key(lc.id.as_str())
            || remote_cgs
                .get(lc.id.as_str())
                .map(|rc| is_newer(&lc.updated_at, &rc.updated_at))
                .unwrap_or(false)
        {
            local_newer_count += 1;
        }
    }

    // 3. Servers (topological order for jump_server_id)
    let local_servers: HashMap<&str, &Server> =
        local.servers.iter().map(|s| (s.id.as_str(), s)).collect();
    let remote_servers: HashMap<&str, &Server> =
        remote.servers.iter().map(|s| (s.id.as_str(), s)).collect();

    for srv in order_servers_topologically(&remote.servers) {
        if is_tombstoned("server", &srv.id, &srv.updated_at) {
            continue;
        }
        let should_apply = match local_servers.get(srv.id.as_str()) {
            None => true,
            Some(ls) => is_newer(&srv.updated_at, &ls.updated_at),
        };
        if should_apply {
            if srv.auth_type == "key"
                && srv.key_source == "file"
                && !srv.key_file_path.is_empty()
                && !Path::new(&crate::models::expand_tilde(&srv.key_file_path)).is_file()
            {
                warnings.push(format!(
                    "服务器「{}」引用的私钥文件在本机不存在：{}",
                    srv.name, srv.key_file_path
                ));
            }
            let enc_pw = db.cipher.encrypt(&srv.password)?;
            let enc_pk = db.cipher.encrypt(&srv.private_key)?;
            let enc_pp = db.cipher.encrypt(&srv.key_passphrase)?;
            let enc_proxy_pw = db.cipher.encrypt(&srv.proxy_password)?;
            tx.execute(
                "INSERT INTO servers (id, name, host, port, group_name, auth_type, username, password, private_key, key_source, key_file_path, key_passphrase, credential_group_id, jump_server_id, proxy_type, proxy_host, proxy_port, proxy_username, proxy_password, folder_id, is_pinned, pin_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, host=excluded.host, port=excluded.port, group_name=excluded.group_name, auth_type=excluded.auth_type, username=excluded.username, password=excluded.password, private_key=excluded.private_key, key_source=excluded.key_source, key_file_path=excluded.key_file_path, key_passphrase=excluded.key_passphrase, credential_group_id=excluded.credential_group_id, jump_server_id=excluded.jump_server_id, proxy_type=excluded.proxy_type, proxy_host=excluded.proxy_host, proxy_port=excluded.proxy_port, proxy_username=excluded.proxy_username, proxy_password=excluded.proxy_password, folder_id=excluded.folder_id, is_pinned=excluded.is_pinned, pin_order=excluded.pin_order, updated_at=excluded.updated_at",
                rusqlite::params![
                    srv.id, srv.name, srv.host, srv.port, srv.group_name, srv.auth_type,
                    srv.username, enc_pw, enc_pk, srv.key_source, srv.key_file_path, enc_pp,
                    srv.credential_group_id, srv.jump_server_id,
                    srv.proxy_type, srv.proxy_host, srv.proxy_port, srv.proxy_username, enc_proxy_pw,
                    srv.folder_id,
                    if srv.is_pinned { 1 } else { 0 }, srv.pin_order,
                    srv.created_at, srv.updated_at
                ],
            )?;
            applied_upserts += 1;
        }
    }
    for ls in &local.servers {
        if is_tombstoned("server", &ls.id, &ls.updated_at) {
            if tx.execute("DELETE FROM servers WHERE id = ?1", [&ls.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_servers.contains_key(ls.id.as_str())
            || remote_servers
                .get(ls.id.as_str())
                .map(|rs| is_newer(&ls.updated_at, &rs.updated_at))
                .unwrap_or(false)
        {
            local_newer_count += 1;
        }
    }

    // 4. Tags & Tag Links
    let local_tags: HashMap<&str, &ServerTag> =
        local.tags.iter().map(|t| (t.id.as_str(), t)).collect();
    let remote_tags: HashMap<&str, &ServerTag> =
        remote.tags.iter().map(|t| (t.id.as_str(), t)).collect();

    for tag in &remote.tags {
        if is_tombstoned("server_tag", &tag.id, &tag.updated_at) {
            continue;
        }
        let should_apply = match local_tags.get(tag.id.as_str()) {
            None => true,
            Some(lt) => is_newer(&tag.updated_at, &lt.updated_at),
        };
        if should_apply {
            tx.execute(
                "INSERT INTO server_tags (id, name, normalized_name, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, normalized_name=excluded.normalized_name, updated_at=excluded.updated_at",
                rusqlite::params![tag.id, tag.name, tag.normalized_name, tag.created_at, tag.updated_at],
            )?;
            applied_upserts += 1;
        }
    }
    for lt in &local.tags {
        if is_tombstoned("server_tag", &lt.id, &lt.updated_at) {
            if tx.execute("DELETE FROM server_tags WHERE id = ?1", [&lt.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_tags.contains_key(lt.id.as_str()) {
            local_newer_count += 1;
        }
    }
    let local_links: HashMap<(&str, &str), &ServerTagLink> = local
        .tag_links
        .iter()
        .map(|l| ((l.server_id.as_str(), l.tag_id.as_str()), l))
        .collect();
    let remote_links: HashMap<(&str, &str), &ServerTagLink> = remote
        .tag_links
        .iter()
        .map(|l| ((l.server_id.as_str(), l.tag_id.as_str()), l))
        .collect();

    let mut superseded_tag_link_tombs: HashSet<String> = HashSet::new();
    for link in &remote.tag_links {
        let tomb_id = format!("{}:{}", link.server_id, link.tag_id);
        if is_tombstoned("server_tag_link", &tomb_id, &link.updated_at) {
            continue;
        }
        let server_exists: bool = tx
            .query_row("SELECT 1 FROM servers WHERE id = ?1", [&link.server_id], |_| Ok(true))
            .unwrap_or(false);
        let tag_exists: bool = tx
            .query_row("SELECT 1 FROM server_tags WHERE id = ?1", [&link.tag_id], |_| Ok(true))
            .unwrap_or(false);
        if !server_exists || !tag_exists {
            continue;
        }
        if merged_tombstones.contains_key(&("server_tag_link".to_string(), tomb_id.clone())) {
            tx.execute(
                "DELETE FROM sync_tombstones WHERE entity_type = 'server_tag_link' AND entity_id = ?1",
                [&tomb_id],
            )?;
            superseded_tag_link_tombs.insert(tomb_id.clone());
        }
        let should_apply = match local_links.get(&(link.server_id.as_str(), link.tag_id.as_str())) {
            None => true,
            Some(ll) => is_newer(&link.updated_at, &ll.updated_at),
        };
        if should_apply {
            let normalized_ts = if link.updated_at.is_empty() {
                String::new()
            } else {
                normalize_rfc3339_utc(&link.updated_at)
            };
            tx.execute(
                "INSERT INTO server_tag_links (server_id, tag_id, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(server_id, tag_id) DO UPDATE SET updated_at = excluded.updated_at",
                rusqlite::params![link.server_id, link.tag_id, normalized_ts],
            )?;
            applied_upserts += 1;
        }
    }
    for ll in &local.tag_links {
        let tomb_id = format!("{}:{}", ll.server_id, ll.tag_id);
        if is_tombstoned("server_tag_link", &tomb_id, &ll.updated_at) {
            if tx.execute(
                "DELETE FROM server_tag_links WHERE server_id = ?1 AND tag_id = ?2",
                rusqlite::params![ll.server_id, ll.tag_id],
            )? > 0
            {
                applied_deletes += 1;
            }
        } else {
            if merged_tombstones.contains_key(&("server_tag_link".to_string(), tomb_id.clone())) {
                tx.execute(
                    "DELETE FROM sync_tombstones WHERE entity_type = 'server_tag_link' AND entity_id = ?1",
                    [&tomb_id],
                )?;
                superseded_tag_link_tombs.insert(tomb_id);
            }
            if !remote_links.contains_key(&(ll.server_id.as_str(), ll.tag_id.as_str()))
                || remote_links
                    .get(&(ll.server_id.as_str(), ll.tag_id.as_str()))
                    .map(|rl| is_newer(&ll.updated_at, &rl.updated_at))
                    .unwrap_or(false)
            {
                local_newer_count += 1;
            }
        }
    }

    // 5. Database Connections
    let local_dbs: HashMap<&str, &DatabaseConnection> =
        local.database_connections.iter().map(|d| (d.id.as_str(), d)).collect();
    let remote_dbs: HashMap<&str, &DatabaseConnection> =
        remote.database_connections.iter().map(|d| (d.id.as_str(), d)).collect();

    for dc in &remote.database_connections {
        if is_tombstoned("database_connection", &dc.id, &dc.updated_at) {
            continue;
        }
        let should_apply = match local_dbs.get(dc.id.as_str()) {
            None => true,
            Some(ld) => is_newer(&dc.updated_at, &ld.updated_at),
        };
        if should_apply {
            let enc_pw = db.cipher.encrypt(&dc.password)?;
            tx.execute(
                "INSERT INTO database_connections (id, name, group_name, engine, ssh_server_id, use_ssh_tunnel, host, port, database_name, username, password, sqlite_path, ssl_mode, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, group_name=excluded.group_name, engine=excluded.engine, ssh_server_id=excluded.ssh_server_id, use_ssh_tunnel=excluded.use_ssh_tunnel, host=excluded.host, port=excluded.port, database_name=excluded.database_name, username=excluded.username, password=excluded.password, sqlite_path=excluded.sqlite_path, ssl_mode=excluded.ssl_mode, updated_at=excluded.updated_at",
                rusqlite::params![
                    dc.id, dc.name, dc.group_name, dc.engine, dc.ssh_server_id,
                    if dc.use_ssh_tunnel { 1 } else { 0 }, dc.host, dc.port, dc.database_name,
                    dc.username, enc_pw, dc.sqlite_path, dc.ssl_mode, dc.created_at, dc.updated_at
                ],
            )?;
            applied_upserts += 1;
        }
    }
    for ld in &local.database_connections {
        if is_tombstoned("database_connection", &ld.id, &ld.updated_at) {
            if tx.execute("DELETE FROM database_connections WHERE id = ?1", [&ld.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_dbs.contains_key(ld.id.as_str())
            || remote_dbs
                .get(ld.id.as_str())
                .map(|rd| is_newer(&ld.updated_at, &rd.updated_at))
                .unwrap_or(false)
        {
            local_newer_count += 1;
        }
    }

    // 6. Tunnel Rules
    let local_tunnels: HashMap<&str, &TunnelRule> =
        local.tunnel_rules.iter().map(|t| (t.id.as_str(), t)).collect();
    let remote_tunnels: HashMap<&str, &TunnelRule> =
        remote.tunnel_rules.iter().map(|t| (t.id.as_str(), t)).collect();

    for tr in &remote.tunnel_rules {
        if is_tombstoned("tunnel_rule", &tr.id, &tr.updated_at) {
            continue;
        }
        let server_exists: bool = tx
            .query_row("SELECT 1 FROM servers WHERE id = ?1", [&tr.server_id], |_| Ok(true))
            .unwrap_or(false);
        if !server_exists {
            continue;
        }
        let should_apply = match local_tunnels.get(tr.id.as_str()) {
            None => true,
            Some(lt) => is_newer(&tr.updated_at, &lt.updated_at),
        };
        if should_apply {
            tx.execute(
                "INSERT INTO tunnel_rules (id, name, server_id, kind, bind_host, bind_port, target_host, target_port, lifecycle, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, server_id=excluded.server_id, kind=excluded.kind, bind_host=excluded.bind_host, bind_port=excluded.bind_port, target_host=excluded.target_host, target_port=excluded.target_port, lifecycle=excluded.lifecycle, updated_at=excluded.updated_at",
                rusqlite::params![tr.id, tr.name, tr.server_id, tr.kind, tr.bind_host, tr.bind_port, tr.target_host, tr.target_port, tr.lifecycle, tr.created_at, tr.updated_at],
            )?;
            applied_upserts += 1;
        }
    }
    for lt in &local.tunnel_rules {
        if is_tombstoned("tunnel_rule", &lt.id, &lt.updated_at) {
            if tx.execute("DELETE FROM tunnel_rules WHERE id = ?1", [&lt.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_tunnels.contains_key(lt.id.as_str())
            || remote_tunnels
                .get(lt.id.as_str())
                .map(|rt| is_newer(&lt.updated_at, &rt.updated_at))
                .unwrap_or(false)
        {
            local_newer_count += 1;
        }
    }

    // 7. Command Snippets
    let local_snips: HashMap<&str, &SyncSnippet> =
        local.snippets.iter().map(|s| (s.id.as_str(), s)).collect();
    let remote_snips: HashMap<&str, &SyncSnippet> =
        remote.snippets.iter().map(|s| (s.id.as_str(), s)).collect();

    for sn in &remote.snippets {
        if is_tombstoned("snippet", &sn.id, &sn.updated_at) {
            continue;
        }
        let should_apply = match local_snips.get(sn.id.as_str()) {
            None => true,
            Some(ls) => is_newer(&sn.updated_at, &ls.updated_at),
        };
        if should_apply {
            tx.execute(
                "INSERT INTO command_snippets (id, name, command, group_name, description, tags_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, command=excluded.command, group_name=excluded.group_name, description=excluded.description, tags_json=excluded.tags_json, updated_at=excluded.updated_at",
                rusqlite::params![sn.id, sn.name, sn.command, sn.group_name, sn.description, sn.tags_json, sn.created_at, sn.updated_at],
            )?;
            applied_upserts += 1;
        }
    }
    for ls in &local.snippets {
        if is_tombstoned("snippet", &ls.id, &ls.updated_at) {
            if tx.execute("DELETE FROM command_snippets WHERE id = ?1", [&ls.id])? > 0 {
                applied_deletes += 1;
            }
        } else if !remote_snips.contains_key(ls.id.as_str())
            || remote_snips
                .get(ls.id.as_str())
                .map(|rs| is_newer(&ls.updated_at, &rs.updated_at))
                .unwrap_or(false)
        {
            local_newer_count += 1;
        }
    }

    // Also count local tombstones absent from remote as needing push
    let remote_tomb_keys: HashSet<(&str, &str)> = remote
        .tombstones
        .iter()
        .map(|t| (t.entity_type.as_str(), t.entity_id.as_str()))
        .collect();
    for lt in &local.tombstones {
        if lt.entity_type == "server_tag_link"
            && superseded_tag_link_tombs.contains(&lt.entity_id)
        {
            continue;
        }
        if !remote_tomb_keys.contains(&(lt.entity_type.as_str(), lt.entity_id.as_str())) {
            local_newer_count += 1;
        }
    }

    tx.commit()?;

    Ok(SyncMergeReport {
        applied_upserts,
        applied_deletes,
        local_newer_count,
        needs_push: local_newer_count > 0,
        merged_at: monotonic_timestamp(None),
        warnings,
    })
}
