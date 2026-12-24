# `alias` & `anyOf` (Type Aliases & Unions)

Use `alias` to give a clear domain name to a type, and `anyOf(...)` to accept multiple allowed types in a type annotation.

## Examples

```jam
alias UserId = anyOf(text, number)

set id: UserId = 101
show(id) // 101

id = "usr-101"
show(id) // usr-101
```

## See Also
- [`set`](../variables/set.md)
- [`dto`](../oop/dto.md)
