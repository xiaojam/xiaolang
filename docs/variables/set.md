# `set` (Mutable Variables)

`set` declares a **mutable variable** whose value can be reassigned later.

## Basic Usage

```jam
set name = "Budi"
set age = 25
show(name) // Budi

age = 26
show(age)  // 26
```

## Optional Type Annotations

You can add a type annotation after `:`:

```jam
set city: text = "Jakarta"
set score: number = 100
set price: decimal = 19.99
set active: yesno = true
set tags: list<text> = ["backend", "api"]
```

## Destructuring

Unpack fields from a `record` or elements from a `list` in one line:

```jam
fixed user = { name: "Siti", email: "siti@example.com", role: "admin" }
set { name, email } = user
show(name)  // Siti
show(email) // siti@example.com

fixed items = ["first", "second", "third"]
set [a, b] = items
show(a) // first
show(b) // second
```

## See Also
- [`fixed`](fixed.md) — For values that must never change
- [`list`](../types/list.md) & [`record`](../types/record.md)
