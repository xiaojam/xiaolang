# `channel` (Thread-Safe Message Passing)

`channel` passes messages safely between `background` tasks in First-In, First-Out (FIFO) order.

## Basic Usage

```jam
set ch = channel.new(4) // optional buffer capacity

set sender = background {
    ch.send("job-1")
    ch.send("job-2")
    ch.close()
    return true
}

show(ch.receive())               // "job-1"
show(ch.receiveWithin(1 second)) // "job-2"
show(ch.receive())               // null (channel closed & empty)
wait for sender
```

## Methods

- `channel.new([capacity])` — Creates an unbounded or bounded channel
- `ch.send(value)` — Sends a value (blocks if bounded channel is full)
- `ch.receive()` — Waits for the next value (returns `null` when closed & empty)
- `ch.receiveWithin(duration)` — Waits up to `duration` (`null` on timeout)
- `ch.close()` — Closes the channel

## See Also
- [`background`, `wait for`, `sleep`](background-wait-sleep.md)
- [`queue`](../collections/queue.md)
