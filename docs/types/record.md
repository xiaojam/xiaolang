# `record` (Key-Value Objects / JSON)

`record` stores key-value pairs and maps directly to JSON objects.

## Creating & Reading

```jam
set user: record = {
    name: "Budi",
    age: 25,
    active: true
}

show(user.name)    // Budi
show(user["age"])  // 25

user.role = "admin"

// Immutable shallow copy with updated fields:
fixed updated = user.with({ role: "superadmin", active: false })
show(updated.role) // superadmin
show(user.role)    // admin (original unchanged)
```

## Destructuring a `record`

```jam
set { name, role } = user
show("${name} is ${role}")
```

## Converting to/from JSON

```jam
fixed jsonText = toJson(user)
fixed parsed = fromJson(jsonText)
show(parsed.name) // Budi
```

## See Also
- [`map` & `orderedMap`](../collections/map.md)
- [JSON & Serialization](../stdlib/json-and-serialization.md)
- [`dto`](../oop/dto.md)
