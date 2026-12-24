# `queue` (FIFO Queue)

`queue` is a **First-In, First-Out (FIFO)** collection—items are removed in the exact order they were added.

## Examples

```jam
set q = queue.new()
q.enqueue("job-1")
q.enqueue("job-2")
q.enqueue("job-3")

show(q.peek())     // "job-1"
show(q.dequeue())  // "job-1"
show(q.size())     // 2
show(q.isEmpty())  // false
```

You can also initialize from a list with `queue.of(["a", "b"])`.

## See Also
- [`stack`](stack.md)
- [`priorityQueue`](priorityQueue.md)
