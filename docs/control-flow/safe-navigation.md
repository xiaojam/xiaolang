# Safe Navigation (`maybe`, `?.`, `??`, `or`)

Xiaolang supports both **plain-English safe navigation** (`maybe ... or ...`) and **concise operators** (`?.`, `??`).

## Plain-English `maybe` + `or`

Safely traverse nested properties without crashing if any intermediate object is `null`:

```jam
fixed user = { name: "Budi", address: null }
fixed city = maybe user.address.city or "Unknown"

show(city) // Unknown
```

## `?.` (Optional Chaining) & `??` (Nullish Coalescing)

```jam
fixed zip = user?.address?.zip ?? "00000"
show(zip) // 00000
```

## `or` Fallback

```jam
fixed nickname = null
show(nickname or "Guest") // Guest
```

## See Also
- [`null`, `nil`, `empty`, `blank`](../types/null-nil-empty-blank.md)
- [`if` / `else if` / `else`](if-else.md)
