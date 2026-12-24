# Date, Time & Durations

Xiaolang provides immutable, `java.time`-style date and time types alongside plain-English duration literals.

## Available Types & Factories

| Type | Format / Example | Factories |
| :--- | :--- | :--- |
| `date` | `2026-12-24` | `date.today()`, `date.of(2026, 12, 24)`, `date.parse("2026-12-24")` |
| `time` | `10:30:00` | `time.now()`, `time.parse("10:30:00")` |
| `dateTime` | `2026-12-24T10:30:00` | `dateTime.now()`, `dateTime.parse("2026-12-24T10:30:00")` |
| `zonedDateTime` | `2026-12-24T10:30:00+07:00[Asia/Jakarta]` | `zonedDateTime.now("Asia/Jakarta")`, `zonedDateTime.parse(...)` |
| `instant` | `2026-12-24T03:30:00Z` | `instant.now()`, `instant.parse("2026-12-24T03:30:00Z")` |
| `year` | `2026` | `year.now()`, `year.of(2026)`, `year.parse("2026")` |
| `yearMonth` | `2026-12` | `yearMonth.now()`, `yearMonth.of(2026, 12)`, `yearMonth.parse("2026-12")` |
| `monthDay` | `12-24` | `monthDay.now()`, `monthDay.of(12, 24)`, `monthDay.parse("12-24")` |

## Properties & Methods

```jam
fixed today = date.today()
show(today.year)
show(today.month)
show(today.day)
show(today.dayOfWeek)

fixed nextWeek = today.addDays(7)
show(today.isBefore(nextWeek))       // true
show(nextWeek.diffDays(today))       // 7

fixed dt = dateTime.now()
show(dt.format("yyyy-MM-dd HH:mm"))
fixed jakarta = instant.now().toZone("Asia/Jakarta")
show(jakarta.toText())
```

## Duration Literals

Write readable durations directly in code using `milliseconds`, `seconds`, `minutes`, `hours`, or `days`:

```jam
sleep 500 milliseconds
cache.set("session", { user: "Budi" }, 15 minutes)
```

## See Also
- [`@DateFormat`](../stdlib/json-and-serialization.md)
- [`sleep` & `background`](../functions/background-wait-sleep.md)
