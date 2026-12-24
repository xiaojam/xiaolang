# Xiaolang Benchmark & Language Comparison

This document provides a **complete, one-by-one technical benchmark** comparing **Xiaolang (`.jam`, `XiaoVM`)** against **Java (Spring Boot)**, **Go**, **Python (FastAPI)**, **TypeScript (Node.js / NestJS)**, **Rust (Axum)**, and **C# (.NET)**, along with a runnable VM micro-benchmark script ([examples/benchmark.jam](examples/benchmark.jam)).

> **Transparency Note:** Feature comparisons reflect the actual implementation in `src/` (40 Rust modules). Runtime throughput numbers depend on your hardware and OS; run `xiao run examples/benchmark.jam` locally to measure exact millisecond timings on your machine.

---

## 1. Engine Optimizations & Runnable VM Micro-Benchmark (`examples/benchmark.jam`)

`XiaoVM` includes:
- **`mimalloc` Global Allocator** (`fast-alloc`, enabled by default)
- **8-byte NaN-boxed `NanValue(u64)`** representation and pre-allocated VM stacks (`2048`) & call frames (`256`)
- **Compiler Optimizations:** Constant folding, dead branch elimination (`if true` / `if false`), and **superinstructions** (`AddInt`, `SubInt`, `MulInt`, `LessInt`, `IncLocalAndJump`)
- **Inline Caching (`GetPropertyIC`)** on object/record property lookups
- **`.jamc` Bytecode Disk Cache** keyed by FNV-1a source hash for near-instant startup
- **Optional Native Cranelift JIT** (`--features jit` + `xiao build --native`) for hot numeric loops
- **Standalone Single-Executable Bundle** (`xiao build --bundle <entry.jam>`) embedding `.jamc` bytecode directly into one portable binary
- **Radix-Tree HTTP Router (`RadixRouter`)** for `{pathVar}` routes with 8 KB pre-allocated connection buffers

Run the built-in benchmark suite on your machine:

```bash
xiao run examples/benchmark.jam
```

It prints an aligned summary table with latency (`ms`) and throughput (`ops/s`) across **12 real-world workloads**:
1. **Integer Loop & Arithmetic** (`100,000` iterations)
2. **Exact Base-10 Financial Math (`bigDecimal`)** (`10,000` iterations)
3. **Standard Collections** (`orderedMap`, `set`, `queue`, `stack`, `priorityQueue`)
4. **OOP Class Instantiation & Method Dispatch** (`10,000` `make` objects)
5. **JSON Serialization & Deserialization** (`toJson` / `fromJson`, `5,000` iterations)
6. **Text Processing** (`trim`, `toLower`, `replace`, `10,000` ops)
7. **Regex Matching (`pattern.test`)** (`5,000` iterations)
8. **Cryptographic Hashing (`hash.sha256`)** (`5,000` iterations)
9. **In-Memory TTL Cache (`cache.set` + `cache.get`)** (`10,000` ops)
10. **SQLite Parameterized Transaction Insert + Query** (`1,000` rows)
11. **JWT Sign & Verify (`security.signJwt` + `verifyJwt`)** (`2,000` ops)
12. **Concurrent `background` + `channel` Message Passing** (`1,000` messages)

### Sample Observed Baseline (Windows x64 Release Build)

| Workload | Time | Speed |
| :--- | :---: | :---: |
| Integer loop (`100k`) | `43 ms` | `~2,325,581 ops/s` |
| `bigDecimal` math (`10k`) | `15 ms` | `~666,666 ops/s` |
| Collections (`2k x 8 ops`) | `75 ms` | `~213,333 ops/s` |
| OOP `make` + call (`10k`) | `32 ms` | `~312,500 ops/s` |
| JSON roundtrip (`5k`) | `62 ms` | `~80,645 ops/s` |
| Regex `pattern.test` (`5k`) | `264 ms` | `~18,939 ops/s` |
| SHA-256 hashing (`5k`) | `57 ms` | `~87,719 ops/s` |

---

## 2. Complete Feature & Architecture Matrix

| Capability | Xiaolang (`.jam`) | Java (Spring Boot) | Go (Gin + GORM) | Python (FastAPI) | TypeScript (NestJS) | Rust (Axum) | C# (.NET 8) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **Zero-Jargon Plain-English Syntax** | Built-in | No | No | Partial | No | No | No |
| **Single-Binary App / Bundle (`xiao build --bundle`)** | Yes | No (needs JVM) | Yes | No (needs Python/`venv`) | No (needs Node/`node_modules`) | Yes | Optional AOT |
| **Generics, Overloading & Variadic `many`** | Built-in | Built-in | Generics only (no overload) | Dynamic (`*args`) | Generics + Overloads | Generics (no overload) | Built-in |
| **Channels (`channel`) & Scope `cleanup`** | Built-in (`channel`, `cleanup`) | `BlockingQueue` + `try-with-resources` | `chan` + `defer` | `queue.Queue` + `with` | `AsyncGenerator` | `mpsc` + `Drop` | `Channel<T>` + `using` |
| **Exhaustive `match`, Guards, `alias`, `anyOf`, `extend`** | Built-in | `switch` patterns | `switch` only | `match/case` | Union + Type Alias | `match` + Traits | `switch` + Extensions |
| **Full OOP (`class`, `abstract`, `interface`, `private`/`protected`)** | Built-in | Built-in | No (structs only) | Partial (`_var` convention) | Built-in (compile-time) | No (traits/structs) | Built-in |
| **Distinction: `null`/`nil` vs `empty` vs `blank`** | Built-in (`is null/empty/blank`) | Manual helpers | Manual | Manual | Manual (`null`/`undefined`) | `Option<T>` | `string.IsNullOrWhiteSpace` |
| **Safe Navigation & Coalescing** | `maybe ... or ...`, `?.`, `??` | `Optional` / `?.` missing | Manual `if != nil` | Manual | `?.` / `??` | `?` / `unwrap_or` | `?.` / `??` |
| **Exact Financial Decimal (`bigDecimal`)** | Built-in (`bigDecimal`) | `BigDecimal` | External (`shopspring/decimal`) | `decimal.Decimal` | External (`decimal.js`) | External (`rust_decimal`) | Built-in (`decimal`) |
| **Auto-Masking `secret` Type** | Built-in (`"***"` in logs/JSON) | Manual (`@ToString.Exclude`) | Manual | Manual (`SecretStr` in Pydantic) | Manual | External (`secrecy`) | Manual |
| **Boilerplate Reduction (`@Data`, `@Builder`, `@Getter`)** | Built-in | External (Lombok) | Not needed / Manual | `@dataclass` | Manual / Decorators | `#[derive(...)]` | `record` |
| **ORM + Query Builder + Migrations** | Built-in (`@Entity`, `repository`, `database.from`, `xiao migrate`) | JPA + Flyway/Liquibase | GORM + Goose | SQLAlchemy + Alembic | Prisma / TypeORM | SQLx / Diesel | EF Core |
| **Multi-DB (SQLite, Postgres, MySQL, Oracle)** | Unified `database.*` | JDBC | Separate drivers | Separate drivers | Separate drivers | Separate drivers | Separate providers |
| **Redis / Cache + Distributed Lock (`cache.lock`)** | Built-in (with memory fallback) | Spring Data Redis + Redisson | `go-redis` + `redsync` | `redis-py` | `ioredis` + `redlock` | `redis-rs` | `StackExchange.Redis` |
| **REST + WebSocket + Multipart + Static Hosting** | Built-in | Spring Web + WebSocket | Gin + Gorilla WS | FastAPI + Starlette | NestJS + Multer | Axum + Tokio-Tungstenite | ASP.NET Core |
| **Auto Swagger UI (`/docs`) + OpenAPI (`/openapi.json`)** | Built-in | `springdoc-openapi` | `swaggo` | Built-in | `@nestjs/swagger` | `utoipa` | `Swashbuckle` |
| **Prometheus `/metrics` & K8s Health Probes** | Built-in | Micrometer + Actuator | `prometheus/client_golang` | `prometheus-fastapi` | `@willsoto/nestjs-prometheus` | `metrics-exporter` | OpenTelemetry |
| **Declarative `@Transactional`, `@Cacheable`, `@Retry`, `@CircuitBreaker`** | Built-in | Spring AOP + Resilience4j | Manual wrappers | Manual decorators | Custom interceptors | Tower middleware | Polly + EF Core |
| **PDF / Excel `.xlsx` / CSV Export (`report.*`)** | Built-in | JasperReports / POI | `gofpdf` / `excelize` | `reportlab` / `openpyxl` | `pdfkit` / `exceljs` | `printpdf` / `rust_xlsxwriter` | QuestPDF / ClosedXML |
| **Background Jobs (`job.*`), Cron (`@Schedule`), Mail (`mail.*`), Workflow (`workflow.*`)** | Built-in | Quartz + Spring Mail + Camunda | `asynq` + `robfig/cron` | Celery + APScheduler | BullMQ + Nodemailer | Custom / Tokio | Hangfire + Elsa |
| **Security: Argon2/Bcrypt, JWT, OIDC, SSRF/XSS/Timing Helpers** | Built-in | Spring Security | Separate packages | `passlib` + `python-jose` | `passport` + `bcrypt` | `argon2` + `jsonwebtoken` | ASP.NET Identity |
| **Built-in Test Runner + Mocking + Linter + LSP + Hot Reload** | Built-in (`xiao test`, `mock`, `xiao lint`, `xiao lsp`, `xiao dev`) | JUnit + Mockito + Sonar + DevTools | `go test` + `golangci-lint` + `gopls` | `pytest` + `ruff` + `pyright` | Jest + ESLint + `tsserver` | `cargo test` + `clippy` + `rust-analyzer` | xUnit + Moq + Roslyn |
| **Native CPU-Bound Execution Speed** | Bytecode VM (Moderate) | JIT (Very High) | Native AOT (Very High) | Interpreted (Low, GIL) | V8 JIT (High) | Native AOT (Maximum) | JIT / NativeAOT (Very High) |
| **Public Third-Party Package Registry** | Not yet | Maven Central | Go Modules | PyPI | npm | crates.io | NuGet |

---

## 3. Detailed One-by-One Language Benchmarks

### 3.1 Xiaolang vs Java (Spring Boot)

**Where Java Wins:**
- **CPU-Bound Throughput:** JVM HotSpot JIT compiles hot loops to native machine code, outperforming Xiaolang's bytecode VM on heavy compute workloads.
- **Enterprise Ecosystem:** Decades of third-party libraries on Maven Central.

**Where Xiaolang Wins:**
- **Zero Dependency Assembly:** A typical Java microservice requires Maven/Gradle, Spring Boot Starter Web, Spring Data JPA, Lombok, Jackson, Flyway, Micrometer, Springdoc, and Resilience4j. Xiaolang ships all of those in a single `xiao` binary.
- **No `NullPointerException` Surprise:** `null` vs `empty` vs `blank` are first-class language checks (`user is null`, `name is blank`), plus `maybe user.address.city or "Unknown"`.
- **Native `secret` Type:** Java logs can accidentally print passwords unless `@ToString.Exclude` and custom serializers are added everywhere. Xiaolang's `secret(...)` masks itself as `"***"` automatically in `show`, `log.*`, `toJson`, and `@Audited`.
- **Concise Code Comparison:**

```jam
// Xiaolang: Complete validated endpoint with transaction & audit in 12 lines
@Create("/orders")
@Auth
@Transactional
@Audited
function createOrder(@Body @Valid order: CreateOrderDto) {
    fixed saved = OrderRepository.save(order.toEntity(Order))
    return saved.toDto(OrderResponseDto)
}
```

---

### 3.2 Xiaolang vs Go (Golang)

**Where Go Wins:**
- **Raw Execution & Concurrency Scale:** Go compiles to native machine code with an M:N goroutine scheduler capable of handling hundreds of thousands of lightweight concurrent connections with very low memory overhead.

**Where Xiaolang Wins:**
- **True OOP & Design Patterns:** Go lacks `class`, `extends`, `abstract class`, `override`, `private`/`protected`, and constructors. Xiaolang supports full OOP cleanly while keeping syntax beginner-friendly.
- **Clean Error Handling:** Instead of repeating `if err != nil { return err }` on every call, Xiaolang supports typed `try { ... } catch DatabaseError as err { ... } finally { ... }` plus global `server.onError(...)`.
- **Batteries-Included API Layer:** Go's `net/http` requires third-party routers, validators, ORM, Swagger generators, JWT libs, and cron libraries. Xiaolang includes `@Get`, `@Valid`, `database.from(...)`, `/docs`, `security.*`, and `@Schedule` out of the box.

---

### 3.3 Xiaolang vs Python (FastAPI + SQLAlchemy)

**Where Python Wins:**
- **AI / ML / Data Science Ecosystem:** Unmatched ecosystem (`PyTorch`, `NumPy`, `Pandas`, `SciPy`).

**Where Xiaolang Wins:**
- **No Environment Hell:** Python requires `python`, `pip`, `venv`/`poetry`/`uv`, and external ASGI servers (`uvicorn`/`gunicorn`) plus separate workers (`celery` + `redis`). Xiaolang runs from a single standalone binary with built-in HTTP server, `job.*` queue, and `cache.*`.
- **Real OOP Encapsulation & Immutability:** Python's `_private` is only a naming convention and constants are uppercase conventions. Xiaolang enforces `private`, `protected`, and `fixed` at runtime.
- **Readable Control Flow for Beginners:** `for i from 1 to 5` and `if score >= 80 { ... } else { ... }` avoid off-by-one `range(1, 6)` confusion and whitespace-indentation bugs.

---

### 3.4 Xiaolang vs TypeScript / Node.js (NestJS + Prisma)

**Where TypeScript Wins:**
- **Full-Stack JS Ecosystem:** Sharing DTO types directly with React/Next.js frontends and accessing the massive `npm` registry.

**Where Xiaolang Wins:**
- **Financial & Numeric Precision:** JavaScript/TypeScript has only IEEE-754 `number` (`0.1 + 0.2 === 0.30000000000000004`). Xiaolang separates `number` (64-bit int), `decimal` (64-bit float), and **`bigDecimal`** (exact base-10 arithmetic: `bigDecimal.of("0.1") + bigDecimal.of("0.2") == bigDecimal.of("0.3")`).
- **Zero `node_modules` Bloat & Zero Build Step:** No `tsconfig.json`, no `webpack`/`tsc` transpile step, no 500 MB `node_modules` folder.
- **Same Modern Ergonomics:** Xiaolang supports `?.`, `??`, destructuring (`set { name, email } = user`), and arrow lambdas (`x => x * 2`), plus plain-English `maybe ... or ...`.

---

### 3.5 Xiaolang vs Rust (Axum + SQLx)

**Where Rust Wins:**
- **Maximum Performance & Zero-GC Predictability:** Native machine code, zero garbage collection pauses, microsecond tail latency. (Xiaolang's own VM is written in Rust for memory safety.)

**Where Xiaolang Wins:**
- **Developer Velocity & Beginner Accessibility:** Rust requires mastering lifetimes (`'a`), borrow checker rules, `Pin`, `Send + Sync`, and `Arc<Mutex<T>>`. Xiaolang uses automatic Garbage Collection with safe references so business developers can ship APIs in minutes without fighting the compiler.
- **Compile & Iteration Speed:** Instant startup with `xiao run` and `xiao dev` hot reload, compared to Rust's heavy link times.

---

### 3.6 Xiaolang vs C# (.NET / ASP.NET Core)

**Where C# Wins:**
- **Enterprise Microsoft/Azure Integration & JIT Speed:** Mature CLR runtime, LINQ, and high-throughput Kestrel web server.

**Where Xiaolang Wins:**
- **Minimal Ceremony & Portable Simplicity:** No `.csproj` XML, no Dependency Injection container boilerplate, no `async Task<ActionResult<T>>` ceremony. A single `.jam` file can define entities, DTOs, mappers, repositories, and Swagger-documented routes cleanly.

---

## 4. Current Trade-offs & Roadmap Priorities

1. **Bytecode VM vs JIT/AOT:** Ideal for typical I/O-bound microservices, internal tools, and rapid API development; not intended for heavy number-crunching engines.
2. **Third-Party Registry:** All core backend capabilities are built-in (`database`, `cache`, `nosql`, `messages`, `web`, `storage`, `security`, `report`, `workflow`, `mail`, `notify`), reducing external dependency risk, though a future `xiao pkg` registry would unlock community SDKs.
3. **Protocols:** REST, Multipart, WebSockets (`@Live`), and Webhooks are built-in; native gRPC and GraphQL can be added as future modules.
