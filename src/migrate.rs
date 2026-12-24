use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use rusqlite::Connection;

use crate::auth;
use crate::gc::GcHeap;
use crate::json;
use crate::object::{Obj, Value};

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = auth::sha256(bytes);
    let mut s = String::with_capacity(64);
    for b in digest {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn find_migration_dir() -> Option<&'static str> {
    if Path::new("resources/db/migrations").exists() {
        Some("resources/db/migrations")
    } else if Path::new("migrations").exists() {
        Some("migrations")
    } else {
        None
    }
}

fn parse_version_prefix(filename: &str) -> (u64, String) {
    if let Some(rest) = filename.strip_prefix('V').or_else(|| filename.strip_prefix('v')) {
        if let Some((ver_str, _)) = rest.split_once("__") {
            let num = ver_str.replace('.', "").parse::<u64>().unwrap_or(0);
            return (num, format!("V{}", ver_str));
        }
    }
    let ver = filename
        .trim_end_matches(".up.sql")
        .trim_end_matches(".sql")
        .to_string();
    let digits: String = ver.chars().filter(|c| c.is_ascii_digit()).collect();
    let num = digits.parse::<u64>().unwrap_or(0);
    (num, ver)
}

fn collect_migrations(dir: &str) -> Result<Vec<(String, String, String)>, String> {
    let changelog = Path::new(dir).join("changelog.json");
    if changelog.exists() {
        let raw = fs::read_to_string(&changelog)
            .map_err(|e| format!("Could not read '{}': {}", changelog.display(), e))?;
        let mut heap = GcHeap::new();
        let val = json::parse_json(&mut heap, &raw)?;
        let mut out = Vec::new();
        if let Value::Obj(lid) = val {
            if let Some(Obj::List(items)) = heap.get(lid).cloned() {
                for item in items {
                    if let Value::Obj(rid) = item {
                        if let Some(Obj::Record(m)) = heap.get(rid) {
                            let ver = m.get("version").map(|v| v.display(&heap)).unwrap_or_default();
                            let file = m.get("file").map(|v| v.display(&heap)).unwrap_or_default();
                            if !ver.is_empty() && !file.is_empty() {
                                let sql = fs::read_to_string(Path::new(dir).join(&file))
                                    .map_err(|e| format!("Could not read migration '{}': {}", file, e))?;
                                out.push((ver, file, sql));
                            }
                        }
                    }
                }
            }
        }
        return Ok(out);
    }

    let mut entries: Vec<(u64, String, String, String)> = Vec::new();
    let rd = fs::read_dir(dir).map_err(|e| format!("Could not read '{}': {}", dir, e))?;
    for entry in rd.flatten() {
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname.ends_with(".down.sql") || !fname.ends_with(".sql") {
            continue;
        }
        let (order, ver) = parse_version_prefix(&fname);
        let sql = fs::read_to_string(entry.path())
            .map_err(|e| format!("Could not read migration '{}': {}", fname, e))?;
        entries.push((order, ver, fname, sql));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    Ok(entries.into_iter().map(|(_, v, f, s)| (v, f, s)).collect())
}

pub fn run_migrations(cmd: &str, db_path: &str) -> Result<(), String> {
    let dir = match find_migration_dir() {
        Some(d) => d,
        None => {
            println!("No migrations directory found (checked resources/db/migrations and migrations).");
            return Ok(());
        }
    };

    let conn = Connection::open(db_path)
        .map_err(|e| format!("Could not open database '{}': {}", db_path, e))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_history (
            version TEXT PRIMARY KEY,
            filename TEXT NOT NULL,
            checksum TEXT NOT NULL,
            applied_at TEXT NOT NULL,
            execution_ms INTEGER NOT NULL
        );",
    )
    .map_err(|e| format!("Could not initialize schema_history: {}", e))?;

    let mut applied: HashMap<String, (String, String)> = HashMap::new();
    let mut applied_order: Vec<String> = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT version, filename, checksum FROM schema_history ORDER BY rowid ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            applied_order.push(r.0.clone());
            applied.insert(r.0, (r.1, r.2));
        }
    }

    let migrations = collect_migrations(dir)?;

    match cmd {
        "status" => {
            println!("{:<18} {:<32} {}", "VERSION", "FILE", "STATUS");
            for (ver, fname, sql) in &migrations {
                let sum = hex_sha256(sql.as_bytes());
                let status = match applied.get(ver) {
                    Some((_, stored_sum)) if stored_sum == &sum => "APPLIED",
                    Some(_) => "CHECKSUM_MISMATCH",
                    None => "PENDING",
                };
                println!("{:<18} {:<32} {}", ver, fname, status);
            }
        }
        "up" => {
            let mut count = 0usize;
            for (ver, fname, sql) in &migrations {
                let sum = hex_sha256(sql.as_bytes());
                if let Some((_, stored_sum)) = applied.get(ver) {
                    if stored_sum != &sum {
                        return Err(format!(
                            "Migration checksum mismatch for '{}' ({}): expected {}, got {}. File was modified after being applied.",
                            fname, ver, stored_sum, sum
                        ));
                    }
                    continue;
                }
                let started = Instant::now();
                conn.execute_batch(&format!("BEGIN;\n{}\nCOMMIT;", sql))
                    .map_err(|e| format!("Migration '{}' ({}) failed: {}", fname, ver, e))?;
                let exec_ms = started.elapsed().as_millis() as i64;
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs().to_string())
                    .unwrap_or_else(|_| "0".to_string());
                conn.execute(
                    "INSERT INTO schema_history (version, filename, checksum, applied_at, execution_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![ver, fname, sum, ts, exec_ms],
                )
                .map_err(|e| e.to_string())?;
                println!("Applied migration {} ({}) in {}ms", ver, fname, exec_ms);
                count += 1;
            }
            if count == 0 {
                println!("Schema is up to date.");
            }
        }
        "down" => {
            if let Some(last_ver) = applied_order.last() {
                let down_file = Path::new(dir).join(format!("{}.down.sql", last_ver));
                let sql = fs::read_to_string(&down_file).map_err(|_| {
                    format!("Missing rollback file '{}'.", down_file.display())
                })?;
                conn.execute_batch(&format!("BEGIN;\n{}\nCOMMIT;", sql))
                    .map_err(|e| format!("Rollback '{}' failed: {}", last_ver, e))?;
                conn.execute("DELETE FROM schema_history WHERE version = ?1", [last_ver])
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

pub fn run_on_startup() -> Result<(), String> {
    let db_path = crate::config::get("database.url")
        .or_else(|| crate::config::get("DATABASE_URL"))
        .unwrap_or_else(|| "xiao.db".to_string());
    run_migrations("up", &db_path)
}
