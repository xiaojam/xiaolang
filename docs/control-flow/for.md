# `for` Loops

Xiaolang provides two readable `for` loop styles: **range loops** and **collection loops**.

## Range Loop (`for ... from ... to ...`)

Both `from` and `to` bounds are **inclusive**:

```jam
for i from 1 to 5 {
    show("Step ${i}")
}
// Prints Step 1 through Step 5
```

## Collection Loop (`for each ... in ...`)

Iterate over every element in a `list`:

```jam
fixed users = ["Budi", "Siti", "Andi"]

for each user in users {
    show("Hello, ${user}!")
}
```

Use `break` to exit a loop early or `continue` to skip to the next iteration.

## See Also
- [`repeat`](repeat.md)
- [`list`](../types/list.md)
