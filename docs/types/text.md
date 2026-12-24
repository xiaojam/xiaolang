# `text` (Strings)

`text` represents UTF-8 text (words, sentences, JSON strings, etc.).

## Basics & Interpolation

```jam
fixed name: text = "Budi"
fixed greeting = "Hello, ${name}!"
show(greeting) // Hello, Budi!
```

## Built-in `text` Methods

```jam
fixed raw = "  Hello, Xiaolang!  "

show(raw.trim())                       // "Hello, Xiaolang!"
show(raw.trim().toUpper())             // "HELLO, XIAOLANG!"
show(raw.trim().toLower())             // "hello, xiaolang!"
show(raw.contains("Xiaolang"))         // true
show("xiao.jam".startsWith("xiao"))    // true
show("xiao.jam".endsWith(".jam"))      // true
show("a,b,c".split(","))               // ["a", "b", "c"]
show("hello world".replace("world", "jam")) // "hello jam"
show("abcdef".substring(1, 4))         // "bcd"
show("abcdef".indexOf("cd"))           // 2
show(length("hello"))                  // 5
```

## Regex Methods on `text`

```jam
fixed email = "user@example.com"
show(email.matches("^[^@]+@[^@]+\\.[^@]+$")) // true
show("a1 b22 c333".findAll("[0-9]+"))        // ["1", "22", "333"]
show("2026-12-24".replacePattern("-", "/"))  // "2026/12/24"
```

## Converting Any Value to `text`

```jam
show((42).toText())       // "42"
show(toText(true))        // "true"
```

## See Also
- [`secret`](secret.md) — Auto-masked sensitive text
- [`null`, `nil`, `empty`, `blank`](null-nil-empty-blank.md)
- [`pattern.*`](../stdlib/math-encode-hash-pattern.md)
