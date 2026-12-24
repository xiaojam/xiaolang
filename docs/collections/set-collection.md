# `set` (Unique Collection)

`set` stores **unique** values with no duplicates and supports mathematical set operations.

## Examples

```jam
set tags = set.new()
tags.add("api")
tags.add("backend")
tags.add("api") // ignored (already present)

show(tags.has("api")) // true
show(tags.size())     // 2
tags.remove("backend")
show(tags.toList())   // ["api"]
```

## Set Operations

```jam
fixed a = set.of([1, 2, 3])
fixed b = set.of([3, 4, 5])

show(a.union(b).toList())      // [1, 2, 3, 4, 5]
show(a.intersect(b).toList())  // [3]
show(a.difference(b).toList()) // [1, 2]
```

## See Also
- [`list`](../types/list.md)
- [`map` & `orderedMap`](map.md)
