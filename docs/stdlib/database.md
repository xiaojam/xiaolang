# `database` (SQL Drivers, Transactions & Query Builder)

Xiaolang provides a unified, parameterized SQL interface for **SQLite**, **PostgreSQL**, **MySQL**, and **Oracle**.

## Connecting

```jam
database.open("app.db")
// Or:
// database.pool({ url: settings.get("database.url"), maxSize: 10 })
// database.connectPostgres("postgres://user:pass@localhost:5432/app")
// database.connectMysql("mysql://user:pass@localhost:3306/app")
// database.connectOracle("oracle://user:pass@localhost:1521/ORCL")
```

## Raw Parameterized Queries & Transactions

```jam
database.begin()
try {
    database.execute("INSERT INTO users (name) VALUES (?)", ["Budi"])
    fixed rows = database.query("SELECT id, name FROM users WHERE name = ?", ["Budi"])
    database.commit()
    show(rows)
} catch DatabaseError as err {
    database.rollback()
    show("Rolled back: ${err.message}")
}
```

## Fluent Query Builder (`database.from(Entity)`)

```jam
fixed activeUsers = database.from(User)
    .select(["id", "name", "email"])
    .where("active", "=", true)
    .like("email", "%@example.com")
    .orderBy("name", "asc")
    .limit(10)
    .offset(0)
    .all()
```

Supported chain methods: `.select(...)`, `.where(...)`, `.orWhere(...)`, `.in(...)`, `.notIn(...)`, `.isNull(...)`, `.isNotNull(...)`, `.like(...)`, `.groupBy(...)`, `.having(...)`, `.orderBy(...)`, `.limit(n)`, `.offset(n)`, `.withDeleted()`.
Terminators: `.all()`, `.first()`, `.count()`, `.delete()`, `.update(record)`.

## See Also
- [`@Entity` & `repository`](../oop/entity-and-repository.md)
- [`migrate.*`](config-resources-ops.md)
