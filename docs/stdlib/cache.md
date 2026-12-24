# `cache` (Redis & In-Memory TTL Cache)

`cache.*` connects to Redis (`redis://...`) or automatically falls back to a thread-safe in-memory TTL cache for zero-config local development.

## Key-Value Operations

```jam
cache.connect(settings.get("redis.url", "memory://"))

cache.set("greeting", "Hello!", 5 minutes)
show(cache.get("greeting"))    // "Hello!"
show(cache.exists("greeting")) // true
show(cache.ttl("greeting"))    // remaining seconds

cache.expire("greeting", 10 minutes)
cache.del("greeting")
```

## Atomic Counters & Hashes

```jam
fixed hits = cache.incr("page:hits")
cache.decr("page:hits")

cache.setField("user:1", "name", "Budi")
show(cache.getField("user:1", "name")) // "Budi"
cache.delField("user:1", "name")
```

## Distributed Lock (`cache.lock`)

Always releases the lock even if an error is thrown inside the callback (raises `ConflictError` if already locked):

```jam
cache.lock("checkout:order-42", 10 seconds, function() {
    // Critical section
    show("Processing order safely")
})
```

## See Also
- [`@Cacheable` & `@CacheEvict`](decorators.md)
- [`background`, `wait for`, `sleep`](../functions/background-wait-sleep.md)
