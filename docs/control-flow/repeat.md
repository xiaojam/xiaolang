# `repeat` Loops

Use `repeat` when you want to run a block a fixed number of times or while a condition stays true.

## `repeat N times`

```jam
repeat 3 times {
    show("Ping!")
}
```

## `repeat while`

```jam
set countdown = 3

repeat while countdown > 0 {
    show(countdown)
    countdown = countdown - 1
}
show("Go!")
```

Use `break` to stop early or `continue` to skip to the next check.

## See Also
- [`for`](for.md)
- [`if` / `else if` / `else`](if-else.md)
