# `match` (Pattern Matching)

`match` compares a value against clear cases (`enum`, `text`, `number`) and returns the matching result.

## Examples

```jam
fixed orderStatus = "PAID"

fixed message = match orderStatus {
    "PENDING" => "Waiting for payment",
    "PAID" => "Processing order",
    "CANCELLED" => "Order cancelled",
    else => "Unknown status"
}

show(message) // Processing order
```

## Matching with Numbers & Pattern Guards (`when ... where ...`)

```jam
fixed code = 201
fixed label = match code {
    200 => "OK",
    201 => "Created",
    when x where x >= 400 and x < 500 => "Client Error (${x})",
    else => "Other"
}
```

## Exhaustive `enum` Checking

When matching on an `enum` without an `else` branch, `xiao check` verifies that every enum variant is covered and reports any missing variants at compile time.

## See Also
- [`enum`](../types/enum.md)
- [`if` / `else if` / `else`](if-else.md)
