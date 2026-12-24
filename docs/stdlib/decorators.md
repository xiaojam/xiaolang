# Declarative Decorators

Place decorators directly above functions, route handlers, or classes to eliminate boilerplate:

| Decorator | Purpose |
| :--- | :--- |
| `@Transactional` | Wraps function in `database.begin()` / `commit()`, auto-rolling back on error |
| `@Cacheable(key, duration)` | Returns cached result if present, otherwise computes and caches |
| `@CacheEvict(key)` | Deletes `key` from `cache` after function succeeds |
| `@Retry(attempts, delayDuration)` | Retries failed calls up to `attempts` times |
| `@Auth` | Requires valid `Authorization: Bearer <token>` JWT (`401` if invalid) |
| `@Role("admin")` | Requires `claims.role == "admin"` (`403` if mismatched) |
| `@RateLimit(max, windowDuration)` | Per-endpoint rate limit (`429` when exceeded) |
| `@Timeout(duration)` | Aborts with `TimeoutError` / HTTP `504` if exceeded |
| `@CircuitBreaker(threshold, cooldown)` | Fails fast with `CircuitOpenError` / HTTP `503` when open |
| `@FeatureFlag("flag_name")` | Returns HTTP `404` when feature flag is disabled |
| `@Audited` | Records `CREATE`/`UPDATE`/`DELETE`/`INVOKE` in `audit_logs` (masks `secret` fields) |
| `@Schedule("* * * * *")` | Runs background cron job on schedule |

## Example

```jam
@Create("/orders")
@Auth
@Role("admin")
@RateLimit(20, 1 minute)
@Timeout(3 seconds)
@Transactional
@CacheEvict("orders-list")
@Audited
function createOrder(@Body @Valid order: CreateOrderDto) {
    database.execute("INSERT INTO orders (item) VALUES (?)", [order.item])
    return { ok: true }
}
```

## See Also
- [HTTP Server & Routing](http-server-and-routing.md)
- [Validation & Boilerplate](validation-and-boilerplate.md)
