# `map` & `orderedMap`

`map` stores key-value pairs with fast lookup. `orderedMap` behaves identically while preserving **insertion order** when iterating keys/values/entries.

## Examples

```jam
set scores = map.new()
scores.set("Budi", 95)
scores.set("Siti", 88)

show(scores.get("Budi"))          // 95
show(scores.get("Missing", 0))    // 0
show(scores.has("Siti"))          // true
show(scores.size())               // 2

scores.remove("Siti")
show(scores.keys())               // ["Budi"]
```

## Preserving Order with `orderedMap`

```jam
fixed steps = orderedMap.of({ first: "Validate", second: "Save", third: "Notify" })
show(steps.keys())    // ["first", "second", "third"]
show(steps.values())  // ["Validate", "Save", "Notify"]
show(steps.entries()) // [["first", "Validate"], ...]
```

## See Also
- [`record`](../types/record.md)
- [`set` (Collection)](set-collection.md)
