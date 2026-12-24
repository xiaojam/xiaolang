# `decimal` (Floating-Point Numbers)

`decimal` represents 64-bit floating-point numbers (numbers with decimal points) such as `3.14` or `-0.5`.

## Examples

```jam
set pi: decimal = 3.14159
set radius: decimal = 2.5
fixed area = pi * radius * radius

show(area) // 19.6349375
```

## Converting to `decimal`

Use `.toDecimal()` or `toDecimal(...)`:

```jam
fixed price = "19.95".toDecimal()
fixed wholeAsDecimal = (10).toDecimal()

show(price + wholeAsDecimal) // 29.95
```

> **Note:** For currency or financial math where binary floating-point rounding (`0.1 + 0.2`) must be avoided, use [`bigDecimal`](bigDecimal.md).

## See Also
- [`number`](number.md)
- [`bigDecimal`](bigDecimal.md)
