mod ast;
mod audit;
mod auth;
mod cache;
mod chunk;
mod compiler;
mod config;
mod cron;
mod db;
mod dev;
mod env;
mod gc;
mod http_client;
mod http_runtime;
mod jit;
mod json;
mod lexer;
mod lint;
mod log;
mod lsp;
mod metrics;
mod migrate;
mod mq;
mod nosql;
mod object;
mod openapi;
mod parser;
mod pkg;
mod plugin;
mod repl;
mod report;
mod resources;
mod stdlib;
mod storage;
mod test_runner;
mod token;
mod typecheck;
mod validate;
mod vm;
mod workflow;
mod ws;

#[cfg(test)]
mod tests;

use std::env as std_env;
use std::fs;
use std::path::Path;
use std::process;

use compiler::Compiler;
use lexer::Lexer;
use parser::Parser;
use typecheck::TypeChecker;
use vm::VM;

#[cfg(feature = "fast-alloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const VERSION: &str = env!("CARGO_PKG_VERSION");

const BUNDLE_MAGIC: &[u8; 8] = b"XIAOBUND";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliParsed {
    pub command: String,
    pub profile: Option<String>,
    pub env_vars: Vec<(String, String)>,
    pub port: Option<u16>,
    pub positional: Vec<String>,
}

pub fn normalize_command(raw: &str) -> String {
    match raw {
        "version" | "-v" | "--version" => "version",
        "help" | "-h" | "--help" => "help",
        "format" | "fmt" | "-f" => "format",
        "list" | "tree" | "-l" => "list",
        "update" | "-u" => "update",
        "clean" | "-c" => "clean",
        "check" | "-k" => "check",
        "test" | "-t" => "test",
        "lint" | "-n" => "lint",
        "build" | "-b" => "build",
        "dev" | "-d" => "dev",
        "run" | "-r" => "run",
        "doctor" | "-o" => "doctor",
        "install" | "-i" => "install",
        other => other,
    }
    .to_string()
}

pub fn parse_cli_flags(args_after_bin: &[String]) -> Result<CliParsed, String> {
    if args_after_bin.is_empty() {
        return Err("Missing command.".to_string());
    }
    let command = normalize_command(&args_after_bin[0]);
    let mut profile: Option<String> = None;
    let mut env_vars: Vec<(String, String)> = Vec::new();
    let mut port: Option<u16> = None;
    let mut positional: Vec<String> = Vec::new();

    let mut i = 1usize;
    while i < args_after_bin.len() {
        let a = &args_after_bin[i];
        if a == "--profile" || a == "-p" {
            let val = args_after_bin
                .get(i + 1)
                .ok_or_else(|| format!("Expected profile name after '{}'.", a))?;
            profile = Some(val.clone());
            i += 2;
        } else if let Some(val) = a.strip_prefix("--profile=") {
            profile = Some(val.to_string());
            i += 1;
        } else if a == "--env" || a == "-e" {
            let pair = args_after_bin
                .get(i + 1)
                .ok_or_else(|| format!("Expected KEY=VALUE after '{}'.", a))?;
            let (k, v) = pair
                .split_once('=')
                .ok_or_else(|| format!("Invalid '{}' value '{}'. Expected KEY=VALUE.", a, pair))?;
            env_vars.push((k.trim().to_string(), v.to_string()));
            i += 2;
        } else if let Some(pair) = a.strip_prefix("--env=") {
            let (k, v) = pair
                .split_once('=')
                .ok_or_else(|| format!("Invalid '--env' value '{}'. Expected KEY=VALUE.", pair))?;
            env_vars.push((k.trim().to_string(), v.to_string()));
            i += 1;
        } else if a == "--port" {
            let val = args_after_bin
                .get(i + 1)
                .ok_or_else(|| "Expected port number after '--port'.".to_string())?;
            let parsed_port = val
                .parse::<u16>()
                .map_err(|_| format!("Invalid port '{}'. Expected a number between 1 and 65535.", val))?;
            port = Some(parsed_port);
            i += 2;
        } else if let Some(val) = a.strip_prefix("--port=") {
            let parsed_port = val
                .parse::<u16>()
                .map_err(|_| format!("Invalid port '{}'. Expected a number between 1 and 65535.", val))?;
            port = Some(parsed_port);
            i += 1;
        } else {
            positional.push(a.clone());
            i += 1;
        }
    }

    Ok(CliParsed {
        command,
        profile,
        env_vars,
        port,
        positional,
    })
}

fn main() {
    if let Some(code) = try_run_bundled_exe() {
        process::exit(code);
    }
    let raw_args: Vec<String> = std_env::args().collect();
    if raw_args.len() < 2 {
        interactive_welcome();
        return;
    }

    let parsed = match parse_cli_flags(&raw_args[1..]) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("CLI error: {}", e);
            process::exit(1);
        }
    };
    config::set_cli_overrides(parsed.profile.clone(), parsed.env_vars.clone(), parsed.port);

    match parsed.command.as_str() {
        "version" => {
            println!("Xiaolang v{}", VERSION);
        }
        "help" => {
            print_usage();
        }
        "check" => {
            let path = parsed.positional.first().cloned().unwrap_or_else(|| {
                eprintln!("Usage: xiao check <file.jam>");
                process::exit(1);
            });
            let source = read_source(&path);
            match compile_source(&source) {
                Ok(_) => println!("OK: '{}' compiled with 0 errors.", path),
                Err(e) => {
                    eprintln!("{}: {}", path, e);
                    process::exit(1);
                }
            }
        }
        "run" => {
            let path = parsed.positional.first().cloned().unwrap_or_else(|| {
                eprintln!("Usage: xiao run <file.jam>");
                process::exit(1);
            });
            let loaded_cfg = config::load_all();
            println!(
                "Xiaolang v{} running '{}' ({} config settings loaded)",
                VERSION,
                path,
                loaded_cfg
            );
            if config::get("database.migrate.auto").as_deref() == Some("true") {
                if let Err(e) = migrate::run_on_startup() {
                    eprintln!("Startup migration error: {}", e);
                    process::exit(1);
                }
            }
            let source = read_source(&path);
            let func = match compile_with_cache(&path, &source) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("{}: {}", path, e);
                    process::exit(1);
                }
            };
            let mut vm = VM::new(&path);
            if let Err(e) = vm.interpret(func) {
                eprintln!("{}", e);
                process::exit(1);
            }
        }
        "test" => {
            let path = parsed.positional.first().cloned().unwrap_or_else(|| {
                eprintln!("Usage: xiao test <file.jam>");
                process::exit(1);
            });
            let _ = config::load_all();
            let source = read_source(&path);
            let func = match compile_with_cache(&path, &source) {
                Ok(f) => f,
                Err(e) => {
                    eprintln!("{}: {}", path, e);
                    process::exit(1);
                }
            };
            let mut vm = VM::new(&path);
            vm.test_mode = true;
            if let Err(e) = vm.interpret(func) {
                eprintln!("{}", e);
                process::exit(1);
            }
            println!(
                "\nTest Summary: Passed: {}, Failed: {}",
                vm.test_passed, vm.test_failed
            );
            if vm.test_failed > 0 {
                process::exit(1);
            }
        }
        "format" => {
            let path = parsed.positional.first().cloned().unwrap_or_else(|| {
                eprintln!("Usage: xiao format <file.jam>");
                process::exit(1);
            });
            let source = read_source(&path);
            let formatted = format_jam(&source);
            if let Err(e) = fs::write(&path, formatted) {
                eprintln!("Failed writing '{}': {}", path, e);
                process::exit(1);
            }
            println!("Formatted '{}'.", path);
        }
        "list" => {
            run_list_command();
        }
        "update" => {
            match pkg::install_all() {
                Ok(msg) => println!("{}", msg),
                Err(e) => {
                    eprintln!("Update error: {}", e);
                    process::exit(1);
                }
            }
        }
        "clean" => {
            run_clean_command(&parsed.positional);
        }
        "doctor" => {
            run_doctor_command();
        }
        "init" => {
            if parsed.positional.is_empty() {
                eprintln!("Usage: xiao init <project-name> [--template <basic|rest-api|redis-api|worker|microservice>]");
                process::exit(1);
            }
            let mut template = "basic";
            if parsed.positional.len() >= 3 && parsed.positional[1] == "--template" {
                template = parsed.positional[2].as_str();
            } else if parsed.positional.len() >= 2 && parsed.positional[1].starts_with("--template=") {
                template = &parsed.positional[1]["--template=".len()..];
            }
            init_project(&parsed.positional[0], template);
        }
        "migrate" => {
            if parsed.positional.is_empty() {
                eprintln!("Usage: xiao migrate <up|down|status> [dbPath]");
                process::exit(1);
            }
            let db_path = parsed.positional.get(1).map(|s| s.as_str()).unwrap_or("xiao.db");
            if let Err(e) = migrate::run_migrations(&parsed.positional[0], db_path) {
                eprintln!("Migration error: {}", e);
                process::exit(1);
            }
        }
        "dockerfile" => {
            generate_dockerfile();
        }
        "lint" => {
            let target = parsed.positional.first().map(|s| s.as_str()).unwrap_or(".");
            match lint::run_lint(target) {
                Ok(0) => {}
                Ok(_) => process::exit(1),
                Err(e) => {
                    eprintln!("Lint error: {}", e);
                    process::exit(1);
                }
            }
        }
        "dev" => {
            let entry = parsed.positional.first().map(|s| s.as_str()).unwrap_or("xiao.jam");
            if let Err(e) = dev::run_dev(entry) {
                eprintln!("Dev server error: {}", e);
                process::exit(1);
            }
        }
        "build" => {
            let mut native = false;
            let mut bundle = false;
            let mut entry: Option<&str> = None;
            for arg in &parsed.positional {
                if arg == "--native" {
                    native = true;
                } else if arg == "--bundle" {
                    bundle = true;
                } else if entry.is_none() {
                    entry = Some(arg.as_str());
                }
            }
            let entry_path = entry.unwrap_or("xiao.jam");
            if bundle {
                match build_bundled_executable(entry_path) {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => {
                        eprintln!("Bundle error: {}", e);
                        process::exit(1);
                    }
                }
            } else if native {
                match jit::build_native_artifact(entry_path, None) {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => {
                        eprintln!("Build error: {}", e);
                        process::exit(1);
                    }
                }
            } else {
                let source = read_source(entry_path);
                match compile_with_cache(entry_path, &source) {
                    Ok(_) => println!("Compiled '{}.jamc' bytecode cache.", entry_path),
                    Err(e) => {
                        eprintln!("{}: {}", entry_path, e);
                        process::exit(1);
                    }
                }
            }
        }
        "lsp" => {
            lsp::run_lsp();
        }
        "repl" => {
            repl::run_repl();
        }
        "setup" | "install-self" => {
            match install_self() {
                Ok(msg) => println!("{}", msg),
                Err(e) => {
                    eprintln!("Setup error: {}", e);
                    process::exit(1);
                }
            }
        }
        "uninstall" => {
            match uninstall_self() {
                Ok(msg) => println!("{}", msg),
                Err(e) => {
                    eprintln!("Uninstall error: {}", e);
                    process::exit(1);
                }
            }
        }
        "add" | "get" => {
            match pkg::add_from_args(&parsed.positional) {
                Ok(msg) => println!("{}", msg),
                Err(e) => {
                    eprintln!("Package error: {}", e);
                    process::exit(1);
                }
            }
        }
        "install" => {
            match pkg::install_all() {
                Ok(msg) => println!("{}", msg),
                Err(e) => {
                    eprintln!("Package install error: {}", e);
                    process::exit(1);
                }
            }
        }
        "remove" => {
            let spec = parsed.positional.first().map(|s| s.as_str()).unwrap_or("");
            match pkg::remove_package(spec) {
                Ok(msg) => println!("{}", msg),
                Err(e) => {
                    eprintln!("Package remove error: {}", e);
                    process::exit(1);
                }
            }
        }
        _ => {
            print_usage();
            process::exit(1);
        }
    }
}

fn compile_source(source: &str) -> Result<std::rc::Rc<chunk::FunctionData>, String> {
    let mut lexer = Lexer::new(source);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    let ast = parser.parse()?;
    TypeChecker::check(&ast)?;
    Compiler::compile(&ast)
}

fn compile_with_cache(
    path: &str,
    source: &str,
) -> Result<std::rc::Rc<chunk::FunctionData>, String> {
    let hash = chunk::Chunk::source_hash(source);
    let jamc_path = format!("{}.jamc", path);
    if let Ok(bytes) = fs::read(&jamc_path) {
        if let Some(chunk) = chunk::Chunk::deserialize_jamc(&bytes, hash) {
            return Ok(std::rc::Rc::new(chunk::FunctionData {
                name: "<script>".to_string(),
                min_arity: 0,
                arity: 0,
                is_variadic: false,
                upvalues: Vec::new(),
                chunk,
            }));
        }
    }
    let fn_data = compile_source(source)?;
    let _ = fs::write(&jamc_path, fn_data.chunk.serialize_jamc(hash));
    Ok(fn_data)
}

fn try_run_bundled_exe() -> Option<i32> {
    let exe_path = std_env::current_exe().ok()?;
    let bytes = fs::read(&exe_path).ok()?;
    if bytes.len() < 16 || &bytes[bytes.len() - 8..] != BUNDLE_MAGIC {
        return None;
    }
    let len_bytes: [u8; 8] = bytes[bytes.len() - 16..bytes.len() - 8].try_into().ok()?;
    let payload_len = u64::from_le_bytes(len_bytes) as usize;
    let payload_start = bytes.len().checked_sub(16 + payload_len)?;
    let payload = &bytes[payload_start..payload_start + payload_len];
    if payload.len() < 16 {
        return Some(1);
    }
    let stored_hash = u64::from_le_bytes(payload[8..16].try_into().ok()?);
    let chunk = chunk::Chunk::deserialize_jamc(payload, stored_hash)?;
    let _ = config::load_all();
    let func = std::rc::Rc::new(chunk::FunctionData {
        name: "<bundled>".to_string(),
        min_arity: 0,
        arity: 0,
        is_variadic: false,
        upvalues: Vec::new(),
        chunk,
    });
    let mut vm = VM::new("<bundled>");
    if let Err(e) = vm.interpret(func) {
        eprintln!("{}", e);
        return Some(1);
    }
    Some(0)
}

fn build_bundled_executable(entry_path: &str) -> Result<String, String> {
    let source = read_source(entry_path);
    let fn_data = compile_source(&source)?;
    let hash = chunk::Chunk::source_hash(&source);
    let jamc_bytes = fn_data.chunk.serialize_jamc(hash);

    let exe_path = std_env::current_exe()
        .map_err(|e| format!("Could not locate xiao executable: {}", e))?;
    let mut out_bytes = fs::read(&exe_path)
        .map_err(|e| format!("Could not read xiao executable: {}", e))?;

    // Strip any existing bundle footer if run from an already-bundled binary
    if out_bytes.len() >= 16 && &out_bytes[out_bytes.len() - 8..] == BUNDLE_MAGIC {
        if let Ok(len_bytes) = out_bytes[out_bytes.len() - 16..out_bytes.len() - 8].try_into() {
            let prev_len = u64::from_le_bytes(len_bytes) as usize;
            if let Some(orig_len) = out_bytes.len().checked_sub(16 + prev_len) {
                out_bytes.truncate(orig_len);
            }
        }
    }

    out_bytes.extend_from_slice(&jamc_bytes);
    out_bytes.extend_from_slice(&(jamc_bytes.len() as u64).to_le_bytes());
    out_bytes.extend_from_slice(BUNDLE_MAGIC);

    let stem = Path::new(entry_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    let target = if cfg!(windows) {
        format!("{}.exe", stem)
    } else {
        stem.to_string()
    };
    fs::write(&target, &out_bytes)
        .map_err(|e| format!("Failed writing bundled executable '{}': {}", target, e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&target) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&target, perms);
        }
    }

    Ok(format!(
        "Built standalone executable '{}' ({} bytes, includes {} bytes bytecode).",
        target,
        out_bytes.len(),
        jamc_bytes.len()
    ))
}

fn init_project(name: &str, template: &str) {
    let dir = Path::new(name);
    if dir.exists() {
        eprintln!("Error: folder '{}' already exists.", name);
        process::exit(1);
    }

    let valid = ["basic", "rest-api", "redis-api", "worker", "microservice"];
    if !valid.contains(&template) {
        eprintln!(
            "Unknown template '{}'. Available templates: {}",
            template,
            valid.join(", ")
        );
        process::exit(1);
    }

    if let Err(e) = fs::create_dir_all(dir) {
        eprintln!("Failed creating folder '{}': {}", name, e);
        process::exit(1);
    }

    let xiao_toml = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nentry = \"xiao.jam\"\ntemplate = \"{}\"\nxiaolang = \"{}\"\n",
        name, template, VERSION
    );
    let gitignore = "target/\n*.db\n*.db-journal\n*.db-wal\n.env\n.DS_Store\n*:Zone.Identifier\n";
    let env_example = concat!(
        "# Port where the server listens\n",
        "PORT=8080\n\n",
        "# Local SQLite path or Postgres URL\n",
        "DATABASE_PATH=xiao.db\n\n",
        "# Redis connection URL\n",
        "REDIS_URL=redis://127.0.0.1:6379\n\n",
        "# Secret key for JWT signing\n",
        "SECRET_KEY=change-me-in-production\n",
    );

    let mut files: Vec<(std::path::PathBuf, String)> = vec![
        (dir.join("xiao.toml"), xiao_toml),
        (dir.join(".gitignore"), gitignore.to_string()),
        (dir.join(".env.example"), env_example.to_string()),
        (dir.join(".env"), env_example.to_string()),
    ];

    match template {
        "basic" => {
            let main_jam = r#"// Basic Xiaolang Web App
fixed port = toNumber(settings.get("PORT", "8080"))

@Get("/hello")
function sayHello(req) {
    return toJson({ message: "Hello from Xiaolang!", status: "ok" }, 200)
}

show("Listening on http://localhost:${port}/hello")
server.listen(port)
"#;
            files.push((dir.join("xiao.jam"), main_jam.to_string()));
        }
        "rest-api" | "redis-api" | "microservice" => {
            for sub in [
                "config",
                "src/controllers",
                "src/services",
                "src/repositories",
                "src/entities",
                "src/dtos",
                "src/mappers",
                "src/middleware",
                "migrations",
                "resources/templates",
                "resources/static",
                "resources/db/migrations",
                "resources/messages",
                "resources/data",
                "deploy",
                "tests",
            ] {
                let _ = fs::create_dir_all(dir.join(sub));
            }

            let app_yml = format!(
                "app:\n  name: {}\n  env: dev\nserver:\n  port: ${{PORT:8080}}\ndatabase:\n  url: ${{DATABASE_URL:xiao.db}}\n  migrate:\n    auto: true\nsecurity:\n  jwtSecret: ${{SECRET_KEY:dev-secret-change-me}}\n",
                name
            );
            let app_dev_yml = "log:\n  level: debug\ncache:\n  url: memory://local\n";
            let app_prod_yml = "app:\n  env: production\nlog:\n  level: info\nserver:\n  port: ${PORT:8080}\n";

            let entity_jam = r#"@Entity
@Table("users")
@SoftDelete
@Data
@EmptyConstructor
export class User {
    @Id
    @GeneratedUuid
    set id: text

    @NotBlank
    set name: text

    @Column({ name: "email", creatable: true, updatable: false, nullable: false })
    @Required
    @Email
    @Unique
    set email: text

    set role: text

    @CreatedAt
    set createdAt: text
}
"#;

            let dto_jam = r#"export dto CreateUserDto {
    @NotBlank @Size(2, 60) name: text,
    @Required @Email email: text,
    role: text = "MEMBER"
}

export dto UserResponseDto {
    id: text,
    name: text,
    email: text,
    role: text
}
"#;

            let mapper_jam = r#"import { User } from "../entities/user_entity.jam"
import { UserResponseDto } from "../dtos/user_dto.jam"

export mapper UserMapper from User to UserResponseDto {
    map id = source.id
}
"#;

            let repo_jam = r#"import { User } from "../entities/user_entity.jam"

export repository UserRepository for User {}
"#;

            let svc_jam = r#"import { User } from "../entities/user_entity.jam"
import { CreateUserDto, UserResponseDto } from "../dtos/user_dto.jam"
import { UserRepository } from "../repositories/user_repository.jam"
import { UserMapper } from "../mappers/user_mapper.jam"

export class UserService {
    function getById(id: text) {
        fixed user = UserRepository.findById(id)
        if user is null {
            return null
        }
        return UserMapper.map(user)
    }

    @Transactional
    function create(dto: CreateUserDto) {
        fixed user = make User()
        user.setName(dto.getName())
        user.setEmail(dto.getEmail())
        user.setRole(dto.getRole())
        UserRepository.save(user)
        return UserMapper.map(user)
    }
}
"#;

            let ctrl_jam = r#"import { CreateUserDto } from "../dtos/user_dto.jam"
import { UserService } from "../services/user_service.jam"

fixed userService = make UserService()

@Get("/users/{id}")
@Message("User loaded")
export function getUser(@Path("id") id: text) {
    fixed user = userService.getById(id)
    if user is null {
        return toJson({ status: "error", message: "User not found", data: null, error: { code: "NOT_FOUND" } }, 404)
    }
    return user
}

@Create("/users")
@Message("User created")
export function createUser(@Body @Valid dto: CreateUserDto) {
    return userService.create(dto)
}
"#;

            let mw_jam = r#"export function requestLogger(req) {
    log.info("http_request", { reqId: req.id, method: req.method, path: req.path })
    return null
}
"#;

            let main_jam = r#"import { User } from "./src/entities/user_entity.jam"
import { requestLogger } from "./src/middleware/request_logger.jam"
import { getUser, createUser } from "./src/controllers/user_controller.jam"

fixed port = toNumber(settings.get("server.port", "8080"))
fixed dbUrl = settings.get("database.url", "xiao.db")

database.open(dbUrl)
database.syncSchema(User)

if settings.get("cache.url", "memory://local") != "" {
    cache.connect(settings.get("cache.url", "memory://local"))
}

server.use(requestLogger)
server.onError(function(err, req) {
    return toJson({
        status: "error",
        message: err.message,
        data: null,
        error: { code: err.type, reqId: req.id }
    }, 500)
})

@Get("/health")
@Message("Service healthy")
function health(req) {
    return { status: "ok", env: settings.get("app.env", "dev") }
}

show("Starting Xiaolang service on port ${port}...")
server.listen(port)
"#;

            let test_jam = r#"import { User } from "../src/entities/user_entity.jam"
import { CreateUserDto } from "../src/dtos/user_dto.jam"
import { UserService } from "../src/services/user_service.jam"

test("create and fetch user", function() {
    database.open(":memory:")
    database.syncSchema(User)

    fixed svc = make UserService()
    fixed dto = CreateUserDto.builder()
        .name("Budi")
        .email("budi@example.com")
        .role("MEMBER")
        .build()

    fixed created = svc.create(dto)
    assert.true(uuid.isValid(created.getId()))

    fixed loaded = svc.getById(created.getId())
    assert.equal(loaded.getEmail(), "budi@example.com")
})
"#;

            let up_sql = "CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, name TEXT NOT NULL, email TEXT NOT NULL UNIQUE, role TEXT, created_at TEXT, deleted_at TEXT);\n";
            let down_sql = "DROP TABLE IF EXISTS users;\n";
            let dockerfile = "FROM rust:1.82-slim AS builder\nWORKDIR /app\nCOPY . .\nRUN cargo build --release\n\nFROM debian:bookworm-slim\nWORKDIR /app\nCOPY --from=builder /app/target/release/xiao /usr/local/bin/xiao\nCOPY . .\nEXPOSE 8080\nCMD [\"xiao\", \"run\", \"xiao.jam\"]\n";
            let compose = "services:\n  postgres:\n    image: postgres:16-alpine\n    environment:\n      POSTGRES_PASSWORD: xiao\n      POSTGRES_DB: xiaolang\n    ports:\n      - \"5432:5432\"\n  redis:\n    image: redis:7-alpine\n    ports:\n      - \"6379:6379\"\n";

            let jenkinsfile = "pipeline {\n  agent any\n  stages {\n    stage('Lint & Test') {\n      steps {\n        sh 'xiao lint .'\n        sh 'xiao test tests/user_test.jam'\n      }\n    }\n    stage('Build Image') {\n      steps {\n        sh 'docker build -t xiaolang-app .'\n      }\n    }\n  }\n}\n";
            let openshift_yaml = format!(
                "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: {}\nspec:\n  replicas: 2\n  selector:\n    matchLabels:\n      app: {}\n  template:\n    metadata:\n      labels:\n        app: {}\n    spec:\n      containers:\n        - name: app\n          image: xiaolang-app:latest\n          ports:\n            - containerPort: 8080\n          livenessProbe:\n            httpGet:\n              path: /health/live\n              port: 8080\n          readinessProbe:\n            httpGet:\n              path: /health/ready\n              port: 8080\n",
                name, name, name
            );

            files.push((dir.join("xiao.jam"), main_jam.to_string()));
            files.push((dir.join("config/app.yml"), app_yml));
            files.push((dir.join("config/app-dev.yml"), app_dev_yml.to_string()));
            files.push((dir.join("config/app-prod.yml"), app_prod_yml.to_string()));
            files.push((dir.join("Jenkinsfile"), jenkinsfile.to_string()));
            files.push((dir.join("deploy/openshift.yaml"), openshift_yaml));
            files.push((dir.join("src/entities/user_entity.jam"), entity_jam.to_string()));
            files.push((dir.join("src/dtos/user_dto.jam"), dto_jam.to_string()));
            files.push((dir.join("src/mappers/user_mapper.jam"), mapper_jam.to_string()));
            files.push((dir.join("src/repositories/user_repository.jam"), repo_jam.to_string()));
            files.push((dir.join("src/services/user_service.jam"), svc_jam.to_string()));
            files.push((dir.join("src/controllers/user_controller.jam"), ctrl_jam.to_string()));
            files.push((dir.join("src/middleware/request_logger.jam"), mw_jam.to_string()));
            files.push((dir.join("migrations/20261224_0001_init.up.sql"), up_sql.to_string()));
            files.push((dir.join("migrations/20261224_0001_init.down.sql"), down_sql.to_string()));
            files.push((dir.join("tests/user_test.jam"), test_jam.to_string()));
            let welcome_html = "<!DOCTYPE html>\n<html><body><h1>Welcome, {{name}}!</h1></body></html>\n";
            let style_css = "body { font-family: system-ui, sans-serif; margin: 2rem; }\n";
            let v1_sql = "CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, name TEXT NOT NULL, email TEXT NOT NULL UNIQUE, role TEXT, created_at TEXT, deleted_at TEXT);\n";
            let msg_id = "greeting.hello=Halo, selamat datang!\n";
            let msg_en = "greeting.hello=Hello, welcome!\n";
            let seed_json = "[{\"name\":\"Admin\",\"email\":\"admin@example.com\",\"role\":\"ADMIN\"}]\n";

            files.push((dir.join("resources/templates/welcome.html"), welcome_html.to_string()));
            files.push((dir.join("resources/static/style.css"), style_css.to_string()));
            files.push((dir.join("resources/db/migrations/V1__create_users.sql"), v1_sql.to_string()));
            files.push((dir.join("resources/messages/id.properties"), msg_id.to_string()));
            files.push((dir.join("resources/messages/en.properties"), msg_en.to_string()));
            files.push((dir.join("resources/data/seed.json"), seed_json.to_string()));
            files.push((dir.join("Dockerfile"), dockerfile.to_string()));
            files.push((dir.join("docker-compose.yml"), compose.to_string()));
        }
        "worker" => {
            let main_jam = r#"// Background Queue & Scheduled Worker
messages.connect("memory://broker")

messages.subscribe("emails.send", function(msg) {
    log.info("sending_email", { id: msg.id, payload: msg.payload })
    messages.done("emails.send", msg.id)
})

@Schedule("*/5 * * * *")
function periodicSync() {
    log.info("worker_tick", { status: "healthy" })
}

show("Worker initialized.")
"#;
            files.push((dir.join("xiao.jam"), main_jam.to_string()));
        }
        _ => {}
    }

    for (p, content) in files {
        if let Err(e) = fs::write(&p, content) {
            eprintln!("Failed writing '{}': {}", p.display(), e);
            process::exit(1);
        }
    }
    println!("Initialized Xiaolang '{}' project in '{}'.", template, name);
}

fn generate_dockerfile() {
    let dockerfile = r#"FROM rust:1.82-slim AS builder
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
WORKDIR /app
COPY --from=builder /app/target/release/xiao /usr/local/bin/xiao
COPY . .
EXPOSE 8080
CMD ["xiao", "run", "xiao.jam"]
"#;
    let dockerignore = "target/\n.git/\n*.db\n";
    let _ = fs::write("Dockerfile", dockerfile);
    let _ = fs::write(".dockerignore", dockerignore);
    println!("Generated Dockerfile and .dockerignore.");
}

fn format_jam(source: &str) -> String {
    let mut out = String::new();
    let mut indent: usize = 0;
    let mut in_block_comment = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            out.push('\n');
            continue;
        }

        let (opens, closes, new_in_block) = count_braces_outside_strings(trimmed, in_block_comment);
        in_block_comment = new_in_block;

        let starts_close = trimmed.starts_with('}');
        let line_indent = if starts_close {
            indent.saturating_sub(1)
        } else {
            indent
        };
        for _ in 0..line_indent {
            out.push_str("    ");
        }
        out.push_str(trimmed);
        out.push('\n');

        indent = indent.saturating_add(opens).saturating_sub(closes);
    }
    out
}

fn count_braces_outside_strings(line: &str, mut in_block_comment: bool) -> (usize, usize, bool) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    let mut opens = 0usize;
    let mut closes = 0usize;
    let mut quote: Option<char> = None;

    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or('\0');
        if in_block_comment {
            if c == '*' && next == '/' {
                in_block_comment = false;
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }
        if let Some(q) = quote {
            if c == '\\' {
                i += 2;
                continue;
            }
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == '/' && next == '/' {
            break;
        }
        if c == '/' && next == '*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if c == '"' || c == '\'' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == '{' {
            opens += 1;
        } else if c == '}' {
            closes += 1;
        }
        i += 1;
    }
    (opens, closes, in_block_comment)
}

fn run_list_command() {
    println!("Xiaolang Workspace Summary:");
    let manifest = pkg::read_toml_sections(Path::new("xiao.toml"));
    if manifest.dependencies.is_empty() && manifest.plugins.is_empty() {
        println!("  Packages: (none)");
    } else {
        for (k, v) in &manifest.dependencies {
            println!("  [dependency] {} = {}", k, v);
        }
        for (k, v) in &manifest.plugins {
            println!("  [plugin]     {} = {}", k, v);
        }
    }
    if let Ok(entries) = fs::read_dir(".") {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("jam") {
                println!("  [source]     {}", p.display());
            }
        }
    }
}

fn run_clean_command(positional: &[String]) {
    let mut removed = 0usize;
    if let Ok(entries) = fs::read_dir(".") {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("jamc") {
                if fs::remove_file(&p).is_ok() {
                    removed += 1;
                }
            }
        }
    }
    println!("Cleaned {} bytecode cache (.jamc) file(s).", removed);

    let do_install = positional.iter().any(|a| a == "-i" || a == "--install" || a == "install");
    let skip_tests = positional.iter().any(|a| a == "--skip-tests");
    if do_install {
        let _ = config::load_all();
        if let Ok(msg) = pkg::install_all() {
            println!("{}", msg);
        }
        if Path::new("xiao.jam").exists() {
            let source = read_source("xiao.jam");
            match compile_with_cache("xiao.jam", &source) {
                Ok(func) => {
                    println!("Compiled 'xiao.jam' -> 'xiao.jamc'.");
                    if !skip_tests {
                        let mut vm = VM::new("xiao.jam");
                        vm.test_mode = true;
                        if let Err(e) = vm.interpret(func) {
                            eprintln!("Test error: {}", e);
                            process::exit(1);
                        }
                        println!("Tests passed: {}, failed: {}", vm.test_passed, vm.test_failed);
                        if vm.test_failed > 0 {
                            process::exit(1);
                        }
                    }
                }
                Err(e) => {
                    eprintln!("Check error: {}", e);
                    process::exit(1);
                }
            }
        }
    }
}

fn run_doctor_command() {
    println!("Xiaolang Doctor v{}:", VERSION);
    println!("  [OK] xiao binary running");
    let git_ok = process::Command::new("git").arg("--version").output().map(|o| o.status.success()).unwrap_or(false);
    println!("  [{}] git CLI", if git_ok { "OK" } else { "MISSING" });
    println!("  [{}] xiao.toml", if Path::new("xiao.toml").exists() { "OK" } else { "NONE" });
    println!(
        "  [{}] config/app.yml or .env",
        if Path::new("config/app.yml").exists() || Path::new(".env").exists() {
            "OK"
        } else {
            "NONE"
        }
    );
}

fn read_source(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("Could not read '{}': {}", path, e);
        process::exit(1);
    })
}

fn print_usage() {
    eprintln!("Xiaolang v{} CLI", VERSION);
    eprintln!("");
    eprintln!("Commands:");
    eprintln!("  run        (-r)  Run a .jam file (auto-loads config & .jamc)");
    eprintln!("  dev        (-d)  Run with hot reload on save");
    eprintln!("  check      (-k)  Check syntax, types, and route bindings");
    eprintln!("  test       (-t)  Run unit tests");
    eprintln!("  format     (-f)  Format a .jam file");
    eprintln!("  lint       (-n)  Run static analysis checks");
    eprintln!("  build      (-b)  Compile .jamc, --native, or --bundle executable");
    eprintln!("  clean      (-c)  Clean .jamc caches (combine with -i to install)");
    eprintln!("  list       (-l)  List workspace files, dependencies, and plugins");
    eprintln!("  update     (-u)  Restore/update packages from xiao.toml");
    eprintln!("  doctor     (-o)  Check environment & project health");
    eprintln!("  init             Create a new backend project");
    eprintln!("  get / add        Install a .jam package or WASM plugin");
    eprintln!("  install    (-i)  Install dependencies & plugins from xiao.toml");
    eprintln!("  remove           Remove a package");
    eprintln!("  migrate          Manage SQL migrations (up|down|status)");
    eprintln!("  dockerfile       Generate Dockerfile");
    eprintln!("  lsp              Start Language Server");
    eprintln!("  repl             Start interactive REPL");
    eprintln!("  setup            Install xiao into your user PATH");
    eprintln!("  version    (-v)  Show version");
    eprintln!("  help       (-h)  Show this help");
    eprintln!("");
    eprintln!("Cross-Shell Environment Flags (Bash, WSL, PowerShell, CMD):");
    eprintln!("  -p, --profile <name>      Load config/app-<name>.yml");
    eprintln!("  -e, --env <KEY=VALUE>     Override any setting (repeatable)");
    eprintln!("      --port <num>          Override server.port / PORT");
    eprintln!("  Example: xiao run app.jam -p prod -e LOG_LEVEL=debug --port 9090");
}

fn default_install_dir() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        std_env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join(".xiao").join("bin"))
    }
    #[cfg(not(windows))]
    {
        std_env::var_os("HOME").map(|p| std::path::PathBuf::from(p).join(".local").join("bin"))
    }
}

fn is_installed_in_default_dir() -> bool {
    let Some(dir) = default_install_dir() else {
        return false;
    };
    #[cfg(windows)]
    let target = dir.join("xiao.exe");
    #[cfg(not(windows))]
    let target = dir.join("xiao");
    target.exists()
}

fn render_progress(percent: u8, label: &str) {
    use std::io::{self, Write};
    let pct = percent.min(100);
    let width = 24usize;
    let filled = (pct as usize * width) / 100;
    let empty = width - filled;
    let bar: String = "#".repeat(filled) + &".".repeat(empty);
    print!("\r[{}] {:>3}%  {:<42}", bar, pct, label);
    let _ = io::stdout().flush();
}

fn install_self() -> Result<String, String> {
    use std::io::{Read, Write};
    let current_exe = std_env::current_exe()
        .map_err(|e| format!("Could not locate the current executable: {}", e))?;
    let install_dir = default_install_dir()
        .ok_or_else(|| "Could not determine your home directory.".to_string())?;

    render_progress(5, "Creating install folder...");
    fs::create_dir_all(&install_dir)
        .map_err(|e| format!("Could not create '{}': {}", install_dir.display(), e))?;

    #[cfg(windows)]
    let bin_name = "xiao.exe";
    #[cfg(not(windows))]
    let bin_name = "xiao";

    let dest = install_dir.join(bin_name);
    render_progress(15, &format!("Copying {}...", bin_name));
    if current_exe != dest {
        let mut src = fs::File::open(&current_exe)
            .map_err(|e| format!("Could not open '{}': {}", current_exe.display(), e))?;
        let total_size = src.metadata().map(|m| m.len()).unwrap_or(0);
        let mut dst = fs::File::create(&dest)
            .map_err(|e| format!("Could not create '{}': {}", dest.display(), e))?;

        let mut buf = [0u8; 65536];
        let mut copied: u64 = 0;
        loop {
            let n = src
                .read(&mut buf)
                .map_err(|e| format!("Read error while copying: {}", e))?;
            if n == 0 {
                break;
            }
            dst.write_all(&buf[..n])
                .map_err(|e| format!("Write error while copying: {}", e))?;
            copied += n as u64;
            if total_size > 0 {
                let pct = 15 + ((copied * 65) / total_size) as u8;
                render_progress(pct.min(80), &format!("Copying {}...", bin_name));
            }
        }
        dst.flush()
            .map_err(|e| format!("Flush error while copying: {}", e))?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&dest)
            .map_err(|e| format!("Could not read permissions: {}", e))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&dest, perms)
            .map_err(|e| format!("Could not mark executable: {}", e))?;
    }

    #[cfg(windows)]
    {
        render_progress(85, "Updating Windows PATH...");
        let dir_str = install_dir.to_string_lossy().to_string();

        // Read HKCU\Environment\Path quickly using reg.exe (avoids slow PowerShell startup)
        let query = process::Command::new("reg")
            .args(["query", "HKCU\\Environment", "/v", "Path"])
            .output();
        let existing_path = match query {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                text.lines()
                    .find_map(|line| {
                        let trimmed = line.trim();
                        if trimmed.starts_with("Path") || trimmed.starts_with("PATH") {
                            if let Some(idx) = trimmed.find("REG_") {
                                let after_type = &trimmed[idx..];
                                let mut parts = after_type.splitn(2, char::is_whitespace);
                                let _ty = parts.next();
                                return parts.next().map(|s| s.trim().to_string());
                            }
                        }
                        None
                    })
                    .unwrap_or_default()
            }
            _ => String::new(),
        };

        let mut parts: Vec<String> = existing_path
            .split(';')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let already_in_path = parts.iter().any(|p| p.eq_ignore_ascii_case(&dir_str));
        if !already_in_path {
            parts.push(dir_str.clone());
            let new_path = parts.join(";");
            let status = process::Command::new("reg")
                .args([
                    "add",
                    "HKCU\\Environment",
                    "/v",
                    "Path",
                    "/t",
                    "REG_EXPAND_SZ",
                    "/d",
                    &new_path,
                    "/f",
                ])
                .stdout(process::Stdio::null())
                .stderr(process::Stdio::null())
                .status()
                .map_err(|e| format!("Failed to update Windows PATH: {}", e))?;
            if !status.success() {
                return Err("Could not update your Windows User PATH automatically.".to_string());
            }
        }
        render_progress(100, "Done!");
        println!();
        return Ok(format!(
            "\nInstallation complete!\n  Location : {}\n  PATH     : {}\n\nNext step: Close this window, open a NEW Command Prompt or PowerShell, and type:\n  xiao -v",
            dest.display(),
            install_dir.display()
        ));
    }

    #[cfg(not(windows))]
    {
        render_progress(100, "Done!");
        println!();
        Ok(format!(
            "\nInstallation complete!\n  Location: {}\nIf '{}' is not in your PATH, add this line to ~/.bashrc or ~/.zshrc:\n  export PATH=\"{}:$PATH\"",
            dest.display(),
            install_dir.display(),
            install_dir.display()
        ))
    }
}

fn default_installed_exe() -> Option<std::path::PathBuf> {
    let dir = default_install_dir()?;
    #[cfg(windows)]
    {
        Some(dir.join("xiao.exe"))
    }
    #[cfg(not(windows))]
    {
        Some(dir.join("xiao"))
    }
}

fn is_running_from_installed_dir() -> bool {
    let Ok(cur) = std_env::current_exe() else {
        return false;
    };
    let Some(target) = default_installed_exe() else {
        return false;
    };
    cur == target
}

fn uninstall_self() -> Result<String, String> {
    let Some(dir) = default_install_dir() else {
        return Err("Could not determine your home directory.".to_string());
    };
    let Some(target) = default_installed_exe() else {
        return Err("Could not determine install path.".to_string());
    };

    render_progress(25, "Removing xiao executable...");
    if target.exists() {
        // On Windows, if the user runs uninstall from inside the installed exe itself,
        // rename it to .old first so deletion/replacement doesn't fail with access denied.
        #[cfg(windows)]
        {
            if is_running_from_installed_dir() {
                let old = dir.join("xiao.old.exe");
                let _ = fs::remove_file(&old);
                fs::rename(&target, &old)
                    .map_err(|e| format!("Could not remove '{}': {}", target.display(), e))?;
            } else {
                fs::remove_file(&target)
                    .map_err(|e| format!("Could not remove '{}': {}", target.display(), e))?;
            }
        }
        #[cfg(not(windows))]
        {
            fs::remove_file(&target)
                .map_err(|e| format!("Could not remove '{}': {}", target.display(), e))?;
        }
    }

    #[cfg(windows)]
    {
        render_progress(65, "Cleaning Windows PATH...");
        let dir_str = dir.to_string_lossy().to_string();
        let query = process::Command::new("reg")
            .args(["query", "HKCU\\Environment", "/v", "Path"])
            .output();
        if let Ok(out) = query {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let existing_path = text
                    .lines()
                    .find_map(|line| {
                        let trimmed = line.trim();
                        if trimmed.starts_with("Path") || trimmed.starts_with("PATH") {
                            if let Some(idx) = trimmed.find("REG_") {
                                let after_type = &trimmed[idx..];
                                let mut parts = after_type.splitn(2, char::is_whitespace);
                                let _ty = parts.next();
                                return parts.next().map(|s| s.trim().to_string());
                            }
                        }
                        None
                    })
                    .unwrap_or_default();
                let new_parts: Vec<String> = existing_path
                    .split(';')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(&dir_str))
                    .collect();
                let new_path = new_parts.join(";");
                let _ = process::Command::new("reg")
                    .args([
                        "add",
                        "HKCU\\Environment",
                        "/v",
                        "Path",
                        "/t",
                        "REG_EXPAND_SZ",
                        "/d",
                        &new_path,
                        "/f",
                    ])
                    .stdout(process::Stdio::null())
                    .stderr(process::Stdio::null())
                    .status();
            }
        }
    }

    render_progress(100, "Uninstalled!");
    println!();
    Ok(format!("\nXiaolang has been uninstalled from {}.", dir.display()))
}

fn pause_before_exit() {
    use std::io::{self, Write};
    print!("\nPress Enter to exit...");
    let _ = io::stdout().flush();
    let mut dummy = String::new();
    let _ = io::stdin().read_line(&mut dummy);
}

fn interactive_welcome() {
    use std::io::{self, IsTerminal, Write};
    if !io::stdin().is_terminal() {
        print_usage();
        return;
    }

    let already_installed = is_installed_in_default_dir();
    let running_installed = is_running_from_installed_dir();
    println!("==================================================");
    println!("  Welcome to Xiaolang v{}!", VERSION);
    println!("==================================================");
    println!();

    if !already_installed {
        println!("Xiaolang is not installed on this computer yet.");
        println!();
        println!("What would you like to do?");
        println!("  [1] Install Xiaolang now (recommended - lets you run 'xiao' anywhere)");
        println!("  [2] Try Xiaolang Playground (interactive mode)");
        println!("  [3] Show all commands");
        println!("  [4] Exit");
        println!();
        print!("Choose (1-4) and press Enter [1]: ");
        let _ = io::stdout().flush();

        let mut choice = String::new();
        if io::stdin().read_line(&mut choice).is_err() {
            return;
        }
        match choice.trim() {
            "" | "1" => {
                println!();
                match install_self() {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => eprintln!("Setup failed: {}", e),
                }
                pause_before_exit();
            }
            "2" => {
                println!();
                repl::run_repl();
            }
            "3" => {
                println!();
                print_usage();
                pause_before_exit();
            }
            _ => {}
        }
    } else if !running_installed {
        println!("Xiaolang is already installed on this computer.");
        println!();
        println!("What would you like to do?");
        println!("  [1] Update / Repair Xiaolang to v{} (recommended)", VERSION);
        println!("  [2] Try Xiaolang Playground (interactive mode)");
        println!("  [3] Uninstall Xiaolang");
        println!("  [4] Show all commands");
        println!("  [5] Exit");
        println!();
        print!("Choose (1-5) and press Enter [1]: ");
        let _ = io::stdout().flush();

        let mut choice = String::new();
        if io::stdin().read_line(&mut choice).is_err() {
            return;
        }
        match choice.trim() {
            "" | "1" => {
                println!();
                match install_self() {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => eprintln!("Update failed: {}", e),
                }
                pause_before_exit();
            }
            "2" => {
                println!();
                repl::run_repl();
            }
            "3" => {
                println!();
                match uninstall_self() {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => eprintln!("Uninstall failed: {}", e),
                }
                pause_before_exit();
            }
            "4" => {
                println!();
                print_usage();
                pause_before_exit();
            }
            _ => {}
        }
    } else {
        println!("What would you like to do?");
        println!("  [1] Start Xiaolang Playground (interactive mode)");
        println!("  [2] Repair Xiaolang (re-verify install & PATH)");
        println!("  [3] Uninstall Xiaolang");
        println!("  [4] Show all commands");
        println!("  [5] Exit");
        println!();
        print!("Choose (1-5) and press Enter [1]: ");
        let _ = io::stdout().flush();

        let mut choice = String::new();
        if io::stdin().read_line(&mut choice).is_err() {
            return;
        }
        match choice.trim() {
            "" | "1" => {
                println!();
                repl::run_repl();
            }
            "2" => {
                println!();
                match install_self() {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => eprintln!("Repair failed: {}", e),
                }
                pause_before_exit();
            }
            "3" => {
                println!();
                match uninstall_self() {
                    Ok(msg) => println!("{}", msg),
                    Err(e) => eprintln!("Uninstall failed: {}", e),
                }
                pause_before_exit();
            }
            "4" => {
                println!();
                print_usage();
                pause_before_exit();
            }
            _ => {}
        }
    }
}
