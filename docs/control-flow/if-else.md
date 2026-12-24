# `if` / `else if` / `else`

Use `if`, `else if`, and `else` to make decisions in plain English.

## Multi-Line Branching

```jam
set score = 85

if score >= 90 {
    show("Grade A")
} else if score >= 75 {
    show("Grade B")
} else {
    show("Keep practicing!")
}
```

## Single-Line `if ... else` Expression

Replaces cryptic `? :` ternary operators:

```jam
set age = 20
fixed label = "Adult" if age >= 18 else "Minor"
show(label) // Adult
```

## Single-Line Guard Clause

Return early when a check fails:

```jam
function findUsername(user) {
    if user is null return null
    return user.name
}
```

## See Also
- [`match`](match.md)
- [`null`, `nil`, `empty`, `blank`](../types/null-nil-empty-blank.md)
