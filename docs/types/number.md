# `number` (Whole Numbers)

`number` represents 64-bit signed whole numbers (integers) such as `0`, `42`, or `-7`.

## Examples

```jam
set count: number = 10
fixed year = 2026

show(count + 5)  // 15
show(count - 3)  // 7
show(count * 2)  // 20
show(10 / 3)     // 3 (integer division when both are number)
show(10 % 3)     // 1 (remainder)
```

## Converting to `number`

Use `.toNumber()` or `toNumber(...)`:

```jam
fixed parsed = "42".toNumber()
fixed truncated = (3.99).toNumber() // 3
fixed fromGlobal = toNumber("100")

show(parsed + fromGlobal) // 142
```

Invalid text raises a catchable `ValidationError` / `RuntimeError`.

## See Also
- [`decimal`](decimal.md) — Floating-point numbers
- [`bigDecimal`](bigDecimal.md) — Exact base-10 numbers for money
- [`math.*`](../stdlib/math-encode-hash-pattern.md)
