use crate::curl::{replace_secrets, shell_single_quote};
use crate::http_exec::HttpExecFailure;
use crate::models::{DbConnectionSpec, DbNodeConfig, FlowContext, SentRequestSnapshot, StepOutput};
use crate::socks5_bridge::Socks5Bridge;
use crate::template::{detect_unreplaced_vars, evaluate_assertions, render_string};
use anyhow::{anyhow, Result};
use base64::Engine;
use mysql::prelude::Queryable;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
enum SqlTok {
    Word(String),
    Eq,
    LParen,
    RParen,
    Other,
}

fn split_single_sql_statement(sql: &str) -> Option<Vec<SqlTok>> {
    let mut statements: Vec<Vec<SqlTok>> = Vec::new();
    let mut cur: Vec<SqlTok> = Vec::new();
    let chars: Vec<char> = sql.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        // Line comments: -- ... or # ...
        if (ch == '-' && chars.get(i + 1) == Some(&'-')) || ch == '#' {
            i += if ch == '-' { 2 } else { 1 };
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // Block comment: /* ... */
        if ch == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            let mut closed = false;
            while i + 1 < chars.len() {
                if chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            continue;
        }
        // Single/double/backtick quoted literals/identifiers
        if matches!(ch, '\'' | '"' | '`') {
            let quote = ch;
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == quote {
                    if chars.get(i + 1) == Some(&quote) {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                if quote == '\'' && chars[i] == '\\' {
                    if i + 1 < chars.len() {
                        i += 2;
                        continue;
                    }
                    return None;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            cur.push(SqlTok::Other);
            continue;
        }
        if ch == ';' {
            if !cur.is_empty() {
                statements.push(std::mem::take(&mut cur));
            }
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '=' {
            cur.push(SqlTok::Eq);
            i += 1;
            continue;
        }
        if ch == '(' {
            cur.push(SqlTok::LParen);
            i += 1;
            continue;
        }
        if ch == ')' {
            cur.push(SqlTok::RParen);
            i += 1;
            continue;
        }
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            i += 1;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let word: String = chars[start..i]
                .iter()
                .collect::<String>()
                .to_ascii_uppercase();
            cur.push(SqlTok::Word(word));
            continue;
        }
        cur.push(SqlTok::Other);
        i += 1;
    }
    if !cur.is_empty() {
        statements.push(cur);
    }
    if statements.len() != 1 {
        return None;
    }
    statements.pop()
}

pub fn is_read_only_sql(sql: &str) -> bool {
    let Some(tokens) = split_single_sql_statement(sql) else {
        return false;
    };
    let Some(SqlTok::Word(first)) = tokens.first() else {
        return false;
    };
    if !matches!(
        first.as_str(),
        "SELECT" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "PRAGMA" | "WITH"
    ) {
        return false;
    }
    for (idx, tok) in tokens.iter().enumerate() {
        if first == "PRAGMA" && matches!(tok, SqlTok::Eq) {
            return false;
        }
        if let SqlTok::Word(word) = tok {
            if matches!(
                word.as_str(),
                "INSERT"
                    | "UPDATE"
                    | "DELETE"
                    | "DROP"
                    | "ALTER"
                    | "TRUNCATE"
                    | "CREATE"
                    | "MERGE"
                    | "ATTACH"
                    | "DETACH"
                    | "VACUUM"
                    | "REINDEX"
                    | "GRANT"
                    | "REVOKE"
                    | "CALL"
                    | "COPY"
            ) {
                return false;
            }
            if word == "REPLACE" && !matches!(tokens.get(idx + 1), Some(SqlTok::LParen)) {
                return false;
            }
            if first == "EXPLAIN" && matches!(word.as_str(), "ANALYZE" | "ANALYSE") {
                return false;
            }
            if word == "INTO" {
                if let Some(SqlTok::Word(next)) = tokens.get(idx + 1) {
                    if matches!(next.as_str(), "OUTFILE" | "DUMPFILE") {
                        return false;
                    }
                }
            }
        }
    }
    true
}

#[derive(Clone)]
struct RenderedDbConn {
    engine: String,
    host: String,
    port: u16,
    database: String,
    username: String,
    password: String,
    sqlite_path: String,
}

fn render_conn(conn: &DbConnectionSpec, ctx: &FlowContext) -> RenderedDbConn {
    let engine = conn.engine.trim().to_ascii_lowercase();
    let default_port = if engine == "postgres" || engine == "postgresql" {
        5432
    } else {
        3306
    };
    RenderedDbConn {
        engine: if engine == "postgresql" {
            "postgres".to_string()
        } else {
            engine
        },
        host: render_string(conn.host.trim(), ctx),
        port: if conn.port == 0 { default_port } else { conn.port },
        database: render_string(conn.database.trim(), ctx),
        username: render_string(conn.username.trim(), ctx),
        password: render_string(&conn.password, ctx),
        sqlite_path: render_string(conn.sqlite_path.trim(), ctx),
    }
}

fn expand_home_path(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("~/") {
        let home = std::env::var("HOME").unwrap_or_default();
        return format!("{}/{}", home, rest);
    }
    raw.to_string()
}

fn build_db_cli_command(conn: &RenderedDbConn, sql: &str, redact: bool, secrets: &HashMap<String, String>) -> String {
    let safe_sql = if redact {
        replace_secrets(sql, secrets)
    } else {
        sql.to_string()
    };
    let safe_pass = if redact {
        "***".to_string()
    } else {
        conn.password.clone()
    };
    match conn.engine.as_str() {
        "sqlite" => format!(
            "sqlite3 {} {}",
            shell_single_quote(&conn.sqlite_path),
            shell_single_quote(&safe_sql)
        ),
        "postgres" => format!(
            "PGPASSWORD={} psql -h {} -p {} -U {} -d {} -c {}",
            shell_single_quote(&safe_pass),
            shell_single_quote(&conn.host),
            conn.port,
            shell_single_quote(&conn.username),
            shell_single_quote(&conn.database),
            shell_single_quote(&safe_sql)
        ),
        _ => format!(
            "MYSQL_PWD={} mysql -h {} -P {} -u {} {} -e {}",
            shell_single_quote(&safe_pass),
            shell_single_quote(&conn.host),
            conn.port,
            shell_single_quote(&conn.username),
            shell_single_quote(&conn.database),
            shell_single_quote(&safe_sql)
        ),
    }
}

fn build_db_url(conn: &RenderedDbConn) -> String {
    if conn.engine == "sqlite" {
        format!("sqlite://{}", conn.sqlite_path)
    } else {
        format!(
            "{}://{}@{}:{}/{}",
            conn.engine, conn.username, conn.host, conn.port, conn.database
        )
    }
}

struct DbExecResult {
    columns: Vec<String>,
    rows: Vec<Value>,
    affected_rows: u64,
}

fn mysql_value_to_json(v: mysql::Value) -> Value {
    match v {
        mysql::Value::NULL => Value::Null,
        mysql::Value::Bytes(bytes) => match String::from_utf8(bytes) {
            Ok(s) => Value::String(s),
            Err(e) => Value::String(base64::engine::general_purpose::STANDARD.encode(e.into_bytes())),
        },
        mysql::Value::Int(i) => json!(i),
        mysql::Value::UInt(u) => json!(u),
        mysql::Value::Float(f) => json!(f),
        mysql::Value::Double(d) => json!(d),
        mysql::Value::Date(y, m, d, hh, mm, ss, us) => {
            if us > 0 {
                json!(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:06}", y, m, d, hh, mm, ss, us))
            } else {
                json!(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, m, d, hh, mm, ss))
            }
        }
        mysql::Value::Time(neg, days, hours, mins, secs, us) => {
            let sign = if neg { "-" } else { "" };
            let total_h = days * 24 + u32::from(hours);
            if us > 0 {
                json!(format!("{}{:02}:{:02}:{:02}.{:06}", sign, total_h, mins, secs, us))
            } else {
                json!(format!("{}{:02}:{:02}:{:02}", sign, total_h, mins, secs))
            }
        }
    }
}

fn run_mysql_sync(
    conn: &RenderedDbConn,
    connect_host: &str,
    connect_port: u16,
    sql: &str,
    read_only: bool,
    timeout_ms: u64,
    max_rows: usize,
) -> Result<DbExecResult> {
    let opts = mysql::OptsBuilder::new()
        .ip_or_hostname(Some(connect_host.to_string()))
        .tcp_port(connect_port)
        .db_name(if conn.database.is_empty() {
            None
        } else {
            Some(conn.database.clone())
        })
        .user(if conn.username.is_empty() {
            None
        } else {
            Some(conn.username.clone())
        })
        .pass(if conn.password.is_empty() {
            None
        } else {
            Some(conn.password.clone())
        })
        .tcp_connect_timeout(Some(Duration::from_millis(timeout_ms.clamp(1_000, 60_000))))
        .read_timeout(Some(Duration::from_millis(timeout_ms.clamp(1_000, 120_000))))
        .write_timeout(Some(Duration::from_millis(timeout_ms.clamp(1_000, 120_000))));
    let mut client = mysql::Conn::new(opts).map_err(|e| anyhow!("连接 MySQL 失败: {}", e))?;
    if timeout_ms > 0 {
        let _ = client.query_drop(format!("SET SESSION max_execution_time = {}", timeout_ms.clamp(1_000, 120_000)));
    }
    if read_only {
        client
            .query_drop("START TRANSACTION READ ONLY")
            .map_err(|e| anyhow!("开启 MySQL 只读事务失败: {}", e))?;
        let _ = client.query_drop(format!("SET SESSION sql_select_limit = {}", max_rows));
        let query_res: std::result::Result<Vec<mysql::Row>, _> = client.query(sql);
        let _ = client.query_drop("ROLLBACK");
        let raw_rows = query_res.map_err(|e| anyhow!("MySQL 查询执行失败: {}", e))?;
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        for row in raw_rows.into_iter().take(max_rows) {
            if columns.is_empty() {
                columns = row
                    .columns_ref()
                    .iter()
                    .map(|c| c.name_str().to_string())
                    .collect();
            }
            let mut obj = Map::new();
            for (idx, col_name) in columns.iter().enumerate() {
                let val = row.get::<mysql::Value, _>(idx).unwrap_or(mysql::Value::NULL);
                obj.insert(col_name.clone(), mysql_value_to_json(val));
            }
            rows.push(Value::Object(obj));
        }
        Ok(DbExecResult {
            columns,
            rows,
            affected_rows: 0,
        })
    } else if is_read_only_sql(sql) {
        let raw_rows: Vec<mysql::Row> = client
            .query(sql)
            .map_err(|e| anyhow!("MySQL 查询执行失败: {}", e))?;
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        for row in raw_rows.into_iter().take(max_rows) {
            if columns.is_empty() {
                columns = row
                    .columns_ref()
                    .iter()
                    .map(|c| c.name_str().to_string())
                    .collect();
            }
            let mut obj = Map::new();
            for (idx, col_name) in columns.iter().enumerate() {
                let val = row.get::<mysql::Value, _>(idx).unwrap_or(mysql::Value::NULL);
                obj.insert(col_name.clone(), mysql_value_to_json(val));
            }
            rows.push(Value::Object(obj));
        }
        Ok(DbExecResult {
            columns,
            rows,
            affected_rows: 0,
        })
    } else {
        client
            .query_drop(sql)
            .map_err(|e| anyhow!("MySQL 写入执行失败: {}", e))?;
        Ok(DbExecResult {
            columns: vec![],
            rows: vec![],
            affected_rows: client.affected_rows(),
        })
    }
}

fn pg_cell_to_json(row: &postgres::Row, idx: usize) -> Value {
    let col = &row.columns()[idx];
    let ty = col.type_().name();
    match ty {
        "bool" => row.try_get::<_, Option<bool>>(idx).ok().flatten().map(Value::Bool).unwrap_or(Value::Null),
        "int2" => row.try_get::<_, Option<i16>>(idx).ok().flatten().map(|v| json!(v)).unwrap_or(Value::Null),
        "int4" => row.try_get::<_, Option<i32>>(idx).ok().flatten().map(|v| json!(v)).unwrap_or(Value::Null),
        "int8" => row.try_get::<_, Option<i64>>(idx).ok().flatten().map(|v| json!(v)).unwrap_or(Value::Null),
        "float4" => row.try_get::<_, Option<f32>>(idx).ok().flatten().map(|v| json!(v)).unwrap_or(Value::Null),
        "float8" => row.try_get::<_, Option<f64>>(idx).ok().flatten().map(|v| json!(v)).unwrap_or(Value::Null),
        "json" | "jsonb" => row
            .try_get::<_, Option<String>>(idx)
            .ok()
            .flatten()
            .map(|s| serde_json::from_str::<Value>(&s).unwrap_or(Value::String(s)))
            .unwrap_or(Value::Null),
        "bytea" => row
            .try_get::<_, Option<Vec<u8>>>(idx)
            .ok()
            .flatten()
            .map(|b| Value::String(base64::engine::general_purpose::STANDARD.encode(b)))
            .unwrap_or(Value::Null),
        _ => row
            .try_get::<_, Option<String>>(idx)
            .ok()
            .flatten()
            .map(Value::String)
            .unwrap_or(Value::Null),
    }
}

fn run_postgres_sync(
    conn: &RenderedDbConn,
    connect_host: &str,
    connect_port: u16,
    sql: &str,
    read_only: bool,
    timeout_ms: u64,
    max_rows: usize,
) -> Result<DbExecResult> {
    let mut cfg = postgres::Config::new();
    cfg.host(connect_host);
    cfg.port(connect_port);
    if !conn.database.is_empty() {
        cfg.dbname(&conn.database);
    }
    if !conn.username.is_empty() {
        cfg.user(&conn.username);
    }
    if !conn.password.is_empty() {
        cfg.password(&conn.password);
    }
    cfg.connect_timeout(Duration::from_millis(timeout_ms.clamp(1_000, 60_000)));
    let mut client = cfg
        .connect(postgres::NoTls)
        .map_err(|e| anyhow!("连接 PostgreSQL 失败: {}", e))?;
    if timeout_ms > 0 {
        let _ = client.batch_execute(&format!("SET statement_timeout = {}", timeout_ms.clamp(1_000, 120_000)));
    }
    if read_only {
        client
            .batch_execute("SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY")
            .map_err(|e| anyhow!("设置 PostgreSQL 只读会话失败: {}", e))?;
    }
    if read_only || is_read_only_sql(sql) {
        let raw_rows = client
            .query(sql, &[])
            .map_err(|e| anyhow!("PostgreSQL 查询执行失败: {}", e))?;
        let mut columns = Vec::new();
        let mut rows = Vec::new();
        for row in raw_rows.into_iter().take(max_rows) {
            if columns.is_empty() {
                columns = row.columns().iter().map(|c| c.name().to_string()).collect();
            }
            let mut obj = Map::new();
            for (idx, col_name) in columns.iter().enumerate() {
                obj.insert(col_name.clone(), pg_cell_to_json(&row, idx));
            }
            rows.push(Value::Object(obj));
        }
        Ok(DbExecResult {
            columns,
            rows,
            affected_rows: 0,
        })
    } else {
        let affected = client
            .execute(sql, &[])
            .map_err(|e| anyhow!("PostgreSQL 写入执行失败: {}", e))?;
        Ok(DbExecResult {
            columns: vec![],
            rows: vec![],
            affected_rows: affected,
        })
    }
}

fn sqlite_val_to_json(v: rusqlite::types::ValueRef<'_>) -> Value {
    match v {
        rusqlite::types::ValueRef::Null => Value::Null,
        rusqlite::types::ValueRef::Integer(i) => json!(i),
        rusqlite::types::ValueRef::Real(f) => json!(f),
        rusqlite::types::ValueRef::Text(bytes) => Value::String(String::from_utf8_lossy(bytes).to_string()),
        rusqlite::types::ValueRef::Blob(bytes) => {
            Value::String(base64::engine::general_purpose::STANDARD.encode(bytes))
        }
    }
}

fn run_sqlite_sync(
    conn: &RenderedDbConn,
    sql: &str,
    read_only: bool,
    max_rows: usize,
) -> Result<DbExecResult> {
    let is_memory = conn.sqlite_path.trim().is_empty() || conn.sqlite_path.trim() == ":memory:";
    let client = if is_memory {
        rusqlite::Connection::open_in_memory()
    } else if read_only {
        rusqlite::Connection::open_with_flags(
            expand_home_path(&conn.sqlite_path),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
    } else {
        rusqlite::Connection::open(expand_home_path(&conn.sqlite_path))
    }
    .map_err(|e| anyhow!("打开 SQLite 数据库失败: {}", e))?;

    if read_only {
        client
            .execute_batch("PRAGMA query_only = ON;")
            .map_err(|e| anyhow!("设置 SQLite 只读模式失败: {}", e))?;
    }

    if read_only || is_read_only_sql(sql) {
        let mut stmt = client
            .prepare(sql)
            .map_err(|e| anyhow!("SQLite SQL 编译失败: {}", e))?;
        let columns: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
        let mut rows = Vec::new();
        let mut iter = stmt
            .query([])
            .map_err(|e| anyhow!("SQLite 查询执行失败: {}", e))?;
        while let Some(row) = iter
            .next()
            .map_err(|e| anyhow!("读取 SQLite 行失败: {}", e))?
        {
            if rows.len() >= max_rows {
                break;
            }
            let mut obj = Map::new();
            for (idx, col_name) in columns.iter().enumerate() {
                let val = row.get_ref(idx).unwrap_or(rusqlite::types::ValueRef::Null);
                obj.insert(col_name.clone(), sqlite_val_to_json(val));
            }
            rows.push(Value::Object(obj));
        }
        Ok(DbExecResult {
            columns,
            rows,
            affected_rows: 0,
        })
    } else {
        client
            .execute_batch(sql)
            .map_err(|e| anyhow!("SQLite 写入执行失败: {}", e))?;
        Ok(DbExecResult {
            columns: vec![],
            rows: vec![],
            affected_rows: client.changes(),
        })
    }
}

pub async fn test_db_connection(
    conn: &DbConnectionSpec,
    ctx: &FlowContext,
    socks5_port: Option<u16>,
) -> Result<(u64, String)> {
    let rendered = render_conn(conn, ctx);
    let egress_sid = conn
        .egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(sid) = egress_sid {
        if socks5_port.is_none() {
            return Err(anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid));
        }
    }
    let started = Instant::now();
    let _bridge = if rendered.engine != "sqlite" {
        if let Some(sp) = socks5_port {
            Some(Socks5Bridge::start(sp, rendered.host.clone(), rendered.port).await?)
        } else {
            None
        }
    } else {
        None
    };
    let (chost, cport) = if let Some(b) = &_bridge {
        ("127.0.0.1".to_string(), b.local_port())
    } else {
        (rendered.host.clone(), rendered.port)
    };
    let res = tokio::task::spawn_blocking(move || match rendered.engine.as_str() {
        "sqlite" => run_sqlite_sync(&rendered, "SELECT 1", true, 1),
        "postgres" => run_postgres_sync(&rendered, &chost, cport, "SELECT 1", true, 8_000, 1),
        _ => run_mysql_sync(&rendered, &chost, cport, "SELECT 1", true, 8_000, 1),
    })
    .await
    .map_err(|e| anyhow!("数据库测试任务异常: {}", e))?;
    drop(_bridge);
    res?;
    let elapsed = started.elapsed().as_millis() as u64;
    Ok((elapsed, format!("连接成功 ({} ms)", elapsed)))
}

pub async fn execute_db_node(
    cfg: &DbNodeConfig,
    conn: &DbConnectionSpec,
    ctx: &FlowContext,
    socks5_port: Option<u16>,
) -> std::result::Result<StepOutput, HttpExecFailure> {
    let rendered = render_conn(conn, ctx);
    let rendered_sql = render_string(cfg.sql.trim(), ctx);
    let egress_label = conn
        .egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|sid| format!("ssh:{}", sid))
        .unwrap_or_else(|| "local".to_string());
    let unreplaced_vars = detect_unreplaced_vars(&[
        &rendered.host,
        &rendered.database,
        &rendered.username,
        &rendered.sqlite_path,
        &rendered_sql,
    ]);
    let mut redact_secrets = ctx.secrets.clone();
    if !rendered.password.is_empty() {
        redact_secrets.insert("__db_password__".to_string(), rendered.password.clone());
    }
    let sent_request = SentRequestSnapshot {
        method: "SQL".to_string(),
        url: build_db_url(&rendered),
        headers: vec![
            ("X-DB-Engine".to_string(), rendered.engine.clone()),
            (
                "X-DB-Mode".to_string(),
                if cfg.read_only { "read-only" } else { "read-write" }.to_string(),
            ),
        ],
        body_mode: "raw".to_string(),
        body_text: rendered_sql.clone(),
        egress: egress_label.clone(),
        curl: build_db_cli_command(&rendered, &rendered_sql, false, &redact_secrets),
        curl_redacted: build_db_cli_command(&rendered, &rendered_sql, true, &redact_secrets),
        unreplaced_vars,
    };

    if rendered_sql.is_empty() {
        return Err(HttpExecFailure::with_sent(
            anyhow!("SQL 语句不能为空"),
            sent_request,
        ));
    }
    if cfg.read_only && !is_read_only_sql(&rendered_sql) {
        return Err(HttpExecFailure::with_sent(
            anyhow!("当前数据库节点处于只读安全模式，拒绝执行写/DDL 语句（如需清理数据请切换为读写模式）"),
            sent_request,
        ));
    }
    if let Some(sid) = conn
        .egress_server_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if socks5_port.is_none() {
            return Err(HttpExecFailure::with_sent(
                anyhow!("未找到服务器 {} 对应的 SSH 隧道端口", sid),
                sent_request,
            ));
        }
    }

    let started = Instant::now();
    let _bridge = if rendered.engine != "sqlite" {
        if let Some(sp) = socks5_port {
            Some(
                Socks5Bridge::start(sp, rendered.host.clone(), rendered.port)
                    .await
                    .map_err(|e| HttpExecFailure::with_sent(e, sent_request.clone()))?,
            )
        } else {
            None
        }
    } else {
        None
    };
    let (chost, cport) = if let Some(b) = &_bridge {
        ("127.0.0.1".to_string(), b.local_port())
    } else {
        (rendered.host.clone(), rendered.port)
    };
    let sql_owned = rendered_sql.clone();
    let read_only = cfg.read_only;
    let timeout_ms = cfg.timeout_ms.clamp(1_000, 120_000);
    let max_rows = cfg.max_rows.clamp(1, 1_000);

    let exec_res = tokio::task::spawn_blocking(move || match rendered.engine.as_str() {
        "sqlite" => run_sqlite_sync(&rendered, &sql_owned, read_only, max_rows),
        "postgres" => run_postgres_sync(&rendered, &chost, cport, &sql_owned, read_only, timeout_ms, max_rows),
        _ => run_mysql_sync(&rendered, &chost, cport, &sql_owned, read_only, timeout_ms, max_rows),
    })
    .await
    .map_err(|e| HttpExecFailure::with_sent(anyhow!("数据库任务调度异常: {}", e), sent_request.clone()))?
    .map_err(|e| HttpExecFailure::with_sent(e, sent_request.clone()))?;
    drop(_bridge);

    let duration_ms = started.elapsed().as_millis() as u64;
    let first_row = exec_res.rows.first().cloned().unwrap_or(Value::Null);
    let body = json!({
        "rowCount": exec_res.rows.len(),
        "affectedRows": exec_res.affected_rows,
        "columns": exec_res.columns,
        "rows": exec_res.rows,
        "firstRow": first_row,
    });
    let body_text = serde_json::to_string_pretty(&body).unwrap_or_else(|_| body.to_string());
    let size_bytes = body_text.len();

    let mut output = StepOutput {
        status: 200,
        duration_ms,
        size_bytes,
        egress: egress_label,
        headers: HashMap::new(),
        body,
        body_text,
        body_is_base64: false,
        extracted: HashMap::new(),
        assertions: vec![],
        sent_request: Some(sent_request),
        script_logs: vec![],
        env_updates: HashMap::new(),
        cookies_saved: vec![],
    };
    output.assertions = evaluate_assertions(&cfg.assertions, &output);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AssertionRule;

    #[test]
    fn read_only_sql_guard_allows_queries_and_blocks_writes_and_multistmt() {
        assert!(is_read_only_sql("SELECT * FROM users WHERE name = 'a;b'"));
        assert!(is_read_only_sql("SELECT REPLACE(name, 'a', 'b') FROM items"));
        assert!(is_read_only_sql("SHOW TABLES;"));
        assert!(is_read_only_sql("PRAGMA table_info(items)"));
        assert!(is_read_only_sql("EXPLAIN SELECT 1"));
        assert!(is_read_only_sql("WITH c AS (SELECT 1) SELECT * FROM c"));
        assert!(!is_read_only_sql("DELETE FROM users WHERE id = 1"));
        assert!(!is_read_only_sql("CREATE TABLE t (id INT)"));
        assert!(!is_read_only_sql("SELECT 1; DROP TABLE users"));
        assert!(!is_read_only_sql("WITH x AS (SELECT 1) DELETE FROM users"));
        assert!(!is_read_only_sql("WITH d AS (DELETE FROM items RETURNING *) SELECT * FROM d"));
        assert!(!is_read_only_sql("WITH d AS (UPDATE items SET status='x') SELECT 1"));
        assert!(!is_read_only_sql("PRAGMA user_version=5"));
        assert!(!is_read_only_sql("PRAGMA user_version = 5"));
        assert!(!is_read_only_sql("EXPLAIN ANALYZE SELECT 1"));
        assert!(!is_read_only_sql("EXPLAIN (ANALYZE) SELECT 1"));
        assert!(!is_read_only_sql("SELECT * FROM items INTO OUTFILE '/tmp/pwn'"));
        assert!(!is_read_only_sql("SELECT * FROM items INTO DUMPFILE '/tmp/pwn'"));
        assert!(!is_read_only_sql("SELECT 1 /* unclosed comment"));
    }

    #[tokio::test]
    async fn sqlite_read_only_blocks_cte_delete_pragma_write_and_missing_egress() {
        let path = std::env::temp_dir().join(format!("hw-db-ro-{}.sqlite", uuid::Uuid::new_v4()));
        let conn = DbConnectionSpec {
            id: "db-ro".to_string(),
            name: "只读测试库".to_string(),
            engine: "sqlite".to_string(),
            sqlite_path: path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let ctx = FlowContext::default();
        execute_db_node(
            &DbNodeConfig {
                sql: "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT)".to_string(),
                read_only: false,
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap();

        let cte_err = execute_db_node(
            &DbNodeConfig {
                sql: "WITH d AS (DELETE FROM items RETURNING *) SELECT * FROM d".to_string(),
                read_only: true,
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap_err();
        assert!(cte_err.error.to_string().contains("只读"));

        let pragma_err = execute_db_node(
            &DbNodeConfig {
                sql: "PRAGMA user_version=5".to_string(),
                read_only: true,
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap_err();
        assert!(pragma_err.error.to_string().contains("只读"));

        // Direct DB-layer enforcement (bypassing lexical guard)
        let rendered = render_conn(&conn, &ctx);
        assert!(run_sqlite_sync(&rendered, "PRAGMA user_version=5", true, 10).is_err());
        assert!(run_sqlite_sync(&rendered, "DELETE FROM items", true, 10).is_err());
        let mem = RenderedDbConn {
            engine: "sqlite".to_string(),
            host: String::new(),
            port: 0,
            database: String::new(),
            username: String::new(),
            password: String::new(),
            sqlite_path: ":memory:".to_string(),
        };
        assert!(run_sqlite_sync(&mem, "PRAGMA user_version=5", true, 10).is_err());

        // Missing egress tunnel fails closed
        let egress_conn = DbConnectionSpec {
            engine: "postgres".to_string(),
            host: "127.0.0.1".to_string(),
            port: 5432,
            egress_server_id: Some("srv-missing".to_string()),
            ..Default::default()
        };
        let egress_err = execute_db_node(
            &DbNodeConfig {
                sql: "SELECT 1".to_string(),
                read_only: true,
                ..Default::default()
            },
            &egress_conn,
            &ctx,
            None,
        )
        .await
        .unwrap_err();
        assert!(egress_err
            .error
            .to_string()
            .contains("未找到服务器 srv-missing 对应的 SSH 隧道端口"));

        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn sqlite_db_node_enforces_read_only_extracts_rows_and_redacts_secrets() {
        let path = std::env::temp_dir().join(format!("hw-db-test-{}.sqlite", uuid::Uuid::new_v4()));
        let conn = DbConnectionSpec {
            id: "db1".to_string(),
            name: "测试库".to_string(),
            engine: "sqlite".to_string(),
            password: "db-secret-password".to_string(),
            sqlite_path: path.to_string_lossy().to_string(),
            ..Default::default()
        };
        let ctx = FlowContext::default();

        let err = execute_db_node(
            &DbNodeConfig {
                connection_id: Some("db1".to_string()),
                sql: "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, status TEXT)".to_string(),
                read_only: true,
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap_err();
        assert!(err.error.to_string().contains("只读"));

        execute_db_node(
            &DbNodeConfig {
                sql: "CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT, status TEXT)".to_string(),
                read_only: false,
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap();

        let ins = execute_db_node(
            &DbNodeConfig {
                sql: "INSERT INTO items (name, status) VALUES ('chain-a', 'RUNNING')".to_string(),
                read_only: false,
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap();
        assert_eq!(ins.body["affectedRows"], json!(1));

        let sel = execute_db_node(
            &DbNodeConfig {
                sql: "SELECT id, name, status FROM items WHERE name = 'chain-a'".to_string(),
                read_only: true,
                assertions: vec![AssertionRule {
                    id: "a1".to_string(),
                    enabled: true,
                    source: "json".to_string(),
                    path: "firstRow.status".to_string(),
                    operator: "eq".to_string(),
                    expected: "RUNNING".to_string(),
                }],
                ..Default::default()
            },
            &conn,
            &ctx,
            None,
        )
        .await
        .unwrap();
        assert_eq!(sel.body["rowCount"], json!(1));
        assert_eq!(sel.body["firstRow"]["status"], json!("RUNNING"));
        assert!(sel.assertions[0].passed);

        let pg_conn = DbConnectionSpec {
            engine: "postgres".to_string(),
            host: "127.0.0.1".to_string(),
            port: 1,
            username: "admin".to_string(),
            password: "super-db-password".to_string(),
            database: "baas".to_string(),
            ..Default::default()
        };
        let pg_err = execute_db_node(
            &DbNodeConfig {
                sql: "SELECT 1".to_string(),
                read_only: true,
                ..Default::default()
            },
            &pg_conn,
            &ctx,
            None,
        )
        .await
        .unwrap_err();
        let sent = pg_err.sent_request.unwrap();
        assert!(sent.curl.contains("super-db-password"));
        assert!(!sent.curl_redacted.contains("super-db-password"));
        assert!(sent.curl_redacted.contains("***"));
        let _ = std::fs::remove_file(&path);
    }
}
