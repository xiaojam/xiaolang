# `stack` (LIFO Stack)

`stack` is a **Last-In, First-Out (LIFO)** collection—the most recently pushed item is popped first.

## Examples

```jam
set history = stack.new()
history.push("page-1")
history.push("page-2")
history.push("page-3")

show(history.peek())    // "page-3"
show(history.pop())     // "page-3"
show(history.size())    // 2
show(history.isEmpty()) // false
```

You can also initialize from a list with `stack.of([1, 2, 3])`.

## See Also
- [`queue`](queue.md)
- [`priorityQueue`](priorityQueue.md)
