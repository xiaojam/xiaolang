# `cleanup` (Scope-Exit Cleanup)

`cleanup` schedules a block or single statement to run automatically when the current function exits—whether via `return` or normal completion. Multiple `cleanup` blocks run in Last-In, First-Out (LIFO) order.

## Examples

```jam
function processFile(path: text) {
    show("Opening ${path}")
    cleanup show("Closing ${path}")

    cleanup {
        show("Flushing buffers")
    }

    show("Working...")
    return true
}

processFile("data.txt")
// Output:
// Opening data.txt
// Working...
// Flushing buffers
// Closing data.txt
```

## See Also
- [`try` / `catch` / `finally`](../control-flow/try-catch-finally.md)
- [`function`](function.md)
