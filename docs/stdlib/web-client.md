# `web` (Outbound HTTP Client)

`web.*` makes resilient outbound HTTP requests (`get`, `post`, `put`, `delete`) with timeouts, exponential-backoff retries, automatic `X-Trace-Id` propagation, and optional SSRF protection.

## Example

```jam
try {
    fixed res = web.get("https://api.example.com/users", {
        headers: { "Accept": "application/json" },
        timeoutMs: 3000,
        retries: 2,
        backoffMs: 200,
        blockPrivateIps: true
    })
    show(res.status)
    show(res.json)
    show(res.attempts)
    show(res.durationMs)
} catch HttpError as err {
    log.error("Upstream call failed", { error: err.message })
}
```

## POST / PUT / DELETE

```jam
fixed created = web.post("https://api.example.com/items", { name: "Book" }, {
    headers: { "Authorization": "Bearer token" },
    timeoutMs: 5000
})
```

## See Also
- [`@CircuitBreaker` & `@Retry`](decorators.md)
- [`security.isSafeUrl`](security.md)
