# `yesno` (Booleans)

`yesno` represents logical truth values: `true` or `false`.

## Examples

```jam
set isReady: yesno = true
fixed hasAccess = false

if isReady and not hasAccess {
    show("Waiting for permission")
}
```

## Logical Operators

- `and` (logical AND)
- `or` (logical OR)
- `not` (logical NOT)

## Converting to `yesno`

Use `.toYesNo()` or `toYesNo(...)`:

```jam
show("true".toYesNo())  // true
show("false".toYesNo()) // false
show((1).toYesNo())     // true
show((0).toYesNo())     // false
```

## See Also
- [`if` / `else if` / `else`](../control-flow/if-else.md)
- [`null`, `nil`, `empty`, `blank`](null-nil-empty-blank.md)
