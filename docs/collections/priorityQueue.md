# `priorityQueue` (Min/Max Heap)

`priorityQueue` orders elements by numeric priority (`"min"` returns the lowest priority first; `"max"` returns the highest priority first).

## Examples

```jam
set tasks = priorityQueue.new("min")
tasks.push("Send email", 3)
tasks.push("Critical alert", 1)
tasks.push("Generate report", 2)

show(tasks.peek())    // "Critical alert"
show(tasks.pop())     // "Critical alert"
show(tasks.pop())     // "Generate report"
show(tasks.size())    // 1
show(tasks.isEmpty()) // false
```

Use `priorityQueue.new("max")` when higher numbers should be processed first.

## See Also
- [`queue`](queue.md)
- [`stack`](stack.md)
