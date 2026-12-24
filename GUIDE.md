# Beginner's Guide to Xiaolang (`.jam`)

Welcome to **Xiaolang**! Every keyword and data type uses plain, everyday English so anyone can read and write code naturally.

---

## 1. Everyday Data Types

| Type | What it means | Examples |
| :--- | :--- | :--- |
| `number` | Whole numbers (no decimal point) | `42`, `-7`, `0` |
| `decimal` | Numbers with a decimal point | `3.14`, `99.95` |
| `text` | Words, names, or sentences in quotes | `"Hello"`, `"Budi"` |
| `yesno` | Logic values (`true`/`false` or `yes`/`no`) | `true`, `false`, `yes`, `no` |
| `list` | An ordered list of items | `["apple", "banana"]` |
| `record` | Key-value pairs (like a JSON object) | `{ name: "Budi", age: 25 }` |

### `null` / `nil` vs `empty` vs `blank`
- `null` (or `nil`): Truly no value at all (missing/unset).
- `is empty`: True if the value is `null` OR has zero items (`""`, `[]`, `{}`).
- `is blank`: True if text is `null`, `""`, or only whitespace (`"   "`, `"\t"`, `"\n"`).
- Negated checks also work naturally: `is not null`, `is not empty`, `is not blank`.

### Safe References (No Pointers Needed)
- `number`, `decimal`, and `yesno` use **value semantics** (copied when passed).
- `list`, `record`, and `class` instances use **automatic safe references** managed by the Garbage Collector—you never need C-style `*` or `&` pointers.

---

## 2. Variables, Decisions & Loops

```jam
set score = 10          // can be changed later
score += 5
fixed appName = "Xiao"  // cannot be changed

if score >= 80 {
    show("Great job!")
} else if score >= 60 {
    show("Good effort!")
} else {
    show("Keep going!")
}

for i from 1 to 5 {
    show("Step ${i}")
}

for each item in ["A", "B", "C"] {
    show("Item: ${item}")
}

repeat while score > 0 {
    score -= 5
}
```

---

## 3. Functions, Classes & Error Handling

```jam
class User {
    public set name: text
    create(name: text) {
        this.name = name
    }
    function greet(): text {
        return "Hello, ${this.name}!"
    }
}

fixed u = make User("Budi")
show(u.greet())

try {
    fixed data = fromJson("{broken}")
} catch JsonError as err {
    show("JSON error: ${err.message}")
} catch err {
    show("Handled error: ${err.message}")
}
```

---

## 4. First Web API in 15 Lines

```jam
@Get("/greet/:name")
function greetPerson(req) {
    fixed name = req.params.name
    return toJson({ greeting: "Hello, ${name}!" }, 200)
}

show("Listening on http://localhost:8080/greet/Budi")
server.listen(8080)
```

---

## 5. Common Mistakes & How to Fix Them

| If you write... | Use this in Xiaolang | Why |
| :--- | :--- | :--- |
| `fn greet()` | `function greet()` | Full English word |
| `let x = 1` / `var x = 1` | `set x = 1` | Plain English for variables |
| `const PI = 3.14` | `fixed PI = 3.14` | Plain English for constants |
| `otherwise` | `else` | Shorter, familiar English word |
| `new User()` | `make User()` | Clear creation verb |
| `on error as err` | `catch err` or `catch JsonError as err` | Concise catch with optional typed matching |
| `print("Hi")` | `show("Hi")` | Everyday display verb |
| `int` / `float` / `bool` / `string` | `number` / `decimal` / `yesno` / `text` | Everyday type names |
