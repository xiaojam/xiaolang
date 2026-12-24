# Xiaolang v1.0.0 Reference Documentation

## 1. CLI Commands & Cross-Shell Flags

Every primary command uses a full, readable English word with a single-letter alias for fast typing:

| Command | Alias | Description |
| :--- | :---: | :--- |
| `xiao run <file.jam>` | `-r` | Auto-loads config & `.jamc` cache and runs `<file.jam>`. |
| `xiao dev [entry.jam]` | `-d` | Hot-reloading dev server watching `.jam`, `.env`, and `config/app*.yml`. |
| `xiao check <file.jam>` | `-k` | Checks syntax, types, and `@PathVariable` bindings. |
| `xiao test <file.jam>` | `-t` | Runs `test("name", function() { ... })` (skips `server.listen` & `@Schedule`). |
| `xiao format <file.jam>` | `-f` | Formats `.jam` files cleanly (string- and comment-aware). |
| `xiao lint [path]` | `-n` | Runs static analysis checks. |
| `xiao build [--native\|--bundle] <file.jam>` | `-b` | Compiles `.jamc`, native launcher, or standalone single-exe bundle. |
| `xiao clean [install [--skip-tests]]` | `-c` | Cleans `.jamc` caches (or runs clean + install + check + test). |
| `xiao list` | `-l` | Lists workspace `.jam` files, `[dependencies]`, and `[plugins]`. |
| `xiao update` | `-u` | Restores/updates packages from `xiao.toml`. |
| `xiao doctor` | `-o` | Checks `xiao`, `git`, `xiao.toml`, and config health. |
| `xiao init <name> [--template <t>]` | — | Scaffolds `basic`, `rest-api`, `redis-api`, `worker`, or `microservice`. |
| `xiao get [<lang>] <repo[@ver]>` / `add` | — | Installs a `.jam` package or cross-language WASM plugin. |
| `xiao install` / `remove <repo>` | — | Restores or removes packages in `.xiao_packages/`. |
| `xiao migrate <up\|down\|status> [db]` | — | Applies or reverts SQL migrations. |
| `xiao dockerfile` / `lsp` / `repl` | — | Generates Dockerfile, starts LSP, or opens interactive REPL. |
| `xiao version` / `help` | `-v` / `-h` | Prints CLI version or command help. |

### Cross-Shell Environment & Profile Flags (Bash, WSL, PowerShell, CMD)

Pass `--profile` (`-p`), `--env` (`-e`, repeatable), and `--port` identically in any shell:

```bash
xiao run app.jam -p prod -e LOG_LEVEL=debug --port 9090
```

Priority order: **CLI `-e KEY=VALUE` > OS Environment / `.env` > `config/app-<profile>.yml` > `config/app.yml`**.

---

## 2. Standard Library & Decorators

- **Control Flow & Errors:** `if / else if / else`, `for ... from ... to ...`, `for each ... in ...`, `repeat`, `repeat while`, `try { ... } catch ErrorType as err { ... } catch err { ... } finally { ... }`, `show(...)`.
- **Decorators:** `@Get("/path")`, `@Create("/path")`, `@Update("/path/{id}")`, `@Delete("/path/{id}")`, `@Live("/ws/path")`, `@Schedule("* * * * *")`, `@Summary("...")`, `@Tag("...")`.
- **Database (`database.*`):** `open`, `pool`, `connectPostgres`, `connectMysql`, `connectOracle`, `execute`, `query`, `begin`, `commit`, `rollback`, `close`.
- **Cache (`cache.*`):** `connect`, `get`, `set(key, val, ttlSeconds)`, `del`, `exists(key)`, `ttl(key)`, `expire(key, seconds)`, `incr(key)`, `decr(key)`, `setField(hashKey, field, val)`, `getField(hashKey, field)`, `delField(hashKey, field)`.
- **Messages (`messages.*`):** `connect`, `publish`, `subscribe`, `done(topic, id)`.
- **Storage (`storage.*`):** `config`, `upload`, `download`, `delete`.
- **Security (`security.*`):** `hashPassword`, `verifyPassword`, `signJwt`, `verifyJwt`, `verifyJwtRs256`, `requireRole`, `escapeHtml`, `safeEquals`, `randomToken`, `isSafeUrl`.
- **Outbound HTTP (`web.*`):** `get`, `post`, `put`, `delete` with `{ headers, timeoutMs, retries, backoffMs, blockPrivateIps }`.
- **Settings & Logging:** `settings.get(key, default)`, `log.info/warn/error(msg, meta)`.
- **Server & Helpers:** `server.use`, `server.onError`, `server.cors`, `server.rateLimit`, `server.static`, `server.listen`, `report.csv/excel/pdf`, `validate(body, rules)`, `paginate(items, page, limit)`, `parsePageParams(req)`, `toJson`, `fromJson`, `toText`, `textResponse`, `length`, `push`, `pop`, `toNumber`, `toDecimal`, `toYesNo`, `typeOf`, `isEmpty`, `pattern.test/find/findAll/replace`.
- **Built-in Endpoints & Security Headers:** `GET /docs` (interactive Swagger UI), `GET /openapi.json`, and `GET /metrics` (Prometheus), with default `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: strict-origin-when-cross-origin`, `Content-Security-Policy`, `X-Permitted-Cross-Domain-Policies: none`, and `Strict-Transport-Security` in `APP_ENV=production`.

---

## 4. OWASP Security Checklist
- **SQL Injection (A03):** Parameterized `?` / `$1` bindings enforced in `database.query` and `database.execute`.
- **Cross-Site Scripting (XSS):** Use `security.escapeHtml(text)` for HTML output plus default `Content-Security-Policy` & `X-Content-Type-Options: nosniff`.
- **SSRF (A10):** Enable `blockPrivateIps: true` on `web.*` calls or validate user URLs with `security.isSafeUrl(url)`.
- **Broken Auth & Timing Attacks (A07):** PBKDF2-HMAC-SHA256 password hashing, HS256/RS256 JWTs, `security.randomToken()`, and constant-time `security.safeEquals()`.
- **DoS & Rate Limiting:** `server.rateLimit(max, windowSecs)`, 25 MB upload cap, 32 KB header cap, and 64-level JSON depth guard.
- **Error Leaks:** `server.onError(function(err, req) { ... })` and automatic stack/internal message redaction when `APP_ENV=production`.

---

## 5. Document Export (`report.*`) & Static Frontend Hosting

Export reports directly from any `@Get` route or serve a built frontend folder (`index.html`, `.js`, `.css`, `.png`, `.svg`) with path-traversal protection:

```jam
server.static("/", "./public")

@Get("/export/users.csv")
function exportCsv(req) {
    fixed rows = database.query("SELECT id, name, email FROM users", [])
    return report.csv("users.csv", rows)
}

@Get("/export/users.xlsx")
function exportExcel(req) {
    fixed rows = database.query("SELECT id, name, email FROM users", [])
    return report.excel("users.xlsx", rows, { sheetName: "Users" })
}

@Get("/export/users.pdf")
function exportPdf(req) {
    fixed rows = database.query("SELECT id, name, email FROM users", [])
    return report.pdf("users.pdf", {
        title: "Registered Users",
        headers: ["id", "name", "email"],
        rows: rows,
        watermark: "CONFIDENTIAL"
    })
}
```

---

## 6. Concurrency, Locks, Idempotency, Jobs, Mail & Health Probes

- **Concurrency (`background`, `wait for`, `sleep`):**
  ```jam
  sleep 250 milliseconds

  set task1 = background { return web.get("https://api.example.com/a") }
  set task2 = background { return web.get("https://api.example.com/b") }
  set results = wait for all [task1, task2]
  ```
- **Distributed Locks & Idempotency:**
  - `cache.lock(key, ttlDuration, function() { ... })` — safely acquires a lock and always releases it even if an error is thrown (`ConflictError` if already locked).
  - `server.idempotent()` — caches responses by `Idempotency-Key` header for `POST`, `PUT`, and `PATCH` requests.
- **Background Jobs (`job.*`):**
  - `job.handle(name, function(payload) { ... })`, `job.enqueue(name, payload, { retries: 3, delay: 5 seconds })`, `job.deadLetters()`.
- **Email & Webhooks (`mail.*`, `notify.*`):**
  - `mail.send({ to, subject, body, html })` — uses `SMTP_HOST` / `SMTP_PORT` / `SMTP_FROM` when configured, or logs safely in mock mode in development.
  - `notify.webhook(url, payload)` — sends JSON webhooks with SSRF protection.
- **Kubernetes Health Probes:**
  - `GET /health/live` -> `200 { "status": "alive" }`
  - `GET /health/ready` -> checks `database` + `cache` and returns `200` (`ready`) or `503` (`not_ready`).

---

## 7. Declarative Decorators

Place decorators directly above any `function` or route handler to eliminate boilerplate:

- `@Transactional` — wraps the function in `database.begin()` / `database.commit()`, automatically calling `database.rollback()` if an error occurs.
- `@Cacheable(key, duration)` — returns cached value from `cache.get(key)` if present, otherwise runs the function and caches its result.
- `@CacheEvict(key)` — deletes `key` from `cache` after the function succeeds.
- `@Retry(attempts, delayDuration)` — retries failed calls up to `attempts` times with `delayDuration` between attempts.
- `@Auth` & `@Role("admin")` — verifies the `Authorization: Bearer <token>` JWT (`401` if invalid) and checks `claims.role` (`403` if mismatched).
- `@RateLimit(maxRequests, windowDuration)` — enforces a per-route rate limit (`429` when exceeded).
- `@Timeout(duration)` — aborts with `TimeoutError` / HTTP `504` if execution exceeds `duration`.

```jam
@Create("/orders")
@Auth
@Role("admin")
@RateLimit(20, 1 minute)
@Timeout(3 seconds)
@Transactional
@CacheEvict("orders-list")
function createOrder(req) {
    fixed body = fromJson(req.body)
    database.execute("INSERT INTO orders (item) VALUES (?)", [body.item])
    return toJson({ ok: true }, 201)
}
```

---

## 8. Class Boilerplate & Field Validation Annotations

- **Class Boilerplate:** `@Getter`, `@Setter`, `@Data`, `@Constructor`, `@EmptyConstructor`, `@Builder`, `@Immutable`.
- **Field & DTO Validation:** `@Required`, `@NotEmpty`, `@NotBlank`, `@Email`, `@Min(n)`, `@Max(n)`, `@Size(min, max)`, `@Pattern("regex")`, and `@Valid(DtoClass)` on route handlers (returns HTTP `400 { error: "Validation failed", details: [...] }` automatically).

```jam
@Data
@Builder
class CreateUserDto {
    @NotBlank
    @Size(2, 50)
    set name: text

    @Required
    @Email
    set email: text

    @Min(18)
    @Max(120)
    set age: number
}

@Create("/users")
@Valid(CreateUserDto)
function createUser(req) {
    fixed dto = fromJson(req.body)
    return toJson({ created: dto.name }, 201)
}
```

---

## 9. Lightweight ORM, Entities & Auto Repositories

- **Entity & Column Annotations:** `@Entity`, `@Table("name")`, `@Id`, `@AutoIncrement`, `@Column("col")`, `@Unique`, `@Index`, `@CreatedAt`, `@UpdatedAt`, `@SoftDelete`.
- **Relationships:** `@BelongsTo(Target, "fk")`, `@HasOne(Target)`, `@HasMany(Target)`, `@ManyToMany(Target, "join_table")`.
- **Schema Sync:** `database.syncSchema(User, Order, ...)` runs `CREATE TABLE IF NOT EXISTS` and index creation safely.
- **Auto Repository (`repository RepoName for Entity {}`):**
  - **Reads:** `findAll()`, `findById(id)`, `findWhere(filter)`, `findFirst(filter)`, `findAllById(ids)`, `existsById(id)`, `existsWhere(filter)`, `count(filter?)`, `findPage(page, limit, { where, sortBy, order }?)`.
  - **Writes (atomic transactions for batch):** `save(entity)`, `saveAll(entities)`, `upsert(entity, uniqueFields)`, `deleteById(id)`, `deleteAll(entities)`, `deleteAllById(ids)`.

```jam
@Entity
@Table("users")
@SoftDelete
@Data
@EmptyConstructor
class User {
    @Id
    @AutoIncrement
    set id: number

    @NotBlank
    set name: text

    @Required
    @Email
    @Unique
    set email: text

    @CreatedAt
    set createdAt: text
}

repository UserRepository for User {}

database.open("app.db")
database.syncSchema(User)

fixed user = make User()
user.setName("Budi")
user.setEmail("budi@example.com")
UserRepository.save(user)

fixed page = UserRepository.findPage(1, 10, { sortBy: "name", order: "asc" })
```

---

## 10. Enterprise API Ergonomics (`uuid`, `dto`, Query Builder, `{pathVar}`, & Auto Envelope)

- **Native `uuid` & `@GeneratedUuid`:** `uuid.new()` generates UUID v4 strings; `@Id @GeneratedUuid` auto-generates primary keys on `save()`.
- **Text-Backed `enum`:** Enum values (`Role.ADMIN`) evaluate directly to `"ADMIN"` for clean JSON and SQL storage.
- **DTOs & `@Column` Flags:** `dto CreateUserDto { @NotBlank name: text, @Email email: text }` with `.toDto(TargetDto)` / `.fromDto(TargetEntity)`; `@Column({ name, creatable, updatable, nullable })`.
- **GORM-Style Query Builder (`database.from(Entity)`):** Chain `.select([...])`, `.where(...)`, `.orWhere(...)`, `.in(...)`, `.notIn(...)`, `.isNull(...)`, `.isNotNull(...)`, `.like(...)`, `.groupBy(...)`, `.having(...)`, `.orderBy(...)`, `.limit(n)`, `.offset(n)`, `.withDeleted()` and terminate with `.all()`, `.first()`, `.count()`, `.delete()`, or `.update(record)`.
- **`{pathVar}` Routing & Parameter Binding:** Use `@Get("/users/{id}")` with `@PathVariable("id")` (or `@Path("id")`), `@Param("search")` (or `@Query("search")`), `@Header("X-Request-Id")`, `@Bearer`, and `@Body @Valid dto: CreateUserDto`.
- **Automatic HTTP Envelope:** Route return values are wrapped in `{"status":"success","message":"...","data":...,"error":null}` (override message with `@Message("...")`, or opt out with `@RawResponse`), while internal function calls return raw values.

---

## 11. JSON Annotations, Date & Time System, and Custom `mapper`

- **Naming Conventions:** `camelCase` in `.jam` code -> automatic `snake_case` columns in SQLite/Postgres (override with `@Column("...")`) -> `camelCase` in JSON (override with `@JsonName("...")`, `@JsonIgnore`, `@JsonStyle("snake_case")`, `@DateFormat("yyyy-MM-dd")`).
- **Date & Time Types (`java.time`-level):** `date`, `time`, `dateTime`, `zonedDateTime`, `instant`, `year`, `yearMonth`, `monthDay` with `.year`, `.month`, `.day`, `.hour`, `.minute`, `.second`, `.dayOfWeek`, `.addDays(n)`, `.addMonths(n)`, `.addYears(n)`, `.isBefore()`, `.isAfter()`, `.diffDays()`, `.toZone("Asia/Jakarta")`, `.format("yyyy-MM-dd HH:mm")`, `.toText()`.
- **Custom `mapper` & Auto-Mapping:** `entity.toDto(Dto)`, `dto.toEntity(Entity)`, `list.toDtoList(Dto)`, plus:
  ```jam
  mapper UserMapper from User to UserResponseDto {
      map fullName = source.firstName + " " + source.lastName
      map userBirthDate = source.birthDate
      ignore passwordHash
  }
  ```

---

## 12. Math, Financial `bigDecimal`, Encoding, Hashing, Safe File I/O & `match`

- **`math.*`:** `abs`, `round`, `floor`, `ceil`, `min`, `max`, `clamp(x, min, max)`, `pow`, `sqrt`, `random`, `randomInt(min, max)`, `sum(list)`, `avg(list)`, `math.pi`, `math.e`.
- **`bigDecimal` (Exact Base-10):** `bigDecimal.of("0.1") + bigDecimal.of("0.2") == bigDecimal.of("0.3")`, `.round(scale, "halfUp" | "down" | "up")`, `.toText()`.
- **`encode.*` & `hash.*`:** `encode.base64`, `encode.fromBase64`, `encode.url`, `encode.fromUrl`, `encode.hex`, `hash.sha256(text)`, `hash.hmacSha256(key, message)`.
- **`file.*` & `path.*`:** `file.read(p)`, `file.write(p, content)`, `file.append(p, content)`, `file.exists(p)`, `file.delete(p)`, `path.join(a, b)` (with path-traversal protection).
- **`match` Expressions:**
  ```jam
  fixed label = match orderStatus {
      "PENDING" => "Waiting for payment",
      "PAID" => "Processing order",
      else => "Unknown status"
  }
  ```

---

## 13. Layered Configuration (`config/app.properties`) & `xiao init` Project Layout

`settings.get(key, defaultVal)` resolves configuration in priority order (supporting `${ENV_VAR}` and `${ENV_VAR:default}` placeholders):
1. `config/app.properties` (base defaults)
2. `config/app-<env>.properties` (`<env>` from `APP_ENV` or `app.env`, defaulting to `dev`)
3. OS Environment Variables / `.env` (highest priority)

`xiao init <name> --template rest-api` scaffolds:
- `xiao.jam`, `xiao.toml`, `.env.example`, `.gitignore`, `Dockerfile`, `docker-compose.yml`
- `config/app.properties`, `config/app-dev.properties`, `config/app-prod.properties`
- `src/entities/`, `src/dtos/`, `src/mappers/`, `src/repositories/`, `src/services/`, `src/controllers/`, `src/middleware/`
- `migrations/` and `tests/`

---

## 14. Password Hashing, NoSQL, Versioned Migrations & `resources/`

- **Password Hashing (`security.hashPassword`):**
  - Supports `{ algorithm: "bcrypt", cost: 10 }` (default) and `{ algorithm: "argon2", cost: 3 }`.
  - `security.verifyPassword(plain, hash)` auto-detects `$2b$` (bcrypt), `$argon2id$`, or `pbkdf2$`.
- **NoSQL Document Store (`nosql.*`):**
  - `nosql.connect(url)` (in-memory or `file://docs.json`), `nosql.collection("users").insert(doc)`, `.find(filter)`, `.findOne(filter)`, `.update(filter, patch)`, `.delete(filter)`.
- **Liquibase / Flyway-Style Migrations:**
  - Reads `resources/db/migrations/V1__create_users.sql` (or `changelog.json`), tracks `version`, `filename`, SHA-256 `checksum`, `applied_at`, and `execution_ms` in `schema_history`, failing fast on checksum mismatch.
  - Enable automatic startup migrations in `config/app.properties` with `database.migrate.auto=true` or call `migrate.runOnStartup()`.
- **`resources/` Directory & Helpers:**
  - `resources/templates/`, `resources/static/`, `resources/db/migrations/`, `resources/messages/` (`id.properties`, `en.properties`), `resources/data/`.
  - `resources.read("data/seed.json")`, `resources.readJson("data/seed.json")`, `template.render("templates/welcome.html", { name: "Budi" })` (XSS auto-escaped), and `i18n.t("greeting.hello", "id")`.

---

## 15. Production Operations & Resilience

- **`@CircuitBreaker(failureThreshold, cooldownDuration)`:** Tracks `Closed`, `Open`, and `HalfOpen` states thread-safely, failing fast with `CircuitOpenError` (HTTP `503`) when open.
- **Graceful Shutdown:** Stops accepting new connections, drains in-flight requests up to `server.shutdownGraceSeconds` (default `10`), and closes database connections cleanly.
- **Distributed Tracing (`traceId`):** Automatically propagates `X-Trace-Id` / `traceparent` across `web.*` calls, `messages.publish(...)`, and `log.*` JSON logs.
- **Feature Flags:** `features.isEnabled("flag_name")` reads `feature.<name>` from `config/app*.properties` or `FEATURE_<NAME>` from env; `@FeatureFlag("flag_name")` returns HTTP `404` when disabled.
- **API Versioning:** `@Version("v1")` prefixes route paths automatically as `/api/v1/...`.

---

## 16. YAML Config, Template Reports, OIDC, Workflow, Mocking & `xiao lint`

- **YAML Config (`config/app.yml`, `app-<env>.yml`):** Default config format with nested key flattening (`server.port`, `database.pool.max`) and `${ENV_VAR}` expansion; `.properties` remains supported as fallback.
- **Template Reports:** `report.fromTemplate("reports/statement.html", data, { format: "pdf", landscape: false, watermark: null })` supports `{{#each rows}}...{{/each}}` loops and `Page X of Y` footers (watermark omitted unless explicitly set).
- **Keycloak / OIDC:** `security.oidc({ issuer, clientId, clientSecret })` with `.discover()`, `.verifyToken(jwt)`, and `.introspect(token)`.
- **Workflow Engine (`workflow.*`):** `workflow.define("loan_approval", [step("submit"), step("review"), step("approve")])`, `workflow.start(name, payload)`, `workflow.advance(id, action, actor)`, `workflow.status(id)`.
- **Test Mocking:** `mock(target)`, `.when(method).returns(val)`, `.verify(method, [times])`, `assertEquals(a, b)`, `assertTrue(cond)`, `assertThrows(fn)`.
- **Static Analysis:** `xiao lint [path]` checks for unused variables, long functions, hardcoded secrets, raw SQL concatenation, and missing `@Valid` on write routes.

---

## 17. Hot Reload (`xiao dev`), `@Audited`, & Native TLS Config

- **Hot Reload (`xiao dev [entry.jam]`):** Watches `.jam` files, `.env`, and `config/app*.yml` for changes, validates syntax, and restarts the server automatically.
- **Automatic Audit Logging (`@Audited`):** Place `@Audited` on any `@Entity` or route handler to automatically record `CREATE`, `UPDATE`, `DELETE`, or `INVOKE` events (with `secret` fields masked as `"***"`) in `audit_logs`.
- **Native TLS Config (`config/app.yml`):**
  ```yaml
  server:
    port: 8443
    tls:
      enabled: true
      cert: "${TLS_CERT_PATH}"
      key: "${TLS_KEY_PATH}"
  ```

---

## 18. Human-Friendly Single-Line Syntax

- **Safe Navigation (`maybe` + `or`):**
  ```jam
  set city = maybe user.address.city or "Unknown"
  ```
- **Single-Line `if ... else`:**
  ```jam
  set label = "Adult" if age >= 18 else "Minor"
  ```
- **Single-Line Guard Clause:**
  ```jam
  if user is null return null
  ```
- **Destructuring & Lightweight Generics:**
  ```jam
  set { name, email } = user
  set [first, second] = items
  set tags: list<text> = ["backend", "api"]
  ```

---

## 19. Standard Collections (`map`, `orderedMap`, `set`, `queue`, `stack`, `priorityQueue`)

- **`map` / `orderedMap`:** `.new()`, `.of({...})`, `.set(k, v)`, `.get(k, default?)`, `.has(k)`, `.remove(k)`, `.keys()`, `.values()`, `.entries()`, `.size()`.
- **`set`:** `.new()`, `.of([...])`, `.add(v)`, `.has(v)`, `.remove(v)`, `.union(other)`, `.intersect(other)`, `.difference(other)`, `.toList()`, `.size()`.
- **`queue` (FIFO):** `.new()`, `.enqueue(v)`, `.dequeue()`, `.peek()`, `.isEmpty()`, `.size()`.
- **`stack` (LIFO):** `.new()`, `.push(v)`, `.pop()`, `.peek()`, `.isEmpty()`, `.size()`.
- **`priorityQueue`:** `.new("min" | "max")`, `.push(item, priority)`, `.pop()`, `.peek()`, `.size()`, `.isEmpty()`.

---

## 3. Reference vs Value Semantics
- **Value Semantics:** `number`, `decimal`, and `yesno` are copied by value.
- **Automatic Safe References:** `list`, `record`, and `class` instances are automatically managed by the Garbage Collector using safe references—no manual C-style pointers (`*` / `&`) needed.

---

## 20. Generics, Overloading, `many`, `cleanup`, `channel`, `extend`, `alias`, & Exhaustive `match`

- **Generics & Overloading:** `class Box<T> { set value: T }`, `function firstOf<T>(items: list<T>) -> T`, and function/method overloading by parameter count.
- **Variadic `many`:** `function sumAll(many nums) { ... }` collects extra arguments into a `list`.
- **Scope `cleanup`:** `cleanup { conn.close() }` (or single-line `cleanup conn.close()`) runs automatically on function exit.
- **Channels (`channel`):** `set ch = channel.new([cap])`, `ch.send(v)`, `ch.receive()`, `ch.receiveWithin(duration)`, `ch.close()`.
- **List & Record Helpers:** `.slice(start, end)`, `.first()`, `.last()`, `.fromEnd(n)`, `.where(fn)`, `.transform(fn)`, `.merge(other)`, `list.combine(a, b)`, and `record.with(patch)`.
- **Type Alias & Union:** `alias UserId = anyOf(text, number)`.
- **Extension Methods:** `extend text { function toSlug() { return this.trim().toLower().replace(" ", "-") } }`.
- **Exhaustive `match` & Guards:** `match` on `enum` checks all variants (or requires `else`), and supports `when x where x > 10 => ...`.
- **Single-Executable Bundle:** `xiao build --bundle <entry.jam>` produces one standalone executable embedding the compiled `.jamc` bytecode.

---

## 21. Dual-Mode Git Package Manager (`xiao get` / `xiao add`)

Install pure Xiaolang libraries or cross-language WASM plugins directly from Git repositories:

- **Pure Xiaolang Mode:** `xiao get github.com/user/repo[@version]` (or `xiao add ...`)
  - Clones into a staging folder first and verifies the repo contains `xiao.toml` or `.jam` files.
  - Non-Xiaolang repos (`Cargo.toml`, `go.mod`, `package.json`, `*.lua`, etc.) are automatically rolled back with a clear hint (`xiao get <lang> <repo>`).
  - Valid packages are saved to `.xiao_packages/<host>/<user>/<repo>/` and recorded under `[dependencies]` in `xiao.toml` and `xiao.lock`.
- **Cross-Language WASM Mode:** `xiao get <lang> github.com/user/repo[@version]` (`rust`, `go`, `lua`, `c`, `cpp`, `zig`, `js`, `ts`, `as`, `wasm`)
  - Validates that a `.wasm` artifact exists, installs to `.xiao_packages/wasm/<lang>/<host>/<user>/<repo>/`, and records under `[plugins]` in `xiao.toml` and `xiao.lock`.
  - Load directly with `plugin.load("github.com/user/repo")`.
- **Restore & Remove:** `xiao install` restores both `[dependencies]` and `[plugins]`; `xiao remove <repo>` cleans `.xiao_packages/`, `xiao.toml`, and `xiao.lock`.
- Importing a package resolves automatically via `.xiao_packages/<pkg>/xiao.toml` (`main`/`entry`), `mod.jam`, or `index.jam`:
  ```jam
  import { add } from "github.com/user/repo"
  ```

---

## 22. Using External Language Ecosystems (`web.*`, Sidecars & `plugin.load`)

When you need a specialized library from Java, Python, Rust, Go, or C/C++:

1. **REST API (`web.*`):** Call an external service over HTTP with retries, timeouts, and SSRF protection (`web.post(...)`).
2. **Sidecar Service (`docker-compose.yml`):** Run the Java/Python service in a companion container on the same Docker network and communicate via `web.*` or `messages.*`.
3. **WASM Plugins (`plugin.load`, `--features wasm`):** Compile Rust/Go/C/C++ libraries to `.wasm` and call exported functions directly inside Xiaolang:
   ```jam
   set p = plugin.load("plugins/image_resizer.wasm")
   set result = p.call("resize", [800, 600])
   ```
