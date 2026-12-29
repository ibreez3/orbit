use crate::crypto;
use crate::models::*;
use crate::server_organization::{
    normalize_name, FolderInput, ServerFolder, ServerOrganizationSnapshot, ServerTag, ServerTagLink,
};
use anyhow::{anyhow, bail, Result};
use rusqlite::{params_from_iter, Connection, OptionalExtension, ToSql, Transaction};
use std::collections::HashSet;
use std::sync::Mutex;
use tracing::info;

pub struct Database {
    pub conn: Mutex<Connection>,
    pub cipher: crypto::CredentialCipher,
    pub host_keys: crate::host_key::HostKeyVerifier,
}

impl Database {
    pub fn new(path: &str) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS credential_vault (id INTEGER PRIMARY KEY CHECK(id = 1), verification TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS ssh_known_hosts (
                host TEXT NOT NULL,
                port INTEGER NOT NULL,
                public_key BLOB NOT NULL,
                PRIMARY KEY (host, port)
            );
            CREATE TABLE IF NOT EXISTS servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL DEFAULT 22,
                group_name TEXT NOT NULL DEFAULT '',
                auth_type TEXT NOT NULL DEFAULT 'password',
                username TEXT NOT NULL,
                password TEXT NOT NULL DEFAULT '',
                private_key TEXT NOT NULL DEFAULT '',
                key_source TEXT NOT NULL DEFAULT 'content',
                key_file_path TEXT NOT NULL DEFAULT '',
                key_passphrase TEXT NOT NULL DEFAULT '',
                credential_group_id TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS credential_groups (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                auth_type TEXT NOT NULL DEFAULT 'password',
                username TEXT NOT NULL,
                password TEXT NOT NULL DEFAULT '',
                private_key TEXT NOT NULL DEFAULT '',
                key_source TEXT NOT NULL DEFAULT 'content',
                key_file_path TEXT NOT NULL DEFAULT '',
                key_passphrase TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS database_connections (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '',
                engine TEXT NOT NULL,
                ssh_server_id TEXT NOT NULL DEFAULT '',
                use_ssh_tunnel INTEGER NOT NULL DEFAULT 0,
                host TEXT NOT NULL DEFAULT '',
                port INTEGER NOT NULL DEFAULT 0,
                database_name TEXT NOT NULL DEFAULT '',
                username TEXT NOT NULL DEFAULT '',
                password TEXT NOT NULL DEFAULT '',
                sqlite_path TEXT NOT NULL DEFAULT '',
                ssl_mode TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS database_backup_records (
                id TEXT PRIMARY KEY,
                connection_id TEXT NOT NULL,
                connection_name TEXT NOT NULL,
                engine TEXT NOT NULL,
                artifact_path TEXT NOT NULL,
                operation TEXT NOT NULL,
                status TEXT NOT NULL,
                summary TEXT NOT NULL,
                created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugin_states (
                plugin_id TEXT PRIMARY KEY,
                enabled INTEGER NOT NULL DEFAULT 1,
                pinned INTEGER NOT NULL DEFAULT 0,
                pin_order INTEGER NOT NULL DEFAULT 0,
                config_json TEXT NOT NULL DEFAULT '{}',
                storage_json TEXT NOT NULL DEFAULT '{}',
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugin_secrets (
                plugin_id TEXT NOT NULL,
                secret_key TEXT NOT NULL,
                encrypted_value TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (plugin_id, secret_key)
            );
            CREATE TABLE IF NOT EXISTS plugin_external_assets (
                provider_id TEXT NOT NULL,
                external_id TEXT NOT NULL,
                server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                metadata_json TEXT NOT NULL DEFAULT '{}',
                last_synced_at TEXT NOT NULL,
                PRIMARY KEY (provider_id, external_id)
            );
            CREATE TABLE IF NOT EXISTS plugin_agent_policies (
                plugin_id TEXT NOT NULL,
                target_id TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 0,
                access_mode TEXT NOT NULL DEFAULT 'read_only',
                allowed_scopes_json TEXT NOT NULL DEFAULT '[\"default\"]',
                denied_scopes_json TEXT NOT NULL DEFAULT '[\"kube-system\",\"kube-node-lease\"]',
                disabled_tools_json TEXT NOT NULL DEFAULT '[]',
                enabled_tools_json TEXT NOT NULL DEFAULT '[]',
                denied_read_resources_json TEXT NOT NULL DEFAULT '[\"secret\"]',
                denied_write_resources_json TEXT NOT NULL DEFAULT '[\"secret\",\"role\",\"rolebinding\",\"clusterrole\",\"clusterrolebinding\",\"node\",\"persistentvolume\",\"namespace\",\"validatingwebhookconfiguration\",\"mutatingwebhookconfiguration\",\"customresourcedefinition\"]',
                updated_at TEXT NOT NULL,
                PRIMARY KEY (plugin_id, target_id)
            );",
        )?;

        let migrations = [
            "ALTER TABLE servers ADD COLUMN key_source TEXT NOT NULL DEFAULT 'content'",
            "ALTER TABLE servers ADD COLUMN key_file_path TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE servers ADD COLUMN credential_group_id TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE servers ADD COLUMN jump_server_id TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE servers ADD COLUMN proxy_type TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE servers ADD COLUMN proxy_host TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE servers ADD COLUMN proxy_port INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE servers ADD COLUMN proxy_username TEXT NOT NULL DEFAULT ''",
            "ALTER TABLE servers ADD COLUMN proxy_password TEXT NOT NULL DEFAULT ''",
        ];
        Self::run_idempotent_alter_migrations(&conn, &migrations)?;

        Self::migrate_server_organization(&mut conn)?;

        let required: bool = Self::has_encrypted_vault_data(&conn)?;
        let key = if path == ":memory:" || path.trim().is_empty() {
            crypto::ephemeral_key()?
        } else {
            #[cfg(test)]
            {
                let _ = required;
                [42u8; 32]
            }
            #[cfg(not(test))]
            {
                crypto::platform_key(path, required)?
            }
        };
        let db = Self {
            cipher: crypto::CredentialCipher::new(key),
            conn: Mutex::new(conn),
            host_keys: crate::host_key::HostKeyVerifier::default(),
        };
        db.migrate_encrypt()?;
        info!("数据库初始化完成: {}", path);
        Ok(db)
    }

    fn run_idempotent_alter_migrations(conn: &Connection, statements: &[&str]) -> Result<()> {
        for sql in statements {
            if let Err(error) = conn.execute_batch(sql) {
                if !error.to_string().contains("duplicate column name") {
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }

    pub(crate) fn has_encrypted_vault_data(conn: &Connection) -> Result<bool> {
        let required: bool = conn.query_row(
            "SELECT EXISTS(\
                SELECT 1 FROM servers WHERE password LIKE 'ORB2:%' OR private_key LIKE 'ORB2:%' OR key_passphrase LIKE 'ORB2:%' OR proxy_password LIKE 'ORB2:%' \
                UNION ALL SELECT 1 FROM credential_groups WHERE password LIKE 'ORB2:%' OR private_key LIKE 'ORB2:%' OR key_passphrase LIKE 'ORB2:%' \
                UNION ALL SELECT 1 FROM database_connections WHERE password LIKE 'ORB2:%' \
                UNION ALL SELECT 1 FROM plugin_secrets WHERE encrypted_value LIKE 'ORB2:%' \
                UNION ALL SELECT 1 FROM credential_vault\
            )",
            [],
            |row| row.get(0),
        )?;
        Ok(required)
    }

    fn migrate_server_organization(conn: &mut Connection) -> Result<()> {
        let needs_legacy_group_migration = {
            let mut stmt = conn.prepare("PRAGMA table_info(servers)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            let columns = rows.collect::<std::result::Result<Vec<_>, _>>()?;
            !columns.iter().any(|column| column == "folder_id")
        };
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS server_folders (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                normalized_name TEXT NOT NULL,
                parent_id TEXT REFERENCES server_folders(id) ON DELETE CASCADE,
                sort_order INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS server_tags (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                normalized_name TEXT NOT NULL UNIQUE,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS server_tag_links (
                server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                tag_id TEXT NOT NULL REFERENCES server_tags(id) ON DELETE CASCADE,
                PRIMARY KEY (server_id, tag_id)
            );
            CREATE TABLE IF NOT EXISTS tunnel_rules (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
                kind TEXT NOT NULL CHECK(kind IN ('local', 'remote', 'dynamic_socks5')),
                bind_host TEXT NOT NULL DEFAULT '127.0.0.1',
                bind_port INTEGER NOT NULL,
                target_host TEXT NOT NULL DEFAULT '',
                target_port INTEGER NOT NULL DEFAULT 0,
                lifecycle TEXT NOT NULL DEFAULT 'manual' CHECK(lifecycle IN ('manual', 'FollowSession')),
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sync_tombstones (
                entity_type TEXT NOT NULL,
                entity_id TEXT NOT NULL,
                deleted_at TEXT NOT NULL,
                PRIMARY KEY (entity_type, entity_id)
            );
            CREATE TABLE IF NOT EXISTS command_snippets (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                command TEXT NOT NULL,
                group_name TEXT NOT NULL DEFAULT '',
                description TEXT NOT NULL DEFAULT '',
                tags_json TEXT NOT NULL DEFAULT '[]',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );",
        )?;

        Self::run_idempotent_alter_migrations(
            &tx,
            &[
                "ALTER TABLE servers ADD COLUMN folder_id TEXT REFERENCES server_folders(id) ON DELETE SET NULL",
                "ALTER TABLE servers ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
                "ALTER TABLE servers ADD COLUMN pin_order INTEGER",
                "ALTER TABLE servers ADD COLUMN last_connected_at TEXT",
                "ALTER TABLE servers ADD COLUMN last_attempted_at TEXT",
                "ALTER TABLE servers ADD COLUMN last_connection_result TEXT CHECK (last_connection_result IN ('success', 'failed'))",
                "ALTER TABLE servers ADD COLUMN last_connection_error TEXT",
                "ALTER TABLE server_tag_links ADD COLUMN updated_at TEXT NOT NULL DEFAULT ''",
            ],
        )?;

        tx.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_server_folders_parent_normalized_name
             ON server_folders (COALESCE(parent_id, ''), normalized_name);",
        )?;

        if needs_legacy_group_migration {
            let legacy_groups: Vec<(String, String)> = {
                let mut stmt =
                    tx.prepare("SELECT id, group_name FROM servers WHERE TRIM(group_name) <> ''")?;
                let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };

            for (server_id, group_name) in legacy_groups {
                let name = group_name.trim();
                let normalized_name = normalize_name(name)?;
                let folder_id = tx
                    .query_row(
                        "SELECT id FROM server_folders WHERE parent_id IS NULL AND normalized_name = ?1",
                        [&normalized_name],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?;
                let folder_id = match folder_id {
                    Some(id) => id,
                    None => {
                        let id = uuid::Uuid::new_v4().to_string();
                        let now = chrono::Utc::now().to_rfc3339();
                        tx.execute(
                            "INSERT INTO server_folders (id, name, normalized_name, parent_id, sort_order, created_at, updated_at)
                             VALUES (?1, ?2, ?3, NULL, 0, ?4, ?5)",
                            rusqlite::params![id, name, normalized_name, now, now],
                        )?;
                        id
                    }
                };
                tx.execute(
                    "UPDATE servers SET folder_id = ?1 WHERE id = ?2 AND folder_id IS NULL",
                    rusqlite::params![folder_id, server_id],
                )?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub(crate) fn migrate_encrypt(&self) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("数据库锁定失败"))?;
        let tx = conn.unchecked_transaction()?;
        let verification: Option<String> = tx.query_row("SELECT verification FROM credential_vault WHERE id = 1", [], |row| row.get(0)).optional()?;
        if let Some(verification) = verification {
            if self.cipher.decrypt(&verification)? != "orbit-vault-v2" { bail!("凭据密钥校验失败"); }
        }
        for (table, fields) in [
            ("servers", &["password", "private_key", "key_passphrase", "proxy_password"][..]),
            ("credential_groups", &["password", "private_key", "key_passphrase"][..]),
            ("database_connections", &["password"][..]),
        ] {
            for field in fields {
                let entries: Vec<(String, String)> = {
                    let mut statement = tx.prepare(&format!("SELECT id, {field} FROM {table}"))?;
                    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
                    rows.collect::<rusqlite::Result<_>>()?
                };
                for (id, original) in entries {
                    let migrated = self.cipher.migrate(&original)?;
                    if migrated != original {
                        tx.execute(&format!("UPDATE {table} SET {field} = ?1 WHERE id = ?2"), rusqlite::params![migrated, id])?;
                    }
                }
            }
        }
        tx.execute("INSERT OR IGNORE INTO credential_vault (id, verification) VALUES (1, ?1)", [self.cipher.encrypt("orbit-vault-v2")?])?;
        tx.commit()?;
        Ok(())
    }

    fn row_to_server(&self, row: &rusqlite::Row) -> rusqlite::Result<Server> {
        Ok(Server {
            id: row.get(0)?,
            name: row.get(1)?,
            host: row.get(2)?,
            port: row.get(3)?,
            group_name: row.get(4)?,
            auth_type: row.get(5)?,
            username: row.get(6)?,
            password: self.cipher.decrypt(&row.get::<_, String>(7)?)?,
            private_key: self.cipher.decrypt(&row.get::<_, String>(8)?)?,
            key_source: row.get(9)?,
            key_file_path: row.get(10)?,
            key_passphrase: self.cipher.decrypt(&row.get::<_, String>(11)?)?,
            credential_group_id: row.get(12)?,
            jump_server_id: row.get(13)?,
            proxy_type: row.get(14)?,
            proxy_host: row.get(15)?,
            proxy_port: row.get(16)?,
            proxy_username: row.get(17)?,
            proxy_password: self.cipher.decrypt(&row.get::<_, String>(18)?)?,
            folder_id: row.get(19)?,
            is_pinned: row.get(20)?,
            pin_order: row.get(21)?,
            last_connected_at: row.get(22)?,
            last_attempted_at: row.get(23)?,
            last_connection_result: row.get(24)?,
            last_connection_error: row.get(25)?,
            created_at: row.get(26)?,
            updated_at: row.get(27)?,
        })
    }

    const SERVER_COLUMNS: &'static str = "id, name, host, port, group_name, auth_type, username, password, private_key, key_source, key_file_path, key_passphrase, credential_group_id, jump_server_id, proxy_type, proxy_host, proxy_port, proxy_username, proxy_password, folder_id, is_pinned, pin_order, last_connected_at, last_attempted_at, last_connection_result, last_connection_error, created_at, updated_at";

    pub fn list_servers(&self) -> Result<Vec<Server>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM servers ORDER BY group_name, name",
            Self::SERVER_COLUMNS
        ))?;
        let servers = stmt
            .query_map([], |row| self.row_to_server(row))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(servers)
    }

    pub fn get_server(&self, id: &str) -> Result<Server> {
        let conn = self.conn.lock().unwrap();
        let server = conn.query_row(
            &format!("SELECT {} FROM servers WHERE id = ?1", Self::SERVER_COLUMNS),
            [id],
            |row| self.row_to_server(row),
        )?;
        Ok(server)
    }

    pub fn mark_connection_attempt(&self, id: &str) -> Result<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("数据库连接锁已损坏"))?;
        if conn.execute(
            "UPDATE servers SET last_attempted_at = ?1, updated_at = ?1 WHERE id = ?2",
            rusqlite::params![now, id],
        )? == 0
        {
            bail!("服务器不存在");
        }
        Ok(())
    }

    pub fn mark_connection_success(&self, id: &str) -> Result<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("数据库连接锁已损坏"))?;
        if conn.execute(
            "UPDATE servers
             SET last_connected_at = ?1, last_connection_result = 'success',
                 last_connection_error = NULL, updated_at = ?1
             WHERE id = ?2",
            rusqlite::params![now, id],
        )? == 0
        {
            bail!("服务器不存在");
        }
        Ok(())
    }

    pub fn mark_connection_failure(&self, id: &str, error: &str) -> Result<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let error = sanitize_connection_error(error);
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("数据库连接锁已损坏"))?;
        if conn.execute(
            "UPDATE servers
             SET last_connection_result = 'failed', last_connection_error = ?1,
                 updated_at = ?2
             WHERE id = ?3",
            rusqlite::params![error, now, id],
        )? == 0
        {
            bail!("服务器不存在");
        }
        Ok(())
    }

    pub fn add_server(&self, input: &ServerInput) -> Result<Server> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let enc_password = self.cipher.encrypt(&input.password.clone().unwrap_or_default())?;
        let enc_private_key = self.cipher.encrypt(&input.private_key.clone().unwrap_or_default())?;
        let enc_key_passphrase = self.cipher.encrypt(&input.key_passphrase.clone().unwrap_or_default())?;
        let enc_proxy_password = self.cipher.encrypt(&input.proxy_password.clone().unwrap_or_default())?;
        let server = Server {
            id: id.clone(),
            name: input.name.clone(),
            host: input.host.clone(),
            port: input.port.unwrap_or(22),
            group_name: input.group_name.clone().unwrap_or_default(),
            auth_type: input.auth_type.clone().unwrap_or_else(|| "password".into()),
            username: input.username.clone(),
            password: input.password.clone().unwrap_or_default(),
            private_key: input.private_key.clone().unwrap_or_default(),
            key_source: input.key_source.clone().unwrap_or_else(|| "content".into()),
            key_file_path: input.key_file_path.clone().unwrap_or_default(),
            key_passphrase: input.key_passphrase.clone().unwrap_or_default(),
            credential_group_id: input.credential_group_id.clone().unwrap_or_default(),
            jump_server_id: input.jump_server_id.clone().unwrap_or_default(),
            proxy_type: input.proxy_type.clone().unwrap_or_default(),
            proxy_host: input.proxy_host.clone().unwrap_or_default(),
            proxy_port: input.proxy_port.unwrap_or(0),
            proxy_username: input.proxy_username.clone().unwrap_or_default(),
            proxy_password: input.proxy_password.clone().unwrap_or_default(),
            folder_id: input.folder_id.clone(),
            is_pinned: false,
            pin_order: None,
            last_connected_at: None,
            last_attempted_at: None,
            last_connection_result: None,
            last_connection_error: None,
            created_at: now.clone(),
            updated_at: now,
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            &format!(
                "INSERT INTO servers ({}) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                Self::SERVER_COLUMNS
            ),
            rusqlite::params![
                server.id,
                server.name,
                server.host,
                server.port,
                server.group_name,
                server.auth_type,
                server.username,
                enc_password,
                enc_private_key,
                server.key_source,
                server.key_file_path,
                enc_key_passphrase,
                server.credential_group_id,
                server.jump_server_id,
                server.proxy_type,
                server.proxy_host,
                server.proxy_port,
                server.proxy_username,
                enc_proxy_password,
                server.folder_id,
                server.is_pinned,
                server.pin_order,
                server.last_connected_at,
                server.last_attempted_at,
                server.last_connection_result,
                server.last_connection_error,
                server.created_at,
                server.updated_at,
            ],
        )?;
        Ok(server)
    }

    pub fn validate_temporary_connection(&self, input: &TemporaryConnectionInput) -> Result<()> {
        input.validate()?;
        let conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("数据库连接锁已损坏"))?;
        validate_temporary_references(&conn, input)
    }

    pub fn promote_temporary_server(
        &self,
        descriptor: &crate::ssh::TemporarySessionDescriptor,
        input: &PromoteTemporaryServerInput,
    ) -> Result<Server> {
        input.validate()?;
        if !descriptor.matches(&input.connection) {
            bail!("保存请求与当前临时会话不匹配");
        }

        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let enc_password = self.cipher.encrypt(&input.connection.password.clone().unwrap_or_default())?;
        let enc_private_key =
            self.cipher.encrypt(&input.connection.private_key.clone().unwrap_or_default())?;
        let enc_key_passphrase =
            self.cipher.encrypt(&input.connection.key_passphrase.clone().unwrap_or_default())?;
        let mut server = input.connection.to_temporary_server(id);
        server.name = input.name.trim().into();
        server.folder_id = input
            .folder_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        server.last_connected_at = Some(now.clone());
        server.last_attempted_at = Some(now.clone());
        server.last_connection_result = Some("success".into());
        server.updated_at = now;

        let mut conn = self
            .conn
            .lock()
            .map_err(|_| anyhow!("数据库连接锁已损坏"))?;
        let tx = conn.transaction()?;
        validate_temporary_references(&tx, &input.connection)?;
        if let Some(folder_id) = server.folder_id.as_deref() {
            folder_by_id(&tx, folder_id)?;
        }
        let mut seen = HashSet::new();
        for tag_id in &input.tag_ids {
            if !seen.insert(tag_id) {
                bail!("标签不能重复");
            }
            tag_by_id(&tx, tag_id)?;
        }

        let enc_proxy_password = self.cipher.encrypt(&server.proxy_password)?;
        tx.execute(
            &format!(
                "INSERT INTO servers ({}) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                Self::SERVER_COLUMNS
            ),
            rusqlite::params![
                server.id,
                server.name,
                server.host,
                server.port,
                server.group_name,
                server.auth_type,
                server.username,
                enc_password,
                enc_private_key,
                server.key_source,
                server.key_file_path,
                enc_key_passphrase,
                server.credential_group_id,
                server.jump_server_id,
                server.proxy_type,
                server.proxy_host,
                server.proxy_port,
                server.proxy_username,
                enc_proxy_password,
                server.folder_id,
                server.is_pinned,
                server.pin_order,
                server.last_connected_at,
                server.last_attempted_at,
                server.last_connection_result,
                server.last_connection_error,
                server.created_at,
                server.updated_at,
            ],
        )?;
        for tag_id in &input.tag_ids {
            Self::upsert_server_tag_link_tx(&tx, &server.id, tag_id)?;
        }
        tx.commit()?;
        Ok(server)
    }

    pub fn update_server(&self, id: &str, input: &ServerInput) -> Result<Server> {
        let now = chrono::Utc::now().to_rfc3339();
        let enc_password = input.password.as_deref().map(|value| self.cipher.encrypt(value)).transpose()?;
        let enc_private_key = input.private_key.as_deref().map(|value| self.cipher.encrypt(value)).transpose()?;
        let enc_key_passphrase = input.key_passphrase.as_deref().map(|value| self.cipher.encrypt(value)).transpose()?;
        let enc_proxy_password = input.proxy_password.as_deref().map(|value| self.cipher.encrypt(value)).transpose()?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE servers SET name=?1,host=?2,port=?3,group_name=COALESCE(?4, group_name),auth_type=?5,username=?6,password=COALESCE(?7, password),private_key=COALESCE(?8, private_key),key_source=?9,key_file_path=?10,key_passphrase=COALESCE(?11, key_passphrase),credential_group_id=?12,jump_server_id=?13,proxy_type=COALESCE(?14, proxy_type),proxy_host=COALESCE(?15, proxy_host),proxy_port=COALESCE(?16, proxy_port),proxy_username=COALESCE(?17, proxy_username),proxy_password=COALESCE(?18, proxy_password),folder_id=COALESCE(?19, folder_id),updated_at=?20 WHERE id=?21",
            rusqlite::params![
                input.name, input.host, input.port.unwrap_or(22),
                input.group_name.as_deref(),
                input.auth_type.as_deref().unwrap_or("password"),
                input.username,
                enc_password, enc_private_key,
                input.key_source.as_deref().unwrap_or("content"),
                input.key_file_path.as_deref().unwrap_or(""),
                enc_key_passphrase,
                input.credential_group_id.as_deref().unwrap_or(""),
                input.jump_server_id.as_deref().unwrap_or(""),
                input.proxy_type.as_deref(),
                input.proxy_host.as_deref(),
                input.proxy_port,
                input.proxy_username.as_deref(),
                enc_proxy_password,
                input.folder_id.as_deref(),
                now, id,
            ],
        )?;
        drop(conn);
        self.get_server(id)
    }

    pub fn delete_server(&self, id: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if tx.execute("DELETE FROM servers WHERE id = ?1", [id])? > 0 {
            let now = crate::sync::merge::monotonic_timestamp(None);
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server', ?1, ?2)
                 ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
                rusqlite::params![id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn server_organization(&self) -> Result<ServerOrganizationSnapshot> {
        let conn = self.conn.lock().unwrap();
        let folders = {
            let mut stmt = conn.prepare(
                "SELECT id, name, normalized_name, parent_id, sort_order, created_at, updated_at
                 FROM server_folders ORDER BY parent_id, sort_order, name",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(ServerFolder {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    normalized_name: row.get(2)?,
                    parent_id: row.get(3)?,
                    sort_order: row.get(4)?,
                    created_at: row.get(5)?,
                    updated_at: row.get(6)?,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let tags = {
            let mut stmt = conn.prepare(
                "SELECT id, name, normalized_name, created_at, updated_at
                 FROM server_tags ORDER BY name",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(ServerTag {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    normalized_name: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let tag_links = {
            let mut stmt = conn.prepare(
                "SELECT server_id, tag_id, updated_at FROM server_tag_links ORDER BY server_id, tag_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(ServerTagLink {
                    server_id: row.get(0)?,
                    tag_id: row.get(1)?,
                    updated_at: row.get(2)?,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        Ok(ServerOrganizationSnapshot {
            folders,
            tags,
            tag_links,
        })
    }

    pub fn create_server_folder(&self, input: &FolderInput) -> Result<ServerFolder> {
        let normalized_name = normalize_name(&input.name)?;
        let name = input.name.trim();
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let parent_depth = folder_ancestors(&tx, input.parent_id.as_deref())?.len();
        if parent_depth + 1 > 3 {
            bail!("文件夹最多支持三层");
        }
        ensure_folder_name_available(&tx, input.parent_id.as_deref(), &normalized_name, None)?;
        let sort_order = input.sort_order.unwrap_or(0);
        tx.execute(
            "INSERT INTO server_folders (id, name, normalized_name, parent_id, sort_order, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![
                id,
                name,
                normalized_name,
                input.parent_id,
                sort_order,
                now,
                now,
            ],
        )?;
        let folder = folder_by_id(&tx, &id)?;
        tx.commit()?;
        Ok(folder)
    }

    pub fn rename_server_folder(&self, id: &str, input: &FolderInput) -> Result<ServerFolder> {
        let normalized_name = normalize_name(&input.name)?;
        let name = input.name.trim();
        let now = chrono::Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let folder = folder_by_id(&tx, id)?;
        ensure_folder_name_available(&tx, folder.parent_id.as_deref(), &normalized_name, Some(id))?;
        tx.execute(
            "UPDATE server_folders SET name = ?1, normalized_name = ?2, updated_at = ?3 WHERE id = ?4",
            rusqlite::params![name, normalized_name, now, id],
        )?;
        let folder = folder_by_id(&tx, id)?;
        tx.commit()?;
        Ok(folder)
    }

    pub fn move_server_folder(
        &self,
        id: &str,
        parent_id: Option<&str>,
        sort_order: i64,
    ) -> Result<ServerFolder> {
        let now = chrono::Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let folder = folder_by_id(&tx, id)?;
        let descendants = folder_subtree(&tx, id)?;
        let descendant_max_depth = descendants
            .iter()
            .map(|(_, depth)| *depth)
            .max()
            .unwrap_or(0);
        let parent_depth = folder_ancestors(&tx, parent_id)?;
        if parent_depth.iter().any(|ancestor| ancestor.id == id) {
            bail!("不能将文件夹移动到自身或其子文件夹");
        }
        if parent_depth.len() + 1 + descendant_max_depth > 3 {
            bail!("移动后文件夹层级不能超过三层");
        }
        ensure_folder_name_available(&tx, parent_id, &folder.normalized_name, Some(id))?;
        tx.execute(
            "UPDATE server_folders SET parent_id = ?1, sort_order = ?2, updated_at = ?3 WHERE id = ?4",
            rusqlite::params![parent_id, sort_order, now, id],
        )?;
        let folder = folder_by_id(&tx, id)?;
        tx.commit()?;
        Ok(folder)
    }

    pub fn delete_server_folder(
        &self,
        id: &str,
        destination_folder_id: Option<&str>,
        delete_servers: bool,
    ) -> Result<()> {
        if destination_folder_id.is_some() && delete_servers {
            bail!("删除文件夹时只能选择移动服务器或删除服务器");
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        folder_by_id(&tx, id)?;
        let subtree = folder_subtree(&tx, id)?;
        let folder_ids: Vec<String> = subtree
            .into_iter()
            .map(|(folder_id, _)| folder_id)
            .collect();
        if let Some(destination) = destination_folder_id {
            if folder_ids.iter().any(|folder_id| folder_id == destination) {
                bail!("不能将服务器移动到正在删除的文件夹中");
            }
            folder_by_id(&tx, destination)?;
        }

        let placeholders = placeholders(folder_ids.len());
        let server_count: i64 = tx.query_row(
            &format!(
                "SELECT COUNT(*) FROM servers WHERE folder_id IN ({})",
                placeholders
            ),
            params_from_iter(folder_ids.iter()),
            |row| row.get(0),
        )?;
        if (server_count > 0 || folder_ids.len() > 1)
            && destination_folder_id.is_none()
            && !delete_servers
        {
            bail!("非空文件夹必须选择移动服务器或删除服务器");
        }

        if let Some(destination) = destination_folder_id {
            let mut values: Vec<&dyn ToSql> = vec![&destination];
            values.extend(folder_ids.iter().map(|folder_id| folder_id as &dyn ToSql));
            tx.execute(
                &format!(
                    "UPDATE servers SET folder_id = ?1 WHERE folder_id IN ({})",
                    placeholders
                ),
                params_from_iter(values),
            )?;
        } else if delete_servers {
            tx.execute(
                &format!(
                    "DELETE FROM server_tag_links WHERE server_id IN (SELECT id FROM servers WHERE folder_id IN ({}))",
                    placeholders
                ),
                params_from_iter(folder_ids.iter()),
            )?;
            tx.execute(
                &format!("DELETE FROM servers WHERE folder_id IN ({})", placeholders),
                params_from_iter(folder_ids.iter()),
            )?;
        }

        for folder_id in folder_ids.iter().rev() {
            tx.execute("DELETE FROM server_folders WHERE id = ?1", [folder_id])?;
            let now = crate::sync::merge::monotonic_timestamp(None);
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server_folder', ?1, ?2)
                 ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
                rusqlite::params![folder_id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn create_server_tag(&self, name: &str) -> Result<ServerTag> {
        let normalized_name = normalize_name(name)?;
        let name = name.trim();
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM server_tags WHERE normalized_name = ?1",
                [&normalized_name],
                |row| row.get(0),
            )
            .optional()?;
        if existing.is_some() {
            bail!("标签名称已存在");
        }
        tx.execute(
            "INSERT INTO server_tags (id, name, normalized_name, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, name, normalized_name, now, now],
        )?;
        let tag = tag_by_id(&tx, &id)?;
        tx.commit()?;
        Ok(tag)
    }

    pub fn delete_server_tag(&self, id: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if tx.execute("DELETE FROM server_tags WHERE id = ?1", [id])? == 0 {
            bail!("标签不存在");
        }
        let now = crate::sync::merge::monotonic_timestamp(None);
        tx.execute(
            "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server_tag', ?1, ?2)
             ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
            rusqlite::params![id, now],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn upsert_server_tag_link_tx(
        tx: &rusqlite::Transaction<'_>,
        server_id: &str,
        tag_id: &str,
    ) -> Result<()> {
        let existing_ts: Option<String> = tx
            .query_row(
                "SELECT updated_at FROM server_tag_links WHERE server_id = ?1 AND tag_id = ?2",
                rusqlite::params![server_id, tag_id],
                |row| row.get(0),
            )
            .optional()?;
        let tomb_id = format!("{server_id}:{tag_id}");
        let prev_tomb: Option<String> = tx
            .query_row(
                "SELECT deleted_at FROM sync_tombstones WHERE entity_type = 'server_tag_link' AND entity_id = ?1",
                [&tomb_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(current_ts) = existing_ts {
            if !current_ts.is_empty() && prev_tomb.is_none() {
                return Ok(());
            }
            let baseline = match (
                (!current_ts.is_empty()).then_some(current_ts.as_str()),
                prev_tomb.as_deref(),
            ) {
                (Some(a), Some(b)) => {
                    if crate::sync::merge::is_newer(a, b) {
                        Some(a)
                    } else {
                        Some(b)
                    }
                }
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            };
            let updated_at = crate::sync::merge::monotonic_timestamp(baseline);
            tx.execute(
                "UPDATE server_tag_links SET updated_at = ?3 WHERE server_id = ?1 AND tag_id = ?2",
                rusqlite::params![server_id, tag_id, updated_at],
            )?;
        } else {
            let added_at = crate::sync::merge::monotonic_timestamp(prev_tomb.as_deref());
            tx.execute(
                "INSERT INTO server_tag_links (server_id, tag_id, updated_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![server_id, tag_id, added_at],
            )?;
        }
        if prev_tomb.is_some() {
            tx.execute(
                "DELETE FROM sync_tombstones WHERE entity_type = 'server_tag_link' AND entity_id = ?1",
                [&tomb_id],
            )?;
        }
        Ok(())
    }

    pub fn set_server_tags(&self, server_id: &str, tag_ids: &[String]) -> Result<()> {
        let mut seen = HashSet::new();
        if tag_ids.iter().any(|tag_id| !seen.insert(tag_id)) {
            bail!("标签不能重复");
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        server_exists(&tx, server_id)?;
        for tag_id in tag_ids {
            tag_by_id(&tx, tag_id)?;
        }
        let existing_links: Vec<(String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT tag_id, updated_at FROM server_tag_links WHERE server_id = ?1",
            )?;
            let rows = stmt.query_map([server_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let desired_set: HashSet<&str> = tag_ids.iter().map(String::as_str).collect();
        let existing_map: std::collections::HashMap<String, String> =
            existing_links.into_iter().collect();

        for (old_tag_id, old_updated) in &existing_map {
            if !desired_set.contains(old_tag_id.as_str()) {
                tx.execute(
                    "DELETE FROM server_tag_links WHERE server_id = ?1 AND tag_id = ?2",
                    rusqlite::params![server_id, old_tag_id],
                )?;
                let tomb_id = format!("{server_id}:{old_tag_id}");
                let deleted_at = crate::sync::merge::monotonic_timestamp(
                    (!old_updated.is_empty()).then_some(old_updated.as_str()),
                );
                tx.execute(
                    "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server_tag_link', ?1, ?2)
                     ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
                    rusqlite::params![tomb_id, deleted_at],
                )?;
            }
        }

        for tag_id in tag_ids {
            if !existing_map.contains_key(tag_id.as_str()) {
                Self::upsert_server_tag_link_tx(&tx, server_id, tag_id)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn batch_update_server_tags(
        &self,
        server_ids: &[String],
        add_tag_ids: &[String],
        remove_tag_ids: &[String],
    ) -> Result<usize> {
        let unique = |items: &[String]| -> Vec<String> {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for item in items {
                if seen.insert(item.as_str()) {
                    out.push(item.clone());
                }
            }
            out
        };
        let servers = unique(server_ids);
        let add_tags = unique(add_tag_ids);
        let remove_tags = unique(remove_tag_ids);
        if servers.is_empty() || (add_tags.is_empty() && remove_tags.is_empty()) {
            return Ok(0);
        }
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        for server_id in &servers {
            server_exists(&tx, server_id)?;
        }
        for tag_id in add_tags.iter().chain(remove_tags.iter()) {
            tag_by_id(&tx, tag_id)?;
        }
        for server_id in &servers {
            for tag_id in &remove_tags {
                let prev_updated: Option<String> = tx
                    .query_row(
                        "SELECT updated_at FROM server_tag_links WHERE server_id = ?1 AND tag_id = ?2",
                        rusqlite::params![server_id, tag_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                if tx.execute(
                    "DELETE FROM server_tag_links WHERE server_id = ?1 AND tag_id = ?2",
                    rusqlite::params![server_id, tag_id],
                )? > 0
                {
                    let tomb_id = format!("{server_id}:{tag_id}");
                    let deleted_at = crate::sync::merge::monotonic_timestamp(
                        prev_updated.as_deref().filter(|s| !s.is_empty()),
                    );
                    tx.execute(
                        "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('server_tag_link', ?1, ?2)
                         ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
                        rusqlite::params![tomb_id, deleted_at],
                    )?;
                }
            }
            for tag_id in &add_tags {
                Self::upsert_server_tag_link_tx(&tx, server_id, tag_id)?;
            }
        }
        tx.commit()?;
        Ok(servers.len())
    }

    pub fn server_tag_ids(&self, server_id: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT tag_id FROM server_tag_links WHERE server_id = ?1 ORDER BY tag_id")?;
        let rows = stmt.query_map([server_id], |row| row.get(0))?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    pub fn move_server(&self, server_id: &str, folder_id: Option<&str>) -> Result<()> {
        let now = chrono::Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        if let Some(folder_id) = folder_id {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM server_folders WHERE id = ?1",
                    [folder_id],
                    |row| row.get(0),
                )
                .optional()?;
            if exists.is_none() {
                bail!("文件夹不存在");
            }
        }
        if conn.execute(
            "UPDATE servers SET folder_id = ?1, updated_at = ?2 WHERE id = ?3",
            rusqlite::params![folder_id, now, server_id],
        )? == 0
        {
            bail!("服务器不存在");
        }
        Ok(())
    }

    pub fn set_server_pin(
        &self,
        server_id: &str,
        is_pinned: bool,
        pin_order: Option<i64>,
    ) -> Result<Server> {
        let now = chrono::Utc::now().to_rfc3339();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        server_exists(&tx, server_id)?;
        let pin_order = if is_pinned {
            match pin_order {
                Some(pin_order) => Some(pin_order),
                None => Some(tx.query_row(
                    "SELECT COALESCE(MAX(pin_order), 0) + 1 FROM servers WHERE is_pinned = 1",
                    [],
                    |row| row.get(0),
                )?),
            }
        } else {
            None
        };
        tx.execute(
            "UPDATE servers SET is_pinned = ?1, pin_order = ?2, updated_at = ?3 WHERE id = ?4",
            rusqlite::params![is_pinned, pin_order, now, server_id],
        )?;
        let server = tx.query_row(
            &format!("SELECT {} FROM servers WHERE id = ?1", Self::SERVER_COLUMNS),
            [server_id],
            |row| self.row_to_server(row),
        )?;
        tx.commit()?;
        Ok(server)
    }

    fn row_to_credential_group(&self, row: &rusqlite::Row) -> rusqlite::Result<CredentialGroup> {
        Ok(CredentialGroup {
            id: row.get(0)?,
            name: row.get(1)?,
            auth_type: row.get(2)?,
            username: row.get(3)?,
            password: self.cipher.decrypt(&row.get::<_, String>(4)?)?,
            private_key: self.cipher.decrypt(&row.get::<_, String>(5)?)?,
            key_source: row.get(6)?,
            key_file_path: row.get(7)?,
            key_passphrase: self.cipher.decrypt(&row.get::<_, String>(8)?)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
        })
    }

    const CG_COLUMNS: &'static str = "id, name, auth_type, username, password, private_key, key_source, key_file_path, key_passphrase, created_at, updated_at";

    pub fn list_credential_groups(&self) -> Result<Vec<CredentialGroup>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM credential_groups ORDER BY name",
            Self::CG_COLUMNS
        ))?;
        let groups = stmt
            .query_map([], |row| self.row_to_credential_group(row))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(groups)
    }

    pub fn get_credential_group(&self, id: &str) -> Result<CredentialGroup> {
        let conn = self.conn.lock().unwrap();
        let group = conn.query_row(
            &format!(
                "SELECT {} FROM credential_groups WHERE id = ?1",
                Self::CG_COLUMNS
            ),
            [id],
            |row| self.row_to_credential_group(row),
        )?;
        Ok(group)
    }

    pub fn add_credential_group(&self, input: &CredentialGroupInput) -> Result<CredentialGroup> {
        let id = uuid::Uuid::new_v4().to_string();
        let now = chrono::Utc::now().to_rfc3339();
        let enc_password = self.cipher.encrypt(&input.password.clone().unwrap_or_default())?;
        let enc_private_key = self.cipher.encrypt(&input.private_key.clone().unwrap_or_default())?;
        let enc_key_passphrase = self.cipher.encrypt(&input.key_passphrase.clone().unwrap_or_default())?;
        let group = CredentialGroup {
            id,
            name: input.name.clone(),
            auth_type: input.auth_type.clone().unwrap_or_else(|| "password".into()),
            username: input.username.clone(),
            password: input.password.clone().unwrap_or_default(),
            private_key: input.private_key.clone().unwrap_or_default(),
            key_source: input.key_source.clone().unwrap_or_else(|| "content".into()),
            key_file_path: input.key_file_path.clone().unwrap_or_default(),
            key_passphrase: input.key_passphrase.clone().unwrap_or_default(),
            created_at: now,
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let conn = self.conn.lock().unwrap();
        conn.execute(
            &format!(
                "INSERT INTO credential_groups ({}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                Self::CG_COLUMNS
            ),
            rusqlite::params![
                &group.id,
                &group.name,
                &group.auth_type,
                &group.username,
                enc_password,
                enc_private_key,
                &group.key_source,
                &group.key_file_path,
                enc_key_passphrase,
                &group.created_at,
                &group.updated_at,
            ],
        )?;
        Ok(group)
    }

    pub fn update_credential_group(
        &self,
        id: &str,
        input: &CredentialGroupInput,
    ) -> Result<CredentialGroup> {
        let now = chrono::Utc::now().to_rfc3339();
        let enc_password = self.cipher.encrypt(&input.password.as_deref().unwrap_or(""))?;
        let enc_private_key = self.cipher.encrypt(&input.private_key.as_deref().unwrap_or(""))?;
        let enc_key_passphrase = self.cipher.encrypt(&input.key_passphrase.as_deref().unwrap_or(""))?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE credential_groups SET name=?1,auth_type=?2,username=?3,password=?4,private_key=?5,key_source=?6,key_file_path=?7,key_passphrase=?8,updated_at=?9 WHERE id=?10",
            rusqlite::params![
                &input.name,
                input.auth_type.as_deref().unwrap_or("password"),
                &input.username,
                enc_password, enc_private_key,
                input.key_source.as_deref().unwrap_or("content"),
                input.key_file_path.as_deref().unwrap_or(""),
                enc_key_passphrase,
                &now, id,
            ],
        )?;
        drop(conn);
        self.get_credential_group(id)
    }

    pub fn delete_credential_group(&self, id: &str) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        if tx.execute("DELETE FROM credential_groups WHERE id = ?1", [id])? > 0 {
            let now = crate::sync::merge::monotonic_timestamp(None);
            tx.execute(
                "INSERT INTO sync_tombstones (entity_type, entity_id, deleted_at) VALUES ('credential_group', ?1, ?2)
                 ON CONFLICT(entity_type, entity_id) DO UPDATE SET deleted_at = excluded.deleted_at",
                rusqlite::params![id, now],
            )?;
        }
        tx.execute(
            "UPDATE servers SET credential_group_id = '' WHERE credential_group_id = ?1",
            [id],
        )?;
        tx.commit()?;
        Ok(())
    }
}

fn validate_temporary_references(
    conn: &Connection,
    input: &TemporaryConnectionInput,
) -> Result<()> {
    if let Some(credential_group_id) = input.credential_group_id() {
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM credential_groups WHERE id = ?1",
                [credential_group_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            bail!("凭据组不存在");
        }
    }
    if let Some(jump_server_id) = input.jump_server_id() {
        let exists: Option<String> = conn
            .query_row(
                "SELECT id FROM servers WHERE id = ?1",
                [jump_server_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            bail!("跳板机服务器不存在");
        }
    }
    Ok(())
}

pub(crate) fn sanitize_connection_error(error: &str) -> String {
    let normalized = error.to_ascii_lowercase();
    if normalized.contains("password")
        || normalized.contains("private key")
        || normalized.contains("privatekey")
        || normalized.contains("private_key")
        || normalized.contains("private-key")
        || normalized.contains("passphrase")
        || error.contains('{')
        || error.contains('}')
    {
        return "SSH 连接失败（敏感详情已隐藏）".into();
    }

    let mut summary = error.chars().take(512).collect::<String>();
    if summary.is_empty() {
        summary = "SSH 连接失败".into();
    }
    summary
}

fn folder_by_id(tx: &Transaction<'_>, id: &str) -> Result<ServerFolder> {
    tx.query_row(
        "SELECT id, name, normalized_name, parent_id, sort_order, created_at, updated_at
         FROM server_folders WHERE id = ?1",
        [id],
        |row| {
            Ok(ServerFolder {
                id: row.get(0)?,
                name: row.get(1)?,
                normalized_name: row.get(2)?,
                parent_id: row.get(3)?,
                sort_order: row.get(4)?,
                created_at: row.get(5)?,
                updated_at: row.get(6)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| anyhow!("文件夹不存在"))
}

fn tag_by_id(tx: &Transaction<'_>, id: &str) -> Result<ServerTag> {
    tx.query_row(
        "SELECT id, name, normalized_name, created_at, updated_at FROM server_tags WHERE id = ?1",
        [id],
        |row| {
            Ok(ServerTag {
                id: row.get(0)?,
                name: row.get(1)?,
                normalized_name: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| anyhow!("标签不存在"))
}

fn server_exists(tx: &Transaction<'_>, id: &str) -> Result<()> {
    let server_id: Option<String> = tx
        .query_row("SELECT id FROM servers WHERE id = ?1", [id], |row| {
            row.get(0)
        })
        .optional()?;
    if server_id.is_none() {
        bail!("服务器不存在");
    }
    Ok(())
}

fn folder_ancestors(tx: &Transaction<'_>, parent_id: Option<&str>) -> Result<Vec<ServerFolder>> {
    let mut ancestors = Vec::new();
    let mut seen = HashSet::new();
    let mut current_id = parent_id.map(str::to_owned);
    while let Some(id) = current_id {
        if !seen.insert(id.clone()) {
            bail!("文件夹层级存在循环");
        }
        let folder = folder_by_id(tx, &id)?;
        current_id = folder.parent_id.clone();
        ancestors.push(folder);
    }
    Ok(ancestors)
}

fn folder_subtree(tx: &Transaction<'_>, root_id: &str) -> Result<Vec<(String, usize)>> {
    let mut folders = Vec::new();
    let mut pending = vec![(root_id.to_owned(), 0)];
    let mut seen = HashSet::new();
    while let Some((folder_id, depth)) = pending.pop() {
        if !seen.insert(folder_id.clone()) {
            bail!("文件夹层级存在循环");
        }
        let children = {
            let mut stmt = tx.prepare("SELECT id FROM server_folders WHERE parent_id = ?1")?;
            let rows = stmt.query_map([&folder_id], |row| row.get::<_, String>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        folders.push((folder_id, depth));
        pending.extend(children.into_iter().map(|child_id| (child_id, depth + 1)));
    }
    Ok(folders)
}

fn ensure_folder_name_available(
    tx: &Transaction<'_>,
    parent_id: Option<&str>,
    normalized_name: &str,
    exclude_id: Option<&str>,
) -> Result<()> {
    let existing: Option<String> = tx
        .query_row(
            "SELECT id FROM server_folders
             WHERE COALESCE(parent_id, '') = COALESCE(?1, '') AND normalized_name = ?2",
            rusqlite::params![parent_id, normalized_name],
            |row| row.get(0),
        )
        .optional()?;
    if existing.as_deref().is_some_and(|id| Some(id) != exclude_id) {
        bail!("同级文件夹名称已存在");
    }
    Ok(())
}

fn placeholders(count: usize) -> String {
    std::iter::repeat("?")
        .take(count)
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Debug, Clone)]
pub struct PluginStateRecord {
    pub enabled: bool,
    pub pinned: bool,
    pub pin_order: i64,
    pub config: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAgentPolicyRow {
    pub plugin_id: String,
    pub target_id: String,
    pub enabled: bool,
    pub access_mode: String,
    pub allowed_scopes: Vec<String>,
    pub denied_scopes: Vec<String>,
    pub disabled_tools: Vec<String>,
    pub enabled_tools: Vec<String>,
    pub denied_read_resources: Vec<String>,
    pub denied_write_resources: Vec<String>,
    pub updated_at: String,
}

impl Database {
    pub fn get_plugin_state(&self, plugin_id: &str) -> Result<PluginStateRecord> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let row: Option<(i64, i64, i64, String)> = conn
            .query_row(
                "SELECT enabled, pinned, pin_order, config_json FROM plugin_states WHERE plugin_id = ?1",
                [plugin_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        if let Some((enabled, pinned, pin_order, config_json)) = row {
            let config = serde_json::from_str(&config_json).unwrap_or_else(|_| serde_json::json!({}));
            Ok(PluginStateRecord {
                enabled: enabled != 0,
                pinned: pinned != 0,
                pin_order,
                config,
            })
        } else {
            Ok(PluginStateRecord {
                enabled: true,
                pinned: false,
                pin_order: 0,
                config: serde_json::json!({}),
            })
        }
    }

    pub fn upsert_plugin_state(&self, plugin_id: &str, enabled: bool, pinned: bool) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO plugin_states (plugin_id, enabled, pinned, pin_order, config_json, storage_json, updated_at)
             VALUES (?1, ?2, ?3, 0, '{}', '{}', ?4)
             ON CONFLICT(plugin_id) DO UPDATE SET enabled = excluded.enabled, pinned = excluded.pinned, updated_at = excluded.updated_at",
            rusqlite::params![plugin_id, if enabled { 1 } else { 0 }, if pinned { 1 } else { 0 }, now],
        )?;
        Ok(())
    }

    pub fn set_plugin_config(&self, plugin_id: &str, config: &serde_json::Value) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let now = chrono::Utc::now().to_rfc3339();
        let config_json = serde_json::to_string(config)?;
        conn.execute(
            "INSERT INTO plugin_states (plugin_id, enabled, pinned, pin_order, config_json, storage_json, updated_at)
             VALUES (?1, 1, 0, 0, ?2, '{}', ?3)
             ON CONFLICT(plugin_id) DO UPDATE SET config_json = excluded.config_json, updated_at = excluded.updated_at",
            rusqlite::params![plugin_id, config_json, now],
        )?;
        Ok(())
    }

    pub fn get_plugin_storage(&self, plugin_id: &str) -> Result<serde_json::Value> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT storage_json FROM plugin_states WHERE plugin_id = ?1",
                [plugin_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(raw
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({})))
    }

    pub fn set_plugin_storage(&self, plugin_id: &str, storage: &serde_json::Value) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let now = chrono::Utc::now().to_rfc3339();
        let storage_json = serde_json::to_string(storage)?;
        conn.execute(
            "INSERT INTO plugin_states (plugin_id, enabled, pinned, pin_order, config_json, storage_json, updated_at)
             VALUES (?1, 1, 0, 0, '{}', ?2, ?3)
             ON CONFLICT(plugin_id) DO UPDATE SET storage_json = excluded.storage_json, updated_at = excluded.updated_at",
            rusqlite::params![plugin_id, storage_json, now],
        )?;
        Ok(())
    }

    pub fn set_plugin_secret(&self, plugin_id: &str, secret_key: &str, plaintext: &str) -> Result<()> {
        let encrypted = self.cipher.encrypt(plaintext)?;
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO plugin_secrets (plugin_id, secret_key, encrypted_value, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(plugin_id, secret_key) DO UPDATE SET encrypted_value = excluded.encrypted_value, updated_at = excluded.updated_at",
            rusqlite::params![plugin_id, secret_key, encrypted, now],
        )?;
        Ok(())
    }

    pub fn get_plugin_secret(&self, plugin_id: &str, secret_key: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let encrypted: Option<String> = conn
            .query_row(
                "SELECT encrypted_value FROM plugin_secrets WHERE plugin_id = ?1 AND secret_key = ?2",
                rusqlite::params![plugin_id, secret_key],
                |r| r.get(0),
            )
            .optional()?;
        match encrypted {
            Some(enc) => Ok(Some(self.cipher.decrypt(&enc)?)),
            None => Ok(None),
        }
    }

    pub fn list_plugin_secret_keys(&self, plugin_id: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let mut stmt = conn.prepare(
            "SELECT secret_key FROM plugin_secrets WHERE plugin_id = ?1 ORDER BY secret_key ASC",
        )?;
        let rows = stmt.query_map([plugin_id], |r| r.get::<_, String>(0))?;
        let mut keys = Vec::new();
        for row in rows {
            keys.push(row?);
        }
        Ok(keys)
    }

    pub fn delete_plugin_secret(&self, plugin_id: &str, secret_key: &str) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        conn.execute(
            "DELETE FROM plugin_secrets WHERE plugin_id = ?1 AND secret_key = ?2",
            rusqlite::params![plugin_id, secret_key],
        )?;
        Ok(())
    }

    pub fn list_plugin_agent_policies(&self, plugin_id: Option<&str>) -> Result<Vec<PluginAgentPolicyRow>> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let map_row = |r: &rusqlite::Row| -> rusqlite::Result<PluginAgentPolicyRow> {
            let parse_vec = |idx: usize| -> Vec<String> {
                r.get::<_, String>(idx)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
                    .unwrap_or_default()
            };
            Ok(PluginAgentPolicyRow {
                plugin_id: r.get(0)?,
                target_id: r.get(1)?,
                enabled: r.get::<_, i64>(2)? != 0,
                access_mode: r.get(3)?,
                allowed_scopes: parse_vec(4),
                denied_scopes: parse_vec(5),
                disabled_tools: parse_vec(6),
                enabled_tools: parse_vec(7),
                denied_read_resources: parse_vec(8),
                denied_write_resources: parse_vec(9),
                updated_at: r.get(10)?,
            })
        };
        let mut out = Vec::new();
        if let Some(pid) = plugin_id {
            let mut stmt = conn.prepare(
                "SELECT plugin_id, target_id, enabled, access_mode, allowed_scopes_json, denied_scopes_json, disabled_tools_json, enabled_tools_json, denied_read_resources_json, denied_write_resources_json, updated_at
                 FROM plugin_agent_policies WHERE plugin_id = ?1 ORDER BY target_id ASC",
            )?;
            let rows = stmt.query_map([pid], map_row)?;
            for row in rows {
                out.push(row?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT plugin_id, target_id, enabled, access_mode, allowed_scopes_json, denied_scopes_json, disabled_tools_json, enabled_tools_json, denied_read_resources_json, denied_write_resources_json, updated_at
                 FROM plugin_agent_policies ORDER BY plugin_id ASC, target_id ASC",
            )?;
            let rows = stmt.query_map([], map_row)?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }

    pub fn get_plugin_agent_policy(&self, plugin_id: &str, target_id: &str) -> Result<Option<PluginAgentPolicyRow>> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        conn.query_row(
            "SELECT plugin_id, target_id, enabled, access_mode, allowed_scopes_json, denied_scopes_json, disabled_tools_json, enabled_tools_json, denied_read_resources_json, denied_write_resources_json, updated_at
             FROM plugin_agent_policies WHERE plugin_id = ?1 AND target_id = ?2",
            rusqlite::params![plugin_id, target_id],
            |r| {
                let parse_vec = |idx: usize| -> Vec<String> {
                    r.get::<_, String>(idx)
                        .ok()
                        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
                        .unwrap_or_default()
                };
                Ok(PluginAgentPolicyRow {
                    plugin_id: r.get(0)?,
                    target_id: r.get(1)?,
                    enabled: r.get::<_, i64>(2)? != 0,
                    access_mode: r.get(3)?,
                    allowed_scopes: parse_vec(4),
                    denied_scopes: parse_vec(5),
                    disabled_tools: parse_vec(6),
                    enabled_tools: parse_vec(7),
                    denied_read_resources: parse_vec(8),
                    denied_write_resources: parse_vec(9),
                    updated_at: r.get(10)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    }

    pub fn upsert_plugin_agent_policy(&self, row: &PluginAgentPolicyRow) -> Result<PluginAgentPolicyRow> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let now = chrono::Utc::now().to_rfc3339();
        let allowed = serde_json::to_string(&row.allowed_scopes)?;
        let denied = serde_json::to_string(&row.denied_scopes)?;
        let disabled_tools = serde_json::to_string(&row.disabled_tools)?;
        let enabled_tools = serde_json::to_string(&row.enabled_tools)?;
        let denied_read = serde_json::to_string(&row.denied_read_resources)?;
        let denied_write = serde_json::to_string(&row.denied_write_resources)?;
        conn.execute(
            "INSERT INTO plugin_agent_policies (plugin_id, target_id, enabled, access_mode, allowed_scopes_json, denied_scopes_json, disabled_tools_json, enabled_tools_json, denied_read_resources_json, denied_write_resources_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(plugin_id, target_id) DO UPDATE SET
               enabled = excluded.enabled,
               access_mode = excluded.access_mode,
               allowed_scopes_json = excluded.allowed_scopes_json,
               denied_scopes_json = excluded.denied_scopes_json,
               disabled_tools_json = excluded.disabled_tools_json,
               enabled_tools_json = excluded.enabled_tools_json,
               denied_read_resources_json = excluded.denied_read_resources_json,
               denied_write_resources_json = excluded.denied_write_resources_json,
               updated_at = excluded.updated_at",
            rusqlite::params![
                row.plugin_id,
                row.target_id,
                if row.enabled { 1 } else { 0 },
                row.access_mode,
                allowed,
                denied,
                disabled_tools,
                enabled_tools,
                denied_read,
                denied_write,
                now
            ],
        )?;
        let mut saved = row.clone();
        saved.updated_at = now;
        Ok(saved)
    }

    pub fn delete_plugin_agent_policy(&self, plugin_id: &str, target_id: &str) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        conn.execute(
            "DELETE FROM plugin_agent_policies WHERE plugin_id = ?1 AND target_id = ?2",
            rusqlite::params![plugin_id, target_id],
        )?;
        Ok(())
    }

    pub fn delete_plugin_data(&self, plugin_id: &str) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        conn.execute("DELETE FROM plugin_secrets WHERE plugin_id = ?1", [plugin_id])?;
        conn.execute("DELETE FROM plugin_states WHERE plugin_id = ?1", [plugin_id])?;
        conn.execute("DELETE FROM plugin_external_assets WHERE provider_id = ?1", [plugin_id])?;
        conn.execute("DELETE FROM plugin_agent_policies WHERE plugin_id = ?1", [plugin_id])?;
        Ok(())
    }

    pub fn find_plugin_external_server(&self, provider_id: &str, external_id: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let server_id: Option<String> = conn
            .query_row(
                "SELECT server_id FROM plugin_external_assets WHERE provider_id = ?1 AND external_id = ?2",
                rusqlite::params![provider_id, external_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(server_id)
    }

    pub fn upsert_plugin_external_asset(
        &self,
        provider_id: &str,
        external_id: &str,
        server_id: &str,
        metadata: &serde_json::Value,
    ) -> Result<()> {
        let conn = self.conn.lock().map_err(|_| anyhow!("DB lock poisoned"))?;
        let now = chrono::Utc::now().to_rfc3339();
        let meta_json = serde_json::to_string(metadata)?;
        conn.execute(
            "INSERT INTO plugin_external_assets (provider_id, external_id, server_id, metadata_json, last_synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(provider_id, external_id) DO UPDATE SET server_id = excluded.server_id, metadata_json = excluded.metadata_json, last_synced_at = excluded.last_synced_at",
            rusqlite::params![provider_id, external_id, server_id, meta_json, now],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod server_organization_tests {
    use super::Database;
    use crate::models::ServerInput;
    use rusqlite::{params, Connection};
    use std::panic::{catch_unwind, AssertUnwindSafe};

    fn seeded_server_db() -> (Database, String) {
        let db = Database::new(":memory:").unwrap();
        let server = db
            .add_server(&ServerInput {
                name: "server".into(),
                host: "127.0.0.1".into(),
                port: Some(22),
                group_name: None,
                auth_type: Some("password".into()),
                username: "root".into(),
                password: Some("hunter2".into()),
                private_key: Some("PRIVATE_KEY_SECRET".into()),
                key_source: Some("content".into()),
                key_file_path: None,
                key_passphrase: Some("PASSPHRASE_SECRET".into()),
                credential_group_id: None,
                jump_server_id: None,
                folder_id: None,
                ..Default::default()
            })
            .unwrap();
        (db, server.id)
    }

    #[test]
    fn partial_update_preserves_omitted_credentials() {
        let (db, server_id) = seeded_server_db();
        let current = db.get_server(&server_id).unwrap();

        db.update_server(
            &server_id,
            &ServerInput {
                name: "renamed".into(),
                host: current.host.clone(),
                port: Some(current.port),
                group_name: None,
                auth_type: Some(current.auth_type.clone()),
                username: current.username.clone(),
                password: None,
                private_key: None,
                key_source: Some(current.key_source.clone()),
                key_file_path: None,
                key_passphrase: None,
                credential_group_id: None,
                jump_server_id: None,
                folder_id: None,
                ..Default::default()
            },
        )
        .unwrap();

        let updated = db.get_server(&server_id).unwrap();
        assert_eq!(updated.name, "renamed");
        assert_eq!(updated.password, "hunter2");
        assert_eq!(updated.private_key, "PRIVATE_KEY_SECRET");
        assert_eq!(updated.key_passphrase, "PASSPHRASE_SECRET");
    }

    #[test]
    fn connection_failure_is_sanitized_and_success_clears_it() {
        let (db, server_id) = seeded_server_db();

        db.mark_connection_attempt(&server_id).unwrap();
        db.mark_connection_failure(
            &server_id,
            "password=hunter2 private_key=PRIVATE_KEY_SECRET passphrase=PASSPHRASE_SECRET {\"password\":\"hunter2\"}",
        )
        .unwrap();

        let failed = db.get_server(&server_id).unwrap();
        assert!(failed.last_attempted_at.is_some());
        assert_eq!(failed.last_connection_result.as_deref(), Some("failed"));
        let failure = failed.last_connection_error.unwrap();
        let normalized_failure = failure.to_ascii_lowercase();
        assert!(!failure.contains("hunter2"));
        assert!(!failure.contains("PRIVATE_KEY_SECRET"));
        assert!(!failure.contains("PASSPHRASE_SECRET"));
        assert!(!failure.contains("{\"password\""));
        assert!(!normalized_failure.contains("password"));
        assert!(!normalized_failure.contains("private key"));
        assert!(!normalized_failure.contains("passphrase"));

        db.mark_connection_success(&server_id).unwrap();

        let success = db.get_server(&server_id).unwrap();
        assert_eq!(success.last_connection_result.as_deref(), Some("success"));
        assert!(success.last_connected_at.is_some());
        assert_eq!(success.last_connection_error, None);
    }

    fn poison_connection_lock(db: &Database) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = db.conn.lock().unwrap();
            panic!("poison database connection lock");
        }));
    }

    #[test]
    fn connection_metadata_writes_return_errors_for_poisoned_locks() {
        let (db, server_id) = seeded_server_db();
        poison_connection_lock(&db);
        let attempt = catch_unwind(AssertUnwindSafe(|| db.mark_connection_attempt(&server_id)));
        assert!(attempt.is_ok());
        assert!(attempt.unwrap().is_err());

        let (db, server_id) = seeded_server_db();
        poison_connection_lock(&db);
        let success = catch_unwind(AssertUnwindSafe(|| db.mark_connection_success(&server_id)));
        assert!(success.is_ok());
        assert!(success.unwrap().is_err());

        let (db, server_id) = seeded_server_db();
        poison_connection_lock(&db);
        let failure = catch_unwind(AssertUnwindSafe(|| {
            db.mark_connection_failure(&server_id, "failed")
        }));
        assert!(failure.is_ok());
        assert!(failure.unwrap().is_err());
    }

    fn create_legacy_database(
        path: &std::path::Path,
        id: &str,
        group_name: &str,
        host: &str,
        jump_server_id: &str,
    ) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                host TEXT NOT NULL,
                port INTEGER NOT NULL DEFAULT 22,
                group_name TEXT NOT NULL DEFAULT '',
                auth_type TEXT NOT NULL DEFAULT 'password',
                username TEXT NOT NULL,
                password TEXT NOT NULL DEFAULT '',
                private_key TEXT NOT NULL DEFAULT '',
                key_source TEXT NOT NULL DEFAULT 'content',
                key_file_path TEXT NOT NULL DEFAULT '',
                key_passphrase TEXT NOT NULL DEFAULT '',
                credential_group_id TEXT NOT NULL DEFAULT '',
                jump_server_id TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO servers (id, name, host, port, group_name, auth_type, username, password, private_key, key_source, key_file_path, key_passphrase, credential_group_id, jump_server_id, created_at, updated_at)
             VALUES (?1, 'legacy', ?2, 22, ?3, 'password', 'root', ?4, ?5, 'content', '', ?6, '', ?7, '2026-08-07T00:00:00Z', '2026-08-07T00:00:00Z')",
            params![
                id,
                host,
                group_name,
                String::new(),
                String::new(),
                String::new(),
                jump_server_id,
            ],
        )
        .unwrap();
    }

    #[test]
    fn legacy_groups_migrate_once_without_touching_connection_fields() {
        let path =
            std::env::temp_dir().join(format!("orbit-migration-{}.db", uuid::Uuid::new_v4()));
        create_legacy_database(&path, "s1", "Prod", "10.0.0.1", "jump-1");
        let db = Database::new(path.to_str().unwrap()).unwrap();
        let snapshot = db.server_organization().unwrap();
        let server = db.get_server("s1").unwrap();
        assert_eq!(snapshot.folders.len(), 1);
        assert_eq!(server.host, "10.0.0.1");
        assert_eq!(server.jump_server_id, "jump-1");
        assert_eq!(
            server.folder_id.as_deref(),
            Some(snapshot.folders[0].id.as_str())
        );
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "DELETE FROM server_folders WHERE id = ?1",
                [&snapshot.folders[0].id],
            )
            .unwrap();
        }
        assert_eq!(db.get_server("s1").unwrap().folder_id, None);
        drop(db);
        let reopened = Database::new(path.to_str().unwrap()).unwrap();
        assert!(reopened.server_organization().unwrap().folders.is_empty());
        assert_eq!(reopened.get_server("s1").unwrap().folder_id, None);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn server_organization_update_preserves_folder_when_input_omits_it() {
        let path = std::env::temp_dir().join(format!(
            "orbit-migration-update-{}.db",
            uuid::Uuid::new_v4()
        ));
        create_legacy_database(&path, "s1", "Prod", "10.0.0.1", "jump-1");
        let db = Database::new(path.to_str().unwrap()).unwrap();
        let folder_id = db.get_server("s1").unwrap().folder_id;

        db.update_server(
            "s1",
            &ServerInput {
                name: "renamed".into(),
                host: "10.0.0.2".into(),
                port: Some(2222),
                group_name: Some("Prod".into()),
                auth_type: Some("password".into()),
                username: "root".into(),
                password: Some("".into()),
                private_key: Some("".into()),
                key_source: Some("content".into()),
                key_file_path: Some("".into()),
                key_passphrase: Some("".into()),
                credential_group_id: Some("".into()),
                jump_server_id: Some("jump-1".into()),
                folder_id: None,
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(db.get_server("s1").unwrap().folder_id, folder_id);
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn server_update_preserves_legacy_group_when_input_omits_it() {
        let path = std::env::temp_dir().join(format!(
            "orbit-migration-group-update-{}.db",
            uuid::Uuid::new_v4()
        ));
        create_legacy_database(&path, "s1", "Prod", "10.0.0.1", "jump-1");
        let db = Database::new(path.to_str().unwrap()).unwrap();

        db.update_server(
            "s1",
            &ServerInput {
                name: "renamed".into(),
                host: "10.0.0.2".into(),
                port: Some(2222),
                group_name: None,
                auth_type: Some("password".into()),
                username: "root".into(),
                password: Some("".into()),
                private_key: Some("".into()),
                key_source: Some("content".into()),
                key_file_path: Some("".into()),
                key_passphrase: Some("".into()),
                credential_group_id: Some("".into()),
                jump_server_id: Some("jump-1".into()),
                folder_id: None,
                ..Default::default()
            },
        )
        .unwrap();

        assert_eq!(db.get_server("s1").unwrap().group_name, "Prod");
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn server_organization_migration_rolls_back_when_schema_creation_fails() {
        let path = std::env::temp_dir().join(format!(
            "orbit-migration-rollback-{}.db",
            uuid::Uuid::new_v4()
        ));
        create_legacy_database(&path, "s1", "Prod", "10.0.0.1", "jump-1");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TABLE server_folders (id TEXT PRIMARY KEY);")
            .unwrap();
        drop(conn);

        assert!(Database::new(path.to_str().unwrap()).is_err());

        let conn = Connection::open(&path).unwrap();
        let columns = {
            let mut stmt = conn.prepare("PRAGMA table_info(servers)").unwrap();
            let rows = stmt.query_map([], |row| row.get::<_, String>(1)).unwrap();
            rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
        };
        assert!(!columns.iter().any(|column| column == "folder_id"));
        let tables = {
            let mut stmt = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
                .unwrap();
            let rows = stmt.query_map([], |row| row.get::<_, String>(0)).unwrap();
            rows.collect::<std::result::Result<Vec<_>, _>>().unwrap()
        };
        assert!(!tables.iter().any(|table| table == "server_tags"));
        assert!(!tables.iter().any(|table| table == "server_tag_links"));
        drop(conn);
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod temporary_connection_tests {
    use super::Database;
    use crate::models::{
        CredentialGroupInput, PromoteTemporaryServerInput, ServerInput, TemporaryConnectionInput,
    };
    use crate::server_organization::FolderInput;
    use crate::ssh::TemporarySessionDescriptor;

    fn direct_connection(host: &str) -> TemporaryConnectionInput {
        TemporaryConnectionInput {
            host: host.into(),
            port: 22,
            username: "alice".into(),
            auth_type: "password".into(),
            password: Some("PROMOTION_SECRET".into()),
            private_key: None,
            key_source: None,
            key_file_path: None,
            key_passphrase: None,
            credential_group_id: None,
            jump_server_id: None,
        }
    }

    fn promotion(host: &str) -> PromoteTemporaryServerInput {
        PromoteTemporaryServerInput {
            connection: direct_connection(host),
            name: "Promoted".into(),
            folder_id: None,
            tag_ids: Vec::new(),
        }
    }

    fn descriptor(host: &str) -> TemporarySessionDescriptor {
        TemporarySessionDescriptor::new(host, 22, "alice", "password", None, None)
    }

    #[test]
    fn temporary_references_must_exist() {
        let db = Database::new(":memory:").unwrap();
        let mut input = direct_connection("host");
        input.password = None;
        input.credential_group_id = Some("missing-group".into());
        assert!(db.validate_temporary_connection(&input).is_err());

        let group = db
            .add_credential_group(&CredentialGroupInput {
                name: "credential".into(),
                auth_type: Some("password".into()),
                username: "alice".into(),
                password: Some("secret".into()),
                private_key: None,
                key_source: None,
                key_file_path: None,
                key_passphrase: None,
            })
            .unwrap();
        input.credential_group_id = Some(group.id);
        input.jump_server_id = Some("missing-jump".into());
        assert!(db.validate_temporary_connection(&input).is_err());

        let jump = db
            .add_server(&ServerInput {
                name: "jump".into(),
                host: "jump.example".into(),
                port: Some(22),
                group_name: None,
                auth_type: Some("password".into()),
                username: "jump".into(),
                password: Some("secret".into()),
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
        input.jump_server_id = Some(jump.id);
        assert!(db.validate_temporary_connection(&input).is_ok());
    }

    #[test]
    fn temporary_promotion_requires_matching_descriptor_without_leaking_secrets() {
        let db = Database::new(":memory:").unwrap();
        let error = db
            .promote_temporary_server(&descriptor("host"), &promotion("other-host"))
            .expect_err("mismatched descriptor");

        assert_eq!(db.list_servers().unwrap().len(), 0);
        assert!(!error.to_string().contains("PROMOTION_SECRET"));
    }

    #[test]
    fn temporary_promotion_atomically_saves_encrypted_server_links_and_success_metadata() {
        let db = Database::new(":memory:").unwrap();
        let folder = db
            .create_server_folder(&FolderInput {
                name: "Production".into(),
                parent_id: None,
                sort_order: None,
            })
            .unwrap();
        let tag = db.create_server_tag("Linux").unwrap();
        let mut input = promotion("host");
        input.folder_id = Some(folder.id.clone());
        input.tag_ids = vec![tag.id.clone()];

        let server = db
            .promote_temporary_server(&descriptor("host"), &input)
            .unwrap();

        assert_eq!(server.folder_id.as_deref(), Some(folder.id.as_str()));
        assert_eq!(db.server_tag_ids(&server.id).unwrap(), vec![tag.id]);
        assert_eq!(server.last_connection_result.as_deref(), Some("success"));
        assert!(server.last_attempted_at.is_some());
        assert!(server.last_connected_at.is_some());
        let stored_password: String = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT password FROM servers WHERE id = ?1",
                [&server.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(stored_password, "PROMOTION_SECRET");
        assert!(!stored_password.contains("PROMOTION_SECRET"));
    }

    #[test]
    fn temporary_promotion_rolls_back_when_a_link_write_fails() {
        let db = Database::new(":memory:").unwrap();
        let tag = db.create_server_tag("Linux").unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER fail_temporary_tag_link
                 BEFORE INSERT ON server_tag_links
                 BEGIN SELECT RAISE(ABORT, 'forced link failure'); END;",
            )
            .unwrap();
        let mut input = promotion("host");
        input.tag_ids = vec![tag.id];

        assert!(db
            .promote_temporary_server(&descriptor("host"), &input)
            .is_err());

        assert_eq!(db.list_servers().unwrap().len(), 0);
        assert!(db.server_organization().unwrap().tag_links.is_empty());
    }

    #[test]
    fn has_encrypted_vault_data_detects_proxy_password_and_plugin_secrets() {
        let db = Database::new(":memory:").unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute("DELETE FROM credential_vault", []).unwrap();
        assert!(!Database::has_encrypted_vault_data(&conn).unwrap());

        conn.execute(
            "INSERT INTO servers (id, name, host, port, username, proxy_password, created_at, updated_at)
             VALUES ('s-proxy', 'proxy', '192.0.2.10', 22, 'ops', 'ORB2:deadbeef', '', '')",
            [],
        )
        .unwrap();
        assert!(Database::has_encrypted_vault_data(&conn).unwrap());

        conn.execute("DELETE FROM servers WHERE id = 's-proxy'", [])
            .unwrap();
        assert!(!Database::has_encrypted_vault_data(&conn).unwrap());

        conn.execute(
            "INSERT INTO plugin_secrets (plugin_id, secret_key, encrypted_value, updated_at)
             VALUES ('com.orbit.k8s', 'token', 'ORB2:deadbeef', '')",
            [],
        )
        .unwrap();
        assert!(Database::has_encrypted_vault_data(&conn).unwrap());
    }

    #[test]
    fn alter_migrations_ignore_duplicate_column_but_fail_closed_on_other_errors() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE sample (id TEXT PRIMARY KEY, name TEXT NOT NULL);")
            .unwrap();
        Database::run_idempotent_alter_migrations(
            &conn,
            &["ALTER TABLE sample ADD COLUMN extra TEXT NOT NULL DEFAULT ''"],
        )
        .unwrap();
        // Idempotent re-run ignores duplicate column
        Database::run_idempotent_alter_migrations(
            &conn,
            &["ALTER TABLE sample ADD COLUMN extra TEXT NOT NULL DEFAULT ''"],
        )
        .unwrap();
        // Non-duplicate error (missing table / bad syntax) must fail closed
        assert!(Database::run_idempotent_alter_migrations(
            &conn,
            &["ALTER TABLE missing_table ADD COLUMN extra TEXT"],
        )
        .is_err());
        assert!(Database::run_idempotent_alter_migrations(
            &conn,
            &["ALTER TABLE sample ADD COLUMN ???"],
        )
        .is_err());
    }

    #[test]
    fn legacy_minimal_servers_schema_upgrades_reentrantly_preserving_data() {
        let path = std::env::temp_dir().join(format!(
            "orbit-legacy-upgrade-{}.db",
            uuid::Uuid::new_v4()
        ));
        {
            let conn = rusqlite::Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE servers (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    host TEXT NOT NULL,
                    port INTEGER NOT NULL DEFAULT 22,
                    group_name TEXT NOT NULL DEFAULT '',
                    auth_type TEXT NOT NULL DEFAULT 'password',
                    username TEXT NOT NULL,
                    password TEXT NOT NULL DEFAULT '',
                    private_key TEXT NOT NULL DEFAULT '',
                    key_passphrase TEXT NOT NULL DEFAULT '',
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                INSERT INTO servers (id, name, host, port, group_name, auth_type, username, password, created_at, updated_at)
                VALUES ('legacy-1', 'OldProd', '192.0.2.50', 22, 'Prod', 'password', 'ops', 'legacy-plain-pw', '2025-01-01T00:00:00Z', '2025-01-01T00:00:00Z');",
            )
            .unwrap();
        }
        {
            let db = Database::new(path.to_str().unwrap()).unwrap();
            let servers = db.list_servers().unwrap();
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].id, "legacy-1");
            assert_eq!(servers[0].password, "legacy-plain-pw");
            assert!(servers[0].folder_id.is_some());
        }
        {
            // Re-open to verify full reentrancy
            let db = Database::new(path.to_str().unwrap()).unwrap();
            let servers = db.list_servers().unwrap();
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[0].password, "legacy-plain-pw");
        }
        let _ = std::fs::remove_file(&path);
    }
}
