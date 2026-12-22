pub mod backup;
pub mod import_mysql;
pub mod models;
pub mod mysql;
pub mod postgres;
pub mod sql;
pub mod sqlite_remote;
pub mod store;
mod table_export;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Result};

use crate::database::backup::{
    artifact_from_tables, backup_path_for, create_backup_record, insert_rows_sql, quote_ident,
    read_artifact, sqlite_rows_to_backup_table, write_artifact,
};
use crate::database::import_mysql::{
    prepare_existing_table_import_plan, prepare_new_table_import_plan, validate_mysql_import_plan,
    validate_mysql_import_sources,
};
use crate::database::models::{
    DatabaseBackupTable as BackupTable, DatabaseImportPlan as ImportPlan,
    DatabaseOperationResult as OpResult, DatabaseQueryRequest as QueryRequest,
    DatabaseQueryResult as QueryResult, DatabaseRestoreRequest as RestoreRequest,
    DatabaseSchema as Schema,
};
use crate::database::mysql::MysqlEngine;
use crate::database::postgres::PostgresEngine;
use crate::database::sqlite_remote::{parse_sqlite_output, SqliteRemote};
use crate::db::Database;
use crate::transport;

pub use models::*;
pub use store::DatabaseStore;

const AGENT_MAX_ROWS: usize = 200;

pub struct DatabaseManager;

impl DatabaseManager {
    pub fn request(db: &Database, pool: &transport::SessionPool, action: &str, args: &serde_json::Value) -> Result<serde_json::Value> {
        let text = |key: &str| args[key].as_str().ok_or_else(|| anyhow!("missing {}", key));
        let database_name = args["database_name"].as_str();
        Ok(match action {
            "database.agent_list" => serde_json::to_value(DatabaseStore::agent_connections(db)?)?,
            "database.catalogs" => {
                let connection = DatabaseStore::get_connection(db, text("id")?)?;
                let names = if connection.engine == "mysql" && connection.database_name.is_empty() {
                    with_driver_connection(db, &connection, MysqlEngine::list_databases)?
                } else { vec![connection.database_name] };
                serde_json::to_value(names)?
            }
            "database.schema" | "database.agent_schema" => serde_json::to_value(Self::schema(db, pool, text("id")?, database_name, action == "database.agent_schema")?)?,
            "database.agent_query" => {
                let connection = scoped_connection(DatabaseStore::get_connection(db, text("id")?)?, database_name)?;
                let sql = text("sql")?;
                if !sql::allows_agent_query(sql, &connection.engine) {
                    return Err(anyhow!("Expected one read-only SELECT or WITH query"));
                }
                let result = match connection.engine.as_str() {
                    "mysql" => with_driver_connection(db, &connection, |c| MysqlEngine::execute(c, sql, true, 15_000, false, Some((AGENT_MAX_ROWS + 1) as i32)))?,
                    "postgres" => with_driver_connection(db, &connection, |c| PostgresEngine::execute(c, sql, true, 15_000, false, Some((AGENT_MAX_ROWS + 1) as i32)))?,
                    "remote_sqlite" => {
                        let server = db.get_server(&connection.ssh_server_id)?;
                        SqliteRemote::agent_query(pool, &server, db, &connection.sqlite_path, sql)?
                    }
                    _ => return Err(anyhow!("Unsupported database engine")),
                };
                let redact_secrets = args["redact_secrets"].as_bool().unwrap_or(true);
                agent_query_result(result, redact_secrets)?
            }
            "database.query" => serde_json::to_value(Self::execute_in_database(db, pool, text("id")?, &serde_json::from_value(args["input"].clone())?, database_name)?)?,
            "database.test_input" => {
                let input: DatabaseConnectionInput = serde_json::from_value(args["input"].clone())?;
                let connection = DatabaseStore::transient_connection(db, args["id"].as_str(), &input)?;
                let install_sqlite = args["install_sqlite"].as_bool().unwrap_or(false);
                serde_json::to_value(Self::test_connection_instance(db, pool, &connection, install_sqlite)?)?
            }
            "database.export_table" => {
                let c = scoped_connection(DatabaseStore::get_connection(db, text("id")?)?, database_name)?;
                table_export::export(db, &c, text("namespace")?, text("table")?,
                    args["data"].as_bool().ok_or_else(|| anyhow!("missing data"))?, std::path::Path::new(text("path")?))?;
                serde_json::Value::Bool(true)
            }
            "database.backup" => serde_json::to_value(Self::backup_in_database(db, pool, text("id")?, database_name)?)?,
            "database.restore" => serde_json::to_value(Self::restore_in_database(db, pool, &serde_json::from_value(args["input"].clone())?, database_name)?)?,
            "database.prepare_import" => serde_json::to_value(Self::prepare_import_in_database(db, text("backup_path")?, text("id")?, text("mode")?, database_name)?)?,
            "database.import" => serde_json::to_value(Self::run_import_in_database(db, &serde_json::from_value(args["input"].clone())?, database_name)?)?,
            _ => return Err(anyhow!("unsupported database action: {}", action)),
        })
    }

    pub fn test_connection(
        db: &Database,
        pool: &transport::SessionPool,
        connection_id: &str,
        install_sqlite: bool,
    ) -> Result<DatabaseOperationResult> {
        let connection = DatabaseStore::get_connection(db, connection_id)?;
        Self::test_connection_instance(db, pool, &connection, install_sqlite)
    }

    pub fn test_connection_instance(
        db: &Database,
        pool: &transport::SessionPool,
        connection: &DatabaseConnection,
        install_sqlite: bool,
    ) -> Result<DatabaseOperationResult> {
        match connection.engine.as_str() {
            "remote_sqlite" => {
                let server = db.get_server(&connection.ssh_server_id)?;
                SqliteRemote::test_connection(pool, &server, db, install_sqlite)
            }
            "mysql" => with_driver_connection(db, &connection, MysqlEngine::test_connection),
            "postgres" => with_driver_connection(db, &connection, PostgresEngine::test_connection),
            engine => Err(anyhow!("unsupported database engine: {}", engine)),
        }
    }

    pub fn list_schema(db: &Database, pool: &transport::SessionPool, connection_id: &str) -> Result<Schema> {
        Self::list_schema_in_database(db, pool, connection_id, None)
    }

    pub fn list_schema_in_database(db: &Database, pool: &transport::SessionPool, connection_id: &str, database_name: Option<&str>) -> Result<Schema> {
        Self::schema(db, pool, connection_id, database_name, false)
    }

    fn schema(db: &Database, pool: &transport::SessionPool, connection_id: &str, database_name: Option<&str>, agent: bool) -> Result<Schema> {
        let connection = scoped_connection(DatabaseStore::get_connection(db, connection_id)?, database_name)?;
        let tables = match connection.engine.as_str() {
            "remote_sqlite" => {
                let server = db.get_server(&connection.ssh_server_id)?;
                SqliteRemote::list_schema(pool, &server, db, &connection.sqlite_path, agent)?
            }
            "mysql" => with_driver_connection(db, &connection, MysqlEngine::list_schema)?,
            "postgres" => with_driver_connection(db, &connection, PostgresEngine::list_schema)?,
            engine => return Err(anyhow!("unsupported database engine: {}", engine)),
        };

        Ok(Schema {
            connection_id: connection.id,
            engine: connection.engine,
            tables,
        })
    }

    pub fn execute(db: &Database, pool: &transport::SessionPool, connection_id: &str, request: &QueryRequest) -> Result<QueryResult> {
        Self::execute_in_database(db, pool, connection_id, request, None)
    }

    pub fn execute_in_database(db: &Database, pool: &transport::SessionPool, connection_id: &str, request: &QueryRequest, database_name: Option<&str>) -> Result<QueryResult> {
        let connection = scoped_connection(DatabaseStore::get_connection(db, connection_id)?, database_name)?;
        if request.read_only && !sql::allows_read_query(&request.sql, &connection.engine) {
            return Err(anyhow!("SQL 查询仅支持单条只读查询"));
        }
        if request.single_row_write && (request.read_only || !crate::database::sql::is_write_statement(&request.sql)) {
            return Err(anyhow!("expected a writable record operation"));
        }
        match connection.engine.as_str() {
            "remote_sqlite" => {
                let server = db.get_server(&connection.ssh_server_id)?;
                SqliteRemote::execute(
                    pool,
                    &server,
                    db,
                    &connection.sqlite_path,
                    &request.sql,
                    request.timeout_ms,
                    request.single_row_write,
                )
            }
            "mysql" => with_driver_connection(db, &connection, |connection| {
                MysqlEngine::execute(
                    connection,
                    &request.sql,
                    request.read_only,
                    request.timeout_ms,
                    request.single_row_write,
                    None,
                )
            }),
            "postgres" => with_driver_connection(db, &connection, |connection| {
                PostgresEngine::execute(
                    connection,
                    &request.sql,
                    request.read_only,
                    request.timeout_ms,
                    request.single_row_write,
                    None,
                )
            }),
            engine => Err(anyhow!("unsupported database engine: {}", engine)),
        }
    }

    pub fn backup(db: &Database, pool: &transport::SessionPool, connection_id: &str) -> Result<OpResult> {
        Self::backup_in_database(db, pool, connection_id, None)
    }

    pub fn backup_in_database(db: &Database, pool: &transport::SessionPool, connection_id: &str, database_name: Option<&str>) -> Result<OpResult> {
        let connection = scoped_connection(DatabaseStore::get_connection(db, connection_id)?, database_name)?;
        let tables = match connection.engine.as_str() {
            "remote_sqlite" => {
                let server = db.get_server(&connection.ssh_server_id)?;
                let schema = SqliteRemote::list_schema(pool, &server, db, &connection.sqlite_path, false)?;
                let mut tables = Vec::new();
                for table in schema {
                    let sql = format!(
                        "SELECT {} FROM {}",
                        table
                            .columns
                            .iter()
                            .map(|column| sqlite_ident(&column.name))
                            .collect::<Vec<_>>()
                            .join(", "),
                        sqlite_ident(&table.name)
                    );
                    let output = SqliteRemote::execute_raw(
                        pool,
                        &server,
                        db,
                        &connection.sqlite_path,
                        &sql,
                        30_000,
                    )?;
                    let rows = parse_sqlite_output(
                        &format!("backup SQLite table {}", table.name),
                        &output,
                    )?
                    .row_maps();
                    tables.push(sqlite_rows_to_backup_table(&table, rows));
                }
                tables
            }
            "mysql" => with_driver_connection(db, &connection, MysqlEngine::backup_tables)?,
            "postgres" => with_driver_connection(db, &connection, PostgresEngine::backup_tables)?,
            engine => return Err(anyhow!("unsupported database engine: {}", engine)),
        };

        let artifact = artifact_from_tables(&connection, tables);
        let path = backup_path_for(&connection)?;
        write_artifact(&path, &artifact)?;
        create_backup_record(
            db,
            &connection,
            "backup",
            &path.to_string_lossy(),
            &artifact,
        )
    }

    pub fn restore(db: &Database, pool: &transport::SessionPool, request: &RestoreRequest) -> Result<OpResult> {
        Self::restore_in_database(db, pool, request, None)
    }

    pub fn restore_in_database(db: &Database, pool: &transport::SessionPool, request: &RestoreRequest, database_name: Option<&str>) -> Result<OpResult> {
        validate_restore_mode(&request.mode)?;
        let connection = scoped_connection(DatabaseStore::get_connection(db, &request.target_connection_id)?, database_name)?;
        let artifact = read_artifact(&request.backup_path)?;
        if artifact.source.engine != connection.engine {
            return Err(anyhow!(
                "restore requires matching engine: backup is {}, target is {}",
                artifact.source.engine,
                connection.engine
            ));
        }

        let affected_rows = match connection.engine.as_str() {
            "remote_sqlite" => restore_sqlite(db, pool, &connection, &artifact.tables)?,
            "mysql" => with_driver_connection(db, &connection, |connection| {
                MysqlEngine::restore_artifact(connection, &artifact)
            })?,
            "postgres" => with_driver_connection(db, &connection, |connection| {
                PostgresEngine::restore_artifact(connection, &artifact)
            })?,
            engine => return Err(anyhow!("unsupported database engine: {}", engine)),
        };

        DatabaseStore::add_backup_record(
            db,
            &DatabaseBackupRecordInput {
                connection_id: connection.id.clone(),
                connection_name: connection.name.clone(),
                engine: connection.engine.clone(),
                artifact_path: request.backup_path.clone(),
                operation: "restore".into(),
                status: "success".into(),
                summary: format!(
                    "{} tables, {} rows restored",
                    artifact.tables.len(),
                    affected_rows
                ),
            },
        )?;

        Ok(
            DatabaseOperationResult::ok("restore", format!("{} rows restored", affected_rows))
                .with_artifact(&request.backup_path)
                .with_affected_rows(affected_rows),
        )
    }

    pub fn prepare_import(db: &Database, backup_path: &str, target_connection_id: &str, mode: &str) -> Result<ImportPlan> {
        Self::prepare_import_in_database(db, backup_path, target_connection_id, mode, None)
    }

    pub fn prepare_import_in_database(db: &Database, backup_path: &str, target_connection_id: &str, mode: &str, database_name: Option<&str>) -> Result<ImportPlan> {
        let connection = scoped_connection(DatabaseStore::get_connection(db, target_connection_id)?, database_name)?;
        if connection.engine != "mysql" {
            return Err(anyhow!("SQLite backup import target must be MySQL"));
        }
        let artifact = read_artifact(backup_path)?;
        if artifact.source.engine != "remote_sqlite" {
            return Err(anyhow!(
                "only remote SQLite backups can be imported to MySQL"
            ));
        }

        match mode {
            "new_table" => Ok(prepare_new_table_import_plan(
                &artifact,
                backup_path,
                target_connection_id,
            )),
            "existing_table" | "existing" | "append_existing" => {
                let schema = with_driver_connection(db, &connection, MysqlEngine::list_schema)?;
                Ok(prepare_existing_table_import_plan(
                    &artifact,
                    backup_path,
                    target_connection_id,
                    &schema,
                ))
            }
            other => Err(anyhow!("unsupported import mode: {}", other)),
        }
    }

    pub fn run_import(db: &Database, request: &DatabaseImportRequest) -> Result<DatabaseOperationResult> {
        Self::run_import_in_database(db, request, None)
    }

    pub fn run_import_in_database(db: &Database, request: &DatabaseImportRequest, database_name: Option<&str>) -> Result<DatabaseOperationResult> {
        validate_mysql_import_plan(&request.plan)?;
        let connection = scoped_connection(DatabaseStore::get_connection(db, &request.plan.target_connection_id)?, database_name)?;
        if connection.engine != "mysql" {
            return Err(anyhow!("SQLite backup import target must be MySQL"));
        }
        let artifact = read_artifact(&request.plan.backup_path)?;
        if artifact.source.engine != "remote_sqlite" {
            return Err(anyhow!(
                "only remote SQLite backups can be imported to MySQL"
            ));
        }
        validate_mysql_import_sources(&request.plan, &artifact)?;
        let affected_rows = with_driver_connection(db, &connection, |connection| {
            MysqlEngine::run_import(connection, &artifact, &request.plan)
        })?;

        DatabaseStore::add_backup_record(
            db,
            &DatabaseBackupRecordInput {
                connection_id: connection.id,
                connection_name: connection.name,
                engine: connection.engine,
                artifact_path: request.plan.backup_path.clone(),
                operation: "import_to_mysql".into(),
                status: "success".into(),
                summary: format!("{} rows imported", affected_rows),
            },
        )?;

        Ok(DatabaseOperationResult::ok(
            "import_to_mysql",
            format!("{} rows imported", affected_rows),
        )
        .with_artifact(&request.plan.backup_path)
        .with_affected_rows(affected_rows))
    }
}

fn agent_query_result(mut result: QueryResult, redact_secrets: bool) -> Result<serde_json::Value> {
    const MAX_BYTES: usize = 256 * 1024;
    let mut bytes = serde_json::to_vec(&result.columns)?.len();
    if bytes >= MAX_BYTES {
        return Err(anyhow!("Column names exceed the result size limit"));
    }
    let sensitive_cols: Vec<bool> = result
        .columns
        .iter()
        .map(|col| crate::redact::is_sensitive_column_name(col))
        .collect();
    let mut redaction_count = 0usize;
    let mut count = 0;
    for row in result.rows.iter_mut().take(AGENT_MAX_ROWS) {
        if redact_secrets {
            for (idx, cell) in row.iter_mut().enumerate() {
                if let Some(value) = cell.as_mut() {
                    if sensitive_cols.get(idx).copied().unwrap_or(false)
                        && !crate::redact::is_placeholder(value)
                    {
                        *value = "[REDACTED:SECRET]".to_string();
                        redaction_count += 1;
                    } else {
                        let out = crate::redact::redact_text(value);
                        if out.summary.redacted {
                            *value = out.text;
                            redaction_count += out.summary.count;
                        }
                    }
                }
            }
        }
        bytes += serde_json::to_vec(row)?.len() + 1;
        if bytes > MAX_BYTES {
            break;
        }
        count += 1;
    }
    let truncated = count < result.rows.len();
    result.rows.truncate(count);
    let mut payload = serde_json::json!({
        "columns": result.columns, "rows": result.rows,
        "elapsedMs": result.elapsed_ms, "truncated": truncated,
    });
    if redaction_count > 0 {
        payload["redactionCount"] = serde_json::json!(redaction_count);
    }
    Ok(payload)
}

fn scoped_connection(mut connection: DatabaseConnection, database_name: Option<&str>) -> Result<DatabaseConnection> {
    if let Some(name) = database_name.filter(|name| !name.is_empty()) {
        if !connection.database_name.is_empty() && connection.database_name != name {
            return Err(anyhow!("此连接已指定数据库，不允许切换"));
        }
        if connection.engine != "mysql" && connection.database_name != name {
            return Err(anyhow!("此连接不支持切换数据库"));
        }
        connection.database_name = name.to_string();
    }
    if connection.engine == "mysql" && connection.database_name.is_empty() {
        return Err(anyhow!("请先选择数据库"));
    }
    Ok(connection)
}

fn with_driver_connection<T>(
    db: &Database,
    connection: &DatabaseConnection,
    operation: impl FnOnce(&DatabaseConnection) -> Result<T>,
) -> Result<T> {
    if !connection.use_ssh_tunnel {
        return operation(connection);
    }

    let tunnel = DbTunnel::open(db, connection)?;
    let mut tunneled = connection.clone();
    tunneled.host = "127.0.0.1".into();
    tunneled.port = tunnel.local_port;
    operation(&tunneled)
}

fn validate_restore_mode(mode: &str) -> Result<()> {
    if mode == "overwrite" {
        return Ok(());
    }
    Err(anyhow!(
        "unsupported restore mode: {}; only overwrite is supported",
        mode
    ))
}

struct DbTunnel {
    local_port: u16,
    running: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    _guard: transport::SessionGuard,
}

impl DbTunnel {
    fn open(db: &Database, connection: &DatabaseConnection) -> Result<Self> {
        if connection.ssh_server_id.is_empty() {
            return Err(anyhow!("SSH tunnel requested but ssh_server_id is empty"));
        }
        let server = db.get_server(&connection.ssh_server_id)?;
        let guard = transport::create_session(&server, db)?;
        let channel =
            guard
                .session
                .channel_direct_tcpip(connection.host.as_str(), connection.port, None)?;
        guard.session.set_blocking(false);
        let (local_port, handle, running) = start_single_connection_proxy(channel)?;
        Ok(Self {
            local_port,
            running,
            handle: Some(handle),
            _guard: guard,
        })
    }
}

impl Drop for DbTunnel {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.local_port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn start_single_connection_proxy(
    mut channel: ssh2::Channel,
) -> Result<(u16, std::thread::JoinHandle<()>, Arc<AtomicBool>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let local_port = listener.local_addr()?.port();
    let running = Arc::new(AtomicBool::new(true));
    let run = running.clone();
    let handle = std::thread::spawn(move || {
        let Ok((mut local, _)) = listener.accept() else {
            return;
        };
        let _ = local.set_nonblocking(true);
        let mut up = [0u8; 32768];
        let mut down = [0u8; 32768];

        while run.load(Ordering::Relaxed) {
            let mut did_work = false;
            match local.read(&mut up) {
                Ok(0) => break,
                Ok(n) => {
                    did_work = true;
                    if channel.write_all(&up[..n]).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => break,
            }
            match channel.read(&mut down) {
                Ok(0) => break,
                Ok(n) => {
                    did_work = true;
                    if local.write_all(&down[..n]).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => break,
            }
            if !did_work {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
    });
    Ok((local_port, handle, running))
}

fn restore_sqlite(
    db: &Database,
    pool: &transport::SessionPool,
    connection: &DatabaseConnection,
    tables: &[BackupTable],
) -> Result<u64> {
    let server = db.get_server(&connection.ssh_server_id)?;
    let mut affected = 0;
    for table in tables {
        let script = sqlite_restore_script_for_table(table);
        SqliteRemote::execute_script(pool, &server, db, &connection.sqlite_path, &script)?;
        affected += table.rows.len() as u64;
    }
    Ok(affected)
}

fn sqlite_ident(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

fn sqlite_restore_script_for_table(table: &BackupTable) -> String {
    let restore_name = restore_table_name("__orbit_restore", &table.name);
    let restore_table = backup_table_with_name(table, &restore_name);
    let mut statements = vec![
        "BEGIN IMMEDIATE".to_string(),
        format!(
            "DROP TABLE IF EXISTS {}",
            quote_ident(&restore_name, "sqlite")
        ),
        crate::database::backup::create_table_sql(&restore_table, "sqlite"),
    ];
    for indexes in (0..restore_table.rows.len())
        .collect::<Vec<_>>()
        .chunks(500)
        .map(|chunk| chunk.to_vec())
    {
        if let Some(sql) = insert_rows_sql(&restore_table, "sqlite", &indexes) {
            statements.push(sql);
        }
    }
    statements.push(format!(
        "DROP TABLE IF EXISTS {}",
        quote_ident(&table.name, "sqlite")
    ));
    statements.push(format!(
        "ALTER TABLE {} RENAME TO {}",
        quote_ident(&restore_name, "sqlite"),
        quote_ident(&table.name, "sqlite")
    ));
    statements.push("COMMIT".into());
    format!("{};", statements.join("; "))
}

fn backup_table_with_name(table: &BackupTable, name: &str) -> BackupTable {
    let mut renamed = table.clone();
    renamed.name = name.into();
    renamed
}

fn restore_table_name(prefix: &str, table_name: &str) -> String {
    let safe = table_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("{}_{}", prefix, safe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_result_preserves_nulls_and_reports_omitted_rows() {
        let mut result = QueryResult::empty_message("", 0, 10);
        result.columns = vec!["n".into()];
        result.rows = vec![vec![None]; AGENT_MAX_ROWS + 1];
        let limited = agent_query_result(result.clone(), true).unwrap();
        assert_eq!(limited["rows"].as_array().unwrap().len(), AGENT_MAX_ROWS);
        assert!(limited["rows"][0][0].is_null());
        assert_eq!(limited["truncated"], true);
        result.rows.truncate(1);
        assert_eq!(agent_query_result(result.clone(), true).unwrap()["truncated"], false);
        result.rows.push(vec![Some("x".repeat(256 * 1024))]);
        assert_eq!(agent_query_result(result, true).unwrap()["rows"], serde_json::json!([[null]]));
    }

    #[test]
    fn agent_result_redacts_sensitive_columns_and_embedded_secrets() {
        let mut result = QueryResult::empty_message("", 0, 5);
        result.columns = vec!["username".into(), "password_hash".into(), "notes".into()];
        result.rows = vec![vec![
            Some("alice".into()),
            Some("s3cr3t_raw_value".into()),
            Some("dsn=postgres://app:dbpass123@10.0.0.9:5432/app".into()),
        ]];
        let redacted = agent_query_result(result.clone(), true).unwrap();
        assert_eq!(redacted["rows"][0][0], "alice");
        assert_eq!(redacted["rows"][0][1], "[REDACTED:SECRET]");
        assert_eq!(redacted["rows"][0][2], "dsn=postgres://app:[REDACTED:URL_SECRET]@10.0.0.9:5432/app");
        assert_eq!(redacted["redactionCount"], 2);

        let raw = agent_query_result(result, false).unwrap();
        assert_eq!(raw["rows"][0][1], "s3cr3t_raw_value");
        assert!(raw.get("redactionCount").is_none());
    }

    fn mysql_connection(database: &str) -> DatabaseConnection {
        serde_json::from_value(serde_json::json!({
            "id":"connection", "name":"test", "group_name":"", "engine":"mysql",
            "ssh_server_id":"", "use_ssh_tunnel":false, "host":"localhost", "port":3306,
            "database_name":database, "username":"test", "password":"", "sqlite_path":"",
            "ssl_mode":"disable", "created_at":"", "updated_at":""
        })).unwrap()
    }

    #[test]
    fn runtime_database_does_not_change_saved_connection() {
        let connection = mysql_connection("");
        assert_eq!(scoped_connection(connection.clone(), Some("first")).unwrap().database_name, "first");
        assert_eq!(scoped_connection(connection.clone(), Some("second")).unwrap().database_name, "second");
        assert!(connection.database_name.is_empty());
        assert!(scoped_connection(connection, None).is_err());
    }

    #[test]
    fn fixed_database_rejects_switching() {
        let connection = mysql_connection("fixed");
        assert!(scoped_connection(connection.clone(), Some("other")).is_err());
        assert_eq!(scoped_connection(connection.clone(), Some("fixed")).unwrap().database_name, "fixed");
        assert_eq!(scoped_connection(connection, None).unwrap().database_name, "fixed");
    }

    #[test]
    fn rejects_restore_modes_other_than_overwrite() {
        let err = validate_restore_mode("merge").expect_err("unsupported restore mode");

        assert!(err.to_string().contains("unsupported restore mode"));
        assert!(err.to_string().contains("merge"));
    }

    #[test]
    fn sqlite_restore_script_populates_restore_table_before_dropping_original() {
        let mut artifact = DatabaseBackupArtifact::single_table_for_test(
            "users",
            vec![("id", "INTEGER"), ("name", "TEXT")],
            vec![vec![("id", Some("1")), ("name", Some("Ada"))]],
        );
        let table = artifact.tables.remove(0);

        let script = sqlite_restore_script_for_table(&table);
        let create_restore = script
            .find("CREATE TABLE \"__orbit_restore_users\"")
            .unwrap();
        let insert_restore = script
            .find("INSERT INTO \"__orbit_restore_users\"")
            .unwrap();
        let drop_original = script.find("DROP TABLE IF EXISTS \"users\"").unwrap();

        assert!(create_restore < drop_original);
        assert!(insert_restore < drop_original);
        assert!(script.starts_with("BEGIN IMMEDIATE;"));
        assert!(script.ends_with("COMMIT;"));
    }
}
