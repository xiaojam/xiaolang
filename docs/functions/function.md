# `function` & Lambdas (`=>`)

Declare reusable functions with `function` or concise inline lambdas with `=>`.

## Named Functions

```jam
function greet(name: text, title: text = "Friend"): text {
    return "Hello, ${title} ${name}!"
}

show(greet("Budi"))          // Hello, Friend Budi!
show(greet("Siti", "Dr."))   // Hello, Dr. Siti!
```

## Generics (`<T>`), Overloading & Variadic (`many`)

```jam
function firstOf<T>(items: list<T>) -> T {
    return items.first()
}

// Overloading by parameter count
function logMsg(msg: text) { show(msg) }
function logMsg(prefix: text, msg: text) { show("${prefix}: ${msg}") }

// Variadic `many` collects extra arguments into a list
function sumAll(many nums) {
    set total = 0
    for each n in nums { total = total + n }
    return total
}
show(sumAll(1, 2, 3, 4)) // 10
```

## Arrow Lambdas (`=>`) & Closures

```jam
fixed double = x => x * 2
fixed add = (a, b) => a + b

show(double(7)) // 14
show(add(3, 4)) // 7

function makeCounter() {
    set count = 0
    return function() {
        count = count + 1
        return count
    }
}

fixed next = makeCounter()
show(next()) // 1
show(next()) // 2
```

## See Also
- [`background`, `wait for`, `sleep`](background-wait-sleep.md)
- [`@Retry`, `@Cacheable`, `@Transactional`](../stdlib/decorators.md)
