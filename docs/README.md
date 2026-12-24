# Xiaolang Documentation (`.jam`)

Welcome to the official **Xiaolang** documentation. Every feature, keyword, data type, collection, and backend module has its own dedicated page with clear examples.

---

## 1. Variables & Constants
- [`set`](variables/set.md) — Mutable variables, type annotations, and destructuring
- [`fixed`](variables/fixed.md) — Immutable constants and read-only class fields

## 2. Data Types
- [`number`](types/number.md) — Whole numbers and `.toNumber()`
- [`decimal`](types/decimal.md) — Floating-point numbers and `.toDecimal()`
- [`bigDecimal`](types/bigDecimal.md) — Exact base-10 financial decimals
- [`text`](types/text.md) — Text strings, interpolation, and string methods
- [`yesno`](types/yesno.md) — Boolean logic (`true` / `false`) and `.toYesNo()`
- [`secret`](types/secret.md) — Auto-masking sensitive values (`"***"`)
- [`null`, `nil`, `empty`, `blank`](types/null-nil-empty-blank.md) — Absence vs emptiness vs whitespace checks (`is` / `is not`)
- [`list`](types/list.md) — Ordered lists and `list<T>` generics
- [`record`](types/record.md) — Key-value objects / JSON records
- [`enum`](types/enum.md) — Text-backed enumerations
- [`alias` & `anyOf`](types/alias-and-anyOf.md) — Type aliases and union types
- [`uuid`](types/uuid.md) — UUID v4 generation and `@GeneratedUuid`
- [Date, Time & Durations](types/datetime.md) — `date`, `time`, `dateTime`, `zonedDateTime`, `instant`, `year`, `yearMonth`, `monthDay`, and duration literals

## 3. Standard Collections
- [`map` & `orderedMap`](collections/map.md) — Key-value maps
- [`set`](collections/set-collection.md) — Unique-value sets (`union`, `intersect`, `difference`)
- [`queue`](collections/queue.md) — First-In, First-Out (FIFO) queue
- [`stack`](collections/stack.md) — Last-In, First-Out (LIFO) stack
- [`priorityQueue`](collections/priorityQueue.md) — Min/Max priority heap

## 4. Control Flow & Operators
- [`if` / `else if` / `else`](control-flow/if-else.md) — Branching, single-line `if ... else`, and guard clauses
- [`for`](control-flow/for.md) — Range loops (`for i from 1 to 5`) and collection loops (`for each item in items`)
- [`repeat`](control-flow/repeat.md) — `repeat N times` and `repeat while`
- [`match`](control-flow/match.md) — Pattern matching expressions
- [Safe Navigation (`maybe`, `?.`, `??`, `or`)](control-flow/safe-navigation.md) — Null-safe property access and fallback values
- [`try` / `catch` / `finally`](control-flow/try-catch-finally.md) — Typed exception handling and cleanup

## 5. Functions, Cleanup & Concurrency
- [`function`, Generics, Overloading, `many` & Lambdas (`=>`)](functions/function.md) — Functions, `<T>`, overloading, variadic `many`, closures, and arrow lambdas
- [`cleanup`](functions/cleanup.md) — Scope-exit cleanup blocks (`defer`-style)
- [`background`, `wait for`, `sleep`](functions/background-wait-sleep.md) — Parallel tasks and delays
- [`channel`](functions/channel.md) — Thread-safe FIFO channels across `background` tasks

## 6. Object-Oriented Programming & Architecture
- [`class`, `create`, `make`, `extends`, `super`](oop/class.md) — Classes, constructors, and inheritance
- [`public`, `private`, `protected`](oop/access-modifiers.md) — Encapsulation and access modifiers
- [`abstract`, `override`, `shared`](oop/abstract-and-override.md) — Abstract classes, method overrides, and shared class members
- [`interface` & `implements`](oop/interface.md) — Contracts and polymorphism
- [`extend`](oop/extend.md) — Extension methods on built-in types
- [`dto`](oop/dto.md) — Data Transfer Objects and `.toDto()` / `.toEntity()`
- [`mapper`](oop/mapper.md) — Custom object-to-object mappers
- [`@Entity` & `repository`](oop/entity-and-repository.md) — Lightweight ORM, relationships, and auto-repositories

## 7. Backend, Decorators & Standard Library
- [HTTP Server & Routing](stdlib/http-server-and-routing.md) — `server.*`, `@Get`, `@Create`, `@Update`, `@Delete`, `@Live`, parameter binding, and auto-envelope
- [Declarative Decorators](stdlib/decorators.md) — `@Transactional`, `@Cacheable`, `@Retry`, `@Auth`, `@Role`, `@RateLimit`, `@Timeout`, `@CircuitBreaker`, `@FeatureFlag`, `@Audited`, `@Schedule`
- [Validation & Boilerplate Annotations](stdlib/validation-and-boilerplate.md) — `@Data`, `@Builder`, `@Getter`, `@Setter`, `@Valid`, `@NotBlank`, `@Email`, `validate(...)`
- [`database`](stdlib/database.md) — SQLite, PostgreSQL, MySQL, Oracle, transactions, and `database.from(...)` query builder
- [`cache`](stdlib/cache.md) — Redis & in-memory TTL cache, hashes, and `cache.lock`
- [`nosql`](stdlib/nosql.md) — Document store (`nosql.collection(...)`)
- [`security`](stdlib/security.md) — Password hashing, JWT, OIDC/Keycloak, XSS/SSRF/timing helpers
- [JSON & Serialization](stdlib/json-and-serialization.md) — `toJson`, `fromJson`, `@JsonName`, `@JsonIgnore`, `@JsonStyle`, `@DateFormat`
- [`web` Outbound HTTP Client](stdlib/web-client.md) — `web.get/post/put/delete` with retries, timeouts, and SSRF protection
- [Messaging, Jobs, Mail & Workflows](stdlib/messaging-and-jobs.md) — `messages.*`, `job.*`, `mail.*`, `notify.*`, `workflow.*`
- [Reports, Storage & File I/O](stdlib/report-and-storage.md) — `report.csv/excel/pdf/fromTemplate`, `storage.*`, `file.*`, `path.*`
- [Math, Encoding, Hashing & Regex](stdlib/math-encode-hash-pattern.md) — `math.*`, `encode.*`, `hash.*`, `pattern.*`
- [Config, Resources & Production Ops](stdlib/config-resources-ops.md) — `settings.*`, `config/app.yml`, `resources.*`, `template.*`, `i18n.*`, `migrate.*`, `features.*`, `log.*`, `/docs`, `/metrics`
- [Testing & CLI Reference](stdlib/testing-and-cli.md) — `test(...)`, `mock(...)`, assertions, and `xiao` CLI commands
