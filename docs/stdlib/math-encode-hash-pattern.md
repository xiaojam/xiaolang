# Math, Encoding, Hashing & Regex

## `math.*`

```jam
show(math.abs(-42))            // 42
show(math.round(3.6))          // 4
show(math.floor(3.9))          // 3
show(math.ceil(3.1))           // 4
show(math.min(10, 20))         // 10
show(math.max(10, 20))         // 20
show(math.clamp(150, 0, 100))  // 100
show(math.pow(2, 8))           // 256
show(math.sqrt(81))            // 9
show(math.randomInt(1, 6))     // random 1..6
show(math.sum([10, 20, 30]))   // 60
show(math.avg([10, 20, 30]))   // 20
show(math.pi)
show(math.e)
```

## `encode.*` & `hash.*`

```jam
fixed b64 = encode.base64("hello")
show(encode.fromBase64(b64))     // "hello"
show(encode.url("a b&c"))        // "a%20b%26c"
show(encode.fromUrl("a%20b"))    // "a b"
show(encode.hex("hi"))

show(hash.sha256("hello"))
show(hash.hmacSha256("secret-key", "payload"))
```

## `pattern.*` (Regex)

```jam
show(pattern.test("^[0-9]+$", "12345"))          // true
show(pattern.find("[0-9]+", "Order #402"))       // "402"
show(pattern.findAll("[0-9]+", "a1 b22 c333"))   // ["1", "22", "333"]
show(pattern.replace("\\s+", "a   b", " "))      // "a b"
```

## See Also
- [`bigDecimal`](../types/bigDecimal.md)
- [`text`](../types/text.md)
