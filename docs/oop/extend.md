# `extend` (Extension Methods)

`extend` lets you add clean helper methods to existing types (`text`, `number`, `decimal`, `yesno`, `list`, `record`) without modifying the runtime.

## Example

```jam
extend text {
    function toSlug() {
        return this.trim().toLower().replace(" ", "-")
    }
}

show("  Hello Xiaolang  ".toSlug()) // "hello-xiaolang"
```

## See Also
- [`text`](../types/text.md)
- [`class`](class.md)
