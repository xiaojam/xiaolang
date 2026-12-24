use std::collections::HashMap;
use std::io::{self, BufRead, Write};

use crate::gc::GcHeap;
use crate::json::{self, escape_json};
use crate::lexer::Lexer;
use crate::object::{Obj, Value};
use crate::parser::Parser;
use crate::typecheck::TypeChecker;

pub fn run_lsp() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut docs: HashMap<String, String> = HashMap::new();
    let mut heap = GcHeap::new();

    while let Ok(Some(msg)) = read_lsp_message(&mut reader) {
        let parsed = match json::parse_json(&mut heap, &msg) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let req_map = match get_map(&heap, Some(parsed)) {
            Some(m) => m,
            None => continue,
        };
        let method = req_map
            .get("method")
            .map(|v| v.display(&heap))
            .unwrap_or_default();
        let req_id = req_map.get("id").copied();

        match method.as_str() {
            "initialize" => {
                let result = r#"{"capabilities":{"textDocumentSync":1,"completionProvider":{"triggerCharacters":[".","@"]}}}"#;
                if let Some(rid) = req_id {
                    let _ = send_response(&mut writer, &heap, rid, result);
                }
            }
            "shutdown" => {
                if let Some(rid) = req_id {
                    let _ = send_response(&mut writer, &heap, rid, "null");
                }
            }
            "exit" => break,
            "textDocument/didOpen" => {
                if let Some(params) = get_map(&heap, req_map.get("params").copied()) {
                    if let Some(td) = get_map(&heap, params.get("textDocument").copied()) {
                        let uri = td.get("uri").map(|v| v.display(&heap)).unwrap_or_default();
                        let text = td.get("text").map(|v| v.display(&heap)).unwrap_or_default();
                        docs.insert(uri.clone(), text.clone());
                        let _ = publish_diagnostics(&mut writer, &uri, &text);
                    }
                }
            }
            "textDocument/didChange" => {
                if let Some(params) = get_map(&heap, req_map.get("params").copied()) {
                    if let Some(td) = get_map(&heap, params.get("textDocument").copied()) {
                        let uri = td.get("uri").map(|v| v.display(&heap)).unwrap_or_default();
                        if let Some(Value::Obj(id)) = params.get("contentChanges") {
                            if let Some(Obj::List(changes)) = heap.get(*id) {
                                if let Some(first) = changes.first() {
                                    if let Some(ch) = get_map(&heap, Some(*first)) {
                                        let text = ch.get("text").map(|v| v.display(&heap)).unwrap_or_default();
                                        docs.insert(uri.clone(), text.clone());
                                        let _ = publish_diagnostics(&mut writer, &uri, &text);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "textDocument/completion" => {
                if let Some(rid) = req_id {
                    let mut prefix = String::new();
                    if let Some(params) = get_map(&heap, req_map.get("params").copied()) {
                        let uri = get_map(&heap, params.get("textDocument").copied())
                            .and_then(|td| td.get("uri").map(|v| v.display(&heap)))
                            .unwrap_or_default();
                        let pos = get_map(&heap, params.get("position").copied());
                        let line_num = pos
                            .as_ref()
                            .and_then(|p| match p.get("line") {
                                Some(Value::Int(i)) => Some(*i as usize),
                                _ => None,
                            })
                            .unwrap_or(0);
                        let char_num = pos
                            .as_ref()
                            .and_then(|p| match p.get("character") {
                                Some(Value::Int(i)) => Some(*i as usize),
                                _ => None,
                            })
                            .unwrap_or(0);
                        if let Some(doc_text) = docs.get(&uri) {
                            if let Some(line_str) = doc_text.lines().nth(line_num) {
                                let clamped = char_num.min(line_str.len());
                                prefix = line_str[..clamped].to_string();
                            }
                        }
                    }
                    let items_json = build_completions(&prefix);
                    let _ = send_response(&mut writer, &heap, rid, &items_json);
                }
            }
            _ => {
                if let Some(rid) = req_id {
                    let _ = send_response(&mut writer, &heap, rid, "null");
                }
            }
        }
    }
}

fn get_map(heap: &GcHeap, val: Option<Value>) -> Option<HashMap<String, Value>> {
    match val? {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::Record(m)) => Some(m.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn read_lsp_message(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }
    if content_length == 0 {
        return Ok(None);
    }
    let mut buf = vec![0u8; content_length];
    reader.read_exact(&mut buf)?;
    Ok(Some(String::from_utf8_lossy(&buf).to_string()))
}

fn send_message(writer: &mut impl Write, payload: &str) -> io::Result<()> {
    write!(
        writer,
        "Content-Length: {}\r\n\r\n{}",
        payload.len(),
        payload
    )?;
    writer.flush()
}

fn send_response(
    writer: &mut impl Write,
    heap: &GcHeap,
    id: Value,
    result_json: &str,
) -> io::Result<()> {
    let id_json = json::to_json(heap, &id);
    let msg = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}",
        id_json, result_json
    );
    send_message(writer, &msg)
}

fn publish_diagnostics(writer: &mut impl Write, uri: &str, source: &str) -> io::Result<()> {
    let err_opt = check_source_err(source);
    let diag_json = match err_opt {
        None => "[]".to_string(),
        Some((line, col, msg)) => {
            let l0 = line.saturating_sub(1);
            let c0 = col.saturating_sub(1);
            format!(
                "[{{\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"severity\":1,\"source\":\"xiao\",\"message\":{}}}]",
                l0,
                c0,
                l0,
                c0 + 5,
                escape_json(&msg)
            )
        }
    };
    let note = format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/publishDiagnostics\",\"params\":{{\"uri\":{},\"diagnostics\":{}}}}}",
        escape_json(uri),
        diag_json
    );
    send_message(writer, &note)
}

fn check_source_err(source: &str) -> Option<(usize, usize, String)> {
    let mut lexer = Lexer::new(source);
    let tokens = match lexer.tokenize() {
        Ok(t) => t,
        Err(e) => return Some((1, 1, e)),
    };
    let mut parser = Parser::new(tokens);
    let ast = match parser.parse() {
        Ok(a) => a,
        Err(e) => return Some((1, 1, e)),
    };
    if let Err(e) = TypeChecker::check(&ast) {
        return Some((1, 1, e));
    }
    None
}

fn build_completions(prefix: &str) -> String {
    let trimmed = prefix.trim_end();
    let items: Vec<(&str, u8, &str)> = if trimmed.ends_with("database.") {
        vec![
            ("open", 2, "open(path)"),
            ("pool", 2, "pool({ url, maxSize })"),
            ("connectPostgres", 2, "connectPostgres(url)"),
            ("connectMysql", 2, "connectMysql(url)"),
            ("connectOracle", 2, "connectOracle(url)"),
            ("execute", 2, "execute(sql, params)"),
            ("query", 2, "query(sql, params)"),
            ("begin", 2, "begin()"),
            ("commit", 2, "commit()"),
            ("rollback", 2, "rollback()"),
            ("syncSchema", 2, "syncSchema(Entity1, ...)"),
            ("from", 2, "from(EntityClass) — fluent query builder"),
            ("close", 2, "close()"),
        ]
    } else if trimmed.ends_with("cache.") {
        vec![
            ("connect", 2, "connect(url)"),
            ("get", 2, "get(key)"),
            ("set", 2, "set(key, val, [ttlSeconds])"),
            ("del", 2, "del(key)"),
            ("exists", 2, "exists(key)"),
            ("ttl", 2, "ttl(key)"),
            ("expire", 2, "expire(key, seconds)"),
            ("incr", 2, "incr(key)"),
            ("decr", 2, "decr(key)"),
            ("setField", 2, "setField(hashKey, field, val)"),
            ("getField", 2, "getField(hashKey, field)"),
            ("delField", 2, "delField(hashKey, field)"),
            ("lock", 2, "lock(key, ttlDuration, function)"),
        ]
    } else if trimmed.ends_with("messages.") {
        vec![
            ("connect", 2, "connect(url)"),
            ("publish", 2, "publish(topic, payload)"),
            ("subscribe", 2, "subscribe(topic, handlerFn)"),
            ("done", 2, "done(topic, msgId)"),
        ]
    } else if trimmed.ends_with("web.") {
        vec![
            ("get", 2, "get(url, [options])"),
            ("post", 2, "post(url, body, [options])"),
            ("put", 2, "put(url, body, [options])"),
            ("delete", 2, "delete(url, [options])"),
        ]
    } else if trimmed.ends_with("security.") {
        vec![
            ("hashPassword", 2, "hashPassword(plain)"),
            ("verifyPassword", 2, "verifyPassword(plain, hash)"),
            ("signJwt", 2, "signJwt(payload, secret)"),
            ("verifyJwt", 2, "verifyJwt(token, secret)"),
            ("verifyJwtRs256", 2, "verifyJwtRs256(token, jwksOrPem)"),
            ("requireRole", 2, "requireRole(claims, role)"),
            ("escapeHtml", 2, "escapeHtml(text)"),
            ("safeEquals", 2, "safeEquals(a, b)"),
            ("randomToken", 2, "randomToken([length])"),
            ("isSafeUrl", 2, "isSafeUrl(url)"),
            ("oidc", 2, "oidc({ issuer, clientId, clientSecret })"),
        ]
    } else if trimmed.ends_with("storage.") {
        vec![
            ("config", 2, "config({ endpoint, bucket, accessKey, secretKey })"),
            ("upload", 2, "upload(key, data, [contentType])"),
            ("download", 2, "download(key)"),
            ("delete", 2, "delete(key)"),
        ]
    } else if trimmed.ends_with("log.") {
        vec![
            ("info", 2, "info(msg, [meta])"),
            ("warn", 2, "warn(msg, [meta])"),
            ("error", 2, "error(msg, [meta])"),
        ]
    } else if trimmed.ends_with("settings.") {
        vec![("get", 2, "get(key, [defaultVal]) — reads OS env, .env, and config/app-<env>.properties")]
    } else if trimmed.ends_with("pattern.") {
        vec![
            ("test", 2, "test(regexText, input)"),
            ("find", 2, "find(regexText, input)"),
            ("findAll", 2, "findAll(regexText, input)"),
            ("replace", 2, "replace(regexText, input, replacement)"),
        ]
    } else if trimmed.ends_with("report.") {
        vec![
            ("csv", 2, "csv(filename, rows)"),
            ("excel", 2, "excel(filename, rows, [options])"),
            ("pdf", 2, "pdf(filename, options)"),
            ("fromTemplate", 2, "fromTemplate(\"reports/statement.html\", data, [options])"),
        ]
    } else if trimmed.ends_with("uuid.") {
        vec![
            ("new", 2, "new() — generate UUID v4"),
            ("isValid", 2, "isValid(text)"),
        ]
    } else if trimmed.ends_with("date.") {
        vec![
            ("today", 2, "today()"),
            ("parse", 2, "parse(\"YYYY-MM-DD\")"),
            ("of", 2, "of(year, month, day)"),
        ]
    } else if trimmed.ends_with("dateTime.") {
        vec![
            ("now", 2, "now()"),
            ("parse", 2, "parse(\"YYYY-MM-DDTHH:MM:SS\")"),
        ]
    } else if trimmed.ends_with("zonedDateTime.") {
        vec![
            ("now", 2, "now(\"Asia/Jakarta\")"),
            ("parse", 2, "parse(\"YYYY-MM-DDTHH:MM:SS+07:00[Asia/Jakarta]\")"),
        ]
    } else if trimmed.ends_with("instant.") {
        vec![
            ("now", 2, "now()"),
            ("parse", 2, "parse(\"YYYY-MM-DDTHH:MM:SSZ\")"),
        ]
    } else if trimmed.ends_with("year.") {
        vec![("now", 2, "now()"), ("of", 2, "of(2026)"), ("parse", 2, "parse(\"2026\")")]
    } else if trimmed.ends_with("yearMonth.") {
        vec![("now", 2, "now()"), ("of", 2, "of(2026, 12)"), ("parse", 2, "parse(\"2026-12\")")]
    } else if trimmed.ends_with("monthDay.") {
        vec![("now", 2, "now()"), ("of", 2, "of(12, 24)"), ("parse", 2, "parse(\"12-24\")")]
    } else if trimmed.ends_with("math.") {
        vec![
            ("abs", 2, "abs(x)"),
            ("round", 2, "round(x)"),
            ("floor", 2, "floor(x)"),
            ("ceil", 2, "ceil(x)"),
            ("min", 2, "min(a, b)"),
            ("max", 2, "max(a, b)"),
            ("clamp", 2, "clamp(x, min, max)"),
            ("pow", 2, "pow(base, exp)"),
            ("sqrt", 2, "sqrt(x)"),
            ("random", 2, "random()"),
            ("randomInt", 2, "randomInt(min, max)"),
            ("sum", 2, "sum(list)"),
            ("avg", 2, "avg(list)"),
            ("pi", 5, "3.141592653589793"),
            ("e", 5, "2.718281828459045"),
        ]
    } else if trimmed.ends_with("bigDecimal.") {
        vec![
            ("of", 2, "of(\"0.1\") — exact base-10 decimal"),
            ("parse", 2, "parse(\"19.99\")"),
            ("zero", 2, "zero()"),
        ]
    } else if trimmed.ends_with("encode.") {
        vec![
            ("base64", 2, "base64(text)"),
            ("fromBase64", 2, "fromBase64(text)"),
            ("url", 2, "url(text)"),
            ("fromUrl", 2, "fromUrl(text)"),
            ("hex", 2, "hex(text)"),
        ]
    } else if trimmed.ends_with("hash.") {
        vec![
            ("sha256", 2, "sha256(text)"),
            ("hmacSha256", 2, "hmacSha256(key, message)"),
        ]
    } else if trimmed.ends_with("file.") {
        vec![
            ("read", 2, "read(path)"),
            ("write", 2, "write(path, content)"),
            ("append", 2, "append(path, content)"),
            ("exists", 2, "exists(path)"),
            ("delete", 2, "delete(path)"),
        ]
    } else if trimmed.ends_with("path.") {
        vec![("join", 2, "join(a, b)")]
    } else if trimmed.ends_with("nosql.") {
        vec![
            ("connect", 2, "connect(url)"),
            ("collection", 2, "collection(\"users\")"),
        ]
    } else if trimmed.ends_with("resources.") {
        vec![
            ("read", 2, "read(\"data/seed.json\")"),
            ("readJson", 2, "readJson(\"data/seed.json\")"),
        ]
    } else if trimmed.ends_with("template.") {
        vec![("render", 2, "render(\"templates/welcome.html\", data)")]
    } else if trimmed.ends_with("i18n.") {
        vec![("t", 2, "t(\"greeting.hello\", \"id\")")]
    } else if trimmed.ends_with("migrate.") {
        vec![("runOnStartup", 2, "runOnStartup()")]
    } else if trimmed.ends_with("features.") {
        vec![("isEnabled", 2, "isEnabled(\"flag_name\", [context])")]
    } else if trimmed.ends_with("workflow.") {
        vec![
            ("define", 2, "define(name, [step(\"submit\"), ...])"),
            ("start", 2, "start(name, payload)"),
            ("advance", 2, "advance(instanceId, action, actor)"),
            ("status", 2, "status(instanceId)"),
        ]
    } else if trimmed.ends_with("map.") || trimmed.ends_with("orderedMap.") {
        vec![("new", 2, "new()"), ("of", 2, "of({ key: val })")]
    } else if trimmed.ends_with("set.") {
        vec![("new", 2, "new()"), ("of", 2, "of([1, 2, 3])")]
    } else if trimmed.ends_with("queue.") || trimmed.ends_with("stack.") {
        vec![("new", 2, "new()"), ("of", 2, "of([1, 2, 3])")]
    } else if trimmed.ends_with("priorityQueue.") {
        vec![("new", 2, "new(\"min\" | \"max\")")]
    } else if trimmed.ends_with("channel.") {
        vec![("new", 2, "new([bufferSize]) — create thread-safe FIFO channel")]
    } else if trimmed.ends_with("list.") {
        vec![("combine", 2, "combine(listA, listB) — merge two lists")]
    } else if trimmed.ends_with("plugin.") {
        vec![("load", 2, "load(\"plugins/mod.wasm\") — load WASM plugin")]
    } else if trimmed.ends_with("job.") {
        vec![
            ("enqueue", 2, "enqueue(jobName, payload, [options])"),
            ("handle", 2, "handle(jobName, function(payload))"),
            ("deadLetters", 2, "deadLetters()"),
        ]
    } else if trimmed.ends_with("mail.") {
        vec![("send", 2, "send({ to, subject, body, html })")]
    } else if trimmed.ends_with("notify.") {
        vec![("webhook", 2, "webhook(url, payload)")]
    } else if trimmed.ends_with("server.") {
        vec![
            ("listen", 2, "listen(port)"),
            ("use", 2, "use(middlewareFn)"),
            ("onError", 2, "onError(handlerFn)"),
            ("cors", 2, "cors({ origins, methods, headers, credentials })"),
            ("rateLimit", 2, "rateLimit(maxRequests, windowSeconds)"),
            ("static", 2, "static(urlPrefix, folderPath)"),
            ("idempotent", 2, "idempotent()"),
        ]
    } else if trimmed.ends_with('@') {
        vec![
            ("Get", 3, "Get(\"/path\")"),
            ("Create", 3, "Create(\"/path\")"),
            ("Update", 3, "Update(\"/path/{id}\")"),
            ("Delete", 3, "Delete(\"/path/{id}\")"),
            ("Live", 3, "Live(\"/ws/path\")"),
            ("Schedule", 3, "Schedule(\"* * * * *\")"),
            ("Summary", 3, "Summary(\"Route description\")"),
            ("Tag", 3, "Tag(\"Group\")"),
            ("Transactional", 3, "Transactional — auto begin/commit/rollback"),
            ("Cacheable", 3, "Cacheable(key, duration)"),
            ("CacheEvict", 3, "CacheEvict(key)"),
            ("Retry", 3, "Retry(attempts, delayDuration)"),
            ("Auth", 3, "Auth — require valid JWT Bearer token"),
            ("Role", 3, "Role(\"admin\") — require JWT role"),
            ("RateLimit", 3, "RateLimit(maxRequests, windowDuration)"),
            ("Timeout", 3, "Timeout(duration)"),
            ("Getter", 3, "Getter — auto-generate getField() methods"),
            ("Setter", 3, "Setter — auto-generate setField(val) methods"),
            ("Data", 3, "Data — Getter + Setter + Constructor + toText + equals"),
            ("Constructor", 3, "Constructor — auto-generate create(fields...)"),
            ("EmptyConstructor", 3, "EmptyConstructor — auto-generate create()"),
            ("Builder", 3, "Builder — auto-generate Class.builder()...build()"),
            ("Immutable", 3, "Immutable — mark all fields fixed (readonly)"),
            ("Required", 3, "Required — field must not be null"),
            ("NotEmpty", 3, "NotEmpty — field must not be null or empty"),
            ("NotBlank", 3, "NotBlank — text must not be blank"),
            ("Email", 3, "Email — field must be a valid email"),
            ("Min", 3, "Min(n) — minimum number or length"),
            ("Max", 3, "Max(n) — maximum number or length"),
            ("Size", 3, "Size(min, max) — inclusive length range"),
            ("Pattern", 3, "Pattern(\"regex\") — text must match regex"),
            ("Valid", 3, "Valid(DtoClass) — validate request body against DTO"),
            ("Entity", 3, "Entity — mark class as database table"),
            ("Table", 3, "Table(\"table_name\") — custom SQL table name"),
            ("Id", 3, "Id — mark primary key field"),
            ("AutoIncrement", 3, "AutoIncrement — auto-increment primary key"),
            ("Column", 3, "Column(\"col_name\") — custom SQL column name"),
            ("Unique", 3, "Unique — unique SQL constraint"),
            ("Index", 3, "Index — create SQL index"),
            ("CreatedAt", 3, "CreatedAt — auto insert timestamp"),
            ("UpdatedAt", 3, "UpdatedAt — auto update timestamp"),
            ("SoftDelete", 3, "SoftDelete — set deleted_at instead of hard delete"),
            ("BelongsTo", 3, "BelongsTo(TargetEntity, \"foreign_key\")"),
            ("HasOne", 3, "HasOne(TargetEntity)"),
            ("HasMany", 3, "HasMany(TargetEntity)"),
            ("ManyToMany", 3, "ManyToMany(TargetEntity, \"join_table\")"),
            ("GeneratedUuid", 3, "GeneratedUuid — auto-generate UUID on insert"),
            ("PathVariable", 3, "PathVariable(\"id\") — bind URL {id} parameter"),
            ("Param", 3, "Param(\"search\") — bind query string parameter"),
            ("Path", 3, "Path(\"id\") — short alias for @PathVariable"),
            ("Query", 3, "Query(\"search\") — short alias for @Param"),
            ("Header", 3, "Header(\"X-Request-Id\") — bind HTTP header"),
            ("Bearer", 3, "Bearer — extract Bearer token (401 if missing)"),
            ("Body", 3, "Body — parse JSON request body"),
            ("Message", 3, "Message(\"Custom message\") — override envelope message"),
            ("RawResponse", 3, "RawResponse — skip automatic HTTP envelope"),
            ("JsonName", 3, "JsonName(\"json_key\") — override JSON field name"),
            ("JsonIgnore", 3, "JsonIgnore — exclude field from JSON"),
            ("JsonStyle", 3, "JsonStyle(\"snake_case\" | \"camelCase\")"),
            ("DateFormat", 3, "DateFormat(\"yyyy-MM-dd\") — date/time JSON format"),
            ("CircuitBreaker", 3, "CircuitBreaker(failureThreshold, cooldownDuration)"),
            ("FeatureFlag", 3, "FeatureFlag(\"flag_name\") — 404 when disabled"),
            ("Version", 3, "Version(\"v1\") — prefix route as /api/v1/..."),
            ("Audited", 3, "Audited — automatic audit_logs tracking"),
        ]
    } else {
        vec![
            ("set", 14, "mutable variable"),
            ("fixed", 14, "immutable constant"),
            ("function", 14, "function declaration"),
            ("class", 14, "class declaration"),
            ("dto", 14, "dto CreateUserDto { ... }"),
            ("mapper", 14, "mapper UserMapper from Source to Target { ... }"),
            ("repository", 14, "repository RepoName for Entity {}"),
            ("create", 14, "class create initializer"),
            ("make", 14, "create class instance"),
            ("enum", 14, "enum declaration"),
            ("abstract", 14, "abstract class"),
            ("override", 14, "override parent method"),
            ("shared", 14, "shared class field or method"),
            ("public", 14, "public access modifier"),
            ("private", 14, "private access modifier"),
            ("protected", 14, "protected access modifier"),
            ("super", 14, "parent class reference"),
            ("secret", 3, "secret(text) auto-masked value"),
            ("seconds", 14, "duration unit (1s)"),
            ("milliseconds", 14, "duration unit (0.001s)"),
            ("minutes", 14, "duration unit (60s)"),
            ("hours", 14, "duration unit (3600s)"),
            ("days", 14, "duration unit (86400s)"),
            ("interface", 14, "interface declaration"),
            ("implements", 14, "implement interface"),
            ("extends", 14, "inherit class"),
            ("if", 14, "if condition"),
            ("else", 14, "else branch"),
            ("maybe", 14, "safe navigation: maybe user.address.city or \"Unknown\""),
            ("or", 14, "fallback value: value or defaultVal"),
            ("for", 14, "for ... from ... to / for each ... in"),
            ("each", 14, "for each item in list"),
            ("from", 14, "range start or module path"),
            ("to", 14, "range end (inclusive)"),
            ("repeat", 14, "repeat N times or repeat while"),
            ("background", 14, "run block or function in parallel"),
            ("wait", 14, "wait for task / wait for all [...]"),
            ("sleep", 14, "sleep <duration>"),
            ("while", 14, "repeat while condition"),
            ("try", 14, "try block"),
            ("catch", 14, "catch error or catch ErrorType as err"),
            ("finally", 14, "finally cleanup block"),
            ("show", 14, "show(value) display output"),
            ("is", 14, "type / state check (is empty, is blank, is null)"),
            ("null", 14, "absent value"),
            ("nil", 14, "synonym for null"),
            ("empty", 14, "empty state (0 items or null)"),
            ("blank", 14, "blank text (whitespace or empty)"),
            ("toJson", 3, "toJson(data, [status])"),
            ("fromJson", 3, "fromJson(text)"),
            ("textResponse", 3, "textResponse(body, [status])"),
            ("validate", 3, "validate(data, rules)"),
            ("length", 3, "length(x)"),
            ("isEmpty", 3, "isEmpty(x)"),
            ("paginate", 3, "paginate(items, page, limit)"),
            ("parsePageParams", 3, "parsePageParams(req)"),
            ("toText", 3, "toText(x) or x.toText()"),
            ("toNumber", 3, "toNumber(x) or x.toNumber()"),
            ("toDecimal", 3, "toDecimal(x) or x.toDecimal()"),
            ("toYesNo", 3, "toYesNo(x) or x.toYesNo()"),
            ("contains", 2, "text.contains(sub) or list.contains(item)"),
            ("substring", 2, "text.substring(start, [end])"),
            ("indexOf", 2, "text.indexOf(sub)"),
            ("matches", 2, "text.matches(regexText)"),
            ("findAll", 2, "text.findAll(regexText)"),
            ("replacePattern", 2, "text.replacePattern(regexText, replacement)"),
            ("typeOf", 3, "typeOf(x)"),
            ("database", 6, "SQL Database"),
            ("cache", 6, "TTL Cache / Redis"),
            ("messages", 6, "Message Broker"),
            ("pattern", 6, "Regex Pattern Matching"),
            ("report", 6, "Document Export (CSV, Excel, PDF)"),
            ("job", 6, "Background Job Queue"),
            ("mail", 6, "Email Sender (SMTP / Mock)"),
            ("notify", 6, "Webhook Notifications"),
            ("uuid", 6, "UUID v4 Generator & Validator"),
            ("date", 6, "Calendar Date (YYYY-MM-DD)"),
            ("dateTime", 6, "Local Date & Time"),
            ("zonedDateTime", 6, "Timezone-Aware Date & Time"),
            ("instant", 6, "UTC Instant Timestamp"),
            ("year", 6, "Calendar Year"),
            ("yearMonth", 6, "Year & Month (YYYY-MM)"),
            ("monthDay", 6, "Month & Day (MM-DD)"),
            ("math", 6, "Math Utilities & Constants"),
            ("bigDecimal", 6, "Exact Base-10 Financial Decimal"),
            ("encode", 6, "Base64, URL, Hex Encoding"),
            ("hash", 6, "SHA-256 & HMAC-SHA256 Hashing"),
            ("file", 6, "Safe File I/O"),
            ("path", 6, "Path Utilities"),
            ("nosql", 6, "NoSQL / Document Database"),
            ("resources", 6, "Project Resources Loader"),
            ("template", 6, "XSS-Safe HTML Template Engine"),
            ("i18n", 6, "Internationalization (i18n)"),
            ("migrate", 6, "Versioned SQL Migrations"),
            ("features", 6, "Feature Flags"),
            ("workflow", 6, "Stateful Workflow Engine"),
            ("map", 6, "Key-Value Map Collection"),
            ("orderedMap", 6, "Insertion-Ordered Map"),
            ("set", 6, "Unique Set Collection"),
            ("queue", 6, "FIFO Queue"),
            ("stack", 6, "LIFO Stack"),
            ("priorityQueue", 6, "Min/Max Priority Queue"),
            ("channel", 6, "Thread-Safe Channel"),
            ("plugin", 6, "WASM Plugin Bridge"),
            ("call", 2, "plugin.call(fnName, [args])"),
            ("many", 14, "variadic parameter (many nums)"),
            ("cleanup", 14, "scope-exit cleanup block"),
            ("alias", 14, "type alias (alias UserId = text)"),
            ("extend", 14, "extension methods (extend text { ... })"),
            ("when", 14, "match binding pattern (when x where x > 10)"),
            ("where", 14, "match pattern guard"),
            ("anyOf", 14, "union type (anyOf(text, number))"),
            ("slice", 2, "list.slice(start, [end])"),
            ("first", 2, "list.first()"),
            ("last", 2, "list.last()"),
            ("fromEnd", 2, "list.fromEnd(n)"),
            ("where", 2, "list.where(fn)"),
            ("transform", 2, "list.transform(fn)"),
            ("merge", 2, "list.merge(otherList)"),
            ("with", 2, "record.with(patchRecord)"),
            ("mock", 3, "mock(target) — create test mock"),
            ("assertEquals", 3, "assertEquals(actual, expected)"),
            ("assertTrue", 3, "assertTrue(condition)"),
            ("assertThrows", 3, "assertThrows(fn)"),
            ("step", 3, "step(name) — workflow step"),
            ("toDto", 2, "entity.toDto(TargetDto)"),
            ("toEntity", 2, "dto.toEntity(TargetEntity)"),
            ("toDtoList", 2, "list.toDtoList(TargetDto)"),
            ("addDays", 2, "dt.addDays(n)"),
            ("addMonths", 2, "dt.addMonths(n)"),
            ("addYears", 2, "dt.addYears(n)"),
            ("isBefore", 2, "dt.isBefore(other)"),
            ("isAfter", 2, "dt.isAfter(other)"),
            ("diffDays", 2, "dt.diffDays(other)"),
            ("toZone", 2, "dt.toZone(\"Asia/Jakarta\")"),
            ("format", 2, "dt.format(\"yyyy-MM-dd HH:mm\")"),
            ("where", 2, "query.where(field, op, value)"),
            ("orWhere", 2, "query.orWhere(field, op, value)"),
            ("in", 2, "query.in(field, valuesList)"),
            ("notIn", 2, "query.notIn(field, valuesList)"),
            ("isNull", 2, "query.isNull(field)"),
            ("isNotNull", 2, "query.isNotNull(field)"),
            ("like", 2, "query.like(field, pattern)"),
            ("groupBy", 2, "query.groupBy(field)"),
            ("having", 2, "query.having(fieldOrCount, op, value)"),
            ("orderBy", 2, "query.orderBy(field, \"asc\" | \"desc\")"),
            ("limit", 2, "query.limit(n)"),
            ("offset", 2, "query.offset(n)"),
            ("findAll", 2, "repository.findAll()"),
            ("findById", 2, "repository.findById(id)"),
            ("findWhere", 2, "repository.findWhere(filterRecord)"),
            ("findFirst", 2, "repository.findFirst(filterRecord)"),
            ("save", 2, "repository.save(entity)"),
            ("saveAll", 2, "repository.saveAll(entitiesList)"),
            ("findAllById", 2, "repository.findAllById(idsList)"),
            ("deleteById", 2, "repository.deleteById(id)"),
            ("deleteAll", 2, "repository.deleteAll(entitiesList)"),
            ("deleteAllById", 2, "repository.deleteAllById(idsList)"),
            ("existsById", 2, "repository.existsById(id)"),
            ("existsWhere", 2, "repository.existsWhere(filterRecord)"),
            ("upsert", 2, "repository.upsert(entity, uniqueFields)"),
            ("findPage", 2, "repository.findPage(page, limit, [options])"),
            ("count", 2, "repository.count([filterRecord])"),
            ("web", 6, "Outbound HTTP Client"),
            ("security", 6, "Security & JWT"),
            ("storage", 6, "S3 Object Storage"),
            ("log", 6, "Structured JSON Logger"),
            ("settings", 6, "Environment Settings"),
            ("server", 6, "HTTP/Live Server"),
        ]
    };

    let parts: Vec<String> = items
        .into_iter()
        .map(|(label, kind, detail)| {
            format!(
                r#"{{"label":{},"kind":{},"detail":{}}}"#,
                escape_json(label),
                kind,
                escape_json(detail)
            )
        })
        .collect();
    format!("[{}]", parts.join(","))
}
