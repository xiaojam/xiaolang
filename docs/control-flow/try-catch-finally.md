# `try` / `catch` / `finally`

Handle runtime errors gracefully using `try`, typed `catch ErrorType as err`, catch-all `catch err`, and optional `finally` cleanup.

## Typed Exception Handling

Built-in error types include `DatabaseError`, `ValidationError`, `JsonError`, `AuthError`, `HttpError`, `AccessError`, `TimeoutError`, `CircuitOpenError`, `ConflictError`, and `RuntimeError`:

```jam
try {
    fixed data = fromJson("invalid json")
    show(data)
} catch JsonError as err {
    show("Invalid JSON: ${err.message}")
} catch DatabaseError as err {
    show("Database failed: ${err.message}")
} catch err {
    show("Unexpected error (${err.type}): ${err.message}")
} finally {
    show("Cleanup complete")
}
```

## Error Object Fields

Inside `catch`, `err` provides:
- `err.message` — Human-readable error description
- `err.type` — Error type name (e.g., `"JsonError"`)
- `err.line` — Source line number

## See Also
- [`server.onError`](../stdlib/http-server-and-routing.md)
- [`@Retry` & `@Timeout`](../stdlib/decorators.md)
