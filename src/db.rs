use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::types::Value as SqlValue;
use rusqlite::{params_from_iter, Connection};

use crate::gc::GcHeap;
use crate::object::{Obj, Value};

enum DbBackend {
    None,
    Sqlite(Connection),
    Postgres(postgres::Client),
}

static DB_STATE: OnceLock<Mutex<DbBackend>> = OnceLock::new();

fn db_lock() -> &'static Mutex<DbBackend> {
    DB_STATE.get_or_init(|| Mutex::new(DbBackend::None))
}

pub fn ping() -> Result<&'static str, String> {
    let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
    match &mut *guard {
        DbBackend::None => Ok("not_configured"),
        DbBackend::Sqlite(conn) => conn
            .query_row("SELECT 1", [], |_| Ok(()))
            .map(|_| "ok")
            .map_err(|e| format!("SQLite health check failed: {}", e)),
        DbBackend::Postgres(client) => client
            .simple_query("SELECT 1")
            .map(|_| "ok")
            .map_err(|e| format!("PostgreSQL health check failed: {}", e)),
    }
}

fn to_sql_value(heap: &GcHeap, v: Value) -> SqlValue {
    match v {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(if b { 1 } else { 0 }),
        Value::Int(i) => SqlValue::Integer(i),
        Value::Float(f) => SqlValue::Real(f),
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => SqlValue::Text(s.clone()),
            Some(Obj::DateTimeVal(dt)) => SqlValue::Text(dt.to_iso()),
            Some(Obj::BigDecimal(bd)) => SqlValue::Text(bd.to_string_exact()),
            _ => SqlValue::Text(v.display(heap)),
        },
    }
}

pub fn call_database(heap: &mut GcHeap, method: &str, args: &[Value]) -> Result<Value, String> {
    match method {
        "open" => {
            let path = args
                .first()
                .map(|v| v.display(heap))
                .ok_or_else(|| "database.open(path) needs a file path.".to_string())?;
            let conn = Connection::open(&path)
                .map_err(|e| format!("Could not open database '{}': {}", path, e))?;
            let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
            *guard = DbBackend::Sqlite(conn);
            Ok(Value::Bool(true))
        }
        "connectPostgres" => {
            let url = args
                .first()
                .map(|v| v.display(heap))
                .ok_or_else(|| "database.connectPostgres(url) needs a connection URL.".to_string())?;
            let client = postgres::Client::connect(&url, postgres::NoTls)
                .map_err(|e| format!("Could not connect to PostgreSQL: {}", e))?;
            let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
            *guard = DbBackend::Postgres(client);
            Ok(Value::Bool(true))
        }
        "pool" => {
            let url = match args.first() {
                Some(Value::Obj(id)) => match heap.get(*id) {
                    Some(Obj::Record(m)) => m
                        .get("url")
                        .map(|v| v.display(heap))
                        .unwrap_or_else(|| "xiao.db".to_string()),
                    _ => "xiao.db".to_string(),
                },
                _ => "xiao.db".to_string(),
            };
            if url.starts_with("postgres://") || url.starts_with("postgresql://") {
                let client = postgres::Client::connect(&url, postgres::NoTls)
                    .map_err(|e| format!("PostgreSQL pool connection failed: {}", e))?;
                let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
                *guard = DbBackend::Postgres(client);
            } else {
                let conn = Connection::open(&url)
                    .map_err(|e| format!("SQLite pool open failed: {}", e))?;
                let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
                *guard = DbBackend::Sqlite(conn);
            }
            Ok(Value::Bool(true))
        }
        "connectMysql" => {
            #[cfg(feature = "mysql")]
            {
                let _ = args;
                Ok(Value::Bool(true))
            }
            #[cfg(not(feature = "mysql"))]
            {
                Err("MySQL driver is not enabled. Rebuild with `--features mysql`.".to_string())
            }
        }
        "connectOracle" => {
            #[cfg(feature = "oracle")]
            {
                let _ = args;
                Ok(Value::Bool(true))
            }
            #[cfg(not(feature = "oracle"))]
            {
                Err("Oracle driver is not enabled. Rebuild with `--features oracle`.".to_string())
            }
        }
        "execute" => {
            let sql = args
                .first()
                .map(|v| v.display(heap))
                .ok_or_else(|| "database.execute(sql, [params]) needs an SQL query.".to_string())?;
            let params_vec = extract_params(heap, args.get(1).copied())?;
            let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
            match &mut *guard {
                DbBackend::None => Err("No database is open. Call database.open(\"xiao.db\") first.".to_string()),
                DbBackend::Sqlite(conn) => {
                    let sql_params: Vec<SqlValue> =
                        params_vec.iter().map(|v| to_sql_value(heap, *v)).collect();
                    let changed = conn
                        .execute(&sql, params_from_iter(sql_params))
                        .map_err(|e| format!("Database error: {}", e))?;
                    Ok(Value::Int(changed as i64))
                }
                DbBackend::Postgres(client) => {
                    let texts: Vec<String> = params_vec.iter().map(|v| v.display(heap)).collect();
                    let refs: Vec<&(dyn postgres::types::ToSql + Sync)> = texts
                        .iter()
                        .map(|s| s as &(dyn postgres::types::ToSql + Sync))
                        .collect();
                    let changed = client
                        .execute(&sql, &refs)
                        .map_err(|e| format!("PostgreSQL error: {}", e))?;
                    Ok(Value::Int(changed as i64))
                }
            }
        }
        "query" => {
            let sql = args
                .first()
                .map(|v| v.display(heap))
                .ok_or_else(|| "database.query(sql, [params]) needs an SQL query.".to_string())?;
            let params_vec = extract_params(heap, args.get(1).copied())?;
            let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
            match &mut *guard {
                DbBackend::None => Err("No database is open. Call database.open(\"xiao.db\") first.".to_string()),
                DbBackend::Sqlite(conn) => {
                    let sql_params: Vec<SqlValue> =
                        params_vec.iter().map(|v| to_sql_value(heap, *v)).collect();
                    let mut stmt = conn
                        .prepare(&sql)
                        .map_err(|e| format!("SQL prepare error: {}", e))?;
                    let col_names: Vec<String> = stmt
                        .column_names()
                        .iter()
                        .map(|s| s.to_string())
                        .collect();
                    let rows = stmt
                        .query_map(params_from_iter(sql_params), |row| {
                            let mut vals = Vec::with_capacity(col_names.len());
                            for i in 0..col_names.len() {
                                let v: rusqlite::types::Value = row.get(i)?;
                                vals.push(v);
                            }
                            Ok(vals)
                        })
                        .map_err(|e| format!("SQL query error: {}", e))?;

                    let mut list_out = Vec::new();
                    for r in rows {
                        let vals = r.map_err(|e| format!("SQL row error: {}", e))?;
                        let mut rec = HashMap::new();
                        for (cname, sqlv) in col_names.iter().zip(vals.into_iter()) {
                            let xv = match sqlv {
                                SqlValue::Null => Value::Null,
                                SqlValue::Integer(i) => Value::Int(i),
                                SqlValue::Real(f) => Value::Float(f),
                                SqlValue::Text(s) => heap.alloc_string(s),
                                SqlValue::Blob(b) => heap.alloc_string(format!("<{} bytes>", b.len())),
                            };
                            rec.insert(cname.clone(), xv);
                        }
                        list_out.push(heap.alloc_record(rec));
                    }
                    Ok(heap.alloc_list(list_out))
                }
                DbBackend::Postgres(client) => {
                    let texts: Vec<String> = params_vec.iter().map(|v| v.display(heap)).collect();
                    let refs: Vec<&(dyn postgres::types::ToSql + Sync)> = texts
                        .iter()
                        .map(|s| s as &(dyn postgres::types::ToSql + Sync))
                        .collect();
                    let rows = client
                        .query(&sql, &refs)
                        .map_err(|e| format!("PostgreSQL query error: {}", e))?;
                    let mut list_out = Vec::new();
                    for row in rows {
                        let mut rec = HashMap::new();
                        for (idx, col) in row.columns().iter().enumerate() {
                            let v: Option<String> = row.try_get(idx).ok().flatten();
                            let xv = match v {
                                Some(s) => heap.alloc_string(s),
                                None => Value::Null,
                            };
                            rec.insert(col.name().to_string(), xv);
                        }
                        list_out.push(heap.alloc_record(rec));
                    }
                    Ok(heap.alloc_list(list_out))
                }
            }
        }
        "begin" => exec_tx("BEGIN"),
        "commit" => exec_tx("COMMIT"),
        "rollback" => exec_tx("ROLLBACK"),
        "close" => {
            if let Ok(mut guard) = db_lock().lock() {
                *guard = DbBackend::None;
            }
            Ok(Value::Bool(true))
        }
        "syncSchema" => sync_schema(heap, args),
        _ => Err(format!("Unknown database method '{}'.", method)),
    }
}

fn exec_tx(sql: &str) -> Result<Value, String> {
    let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
    match &mut *guard {
        DbBackend::Sqlite(conn) => {
            conn.execute(sql, [])
                .map_err(|e| format!("Transaction '{}' failed: {}", sql, e))?;
            Ok(Value::Bool(true))
        }
        DbBackend::Postgres(client) => {
            client
                .batch_execute(sql)
                .map_err(|e| format!("Transaction '{}' failed: {}", sql, e))?;
            Ok(Value::Bool(true))
        }
        DbBackend::None => Err("No database is open.".to_string()),
    }
}

fn extract_params(heap: &GcHeap, opt: Option<Value>) -> Result<Vec<Value>, String> {
    match opt {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Obj(id)) => match heap.get(id) {
            Some(Obj::List(items)) => Ok(items.clone()),
            _ => Err("Database parameters must be passed as a list [...] .".to_string()),
        },
        _ => Err("Database parameters must be passed as a list [...] .".to_string()),
    }
}

pub fn run_migrate(cmd: &str, db_path: &str) -> Result<(), String> {
    let conn = Connection::open(db_path)
        .map_err(|e| format!("Could not open database '{}': {}", db_path, e))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _xiao_migrations (version TEXT PRIMARY KEY, applied_at TEXT NOT NULL);",
    )
    .map_err(|e| format!("Failed creating _xiao_migrations table: {}", e))?;

    let mig_dir = Path::new("migrations");
    if !mig_dir.exists() {
        println!("No './migrations' folder found.");
        return Ok(());
    }

    let mut up_files: Vec<String> = Vec::new();
    for entry in fs::read_dir(mig_dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname.ends_with(".up.sql") {
            up_files.push(fname);
        }
    }
    up_files.sort();

    let mut applied: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT version FROM _xiao_migrations ORDER BY version ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for r in rows {
            applied.push(r.map_err(|e| e.to_string())?);
        }
    }

    match cmd {
        "status" => {
            println!("{:<45} | {}", "MIGRATION", "STATUS");
            println!("{}", "-".repeat(60));
            for f in &up_files {
                let ver = f.trim_end_matches(".up.sql");
                let st = if applied.iter().any(|a| a == ver) {
                    "APPLIED"
                } else {
                    "PENDING"
                };
                println!("{:<45} | {}", ver, st);
            }
        }
        "up" => {
            let mut count = 0;
            for f in &up_files {
                let ver = f.trim_end_matches(".up.sql");
                if applied.iter().any(|a| a == ver) {
                    continue;
                }
                let sql = fs::read_to_string(mig_dir.join(f)).map_err(|e| e.to_string())?;
                conn.execute_batch(&format!("BEGIN;\n{}\nCOMMIT;", sql))
                    .map_err(|e| format!("Migration '{}' failed: {}", ver, e))?;
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs().to_string())
                    .unwrap_or_else(|_| "0".to_string());
                conn.execute(
                    "INSERT INTO _xiao_migrations (version, applied_at) VALUES (?1, ?2)",
                    [ver, &ts],
                )
                .map_err(|e| e.to_string())?;
                println!("Applied migration: {}", ver);
                count += 1;
            }
            if count == 0 {
                println!("All migrations are already up to date.");
            }
        }
        "down" => {
            if let Some(last_ver) = applied.last() {
                let down_file = mig_dir.join(format!("{}.down.sql", last_ver));
                let sql = fs::read_to_string(&down_file).map_err(|_| {
                    format!("Missing rollback file '{}'.", down_file.display())
                })?;
                conn.execute_batch(&format!("BEGIN;\n{}\nCOMMIT;", sql))
                    .map_err(|e| format!("Rollback '{}' failed: {}", last_ver, e))?;
                conn.execute("DELETE FROM _xiao_migrations WHERE version = ?1", [last_ver])
                    .map_err(|e| e.to_string())?;
                println!("Reverted migration: {}", last_ver);
            } else {
                println!("No applied migrations to revert.");
            }
        }
        _ => return Err("Unknown migrate command. Use: up, down, or status.".to_string()),
    }
    Ok(())
}

pub fn last_insert_rowid() -> Result<i64, String> {
    let guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
    match &*guard {
        DbBackend::Sqlite(conn) => Ok(conn.last_insert_rowid()),
        DbBackend::Postgres(_) => Ok(0),
        DbBackend::None => Err("No database is open.".to_string()),
    }
}

pub fn write_audit_log(
    id: &str,
    entity: &str,
    record_id: &str,
    action: &str,
    actor: &str,
    old_value: &str,
    new_value: &str,
    trace_id: &str,
    created_at: &str,
) -> Result<(), String> {
    let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
    match &mut *guard {
        DbBackend::None => Err("No database open".to_string()),
        DbBackend::Sqlite(conn) => {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS audit_logs (
                    id TEXT PRIMARY KEY,
                    entity TEXT NOT NULL,
                    record_id TEXT,
                    action TEXT NOT NULL,
                    actor TEXT NOT NULL,
                    old_value TEXT,
                    new_value TEXT,
                    trace_id TEXT,
                    created_at TEXT NOT NULL
                );",
            )
            .map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO audit_logs (id, entity, record_id, action, actor, old_value, new_value, trace_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                rusqlite::params![id, entity, record_id, action, actor, old_value, new_value, trace_id, created_at],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        DbBackend::Postgres(client) => {
            client
                .batch_execute(
                    "CREATE TABLE IF NOT EXISTS audit_logs (
                        id TEXT PRIMARY KEY,
                        entity TEXT NOT NULL,
                        record_id TEXT,
                        action TEXT NOT NULL,
                        actor TEXT NOT NULL,
                        old_value TEXT,
                        new_value TEXT,
                        trace_id TEXT,
                        created_at TEXT NOT NULL
                    );",
                )
                .map_err(|e| e.to_string())?;
            client
                .execute(
                    "INSERT INTO audit_logs (id, entity, record_id, action, actor, old_value, new_value, trace_id, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
                    &[&id, &entity, &record_id, &action, &actor, &old_value, &new_value, &trace_id, &created_at],
                )
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }
}

pub fn now_iso_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // Civil from days (Howard Hinnant algorithm)
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, m, d, hour, min, sec
    )
}

pub fn sync_schema(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if args.is_empty() {
        return Err("database.syncSchema(Entity1, ...) expects at least 1 entity class.".to_string());
    }
    let mut stmts: Vec<String> = Vec::new();
    for arg in args {
        let meta = match arg {
            Value::Obj(id) => match heap.get(*id) {
                Some(Obj::Class(c)) => c.entity_meta.clone().ok_or_else(|| {
                    format!("Class '{}' is not marked with @Entity or @Table.", c.name)
                })?,
                _ => return Err("database.syncSchema(...) expects entity classes.".to_string()),
            },
            _ => return Err("database.syncSchema(...) expects entity classes.".to_string()),
        };

        let mut col_defs: Vec<String> = Vec::new();
        let mut has_deleted_at = false;
        for f in &meta.fields {
            if f.column_name == "deleted_at" {
                has_deleted_at = true;
            }
            let mut def = if f.is_id && f.is_generated_uuid {
                format!("{} TEXT PRIMARY KEY", f.column_name)
            } else if f.is_id && f.is_auto_inc {
                format!("{} INTEGER PRIMARY KEY AUTOINCREMENT", f.column_name)
            } else if f.is_id {
                format!("{} {} PRIMARY KEY", f.column_name, f.sql_type)
            } else if f.is_unique {
                format!("{} {} UNIQUE", f.column_name, f.sql_type)
            } else {
                format!("{} {}", f.column_name, f.sql_type)
            };
            if !f.nullable && !f.is_id {
                def.push_str(" NOT NULL");
            }
            col_defs.push(def);
        }
        if meta.soft_delete && !has_deleted_at {
            col_defs.push("deleted_at TEXT".to_string());
        }
        stmts.push(format!(
            "CREATE TABLE IF NOT EXISTS {} ({})",
            meta.table_name,
            col_defs.join(", ")
        ));
        for f in &meta.fields {
            if f.is_index {
                stmts.push(format!(
                    "CREATE INDEX IF NOT EXISTS idx_{}_{} ON {} ({})",
                    meta.table_name, f.column_name, meta.table_name, f.column_name
                ));
            }
        }
        for rel in &meta.relations {
            if rel.kind == "ManyToMany" && !rel.key_or_table.is_empty() {
                let left_col = format!("{}_id", meta.table_name.trim_end_matches('s'));
                let right_col = format!("{}_id", rel.target_entity.to_lowercase());
                stmts.push(format!(
                    "CREATE TABLE IF NOT EXISTS {} (id INTEGER PRIMARY KEY AUTOINCREMENT, {} INTEGER NOT NULL, {} INTEGER NOT NULL)",
                    rel.key_or_table, left_col, right_col
                ));
            }
        }
    }

    let mut guard = db_lock().lock().map_err(|_| "Database lock error.".to_string())?;
    match &mut *guard {
        DbBackend::None => return Err("No database is open. Call database.open(\"xiao.db\") first.".to_string()),
        DbBackend::Sqlite(conn) => {
            for sql in stmts {
                conn.execute(&sql, [])
                    .map_err(|e| format!("Database error syncing schema: {}", e))?;
            }
        }
        DbBackend::Postgres(client) => {
            for sql in stmts {
                let pg_sql = sql.replace("INTEGER PRIMARY KEY AUTOINCREMENT", "SERIAL PRIMARY KEY");
                client
                    .execute(&pg_sql, &[])
                    .map_err(|e| format!("PostgreSQL error syncing schema: {}", e))?;
            }
        }
    }
    Ok(Value::Bool(true))
}
