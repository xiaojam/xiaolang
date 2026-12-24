use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, SystemTime};

use crate::lexer::Lexer;
use crate::parser::Parser;

fn collect_watched_files(dir: &Path, out: &mut HashMap<PathBuf, SystemTime>) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name == "target" || name == ".git" || name == "node_modules" {
                continue;
            }
        }
        if p.is_dir() {
            collect_watched_files(&p, out);
        } else if p.is_file() {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if ext == "jam"
                || ext == "yml"
                || ext == "yaml"
                || ext == "properties"
                || fname == ".env"
            {
                if let Ok(meta) = fs::metadata(&p) {
                    if let Ok(mtime) = meta.modified() {
                        out.insert(p, mtime);
                    }
                }
            }
        }
    }
}

fn quick_syntax_check(entry: &str) -> Result<(), String> {
    let src = fs::read_to_string(entry)
        .map_err(|e| format!("Could not read '{}': {}", entry, e))?;
    let mut lexer = Lexer::new(&src);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    let _ = parser.parse()?;
    Ok(())
}

fn spawn_child(entry: &str) -> Result<Child, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not locate xiao executable: {}", e))?;
    Command::new(exe)
        .arg("run")
        .arg(entry)
        .spawn()
        .map_err(|e| format!("Could not start dev server: {}", e))
}

pub fn run_dev(entry: &str) -> Result<(), String> {
    println!("[dev] Watching .jam and config files (entry: '{}')...", entry);
    if let Err(e) = quick_syntax_check(entry) {
        eprintln!("[dev] Syntax error in '{}': {}", entry, e);
    }

    let mut snapshot: HashMap<PathBuf, SystemTime> = HashMap::new();
    collect_watched_files(Path::new("."), &mut snapshot);

    let mut child = spawn_child(entry)?;

    loop {
        std::thread::sleep(Duration::from_millis(500));
        let mut current: HashMap<PathBuf, SystemTime> = HashMap::new();
        collect_watched_files(Path::new("."), &mut current);

        let changed = current
            .iter()
            .find(|(p, t)| snapshot.get(*p) != Some(*t))
            .map(|(p, _)| p.clone())
            .or_else(|| {
                snapshot
                    .keys()
                    .find(|p| !current.contains_key(*p))
                    .cloned()
            });

        if let Some(changed_path) = changed {
            snapshot = current;
            println!(
                "[dev] Change detected in '{}'. Checking syntax...",
                changed_path.display()
            );
            if let Err(e) = quick_syntax_check(entry) {
                eprintln!("[dev] Reload paused — syntax error:\n  {}", e);
                continue;
            }
            let _ = child.kill();
            let _ = child.wait();
            println!("[dev] Reloading '{}'...", entry);
            child = spawn_child(entry)?;
        }
    }
}
