# `background`, `wait for`, and `sleep`

Run tasks concurrently on lightweight worker threads and pause execution with readable duration literals.

## `sleep`

```jam
show("Starting...")
sleep 500 milliseconds
show("Done waiting!")
```

## `background` & `wait for`

```jam
set task1 = background {
    sleep 100 milliseconds
    return "Result A"
}

set task2 = background {
    sleep 100 milliseconds
    return "Result B"
}

fixed first = wait for task1
show(first) // Result A

// Or wait for multiple tasks in parallel:
set a = background { return 10 }
set b = background { return 20 }
fixed both = wait for all [a, b]
show(both) // [10, 20]
```

## See Also
- [`job.*`](../stdlib/messaging-and-jobs.md) — Persistent background job queue with retries
- [`cache.lock`](../stdlib/cache.md) — Distributed locking
