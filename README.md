# Xiaolang (`.jam`)

**Xiaolang** (`xiao`) is a standalone, backend-first programming language designed to read like **plain, everyday English**—powered by its own bytecode Virtual Machine (`XiaoVM`), Mark-and-Sweep Garbage Collector, multithreaded HTTP/Live server, and batteries-included standard library.

Zero external language runtimes required—`xiao` compiles to a single native binary.

---

## Highlights

- **100% Plain-English Syntax:** `set`, `fixed`, `function`, `create`, `make`, `if` / `else`, `for i from 1 to 5`, `for each item in items`, `repeat while`, `try ... catch ErrorType as err`, `show(...)`.
- **Distinct `null` / `nil` / `empty` / `blank` Semantics:** `value is null` (absent), `value is empty` (0 items/chars or null), `value is blank` (whitespace or empty), plus `is not ...`.
- **Standalone Bytecode VM & Mark-and-Sweep GC:** Custom Lexer, Pratt Parser, Typechecker, Bytecode Compiler, Stack VM, and tracing GC written in safe Rust.
- **Batteries-Included Backend:** `@Get`, `@Create`, `@Update`, `@Delete`, `@Live` (WebSockets), `@Schedule`, `database.*` (SQLite + Postgres + pooling + transactions + `syncSchema`), `repository ... for ...` ORM, `cache.*` (with `cache.lock`), `messages.*`, `storage.*`, `security.*` (PBKDF2 + JWT), `web.*`, `job.*`, `mail.*`, `notify.*`, `report.*` (CSV/Excel/PDF), `server.static`, `server.idempotent()`, `/docs` (Swagger UI), `/openapi.json`, `/metrics`, `/health/live`, `/health/ready`, and `xiao migrate`.
- **Declarative Annotations:** Spring Boot-style (`@Transactional`, `@Cacheable`, `@CacheEvict`, `@Retry`, `@Auth`, `@Role`, `@RateLimit`, `@Timeout`), Lombok-style (`@Data`, `@Getter`, `@Setter`, `@Constructor`, `@EmptyConstructor`, `@Builder`, `@Immutable`), validation (`@Required`, `@NotEmpty`, `@NotBlank`, `@Email`, `@Min`, `@Max`, `@Size`, `@Pattern`, `@Valid`), and ORM (`@Entity`, `@Table`, `@Id`, `@AutoIncrement`, `@Column`, `@Unique`, `@Index`, `@CreatedAt`, `@UpdatedAt`, `@SoftDelete`).
- **Plain-English Concurrency:** `background { ... }`, `wait for task`, `wait for all [...]`, `sleep <duration>` (with `milliseconds`, `seconds`, `minutes`, `hours`, `days`).
- **Developer Experience:** Teacher-style error hints, `xiao init --template <name>`, `xiao check`, `xiao fmt`, `xiao test`, `xiao lsp`, `xiao repl`, and `vscode-xiaolang/`.

---

## Installation

### Linux / macOS / WSL
```bash
curl -fsSL https://raw.githubusercontent.com/xiaojam/xiaolang/main/scripts/install.sh | bash
```

### Windows (Easiest — No Terminal Needed)
1. Download **`xiao-windows-amd64-setup.exe`** from [GitHub Releases](https://github.com/xiaojam/xiaolang/releases/latest) and double-click it (**Next → Next → Finish**).
2. *(Or download **`xiao-windows-amd64.exe`**, double-click it, and press **Enter** — it will install itself automatically!)*

Or via PowerShell (1-liner):
```powershell
irm https://raw.githubusercontent.com/xiaojam/xiaolang/main/scripts/install.ps1 | iex
```

### Build from Source
```bash
git clone https://github.com/xiaojam/xiaolang.git
cd xiaolang
cargo build --release
```

---

## Quick Start

```bash
xiao init my_first_api
cd my_first_api
xiao run xiao.jam
```

Or read the zero-jargon [Beginner's Guide (GUIDE.md)](GUIDE.md) and full [Reference (DOCS.md)](DOCS.md).
