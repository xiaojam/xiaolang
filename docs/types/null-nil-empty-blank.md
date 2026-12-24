# `null`, `nil`, `empty`, and `blank`

Xiaolang distinguishes **absence** (`null` / `nil`), **emptiness** (`empty`), and **whitespace** (`blank`) so your checks are always exact.

## Semantics

| Value | `is null` / `is nil` | `is empty` | `is blank` |
| :--- | :---: | :---: | :---: |
| `null` / `nil` | `true` | `true` | `true` |
| `""` (empty text) | `false` | `true` | `true` |
| `"   "` (whitespace only) | `false` | `false` | `true` |
| `"hello"` | `false` | `false` | `false` |
| `[]` (empty list) | `false` | `true` | `false` |
| `{}` (empty record) | `false` | `true` | `false` |

## Examples

```jam
set missing = null
set nothing = nil
set spaces = "   "
set items = []

show(missing is null)    // true
show(nothing is nil)     // true
show(items is empty)     // true
show(spaces is empty)    // false (it has 3 spaces)
show(spaces is blank)    // true  (only whitespace)

if spaces is not null {
    show("Not null, but blank!")
}
```

## See Also
- [Safe Navigation (`maybe`, `?.`, `??`, `or`)](../control-flow/safe-navigation.md)
- [`@Required`, `@NotEmpty`, `@NotBlank`](../stdlib/validation-and-boilerplate.md)
