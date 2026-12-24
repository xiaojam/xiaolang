# `fixed` (Immutable Constants)

`fixed` declares a **constant** whose value cannot be reassigned after it is set.

## Basic Usage

```jam
fixed appName = "Xiaolang API"
fixed maxRetries: number = 3

show(appName)
// appName = "Other" // Runtime/Type Error: cannot reassign a fixed variable
```

## `fixed` Inside Classes

Use `fixed` on class fields to make them read-only after `create(...)` finishes:

```jam
class Account {
    fixed id: text
    set balance: number

    create(id: text, initialBalance: number) {
        this.id = id
        this.balance = initialBalance
    }
}

fixed acc = make Account("ACC-001", 500)
acc.balance = 600   // Allowed (set)
// acc.id = "OTHER" // Error: fixed field cannot be modified
```

## See Also
- [`set`](set.md) — Mutable variables
- [`class`](../oop/class.md)
