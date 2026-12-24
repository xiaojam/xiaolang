use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SUPPORTED_WASM_LANGS: &[&str] = &[
    "rust", "go", "lua", "c", "cpp", "zig", "js", "ts", "as", "wasm",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkgSpec {
    pub key: String,
    pub git_url: String,
    pub version: Option<String>,
    pub install_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GetRequest {
    PureXiaolang(PkgSpec),
    WasmPlugin { lang: String, spec: PkgSpec },
}

pub fn parse_get_args(args: &[String]) -> Result<GetRequest, String> {
    if args.is_empty() {
        return Err(
            "Usage: xiao get <repo[@version]> or xiao get <lang> <repo[@version]>".to_string(),
        );
    }
    let first = args[0].trim();
    if args.len() >= 2 && is_supported_wasm_lang(first) {
        let lang = first.to_lowercase();
        let spec = parse_pkg_spec_with_root(&args[1], Path::new(".xiao_packages").join("wasm").join(&lang))?;
        return Ok(GetRequest::WasmPlugin { lang, spec });
    }
    if args.len() >= 2 && !first.contains('/') && !first.contains('.') {
        return Err(format!(
            "Unsupported language tag '{}'. Supported WASM plugin languages: {}.",
            first,
            SUPPORTED_WASM_LANGS.join(", ")
        ));
    }
    let spec = parse_pkg_spec(first)?;
    Ok(GetRequest::PureXiaolang(spec))
}

pub fn is_supported_wasm_lang(s: &str) -> bool {
    let lower = s.trim().to_lowercase();
    SUPPORTED_WASM_LANGS.contains(&lower.as_str())
}

pub fn parse_pkg_spec(raw: &str) -> Result<PkgSpec, String> {
    parse_pkg_spec_with_root(raw, PathBuf::from(".xiao_packages"))
}

pub fn parse_pkg_spec_with_root(raw: &str, root: PathBuf) -> Result<PkgSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Please provide a package repository, e.g. github.com/user/repo@v1.0.0".to_string());
    }
    let (base, version) = match trimmed.rsplit_once('@') {
        Some((b, v)) if !b.is_empty() && !v.is_empty() && !b.ends_with("://") => {
            (b.trim(), Some(v.trim().to_string()))
        }
        _ => (trimmed, None),
    };

    let no_proto = base
        .strip_prefix("https://")
        .or_else(|| base.strip_prefix("http://"))
        .unwrap_or(base);
    let clean_key = no_proto.trim_end_matches('/').trim_end_matches(".git");
    let parts: Vec<&str> = clean_key.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() < 3 {
        return Err(format!(
            "Invalid package '{}'. Expected format like 'github.com/user/repo' or 'https://github.com/user/repo'.",
            raw
        ));
    }

    let key = parts.join("/");
    let git_url = if base.starts_with("http://") || base.starts_with("https://") {
        if base.ends_with(".git") {
            base.to_string()
        } else {
            format!("{}.git", base.trim_end_matches('/'))
        }
    } else {
        format!("https://{}.git", key)
    };

    let mut install_dir = root;
    for seg in &parts {
        install_dir.push(seg);
    }

    Ok(PkgSpec {
        key,
        git_url,
        version,
        install_dir,
    })
}

pub fn add_from_args(args: &[String]) -> Result<String, String> {
    match parse_get_args(args)? {
        GetRequest::PureXiaolang(spec) => add_pure_package(&spec),
        GetRequest::WasmPlugin { lang, spec } => add_wasm_plugin(&lang, &spec),
    }
}

pub fn add_pure_package(spec: &PkgSpec) -> Result<String, String> {
    let staging = create_staging_dir()?;
    if let Err(e) = clone_into(&spec.git_url, spec.version.as_deref(), &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }

    if let Err(msg) = validate_pure_xiaolang_dir(&staging, &spec.key) {
        let _ = fs::remove_dir_all(&staging);
        return Err(msg);
    }

    let commit = resolve_commit(&staging).unwrap_or_else(|| "HEAD".to_string());
    move_staged_dir(&staging, &spec.install_dir)?;
    let ver_label = spec.version.clone().unwrap_or_else(|| "latest".to_string());

    let mut toml = read_toml_sections(Path::new("xiao.toml"));
    toml.dependencies.insert(spec.key.clone(), ver_label.clone());
    write_toml_sections(Path::new("xiao.toml"), &toml)?;

    let mut locks = read_lock_file(Path::new("xiao.lock"));
    locks.insert(spec.key.clone(), (ver_label.clone(), commit.clone()));
    write_lock_file(Path::new("xiao.lock"), &locks)?;

    Ok(format!(
        "Added Xiaolang package '{}' ({}, commit {}) into '{}'.",
        spec.key,
        ver_label,
        &commit[..commit.len().min(8)],
        spec.install_dir.display()
    ))
}

pub fn add_wasm_plugin(lang: &str, spec: &PkgSpec) -> Result<String, String> {
    let staging = create_staging_dir()?;
    if let Err(e) = clone_into(&spec.git_url, spec.version.as_deref(), &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }

    if find_first_file_with_ext(&staging, "wasm").is_none() {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "Cancelled: no prebuilt '.wasm' artifact was found in '{}' ({}). Build or publish a '.wasm' file in that repository first.",
            spec.key, lang
        ));
    }

    let commit = resolve_commit(&staging).unwrap_or_else(|| "HEAD".to_string());
    move_staged_dir(&staging, &spec.install_dir)?;
    let ver_label = spec.version.clone().unwrap_or_else(|| "latest".to_string());

    let mut toml = read_toml_sections(Path::new("xiao.toml"));
    toml.plugins
        .insert(spec.key.clone(), format!("{}@{}", lang, ver_label));
    write_toml_sections(Path::new("xiao.toml"), &toml)?;

    let mut locks = read_lock_file(Path::new("xiao.lock"));
    locks.insert(
        format!("wasm:{}:{}", lang, spec.key),
        (ver_label.clone(), commit.clone()),
    );
    write_lock_file(Path::new("xiao.lock"), &locks)?;

    Ok(format!(
        "Added {} WASM plugin '{}' ({}, commit {}) into '{}'.",
        lang,
        spec.key,
        ver_label,
        &commit[..commit.len().min(8)],
        spec.install_dir.display()
    ))
}

pub fn validate_pure_xiaolang_dir(dir: &Path, repo_key: &str) -> Result<(), String> {
    let has_toml = dir.join("xiao.toml").exists();
    let has_jam = find_first_file_with_ext(dir, "jam").is_some();
    if has_toml || has_jam {
        return Ok(());
    }
    let detected = detect_external_language(dir);
    Err(format!(
        "Cancelled: this repository is not a pure Xiaolang (.jam) package (detected: {}). To use it as a WASM plugin, run: xiao get {} {}",
        detected, detected, repo_key
    ))
}

pub fn detect_external_language(dir: &Path) -> &'static str {
    if dir.join("Cargo.toml").exists() {
        return "rust";
    }
    if dir.join("go.mod").exists() {
        return "go";
    }
    if dir.join("package.json").exists() {
        return "js";
    }
    if dir.join("pom.xml").exists()
        || dir.join("build.gradle").exists()
        || dir.join("build.gradle.kts").exists()
    {
        return "java";
    }
    if dir.join("pyproject.toml").exists()
        || dir.join("requirements.txt").exists()
        || dir.join("setup.py").exists()
    {
        return "python";
    }
    if find_first_file_with_ext(dir, "lua").is_some()
        || find_first_file_with_ext(dir, "rockspec").is_some()
    {
        return "lua";
    }
    if dir.join("CMakeLists.txt").exists() || find_first_file_with_ext(dir, "c").is_some() {
        return "c";
    }
    if find_first_file_with_ext(dir, "zig").is_some() {
        return "zig";
    }
    "wasm"
}

fn find_first_file_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        if path.is_dir() {
            if let Some(found) = find_first_file_with_ext(&path, ext) {
                return Some(found);
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some(ext) {
            return Some(path);
        }
    }
    None
}

pub fn install_all() -> Result<String, String> {
    let toml = read_toml_sections(Path::new("xiao.toml"));
    if toml.dependencies.is_empty() && toml.plugins.is_empty() {
        return Ok("No dependencies or plugins found in xiao.toml.".to_string());
    }
    let mut installed = 0usize;
    let mut skipped = 0usize;

    for (key, ver) in &toml.dependencies {
        let raw = if ver == "latest" || ver.is_empty() {
            key.clone()
        } else {
            format!("{}@{}", key, ver)
        };
        let spec = parse_pkg_spec(&raw)?;
        if spec.install_dir.exists() {
            skipped += 1;
            continue;
        }
        add_pure_package(&spec)?;
        installed += 1;
    }

    for (key, val) in &toml.plugins {
        let (lang, ver) = match val.split_once('@') {
            Some((l, v)) => (l.trim(), v.trim()),
            None => ("wasm", val.trim()),
        };
        let raw = if ver == "latest" || ver.is_empty() {
            key.clone()
        } else {
            format!("{}@{}", key, ver)
        };
        let spec = parse_pkg_spec_with_root(&raw, Path::new(".xiao_packages").join("wasm").join(lang))?;
        if spec.install_dir.exists() {
            skipped += 1;
            continue;
        }
        add_wasm_plugin(lang, &spec)?;
        installed += 1;
    }

    Ok(format!(
        "Install complete: {} installed, {} already present.",
        installed, skipped
    ))
}

pub fn remove_package(raw_spec: &str) -> Result<String, String> {
    let spec = parse_pkg_spec(raw_spec)?;
    if spec.install_dir.exists() {
        fs::remove_dir_all(&spec.install_dir)
            .map_err(|e| format!("Failed removing '{}': {}", spec.install_dir.display(), e))?;
    }
    for lang in SUPPORTED_WASM_LANGS {
        let mut wasm_dir = Path::new(".xiao_packages").join("wasm").join(lang);
        for seg in spec.key.split('/') {
            wasm_dir.push(seg);
        }
        if wasm_dir.exists() {
            let _ = fs::remove_dir_all(&wasm_dir);
        }
    }

    let mut toml = read_toml_sections(Path::new("xiao.toml"));
    toml.dependencies.remove(&spec.key);
    toml.plugins.remove(&spec.key);
    if Path::new("xiao.toml").exists() {
        write_toml_sections(Path::new("xiao.toml"), &toml)?;
    }

    let mut locks = read_lock_file(Path::new("xiao.lock"));
    locks.remove(&spec.key);
    let wasm_keys: Vec<String> = locks
        .keys()
        .filter(|k| k.ends_with(&format!(":{}", spec.key)))
        .cloned()
        .collect();
    for wk in wasm_keys {
        locks.remove(&wk);
    }
    if Path::new("xiao.lock").exists() {
        write_lock_file(Path::new("xiao.lock"), &locks)?;
    }

    Ok(format!("Removed package '{}'.", spec.key))
}

fn create_staging_dir() -> Result<PathBuf, String> {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = Path::new(".xiao_packages").join(format!(".staging_{}_{}", pid, nanos));
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating staging folder '{}': {}", dir.display(), e))?;
    Ok(dir)
}

fn move_staged_dir(staging: &Path, target: &Path) -> Result<(), String> {
    if target.exists() {
        let _ = fs::remove_dir_all(target);
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating '{}': {}", parent.display(), e))?;
    }
    fs::rename(staging, target)
        .map_err(|e| format!("Failed moving staged package to '{}': {}", target.display(), e))
}

fn clone_into(git_url: &str, version: Option<&str>, dest: &Path) -> Result<(), String> {
    let mut cmd = Command::new("git");
    cmd.arg("clone").arg("--depth").arg("1");
    if let Some(ver) = version {
        cmd.arg("--branch").arg(ver);
    }
    cmd.arg(git_url).arg(dest);

    let out = cmd
        .output()
        .map_err(|e| format!("Failed running git clone (is git installed?): {}", e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Failed cloning '{}' ({}): {}",
            git_url,
            version.unwrap_or("default branch"),
            stderr.trim()
        ));
    }
    Ok(())
}

fn resolve_commit(dir: &Path) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .arg("rev-parse")
        .arg("HEAD")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[derive(Debug, Default, Clone)]
pub struct TomlManifest {
    pub dependencies: BTreeMap<String, String>,
    pub plugins: BTreeMap<String, String>,
}

pub fn read_toml_sections(path: &Path) -> TomlManifest {
    let mut manifest = TomlManifest::default();
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return manifest,
    };
    let mut section = String::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.to_string();
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().trim_matches('"').to_string();
            let val = v.trim().trim_matches('"').to_string();
            if key.is_empty() {
                continue;
            }
            if section == "[dependencies]" {
                manifest.dependencies.insert(key, val);
            } else if section == "[plugins]" {
                manifest.plugins.insert(key, val);
            }
        }
    }
    manifest
}

pub fn write_toml_sections(path: &Path, manifest: &TomlManifest) -> Result<(), String> {
    let existing = fs::read_to_string(path).unwrap_or_else(|_| {
        "[package]\nname = \"xiaolang-app\"\nversion = \"0.1.0\"\nentry = \"xiao.jam\"\n".to_string()
    });
    let mut kept_lines = Vec::new();
    let mut skip_section = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            skip_section = trimmed == "[dependencies]" || trimmed == "[plugins]";
            if skip_section {
                continue;
            }
        }
        if !skip_section {
            kept_lines.push(line.to_string());
        }
    }
    let mut out = kept_lines.join("\n").trim_end().to_string();
    if !manifest.dependencies.is_empty() {
        out.push_str("\n\n[dependencies]\n");
        for (k, v) in &manifest.dependencies {
            out.push_str(&format!("\"{}\" = \"{}\"\n", k, v));
        }
    }
    if !manifest.plugins.is_empty() {
        out.push_str("\n\n[plugins]\n");
        for (k, v) in &manifest.plugins {
            out.push_str(&format!("\"{}\" = \"{}\"\n", k, v));
        }
    }
    out.push('\n');
    fs::write(path, out).map_err(|e| format!("Failed writing '{}': {}", path.display(), e))
}

pub fn read_lock_file(path: &Path) -> BTreeMap<String, (String, String)> {
    let mut locks = BTreeMap::new();
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return locks,
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split('|').collect();
        if parts.len() == 3 {
            locks.insert(
                parts[0].trim().to_string(),
                (parts[1].trim().to_string(), parts[2].trim().to_string()),
            );
        }
    }
    locks
}

pub fn write_lock_file(
    path: &Path,
    locks: &BTreeMap<String, (String, String)>,
) -> Result<(), String> {
    let mut out = String::from("# Xiaolang lockfile — auto-generated\n");
    for (k, (ver, commit)) in locks {
        out.push_str(&format!("{} | {} | {}\n", k, ver, commit));
    }
    fs::write(path, out).map_err(|e| format!("Failed writing '{}': {}", path.display(), e))
}

pub fn resolve_import_path(raw_path: &str) -> String {
    resolve_import_path_in_base(Path::new("."), raw_path)
}

pub fn resolve_import_path_in_base(base_dir: &Path, raw_path: &str) -> String {
    let direct = base_dir.join(raw_path);
    if direct.exists() && direct.is_file() {
        return direct.to_string_lossy().to_string();
    }

    let clean = raw_path
        .strip_prefix("https://")
        .or_else(|| raw_path.strip_prefix("http://"))
        .unwrap_or(raw_path)
        .split('@')
        .next()
        .unwrap_or(raw_path)
        .trim_end_matches('/');

    let pkg_dir = base_dir.join(".xiao_packages").join(clean);
    if pkg_dir.exists() && pkg_dir.is_dir() {
        let toml_path = pkg_dir.join("xiao.toml");
        if let Ok(toml) = fs::read_to_string(&toml_path) {
            for line in toml.lines() {
                let t = line.trim();
                if let Some((k, v)) = t.split_once('=') {
                    let key = k.trim();
                    if key == "main" || key == "entry" {
                        let entry = v.trim().trim_matches('"');
                        let candidate = pkg_dir.join(entry);
                        if candidate.exists() {
                            return candidate.to_string_lossy().to_string();
                        }
                    }
                }
            }
        }
        for fallback in ["mod.jam", "index.jam"] {
            let candidate = pkg_dir.join(fallback);
            if candidate.exists() {
                return candidate.to_string_lossy().to_string();
            }
        }
    }

    raw_path.to_string()
}

pub fn resolve_plugin_path_in_base(base_dir: &Path, raw_path: &str) -> String {
    let direct = base_dir.join(raw_path);
    if direct.exists() && direct.is_file() {
        return direct.to_string_lossy().to_string();
    }
    let clean = raw_path
        .strip_prefix("https://")
        .or_else(|| raw_path.strip_prefix("http://"))
        .unwrap_or(raw_path)
        .split('@')
        .next()
        .unwrap_or(raw_path)
        .trim_end_matches('/');
    for lang in SUPPORTED_WASM_LANGS {
        let pkg_dir = base_dir.join(".xiao_packages").join("wasm").join(lang).join(clean);
        if pkg_dir.exists() && pkg_dir.is_dir() {
            if let Some(wasm_file) = find_first_file_with_ext(&pkg_dir, "wasm") {
                return wasm_file.to_string_lossy().to_string();
            }
        }
    }
    raw_path.to_string()
}

pub fn resolve_plugin_path(raw_path: &str) -> String {
    resolve_plugin_path_in_base(Path::new("."), raw_path)
}
