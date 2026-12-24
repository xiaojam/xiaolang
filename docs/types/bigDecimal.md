# `bigDecimal` (Exact Base-10 Financial Decimals)

`bigDecimal` performs **exact base-10 arithmetic** with zero binary floating-point drift—ideal for prices, taxes, balances, and invoices.

## Examples

```jam
fixed a = bigDecimal.of("0.1")
fixed b = bigDecimal.of("0.2")
fixed total = a + b

show(total == bigDecimal.of("0.3")) // true
show(total.toText())                // "0.3"
```

## Creating & Rounding

```jam
fixed zero = bigDecimal.zero()
fixed taxRate = bigDecimal.parse("0.11")
fixed subtotal = bigDecimal.of("199.99")
fixed tax = (subtotal * taxRate).round(2, "halfUp")

show(tax.toText()) // "22.00"
```

Rounding modes: `"halfUp"`, `"down"`, `"up"`.

## See Also
- [`decimal`](decimal.md)
- [`number`](number.md)
