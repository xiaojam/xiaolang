# Changelog

## v1.0.3 (2026-12-24)
- Added Update, Repair, and Uninstall options to the Windows Setup Wizard and `xiao` interactive menu.
- Added `xiao uninstall` command.

## v1.0.2 (2026-12-24)
- Separated `clean` (`-c`) and `install` (`-i`) flags (`xiao -c -i` for clean + install).
- Removed tagline/subtitle text from CLI output and documentation.
- Bumped version to `1.0.2`.

## v1.0.1 (2026-12-24)
- Added interactive Welcome & self-installer menu when opening `xiao` without arguments.
- Added animated percentage progress bar during installation.
- Added Windows GUI Setup installer (`xiao-windows-amd64-setup.exe`).

## v1.0.0 (2026-12-24)

### Language Surface
- Core keywords: `set`, `fixed`, `function`, `create`, `make`, `if` / `else if` / `else`, `for ... from ... to ...`, `for each ... in ...`, `repeat`, `repeat while`, `try ... catch ErrorType as err`, `show(...)`.
- Everyday data types: `number`, `decimal`, `text`, `yesno` (`true`/`false`/`yes`/`no`), `list`, `record`, `enum`.
- Distinct `null` / `nil` / `empty` / `blank` semantics with `is [not] null|nil|empty|blank`.
- Teacher-style error messages suggesting Xiaolang equivalents when users write `fn`, `let`, `const`, `int`, `float`, or `bool`.
- Chainable list methods: `.sort()`, `.filter()`, `.map()`, `.find()`, `.each()`, `.reverse()`, `.join()`, `.contains()`.

### Backend Runtime & Tooling
- Standalone Lexer, Pratt Parser, Typechecker, Bytecode Compiler, Stack VM, and Mark-and-Sweep GC in Rust.
- Multithreaded HTTP/1.1 server, `@Get`/`@Create`/`@Update`/`@Delete`/`@Live`/`@Schedule`, `database.*`, `cache.*` (with `cache.lock` & Redis-compatible ops), `messages.*` (with `done`), `storage.*`, `security.*` (PBKDF2 + HS256/RS256 JWT + OWASP helpers), `web.*`, `settings.*`, `log.*`, `job.*` (background queue with retries & dead letters), `mail.send`, `notify.webhook`, `report.csv/excel/pdf`, `server.static`, `server.idempotent()`, `/docs` (Swagger UI), `/openapi.json`, `/metrics`, `/health/live`, `/health/ready`, `xiao migrate`, `xiao lsp`, `vscode-xiaolang/` with snippets, `GUIDE.md`, `DOCS.md`, and `examples/`.
- Concurrency: `background { ... }`, `wait for task`, `wait for all [...]`, and `sleep <duration>` (including `milliseconds`).
- Declarative annotations: `@Transactional`, `@Cacheable`, `@CacheEvict`, `@Retry`, `@Auth`, `@Role`, `@RateLimit`, `@Timeout`, `@Getter`, `@Setter`, `@Data`, `@Constructor`, `@EmptyConstructor`, `@Builder`, `@Immutable`, `@Required`, `@NotEmpty`, `@NotBlank`, `@Email`, `@Min`, `@Max`, `@Size`, `@Pattern`, `@Valid`.
- Lightweight ORM & Auto Repositories: `@Entity`, `@Table`, `@Id`, `@AutoIncrement`, `@Column`, `@Unique`, `@Index`, `@CreatedAt`, `@UpdatedAt`, `@SoftDelete`, `@BelongsTo`/`@HasOne`/`@HasMany`/`@ManyToMany`, `database.syncSchema(...)`, and `repository ... for ...` with full CRUD, atomic batch (`saveAll`, `findAllById`, `deleteAll`, `deleteAllById`), `existsById`, `existsWhere`, `upsert`, and `findPage`.
