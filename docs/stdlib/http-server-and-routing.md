# HTTP Server & Routing

Build REST APIs and WebSockets with `server.*`, route decorators, parameter binding, and automatic response envelopes.

## Route Decorators & Parameter Binding

- Routes: `@Get("/path")`, `@Create("/path")`, `@Update("/path/{id}")`, `@Delete("/path/{id}")`, `@Live("/ws/path")`
- Parameter Binding: `@PathVariable("id")` (short alias `@Path("id")`), `@Param("search")` (short alias `@Query("search")`), `@Header("X-Request-Id")`, `@Bearer`, `@Body`, `@Valid(DtoClass)`
- Response Control: `@Message("Custom message")`, `@RawResponse`, `@Version("v1")`, `@Summary("...")`, `@Tag("...")`

> **Note:** Xiaolang enforces `{pathVar}` placeholders in route URLs (using `:id` fails fast with a helpful error) and cross-checks `@PathVariable` bindings at compile time (`xiao check`).

```jam
@Tag("Users")
@Version("v1")
@Get("/users/{id}")
@Summary("Get user by ID")
@Message("User loaded")
function getUser(@PathVariable("id") id: text, @Param("verbose") verbose: text = "false") {
    return { id: id, verbose: verbose }
}
```

Route return values are automatically wrapped in:
```json
{ "status": "success", "message": "User loaded", "data": { ... }, "error": null }
```
Use `@RawResponse` (or `toJson(...)` / `textResponse(...)`) when you want raw output without the envelope.

## `server.*` Configuration & Helpers

```jam
server.cors({
    origins: ["https://app.example.com"],
    methods: ["GET", "POST", "PUT", "DELETE"],
    headers: ["Content-Type", "Authorization"],
    credentials: true
})

server.rateLimit(100, 1 minute)
server.idempotent()
server.static("/", "./resources/static")

server.onError(function(err, req) {
    log.error("Unhandled API error", { reqId: req.id, error: err.message })
    return toJson({ error: err.message, reqId: req.id }, 500)
})

server.listen(8080)
```

## Pagination Helpers

```jam
fixed pageParams = parsePageParams(req)
fixed result = paginate(items, pageParams.page, pageParams.limit)
```

## See Also
- [Declarative Decorators](decorators.md)
- [Validation & Boilerplate](validation-and-boilerplate.md)
