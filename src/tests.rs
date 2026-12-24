use crate::compiler::Compiler;
use crate::lexer::Lexer;
use crate::object::Value;
use crate::parser::Parser;
use crate::typecheck::TypeChecker;
use crate::vm::VM;

fn db_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static DB_LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    DB_LOCK
        .get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn eval_jam(source: &str) -> Result<Value, String> {
    let mut lexer = Lexer::new(source);
    let tokens = lexer.tokenize()?;
    let mut parser = Parser::new(tokens);
    let ast = parser.parse()?;
    TypeChecker::check(&ast)?;
    let func = Compiler::compile(&ast)?;
    let mut vm = VM::new("<test>");
    vm.interpret(func)
}

#[test]
fn test_variables_types_and_teacher_hints() {
    let ok = eval_jam(
        r#"
        set a: number = 10
        fixed b: number = 20
        set price: decimal = 3.5
        set active: yesno = yes
        function add(x: number, y: number): number { return x + y }
        if add(a, b) != 30 || !active { throw "math failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);

    assert!(eval_jam(r#"fn hi() {}"#).unwrap_err().contains("function"));
    assert!(eval_jam(r#"let x = 1"#).unwrap_err().contains("set"));
    assert!(eval_jam(r#"const x = 1"#).unwrap_err().contains("fixed"));
    assert!(eval_jam(r#"set x: int = 1"#).unwrap_err().contains("number"));
    assert!(eval_jam(r#"set x: bool = true"#).unwrap_err().contains("yesno"));
}

#[test]
fn test_null_nil_empty_blank_semantics() {
    let ok = eval_jam(
        r#"
        set a = null
        set b = nil
        if !(a is null) || !(b is null) || !(a is nil) { throw "null/nil failed" }
        if !(a is empty) || !(a is blank) { throw "null should be empty & blank" }

        set emptyText = ""
        set spaces = "   \t\n"
        set emptyList = []
        set emptyRecord = {}

        if emptyText is null || emptyList is null || emptyRecord is null {
            throw "empty values must not be null"
        }
        if !(emptyText is empty) || !(emptyList is empty) || !(emptyRecord is empty) {
            throw "is empty failed"
        }
        if spaces is empty { throw "spaces should not be empty" }
        if !(spaces is blank) || !(emptyText is blank) { throw "is blank failed" }
        if !("hello" is not blank) || !([1] is not empty) || !("ok" is not null) {
            throw "is not failed"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_loops_oop_list_methods_and_error_handling() {
    let ok = eval_jam(
        r#"
        set sum = 0
        for i from 1 to 5 {
            if i == 3 { continue }
            sum += i
        }
        if sum != 12 { throw "for from..to failed" }

        set count = 0
        repeat 3 { count += 1 }
        repeat while count < 5 { count += 1 }
        if count != 5 { throw "repeat failed" }

        enum Role { Admin, Member }
        interface Greeter {
            function greet(): text
        }
        class User implements Greeter {
            public set name: text
            public set role: Role
            create(name: text, role: Role = Role.Member) {
                this.name = name
                this.role = role
            }
            function greet(): text {
                return "Hello ${this.name}"
            }
        }

        fixed u = make User("Budi", Role.Admin)
        if !(u is User) || u.greet() != "Hello Budi" { throw "oop failed" }

        fixed nums = [3, 1, 4, 2]
        fixed res = nums.sort().filter(x => x > 1).map(x => x * 10)
        if res.join(",") != "20,30,40" { throw "list chain failed" }

        set seen = 0
        res.each(x => { seen += x })
        if seen != 90 { throw "list.each failed" }

        set caught = ""
        try {
            fixed bad = fromJson("{broken}")
        } catch err {
            caught = err.message
        }
        if caught is blank { throw "catch failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_else_and_typed_catch_clauses() {
    let ok = eval_jam(
        r#"
        // 1. if / else if / else
        function grade(score: number): text {
            if score >= 90 {
                return "A"
            } else if score >= 75 {
                return "B"
            } else {
                return "C"
            }
        }
        if grade(95) != "A" || grade(80) != "B" || grade(50) != "C" {
            throw "if/else if/else failed"
        }

        // 2. Typed catch: JsonError vs DatabaseError vs fallback
        set route = ""
        try {
            fixed x = fromJson("{invalid")
        } catch DatabaseError as err {
            route = "db"
        } catch JsonError as err {
            route = "json:${err.kind}"
        } catch err {
            route = "fallback"
        }
        if route != "json:JsonError" { throw "typed JsonError catch failed: ${route}" }

        // 3. Fallback catch when no typed handler matches
        set fb = ""
        try {
            throw "custom failure"
        } catch DatabaseError as err {
            fb = "db"
        } catch err {
            fb = err.message
        }
        if fb != "custom failure" { throw "fallback catch failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_conversions_text_methods_and_pattern_regex() {
    let ok = eval_jam(
        r#"
        // 1. Unified value conversions (.toText, .toNumber, .toDecimal, .toYesNo)
        if 42.toText() != "42" || (3.5).toText() != "3.5" || true.toText() != "true" {
            throw "primitive toText failed"
        }
        if "42".toNumber() != 42 || "3.14".toDecimal() != 3.14 || "yes".toYesNo() != true || 0.toYesNo() != false {
            throw "text/number conversion failed"
        }

        class Box {
            set label: text
            create(label: text) { this.label = label }
            function toText(): text { return "Box(${this.label})" }
        }
        fixed b = make Box("Gift")
        if b.toText() != "Box(Gift)" { throw "custom class toText failed" }

        // 2. Text convenience methods
        fixed raw = "  Hello Xiaolang  "
        if raw.trim().toUpper() != "HELLO XIAOLANG" { throw "trim/toUpper failed" }
        if !raw.contains("Xiao") || !raw.trim().startsWith("Hello") || !raw.trim().endsWith("lang") {
            throw "contains/startsWith/endsWith failed"
        }
        if "a,b,c".replace(",", "|").split("|").join("-") != "a-b-c" {
            throw "replace/split/join failed"
        }
        if "Xiaolang".substring(0, 4) != "Xiao" || "Xiaolang".indexOf("lang") != 4 || "Xiaolang".indexOf("xyz") != -1 {
            throw "substring/indexOf failed"
        }

        // 3. Regex (.matches, .findAll, .replacePattern, pattern.*)
        if !"order-123".matches("^order-\\d+$") { throw "matches failed" }
        fixed nums = "a12 b345".findAll("\\d+")
        if nums.join(",") != "12,345" { throw "findAll failed" }
        if "a1b2".replacePattern("\\d", "X") != "aXbX" { throw "replacePattern failed" }
        if !pattern.test("\\d+", "id99") || pattern.find("\\d+", "id99") != "99" {
            throw "pattern.test/find failed"
        }
        if pattern.replace("\\s+", "a   b   c", "-") != "a-b-c" {
            throw "pattern.replace failed"
        }

        // Invalid regex must be catchable, not panic
        set badCaught = false
        try {
            pattern.test("[unclosed", "abc")
        } catch err {
            badCaught = true
        }
        if !badCaught { throw "invalid regex should be catchable" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_expanded_cache_api() {
    let ok = eval_jam(
        r#"
        cache.connect("memory://local")
        cache.set("session:1", { user: "Budi" }, 60)
        if !cache.exists("session:1") { throw "cache.exists failed" }
        if cache.ttl("session:1") < 0 { throw "cache.ttl failed" }
        if !cache.expire("session:1", 120) { throw "cache.expire failed" }

        if cache.incr("views:home") != 1 || cache.incr("views:home") != 2 || cache.decr("views:home") != 1 {
            throw "cache.incr/decr failed"
        }

        cache.setField("user:1", "name", "Budi")
        if cache.getField("user:1", "name") != "Budi" || !cache.delField("user:1", "name") {
            throw "cache hash field methods failed"
        }

        // Pagination helper
        fixed pageRes = paginate([1, 2, 3, 4, 5], 2, 2)
        if pageRes.data.join(",") != "3,4" || pageRes.meta.totalPages != 3 || !pageRes.meta.hasNext || !pageRes.meta.hasPrev {
            throw "paginate failed"
        }
        fixed pp = parsePageParams({ query: { page: "2", limit: "250" } })
        if pp.page != 2 || pp.limit != 100 { throw "parsePageParams clamping failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_owasp_security_helpers_and_json_depth_guard() {
    let ok = eval_jam(
        r#"
        if security.escapeHtml("<script>alert('x')</script>") != "&lt;script&gt;alert(&#x27;x&#x27;)&lt;/script&gt;" {
            throw "escapeHtml failed"
        }
        if !security.safeEquals("secret-123", "secret-123") || security.safeEquals("secret-123", "secret-999") {
            throw "safeEquals failed"
        }
        fixed tok = security.randomToken(32)
        if length(tok) != 32 { throw "randomToken length failed" }

        if security.isSafeUrl("http://127.0.0.1:8080") || security.isSafeUrl("http://169.254.169.254/latest") || security.isSafeUrl("http://10.0.0.1") {
            throw "isSafeUrl should block private/metadata IPs"
        }
        if !security.isSafeUrl("https://api.example.com/v1") {
            throw "isSafeUrl should allow public https URLs"
        }

        // JSON depth guard (> 64 levels -> catchable JsonError)
        set deep = ""
        repeat 70 { deep += "[" }
        repeat 70 { deep += "]" }
        set depthCaught = false
        try {
            fromJson(deep)
        } catch JsonError as err {
            depthCaught = true
        }
        if !depthCaught { throw "JSON depth limit should raise JsonError" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_oop_enforcement_secret_and_duration_literals() {
    // 1. Private & protected access enforcement
    let priv_err = eval_jam(
        r#"
        class Vault {
            private set pin: text = "1234"
        }
        fixed v = make Vault()
        show(v.pin)
        "#,
    );
    assert!(priv_err.is_err(), "Private field access should fail");

    let prot_err = eval_jam(
        r#"
        class Base {
            protected set code: number = 99
        }
        fixed b = make Base()
        show(b.code)
        "#,
    );
    assert!(prot_err.is_err(), "Protected field access outside subclass should fail");

    // 2. Abstract class cannot be instantiated
    let abs_err = eval_jam(
        r#"
        abstract class Shape {}
        fixed s = make Shape()
        "#,
    );
    assert!(abs_err.is_err(), "Abstract class cannot be instantiated");

    // 3. Fixed class field cannot be mutated outside create()
    let fixed_err = eval_jam(
        r#"
        class Item {
            fixed id: text = "A1"
            function rename() { this.id = "B2" }
        }
        "#,
    );
    assert!(fixed_err.is_err(), "Fixed field reassignment outside create should fail");

    // 4. Valid super.create, super.method, protected subclass access, override, shared, secret, durations
    let ok = eval_jam(
        r#"
        class Animal {
            protected set name: text
            create(name: text) {
                this.name = name
            }
            function speak(): text {
                return "..."
            }
        }

        class Dog extends Animal {
            create(name: text) {
                super.create(name)
            }
            override function speak(): text {
                return "${this.name}: Woof (${super.speak()})"
            }
        }

        fixed d = make Dog("Rex")
        if d.speak() != "Rex: Woof (...)" { throw "super/override/protected failed" }

        class Counter {
            shared set count: number = 0
            shared function next(): number {
                Counter.count += 1
                return Counter.count
            }
        }
        if Counter.next() != 1 || Counter.next() != 2 || Counter.count != 2 {
            throw "shared members failed"
        }

        // Secret auto-masking
        fixed apiKey = secret("sk_live_999")
        if apiKey.toText() != "***" { throw "secret toText should mask" }
        if toJson({ key: apiKey }) != "{\"key\":\"***\"}" { throw "secret toJson should mask" }
        if !(apiKey == "sk_live_999") { throw "secret explicit comparison should succeed" }

        // Duration literals
        if 5 seconds != 5 || 2 minutes != 120 || 1 hour != 3600 || 1 day != 86400 {
            throw "duration literals failed"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_report_exports_and_static_registration() {
    let ok = eval_jam(
        r#"
        fixed rows = [
            { name: "Budi", role: "admin" },
            { name: "Siti, Jr.", role: "user" }
        ]

        fixed csvResp = report.csv("users.csv", rows)
        if csvResp.status != 200 { throw "csv status should be 200" }
        if !csvResp.contentType.contains("text/csv") { throw "csv contentType mismatch" }
        if !csvResp.body.contains("\"Siti, Jr.\"") { throw "csv quoting failed" }

        fixed xlsxResp = report.excel("users.xlsx", rows, { sheetName: "Users" })
        if xlsxResp.status != 200 { throw "excel status should be 200" }
        if !xlsxResp.contentType.contains("spreadsheetml") { throw "excel contentType mismatch" }

        fixed pdfResp = report.pdf("users.pdf", {
            title: "User Directory",
            rows: rows,
            watermark: "INTERNAL"
        })
        if pdfResp.status != 200 { throw "pdf status should be 200" }
        if pdfResp.contentType != "application/pdf" { throw "pdf contentType mismatch" }

        server.static("/assets", "./public")
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_concurrency_locks_jobs_and_mail() {
    let ok = eval_jam(
        r#"
        // 1. Sleep with millisecond duration
        sleep 20 milliseconds

        // 2. background + wait for + wait for all
        fixed factor = 2
        set t1 = background {
            return 21 * factor
        }
        set t2 = background function() {
            return 100
        }
        set results = wait for all [t1, t2]
        if results[0] != 42 || results[1] != 100 {
            throw "wait for all failed"
        }

        // 3. cache.lock acquires, executes, and releases even on error
        fixed lockedRes = cache.lock("order-lock-1", 2 seconds, function() {
            return "ok"
        })
        if lockedRes != "ok" { throw "cache.lock return mismatch" }

        try {
            cache.lock("order-lock-2", 2 seconds, function() {
                throw "boom"
            })
        } catch err {
            // lock should now be released
        }
        fixed reacquired = cache.lock("order-lock-2", 2 seconds, function() {
            return "reacquired"
        })
        if reacquired != "reacquired" { throw "cache.lock did not release on error" }

        // 4. job.handle + job.enqueue + job.deadLetters
        job.handle("send-welcome", function(payload) {
            return payload.email
        })
        job.enqueue("send-welcome", { email: "budi@example.com" }, { retries: 1 })
        job.enqueue("missing-handler-job", { id: 1 }, { retries: 0 })
        sleep 60 milliseconds
        fixed dead = job.deadLetters()
        if length(dead) < 1 { throw "expected dead letter for missing job handler" }

        // 5. mail.send in mock mode
        fixed m = mail.send({
            to: "budi@example.com",
            subject: "Welcome",
            body: "Hello from Xiaolang!"
        })
        if !m.ok || m.mode != "mock" { throw "mail.send mock mode failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_declarative_decorators() {
    let _db_guard = db_test_lock();
    let ok = eval_jam(
        r#"
        // 1. @Transactional (commit on success, rollback on error)
        database.open(":memory:")
        database.execute("CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL)", [])

        @Transactional
        function insertOk(name) {
            database.execute("INSERT INTO items (name) VALUES (?)", [name])
            return true
        }

        @Transactional
        function insertFail(name) {
            database.execute("INSERT INTO items (name) VALUES (?)", [name])
            throw "force rollback"
        }

        insertOk("kept")
        try {
            insertFail("rolled_back")
        } catch err {
            // expected
        }
        fixed rows = database.query("SELECT name FROM items", [])
        if length(rows) != 1 || rows[0].name != "kept" {
            throw "@Transactional commit/rollback failed"
        }

        // 2. @Cacheable + @CacheEvict
        set computeCalls = 0

        @Cacheable("dec-key-1", 1 minute)
        function expensiveSum(a, b) {
            computeCalls += 1
            return a + b
        }

        @CacheEvict("dec-key-1")
        function clearSumCache() {
            return true
        }

        if expensiveSum(10, 20) != 30 { throw "@Cacheable first call failed" }
        if expensiveSum(10, 20) != 30 { throw "@Cacheable cached call failed" }
        if computeCalls != 1 { throw "@Cacheable should only execute body once" }

        clearSumCache()
        if expensiveSum(10, 20) != 30 { throw "@Cacheable after evict failed" }
        if computeCalls != 2 { throw "@CacheEvict should have cleared cache" }

        // 3. @Retry
        set tries = 0

        @Retry(3, 10 milliseconds)
        function flakyOperation() {
            tries += 1
            if tries < 3 {
                throw "temporary glitch"
            }
            return "recovered"
        }

        if flakyOperation() != "recovered" || tries != 3 {
            throw "@Retry failed"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_lombok_and_validation_annotations() {
    let ok = eval_jam(
        r#"
        // 1. @Data with secret masking + equals + getter/setter
        @Data
        class Account {
            set username: text
            set apiKey: secret
        }

        fixed a1 = make Account("budi", secret("sk_123"))
        fixed a2 = make Account("budi", secret("sk_123"))
        if a1.getUsername() != "budi" { throw "@Data getter failed" }
        a1.setUsername("siti")
        if a1.getUsername() != "siti" { throw "@Data setter failed" }
        if !a1.toText().contains("***") { throw "@Data toText should mask secret" }
        if a1.equals(a2) { throw "@Data equals should be false after mutation" }
        a1.setUsername("budi")
        if !a1.equals(a2) { throw "@Data equals should be true" }

        // 2. @Builder + field validation annotations
        @Builder
        @Getter
        class UserDto {
            @NotBlank
            @Size(3, 20)
            set name: text

            @Required
            @Email
            set email: text

            @Min(18)
            @Max(120)
            set age: number

            @Pattern("^[a-z0-9_]+$")
            set handle: text
        }

        fixed validUser = UserDto.builder()
            .name("Budi")
            .email("budi@example.com")
            .age(25)
            .handle("budi_25")
            .build()
        if validUser.getName() != "Budi" { throw "@Builder + @Getter failed" }

        // Invalid email / blank / min / pattern should raise ValidationError
        set caughtValidation = false
        try {
            UserDto.builder()
                .name("   ")
                .email("not-an-email")
                .age(12)
                .handle("INVALID!")
                .build()
        } catch ValidationError as err {
            caughtValidation = true
        }
        if !caughtValidation { throw "Expected ValidationError from invalid builder" }

        // 3. @Valid on handler
        @Valid(UserDto)
        function handleCreate(req) {
            return { ok: true }
        }
        fixed badResp = handleCreate({
            method: "POST",
            path: "/users",
            body: "{\"name\":\"\",\"email\":\"bad\",\"age\":10,\"handle\":\"BAD\"}"
        })
        if badResp.status != 400 { throw "@Valid should return 400 on invalid JSON body" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);

    // 4. @Immutable prevents reassigning fields outside create()
    let immut_err = eval_jam(
        r#"
        @Immutable
        @Constructor
        class Point {
            set x: number
            set y: number
            function moveX(nx: number) {
                this.x = nx
            }
        }
        "#,
    );
    assert!(immut_err.is_err(), "Expected @Immutable reassignment to fail typecheck");
}

#[test]
fn test_orm_entity_and_repository() {
    let _db_guard = db_test_lock();
    let ok = eval_jam(
        r#"
        database.open(":memory:")

        @Entity
        @Table("orm_users")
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

            @UpdatedAt
            set updatedAt: text
        }

        repository UserRepository for User {}

        database.syncSchema(User)

        // 1. save (insert + update)
        fixed u1 = make User()
        u1.setName("Budi")
        u1.setEmail("budi@example.com")
        UserRepository.save(u1)
        if u1.getId() is null { throw "save should populate auto-increment id" }
        if u1.getCreatedAt() is null || u1.getUpdatedAt() is null {
            throw "save should populate @CreatedAt and @UpdatedAt"
        }

        // 2. findById / findWhere / findFirst / count
        fixed found = UserRepository.findById(u1.getId())
        if found is null || found.getEmail() != "budi@example.com" {
            throw "findById failed"
        }
        if UserRepository.count() != 1 { throw "count should be 1" }
        if !UserRepository.existsById(u1.getId()) { throw "existsById failed" }
        if !UserRepository.existsWhere({ email: "budi@example.com" }) {
            throw "existsWhere failed"
        }

        // 3. saveAll (atomic transaction) + rollback on duplicate unique email
        fixed u2 = make User()
        u2.setName("Siti")
        u2.setEmail("siti@example.com")
        fixed u3 = make User()
        u3.setName("Andi")
        u3.setEmail("andi@example.com")
        UserRepository.saveAll([u2, u3])
        if UserRepository.count() != 3 { throw "saveAll should have inserted 2 more rows" }

        try {
            fixed bad1 = make User()
            bad1.setName("Temp")
            bad1.setEmail("temp@example.com")
            fixed dup = make User()
            dup.setName("Dup")
            dup.setEmail("budi@example.com")
            UserRepository.saveAll([bad1, dup])
        } catch err {
            // rolled back
        }
        if UserRepository.existsWhere({ email: "temp@example.com" }) {
            throw "saveAll should roll back atomically on error"
        }

        // 4. findAllById + upsert + findPage
        fixed batch = UserRepository.findAllById([u2.getId(), u3.getId()])
        if length(batch) != 2 { throw "findAllById failed" }

        fixed up = make User()
        up.setName("Budi Updated")
        up.setEmail("budi@example.com")
        UserRepository.upsert(up, ["email"])
        fixed reloaded = UserRepository.findFirst({ email: "budi@example.com" })
        if reloaded.getName() != "Budi Updated" { throw "upsert failed to update existing row" }

        fixed page1 = UserRepository.findPage(1, 2, { sortBy: "name", order: "asc" })
        if length(page1.data) != 2 || page1.meta.total != 3 || !page1.meta.hasNext {
            throw "findPage failed"
        }

        // 5. SoftDelete via deleteById + deleteAllById
        UserRepository.deleteById(u1.getId())
        if UserRepository.findById(u1.getId()) is not null {
            throw "@SoftDelete should hide deleted row from findById"
        }
        if UserRepository.count() != 2 { throw "count should exclude soft-deleted row" }

        UserRepository.deleteAllById([u2.getId(), u3.getId()])
        if UserRepository.count() != 0 { throw "deleteAllById should soft-delete remaining rows" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_enterprise_api_ergonomics() {
    let _db_guard = db_test_lock();
    let ok = eval_jam(
        r#"
        database.open(":memory:")

        // 1. Text-backed enum + uuid + @GeneratedUuid + @Column({ updatable: false })
        enum AccountRole { ADMIN, MEMBER }
        if AccountRole.ADMIN != "ADMIN" { throw "enum should be text-backed" }
        if !uuid.isValid(uuid.new()) { throw "uuid.new() should be valid UUID v4" }

        @Entity
        @Table("accounts_v2")
        @Data
        @EmptyConstructor
        class Account {
            @Id
            @GeneratedUuid
            set id: text

            @Column({ name: "email", creatable: true, updatable: false, nullable: false })
            @Required
            @Email
            set email: text

            @NotBlank
            set name: text

            set role: text
        }

        dto CreateAccountDto {
            @NotBlank name: text,
            @Required @Email email: text,
            role: text = "MEMBER"
        }

        repository AccountRepo for Account {}
        database.syncSchema(Account)

        fixed dtoIn = CreateAccountDto.builder()
            .name("Budi")
            .email("budi@example.com")
            .role(AccountRole.ADMIN)
            .build()

        // Internal call returns raw entity/DTO
        fixed acc = dtoIn.fromDto(Account)
        AccountRepo.save(acc)
        if !uuid.isValid(acc.getId()) { throw "@GeneratedUuid did not populate id" }

        // @Column({ updatable: false }) prevents changing email on update
        acc.setName("Budi Updated")
        acc.setEmail("hacked@example.com")
        AccountRepo.save(acc)
        fixed reloaded = AccountRepo.findById(acc.getId())
        if reloaded.getEmail() != "budi@example.com" {
            throw "updatable: false column should not change on update"
        }
        if reloaded.getName() != "Budi Updated" {
            throw "updatable column should update"
        }

        // 2. GORM-style fluent query builder
        fixed extra = make Account()
        extra.setName("Siti")
        extra.setEmail("siti@example.com")
        extra.setRole(AccountRole.MEMBER)
        AccountRepo.save(extra)

        fixed admins = database.from(Account)
            .where("role", "=", AccountRole.ADMIN)
            .in("email", ["budi@example.com", "other@example.com"])
            .orderBy("name", "asc")
            .limit(10)
            .all()
        if length(admins) != 1 || admins[0].getName() != "Budi Updated" {
            throw "query builder where/in/orderBy/limit failed"
        }

        fixed grouped = database.from(Account)
            .select(["role"])
            .groupBy("role")
            .having("count", ">=", 1)
            .all()
        if length(grouped) != 2 {
            throw "query builder groupBy/having failed"
        }

        // 3. {id} route + @Path + @Bearer + @Body @Valid + Auto Response Envelope
        @Get("/accounts/{id}")
        @Message("Account loaded")
        function getAccount(@Path("id") id: text, @Bearer token: text) {
            return AccountRepo.findById(id)
        }

        @Create("/accounts")
        function createAccount(@Body @Valid body: CreateAccountDto) {
            return body
        }

        // Missing @Bearer -> 401 envelope
        fixed unauth = getAccount({
            method: "GET",
            path: "/accounts/1",
            params: { id: acc.getId() },
            headers: {}
        })
        if unauth.status != 401 { throw "@Bearer should return 401 when missing" }

        // Invalid @Body @Valid -> 400 envelope with details
        fixed badBody = createAccount({
            method: "POST",
            path: "/accounts",
            body: "{\"name\":\"\",\"email\":\"not-email\"}"
        })
        if badBody.status != 400 { throw "@Body @Valid should return 400 on invalid input" }
        fixed badParsed = fromJson(badBody.body)
        if badParsed.status != "error" || badParsed.error.code != "VALIDATION_ERROR" {
            throw "Expected standard error envelope"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);

    // 4. Route matching {pathVar}
    let matched = crate::http_runtime::match_route("/users/{id}/orders/{orderId}", "/users/42/orders/99");
    assert!(matched.is_some());
    let m = matched.unwrap();
    assert_eq!(m.get("id").map(|s| s.as_str()), Some("42"));
    assert_eq!(m.get("orderId").map(|s| s.as_str()), Some("99"));
}

#[test]
fn test_json_annotations_datetime_and_mapper() {
    let _db_guard = db_test_lock();
    let ok = eval_jam(
        r#"
        database.open(":memory:")

        // 1. Complete Date & Time system
        fixed d = date.parse("2026-12-24")
        if d.year != 2026 || d.month != 12 || d.day != 24 || d.dayOfWeek != "THURSDAY" {
            throw "date properties failed"
        }
        fixed d2 = d.addDays(7)
        if d2.toText() != "2026-12-31" || !d.isBefore(d2) || !d2.isAfter(d) || d2.diffDays(d) != 7 {
            throw "date arithmetic/comparison failed"
        }
        fixed t = time.parse("10:30:00")
        if t.hour != 10 || t.minute != 30 { throw "time parse failed" }
        fixed dt = dateTime.parse("2026-12-24T10:30:00")
        if dt.format("yyyy/MM/dd HH:mm") != "2026/12/24 10:30" { throw "dateTime format failed" }
        fixed zdt = zonedDateTime.now("Asia/Jakarta")
        if !zdt.toText().contains("+07:00[Asia/Jakarta]") { throw "zonedDateTime zone failed" }
        fixed inst = instant.now()
        if !inst.toText().endsWith("Z") { throw "instant should end with Z" }
        fixed ym = yearMonth.of(2026, 12)
        fixed md = monthDay.of(12, 24)
        fixed yr = year.of(2026)
        if ym.toText() != "2026-12" || md.toText() != "12-24" || yr.toText() != "2026" {
            throw "year/yearMonth/monthDay failed"
        }

        // 2. JSON annotations (@JsonStyle, @JsonName, @JsonIgnore, @DateFormat) + snake_case DB columns
        @Entity
        @Table("profiles")
        @Data
        @EmptyConstructor
        class Profile {
            @Id
            @AutoIncrement
            set id: number

            set firstName: text
            set lastName: text
            set birthDate: date
            set passwordHash: text
        }

        @JsonStyle("snake_case")
        dto ProfileDto {
            @JsonName("display_name")
            fullName: text,
            @DateFormat("yyyy/MM/dd")
            userBirthDate: date,
            @JsonIgnore
            internalSecret: text
        }

        mapper ProfileMapper from Profile to ProfileDto {
            map fullName = source.firstName + " " + source.lastName
            map userBirthDate = source.birthDate
            ignore passwordHash
        }

        database.syncSchema(Profile)

        fixed p = make Profile()
        p.setFirstName("Budi")
        p.setLastName("Santoso")
        p.setBirthDate(d)
        p.setPasswordHash("secret-hash")
        repository ProfileRepo for Profile {}
        ProfileRepo.save(p)

        // Verify snake_case DB column 'first_name' was created & populated
        fixed rawRows = database.query("SELECT first_name, birth_date FROM profiles", [])
        if length(rawRows) != 1 || rawRows[0].first_name != "Budi" || rawRows[0].birth_date != "2026-12-24" {
            throw "snake_case DB column mapping failed"
        }

        fixed mapped = ProfileMapper.map(p)
        fixed mappedJson = toJson(mapped)
        if !mappedJson.contains("\"display_name\":\"Budi Santoso\"") {
            throw "@JsonName failed in toJson"
        }
        if !mappedJson.contains("\"user_birth_date\":\"2026/12/24\"") {
            throw "@JsonStyle + @DateFormat failed in toJson"
        }
        if mappedJson.contains("passwordHash") {
            throw "mapper ignore failed"
        }

        // Zero-config toDtoList
        dto SimpleProfileDto {
            firstName: text,
            lastName: text
        }
        fixed dtoList = [p].toDtoList(SimpleProfileDto)
        if length(dtoList) != 1 || dtoList[0].getFirstName() != "Budi" {
            throw "toDtoList failed"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_math_bigdecimal_encode_hash_file_and_match() {
    let ok = eval_jam(
        r#"
        // 1. math.*
        if math.clamp(15, 0, 10) != 10 { throw "math.clamp failed" }
        if math.sum([1, 2, 3, 4]) != 10 { throw "math.sum failed" }
        if math.avg([2, 4, 6]) != 4 { throw "math.avg failed" }
        fixed r = math.randomInt(1, 3)
        if r < 1 || r > 3 { throw "math.randomInt out of range" }
        if math.pi < 3.14 || math.e < 2.71 { throw "math constants failed" }

        // 2. bigDecimal exact financial arithmetic
        fixed a = bigDecimal.of("0.1")
        fixed b = bigDecimal.of("0.2")
        fixed sum = a + b
        if !(sum == bigDecimal.of("0.3")) || sum.toText() != "0.3" {
            throw "bigDecimal 0.1 + 0.2 should equal 0.3 exactly"
        }
        fixed tax = (bigDecimal.of("19.99") * bigDecimal.of("0.075")).round(2, "halfUp")
        if tax.toText() != "1.50" { throw "bigDecimal round halfUp failed" }

        // 3. encode.* & hash.*
        fixed b64 = encode.base64("hello")
        if encode.fromBase64(b64) != "hello" { throw "encode base64 roundtrip failed" }
        fixed u = encode.url("hello world!")
        if encode.fromUrl(u) != "hello world!" { throw "encode url roundtrip failed" }
        if encode.hex("AB") != "4142" { throw "encode.hex failed" }
        if length(hash.sha256("xiao")) != 64 { throw "hash.sha256 length failed" }
        if length(hash.hmacSha256("secret", "payload")) != 64 { throw "hash.hmacSha256 failed" }

        // 4. path.* & file.*
        fixed p = path.join(".", "_xiao_test_tmp.txt")
        file.write(p, "line1\n")
        file.append(p, "line2")
        if !file.exists(p) { throw "file.exists failed" }
        if file.read(p) != "line1\nline2" { throw "file.read/append failed" }
        file.delete(p)
        if file.exists(p) { throw "file.delete failed" }

        // 5. match expression
        enum OrderStatus { PENDING, PAID, CANCELLED }
        fixed orderStatus = OrderStatus.PAID
        fixed label = match orderStatus {
            "PENDING" => "Waiting for payment",
            "PAID" => "Processing order",
            "CANCELLED" => "Order cancelled",
            else => "Unknown status"
        }
        if label != "Processing order" { throw "match expression failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_bcrypt_argon2_and_nosql() {
    let ok = eval_jam(
        r#"
        // 1. Explicit bcrypt & argon2 password hashing + auto-detection
        fixed hBcrypt = security.hashPassword("secret123", { algorithm: "bcrypt", cost: 4 })
        if !hBcrypt.startsWith("$2b$") || !security.verifyPassword("secret123", hBcrypt) {
            throw "bcrypt hash/verify failed"
        }
        fixed hArgon = security.hashPassword("secret123", { algorithm: "argon2", cost: 2 })
        if !hArgon.startsWith("$argon2id$") || !security.verifyPassword("secret123", hArgon) {
            throw "argon2 hash/verify failed"
        }
        if security.verifyPassword("wrong", hArgon) {
            throw "argon2 should reject wrong password"
        }

        // 2. nosql.* document store
        nosql.connect("memory://docs")
        fixed users = nosql.collection("users_test")
        users.insert({ name: "Budi", role: "ADMIN" })
        users.insert({ name: "Siti", role: "MEMBER" })
        if length(users.find({ role: "ADMIN" })) != 1 { throw "nosql.find failed" }
        fixed one = users.findOne({ name: "Siti" })
        if one is null || one.role != "MEMBER" { throw "nosql.findOne failed" }
        users.update({ name: "Siti" }, { role: "ADMIN" })
        if length(users.find({ role: "ADMIN" })) != 2 { throw "nosql.update failed" }
        users.delete({ name: "Budi" })
        if length(users.find({})) != 1 { throw "nosql.delete failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_circuit_breaker_and_feature_flags() {
    std::env::set_var("FEATURE_NEW_CHECKOUT", "true");
    let ok = eval_jam(
        r#"
        // 1. features.isEnabled
        if !features.isEnabled("new_checkout") {
            throw "expected FEATURE_NEW_CHECKOUT to be enabled"
        }
        if features.isEnabled("disabled_flag_xyz") {
            throw "expected unset flag to be disabled"
        }

        // 2. @CircuitBreaker state transitions: Closed -> Open -> HalfOpen -> Closed
        set shouldFail = true

        @CircuitBreaker(2, 60 milliseconds)
        function callPartner() {
            if shouldFail {
                throw "partner down"
            }
            return "partner-ok"
        }

        // 2 failures trip the breaker to Open
        for i from 1 to 2 {
            try { callPartner() } catch err {}
        }

        // Next call while Open must fail fast with CircuitOpenError
        set tripped = false
        try {
            callPartner()
        } catch CircuitOpenError as err {
            tripped = true
        }
        if !tripped { throw "expected CircuitOpenError while circuit is Open" }

        // Wait past cooldown -> HalfOpen -> succeeds -> Closed
        sleep 80 milliseconds
        shouldFail = false
        if callPartner() != "partner-ok" { throw "expected circuit to recover after cooldown" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_workflow_mocking_and_lint() {
    let ok = eval_jam(
        r#"
        // 1. Camunda-style workflow engine
        workflow.define("loan_approval", [step("submit"), step("review"), step("approve")])
        fixed wf = workflow.start("loan_approval", { amount: 5000 })
        assertEquals(wf.currentStep, "submit")
        assertEquals(wf.status, "RUNNING")

        fixed wf2 = workflow.advance(wf.id, "next", "budi")
        assertEquals(wf2.currentStep, "review")
        workflow.advance(wf.id, "next", "siti")
        fixed wfDone = workflow.advance(wf.id, "approve", "manager")
        assertEquals(wfDone.status, "COMPLETED")
        assertEquals(workflow.status(wf.id).status, "COMPLETED")

        // 2. Mockito-style mocking + assertThrows
        fixed repoMock = mock("UserRepository")
        repoMock.when("findById").returns({ id: "1", name: "Budi" })
        fixed u = repoMock.findById("1")
        assertEquals(u.name, "Budi")
        repoMock.verify("findById", 1)

        assertTrue(true)
        assertThrows(function() {
            throw "expected failure"
        })
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);

    // 3. Static analysis (xiao lint)
    let issues = crate::lint::lint_source(
        "bad.jam",
        r#"
        fixed apiKey = "hardcoded-secret-123"
        @Create("/items")
        function addItem(req) {
            set unusedVar = 42
            return database.query("SELECT * FROM items WHERE id = " + req.params.id, [])
        }
        "#,
    );
    assert!(issues.iter().any(|i| i.rule == "HARDCODED_SECRET"));
    assert!(issues.iter().any(|i| i.rule == "MISSING_VALID"));
    assert!(issues.iter().any(|i| i.rule == "UNUSED_VARIABLE"));
    assert!(issues.iter().any(|i| i.rule == "RAW_SQL_CONCAT"));
}

#[test]
fn test_audited_entity_and_secret_masking() {
    let _db_guard = db_test_lock();
    let ok = eval_jam(
        r#"
        database.open(":memory:")

        @Entity
        @Table("audited_users")
        @Audited
        @Data
        @EmptyConstructor
        class AuditedUser {
            @Id
            @AutoIncrement
            set id: number
            set name: text
            set apiSecret: secret
        }

        repository AuditedUserRepo for AuditedUser {}
        database.syncSchema(AuditedUser)

        fixed u = make AuditedUser()
        u.setName("Budi")
        u.setApiSecret(secret("top-secret-999"))
        AuditedUserRepo.save(u)

        u.setName("Budi v2")
        AuditedUserRepo.save(u)

        AuditedUserRepo.deleteById(u.getId())

        fixed logs = database.query("SELECT action, old_value, new_value FROM audit_logs ORDER BY rowid ASC", [])
        if length(logs) != 3 { throw "expected 3 audit log entries (CREATE, UPDATE, DELETE)" }
        if logs[0].action != "CREATE" || logs[1].action != "UPDATE" || logs[2].action != "DELETE" {
            throw "audit log actions mismatch"
        }
        if logs[0].new_value.contains("top-secret-999") || !logs[0].new_value.contains("***") {
            throw "audit log should mask secret fields as ***"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_human_friendly_single_line_syntax() {
    let ok = eval_jam(
        r#"
        // 1. Safe navigation (maybe + or)
        fixed user = { name: "Budi", address: null }
        fixed city = maybe user.address.city or "Unknown"
        if city != "Unknown" { throw "maybe + or failed for null nested field" }

        fixed nullUser = null
        fixed fallbackName = maybe nullUser.profile.name or "Guest"
        if fallbackName != "Guest" { throw "maybe + or failed for null root" }

        fixed realUser = { address: { city: "Jakarta" } }
        fixed realCity = maybe realUser.address.city or "Unknown"
        if realCity != "Jakarta" { throw "maybe + or failed for non-null chain" }

        // 2. Single-line if ... else
        fixed age = 20
        fixed label = "Adult" if age >= 18 else "Minor"
        if label != "Adult" { throw "single-line if/else failed" }

        // 3. Single-line guard clause
        function checkNull(x) {
            if x is null return "was-null"
            return "not-null"
        }
        if checkNull(null) != "was-null" || checkNull(1) != "not-null" {
            throw "single-line guard clause failed"
        }

        // 4. Destructuring + lightweight generics
        fixed { name } = user
        fixed [first, second] = [10, 20]
        fixed tags: list<text> = ["a", "b"]
        if name != "Budi" || first != 10 || second != 20 || length(tags) != 2 {
            throw "destructuring or generics failed"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}


#[test]
fn test_standard_collections_and_optional_operators() {
    let ok = eval_jam(
        r#"
        // 1. map & orderedMap
        fixed m = orderedMap.new()
        m.set("b", 2).set("a", 1).set(100, "num-key")
        if m.get("a") != 1 || m.get("missing", 99) != 99 || !m.has(100) || m.size() != 3 {
            throw "orderedMap failed"
        }
        if m.keys()[0] != "b" { throw "orderedMap should preserve insertion order" }
        m.remove("b")
        if m.has("b") || m.size() != 2 { throw "orderedMap remove failed" }

        // 2. set (unique + union/intersect/difference)
        fixed s1 = set.of([1, 2, 2, 3])
        fixed s2 = set.of([3, 4])
        if s1.size() != 3 || !s1.has(2) { throw "set.of failed" }
        if s1.union(s2).size() != 4 { throw "set.union failed" }
        if s1.intersect(s2).toList()[0] != 3 { throw "set.intersect failed" }
        if s1.difference(s2).size() != 2 { throw "set.difference failed" }

        // 3. queue (FIFO) & stack (LIFO)
        fixed q = queue.new()
        q.enqueue("first").enqueue("second")
        if q.peek() != "first" || q.dequeue() != "first" || q.dequeue() != "second" || !q.isEmpty() {
            throw "queue FIFO failed"
        }

        fixed st = stack.new()
        st.push("a").push("b")
        if st.peek() != "b" || st.pop() != "b" || st.pop() != "a" || !st.isEmpty() {
            throw "stack LIFO failed"
        }

        // 4. priorityQueue (min & max)
        fixed pq = priorityQueue.new("min")
        pq.push("low", 10).push("urgent", 1).push("med", 5)
        if pq.peek() != "urgent" || pq.pop() != "urgent" || pq.pop() != "med" || pq.size() != 1 {
            throw "priorityQueue min failed"
        }

        // 5. ?. and ?? operators
        fixed obj = { profile: null }
        fixed city = obj.profile?.city ?? "Jakarta"
        if city != "Jakarta" { throw "?. / ?? failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);
}

#[test]
fn test_nan_boxing_constant_folding_jamc_and_radix_router() {
    use crate::chunk::{Chunk, OpCode};
    use crate::http_runtime::RadixRouter;
    use crate::object::{NanValue, Value};

    // 1. NanValue 8-byte NaN-boxing roundtrip
    assert_eq!(std::mem::size_of::<NanValue>(), 8);
    for v in [
        Value::Null,
        Value::Bool(true),
        Value::Bool(false),
        Value::Int(0),
        Value::Int(-42),
        Value::Int(1_000_000_007),
        Value::Float(3.14159),
        Value::Obj(12345),
    ] {
        let packed = NanValue::from_value(v).expect("should pack");
        assert_eq!(packed.to_value(), v);
    }

    // 2. Constant folding, dead branch elimination, and IncLocalAndJump superinstruction
    let ok = eval_jam(
        r#"
        fixed x = 10 + 20 * 3
        if x != 70 { throw "constant folding failed" }
        if false {
            throw "dead branch should be eliminated"
        }
        set total = 0
        for i from 1 to 100 {
            total = total + i
        }
        if total != 5050 { throw "for range loop failed" }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);

    // 3. .jamc serialization/deserialization roundtrip
    let mut chunk = Chunk::new();
    let c = chunk.add_constant(crate::chunk::ConstantValue::Int(77));
    chunk.write(OpCode::Constant(c), 1);
    chunk.write(OpCode::Return, 1);
    let hash = Chunk::source_hash("fixed x = 77");
    let bytes = chunk.serialize_jamc(hash);
    let decoded = Chunk::deserialize_jamc(&bytes, hash).expect("valid jamc");
    assert_eq!(decoded.code.len(), 2);
    assert!(Chunk::deserialize_jamc(&bytes, hash ^ 1).is_none());

    // 4. RadixRouter matching with {pathVar}
    let mut router = RadixRouter::new();
    router.insert("GET", "/users/{id}/orders/{orderId}", 7);
    let (idx, params) = router
        .lookup("GET", "/users/42/orders/99")
        .expect("route should match");
    assert_eq!(idx, 7);
    assert_eq!(params.get("id").map(String::as_str), Some("42"));
    assert_eq!(params.get("orderId").map(String::as_str), Some("99"));
    assert!(router.lookup("GET", "/users/42/orders/99").is_some());

    // 5. Reject :param syntax with plain-English hint
    let bad_route = eval_jam(
        r#"
        @Get("/users/:id")
        function getUser(@PathVariable id: number) {
            return { id: id }
        }
        "#,
    );
    let err_msg = bad_route.expect_err("Expected :id route to be rejected");
    assert!(
        err_msg.contains("Use \"{id}\" instead and bind it with @PathVariable"),
        "Unexpected error: {}",
        err_msg
    );

    // 6. @PathVariable & @Param compile cleanly with {pathVar}
    let good_route = eval_jam(
        r#"
        @Get("/users/{id}")
        function getUser(@PathVariable id: number, @Param("page") page: number = 1) {
            return { id: id, page: page }
        }
        "#,
    );
    assert!(good_route.is_ok(), "Expected Ok, got {:?}", good_route);

    // 7. Route/Param cross-check fails fast on missing or mismatched @PathVariable
    let missing_pv = eval_jam(
        r#"
        @Get("/users/{id}")
        function getUser(@Param("page") page: number = 1) {
            return { page: page }
        }
        "#,
    );
    let missing_err = missing_pv.expect_err("Expected missing @PathVariable to fail");
    assert!(missing_err.contains("no matching @PathVariable(\"id\")"), "Unexpected: {}", missing_err);

    let extra_pv = eval_jam(
        r#"
        @Get("/users")
        function listUsers(@PathVariable("ghost") ghost: text) {
            return { ghost: ghost }
        }
        "#,
    );
    let extra_err = extra_pv.expect_err("Expected unmatched @PathVariable to fail");
    assert!(extra_err.contains("does not match any {ghost} placeholder"), "Unexpected: {}", extra_err);
}

#[test]
fn test_nan_value_preserves_secret_and_gc_heap_objects() {
    use crate::gc::GcHeap;
    use crate::json::to_json;
    use crate::object::{BigDecimalVal, DateTimeKind, DateTimeVal, NanValue, Obj, Value};

    let mut heap = GcHeap::new();
    let sec_id = heap.alloc(Obj::Secret("super-secret-key".to_string()));
    let bd_id = heap.alloc(Obj::BigDecimal(BigDecimalVal { coeff: 12345, scale: 2 }));
    let dt_id = heap.alloc(Obj::DateTimeVal(DateTimeVal {
        kind: DateTimeKind::Instant,
        year: 2026,
        month: 12,
        day: 24,
        hour: 5,
        minute: 0,
        second: 0,
        offset_secs: 0,
        zone_name: "UTC".to_string(),
    }));
    let dead_id = heap.alloc(Obj::String("unreachable".to_string()));

    let sec_nan = NanValue::from_value(Value::Obj(sec_id)).unwrap();
    let bd_nan = NanValue::from_value(Value::Obj(bd_id)).unwrap();
    let dt_nan = NanValue::from_value(Value::Obj(dt_id)).unwrap();

    // Unbox and verify secret masking + GC root preservation
    let roots = vec![sec_nan.to_value(), bd_nan.to_value(), dt_nan.to_value()];
    heap.collect(&roots, &[]);

    assert_eq!(sec_nan.to_value().display(&heap), "***");
    assert_eq!(to_json(&heap, &sec_nan.to_value()), "\"***\"");
    assert!(heap.get(bd_id).is_some());
    assert!(heap.get(dt_id).is_some());
    assert!(heap.get(dead_id).is_none());
}

#[test]
fn test_generics_overloading_many_cleanup_channel_extend_and_exhaustive_match() {
    let ok = eval_jam(
        r#"
        // 1. Type alias, anyOf union, user generic class & generic function
        alias UserId = anyOf(text, number)
        set uid: UserId = 101
        uid = "usr-101"

        class Box<T> {
            set value: T
            create(value: T) { this.value = value }
        }
        function firstOf<T>(items: list<T>) -> T {
            return items.first()
        }
        fixed b = make Box<text>("hello")
        if b.value != "hello" || firstOf([10, 20]) != 10 {
            throw "generics failed"
        }

        // 2. Method / function overloading + variadic `many`
        function greet() { return "Hi!" }
        function greet(name: text) { return "Hi, ${name}!" }
        if greet() != "Hi!" || greet("Budi") != "Hi, Budi!" {
            throw "overloading failed"
        }

        function sumAll(many nums) {
            set total = 0
            for each n in nums { total = total + n }
            return total
        }
        if sumAll(1, 2, 3, 4) != 10 {
            throw "variadic many failed"
        }

        // 3. Single-word `cleanup`
        set trace = []
        function workWithCleanup() {
            cleanup { trace.push("closed") }
            trace.push("running")
            return 42
        }
        if workWithCleanup() != 42 || trace.length() != 2 || trace[1] != "closed" {
            throw "cleanup failed"
        }

        // 4. Channels across `background` tasks
        set ch = channel.new(4)
        set sender = background {
            ch.send("msg-1")
            ch.send("msg-2")
            ch.close()
            return true
        }
        wait for sender
        if ch.receive() != "msg-1" || ch.receiveWithin(1 second) != "msg-2" || ch.receive() is not null {
            throw "channel failed"
        }

        // 5. Python-style list helpers & TS-style record.with
        fixed nums = [10, 20, 30, 40]
        if nums.slice(1, 3)[0] != 20 || nums.last() != 40 || nums.fromEnd(1) != 30 {
            throw "list slice/end failed"
        }
        fixed doubled = nums.where(x => x > 15).transform(x => x * 2)
        if doubled.length() != 3 || doubled[0] != 40 {
            throw "where/transform failed"
        }
        fixed merged = [1, 2].merge([3, 4])
        fixed combined = list.combine([5], [6])
        if merged.length() != 4 || combined[1] != 6 {
            throw "merge/combine failed"
        }
        fixed user = { name: "Budi", role: "MEMBER" }
        fixed admin = user.with({ role: "ADMIN" })
        if user.role != "MEMBER" || admin.role != "ADMIN" {
            throw "record.with failed"
        }

        // 6. Kotlin-style `extend` & match pattern guards
        extend text {
            function toSlug() {
                return this.trim().toLower().replace(" ", "-")
            }
        }
        if "  Hello World  ".toSlug() != "hello-world" {
            throw "extend failed"
        }

        set bucket = ""
        match 25 {
            when x where x > 20 => { bucket = "big" },
            else => { bucket = "small" }
        }
        if bucket != "big" {
            throw "match guard failed"
        }
        "#,
    );
    assert!(ok.is_ok(), "Expected Ok, got {:?}", ok);

    // 7. Exhaustive enum match check
    let non_exhaustive = eval_jam(
        r#"
        enum Color { Red, Green, Blue }
        fixed c: Color = Color.Red
        match c {
            Color.Red => show("red")
        }
        "#,
    );
    let err = non_exhaustive.expect_err("Expected non-exhaustive enum match to fail");
    assert!(err.contains("not exhaustive") && err.contains("Blue"), "Unexpected: {}", err);
}

#[test]
fn test_git_package_spec_toml_lock_and_resolution() {
    use crate::pkg::{
        parse_get_args, parse_pkg_spec, read_lock_file, read_toml_sections,
        resolve_import_path_in_base, resolve_plugin_path_in_base, validate_pure_xiaolang_dir,
        write_lock_file, write_toml_sections, GetRequest, TomlManifest,
    };
    use std::collections::BTreeMap;

    // 1. Parse shorthand with @version, full HTTPS URL, and cross-language WASM mode
    let s1 = parse_pkg_spec("github.com/xiaojam/mathutils@v1.0.0").expect("valid shorthand");
    assert_eq!(s1.key, "github.com/xiaojam/mathutils");
    assert_eq!(s1.git_url, "https://github.com/xiaojam/mathutils.git");
    assert_eq!(s1.version.as_deref(), Some("v1.0.0"));

    let s2 = parse_pkg_spec("https://gitlab.com/acme/auth.git@main").expect("valid https");
    assert_eq!(s2.key, "gitlab.com/acme/auth");
    assert_eq!(s2.version.as_deref(), Some("main"));

    let wasm_req = parse_get_args(&[
        "rust".to_string(),
        "github.com/acme/image-resizer@v2.1.0".to_string(),
    ])
    .expect("valid wasm get");
    match wasm_req {
        GetRequest::WasmPlugin { lang, spec } => {
            assert_eq!(lang, "rust");
            assert_eq!(spec.key, "github.com/acme/image-resizer");
            assert_eq!(spec.version.as_deref(), Some("v2.1.0"));
        }
        _ => panic!("Expected WasmPlugin"),
    }

    // 2. xiao.toml ([dependencies] & [plugins]) + xiao.lock roundtrip
    let tmp = std::env::temp_dir().join(format!("xiao_pkg_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let toml_path = tmp.join("xiao.toml");
    let mut manifest = TomlManifest::default();
    manifest
        .dependencies
        .insert("github.com/xiaojam/mathutils".to_string(), "v1.0.0".to_string());
    manifest
        .plugins
        .insert("github.com/acme/image-resizer".to_string(), "rust@v2.1.0".to_string());
    write_toml_sections(&toml_path, &manifest).unwrap();
    let read_manifest = read_toml_sections(&toml_path);
    assert_eq!(
        read_manifest
            .dependencies
            .get("github.com/xiaojam/mathutils")
            .map(String::as_str),
        Some("v1.0.0")
    );
    assert_eq!(
        read_manifest
            .plugins
            .get("github.com/acme/image-resizer")
            .map(String::as_str),
        Some("rust@v2.1.0")
    );

    let lock_path = tmp.join("xiao.lock");
    let mut locks = BTreeMap::new();
    locks.insert(
        "github.com/xiaojam/mathutils".to_string(),
        ("v1.0.0".to_string(), "abc12345".to_string()),
    );
    write_lock_file(&lock_path, &locks).unwrap();
    let read_locks = read_lock_file(&lock_path);
    assert_eq!(
        read_locks.get("github.com/xiaojam/mathutils"),
        Some(&("v1.0.0".to_string(), "abc12345".to_string()))
    );

    // 3. Pure Xiaolang validation & automatic non-Xiaolang language detection
    let pure_dir = tmp.join("pure_pkg");
    std::fs::create_dir_all(&pure_dir).unwrap();
    std::fs::write(pure_dir.join("mod.jam"), "export fixed v = 1").unwrap();
    assert!(validate_pure_xiaolang_dir(&pure_dir, "github.com/xiaojam/pure").is_ok());

    for (marker, expected_lang) in [
        ("Cargo.toml", "rust"),
        ("go.mod", "go"),
        ("init.lua", "lua"),
        ("package.json", "js"),
    ] {
        let foreign_dir = tmp.join(format!("foreign_{}", expected_lang));
        std::fs::create_dir_all(&foreign_dir).unwrap();
        std::fs::write(foreign_dir.join(marker), "").unwrap();
        let err = validate_pure_xiaolang_dir(&foreign_dir, "github.com/acme/lib")
            .expect_err("Should reject non-Xiaolang repo");
        assert!(
            err.contains(&format!("detected: {}", expected_lang))
                && err.contains(&format!("xiao get {} github.com/acme/lib", expected_lang)),
            "Unexpected error for {}: {}",
            marker,
            err
        );
    }

    // 4. Resolution via mod.jam, xiao.toml main entry, and WASM plugin folder
    let pkg_a = tmp.join(".xiao_packages/github.com/xiaojam/mathutils");
    std::fs::create_dir_all(&pkg_a).unwrap();
    std::fs::write(pkg_a.join("mod.jam"), "export function add(a, b) { return a + b }").unwrap();
    let resolved_a = resolve_import_path_in_base(&tmp, "github.com/xiaojam/mathutils");
    assert!(resolved_a.ends_with("mod.jam"), "Got {}", resolved_a);

    let pkg_b = tmp.join(".xiao_packages/github.com/xiaojam/custom");
    std::fs::create_dir_all(&pkg_b).unwrap();
    std::fs::write(pkg_b.join("xiao.toml"), "[package]\nmain = \"src/entry.jam\"\n").unwrap();
    std::fs::create_dir_all(pkg_b.join("src")).unwrap();
    std::fs::write(pkg_b.join("src/entry.jam"), "export fixed ok = true").unwrap();
    let resolved_b = resolve_import_path_in_base(&tmp, "github.com/xiaojam/custom");
    assert!(resolved_b.ends_with("entry.jam"), "Got {}", resolved_b);

    let wasm_pkg = tmp.join(".xiao_packages/wasm/rust/github.com/acme/image-resizer");
    std::fs::create_dir_all(&wasm_pkg).unwrap();
    std::fs::write(wasm_pkg.join("resizer.wasm"), b"\0asm\x01\0\0\0").unwrap();
    let resolved_wasm = resolve_plugin_path_in_base(&tmp, "github.com/acme/image-resizer");
    assert!(resolved_wasm.ends_with("resizer.wasm"), "Got {}", resolved_wasm);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_plugin_load_helpful_message() {
    let res = eval_jam(
        r#"
        set p = plugin.load("plugins/math.wasm")
        "#,
    );
    if cfg!(feature = "wasm") {
        assert!(res.is_err());
    } else {
    let err = res.expect_err("Expected helpful feature-flag hint");
        assert!(err.contains("--features wasm"), "Unexpected: {}", err);
    }
}

#[test]
fn test_cli_full_word_aliases_and_profile_env_priority() {
    use crate::{config, normalize_command, parse_cli_flags};

    // 1. Full-word commands & single-letter aliases
    for (alias, expected) in [
        ("-v", "version"),
        ("-h", "help"),
        ("-f", "format"),
        ("format", "format"),
        ("-l", "list"),
        ("tree", "list"),
        ("-u", "update"),
        ("-c", "clean"),
        ("-k", "check"),
        ("-t", "test"),
        ("-n", "lint"),
        ("-b", "build"),
        ("-d", "dev"),
        ("-r", "run"),
        ("-o", "doctor"),
    ] {
        assert_eq!(normalize_command(alias), expected);
    }

    // 2. Parse --profile (-p), --env (-e), and --port cross-shell flags
    let raw: Vec<String> = vec![
        "-r",
        "app.jam",
        "-p",
        "prod",
        "-e",
        "LOG_LEVEL=debug",
        "--env",
        "CUSTOM_KEY=xyz",
        "--port",
        "9090",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    let parsed = parse_cli_flags(&raw).expect("valid cli flags");
    assert_eq!(parsed.command, "run");
    assert_eq!(parsed.positional, vec!["app.jam"]);
    assert_eq!(parsed.profile.as_deref(), Some("prod"));
    assert_eq!(parsed.port, Some(9090));
    assert_eq!(
        parsed.env_vars,
        vec![
            ("LOG_LEVEL".to_string(), "debug".to_string()),
            ("CUSTOM_KEY".to_string(), "xyz".to_string()),
        ]
    );

    // 3. Config priority: CLI -e > app-<profile>.yml > app.yml
    let tmp = std::env::temp_dir().join(format!("xiao_cfg_prio_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("config")).unwrap();
    std::fs::write(
        tmp.join("config/app.yml"),
        "server:\n  port: 8080\napp:\n  mode: base\n",
    )
    .unwrap();
    std::fs::write(
        tmp.join("config/app-prod.yml"),
        "server:\n  port: 8443\napp:\n  mode: production\n",
    )
    .unwrap();

    config::set_cli_overrides(
        Some("prod".to_string()),
        vec![("LOG_LEVEL".to_string(), "trace".to_string())],
        Some(9090),
    );
    config::load_all_in_dir(&tmp.to_string_lossy());
    assert_eq!(config::get("app.mode").as_deref(), Some("production"));
    assert_eq!(config::get("server.port").as_deref(), Some("9090"));
    assert_eq!(config::get("LOG_LEVEL").as_deref(), Some("trace"));

    // Reset CLI overrides cleanly
    config::set_cli_overrides(None, Vec::new(), None);
    let _ = std::fs::remove_dir_all(&tmp);
}
