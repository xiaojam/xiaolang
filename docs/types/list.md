# `list` (Ordered Lists)

`list` stores an ordered sequence of values. Lists are 0-indexed and managed automatically by the Garbage Collector.

## Creating & Accessing

```jam
set fruits: list<text> = ["apple", "banana", "cherry"]
show(fruits[0])      // apple
show(length(fruits)) // 3
```

## Common Operations

```jam
push(fruits, "mango")
show(fruits.contains("banana")) // true
show(fruits.first())            // "apple"
show(fruits.last())             // "mango"
show(fruits.fromEnd(1))         // "cherry"
show(fruits.slice(1, 3))        // ["banana", "cherry"]

fixed upper = fruits
    .where(f => f.startsWith("b"))
    .transform(f => f.toUpper())
show(upper)                     // ["BANANA"]

fixed combined = [1, 2].merge([3, 4])       // [1, 2, 3, 4]
fixed alsoCombined = list.combine([5], [6]) // [5, 6]

fixed last = pop(fruits)
show(last)                      // mango
```

## Looping Over a `list`

```jam
for each fruit in fruits {
    show(fruit)
}
```

## Mapping Lists of Entities to DTOs

```jam
fixed userDtos = users.toDtoList(UserResponseDto)
```

## See Also
- [`set` (Collection)](../collections/set-collection.md)
- [`for`](../control-flow/for.md)
- [`paginate`](../stdlib/http-server-and-routing.md)
