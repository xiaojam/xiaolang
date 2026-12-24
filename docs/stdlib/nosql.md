# `nosql` (Document Store)

`nosql.*` provides a document database API supporting MongoDB URLs or an offline in-memory/file-backed JSON store (`file://docs.json`).

## Example

```jam
nosql.connect("file://data/docs.json")

fixed users = nosql.collection("users")
users.insert({ name: "Budi", role: "admin", active: true })

fixed admins = users.find({ role: "admin" })
fixed one = users.findOne({ name: "Budi" })

users.update({ name: "Budi" }, { active: false })
users.delete({ name: "Budi" })
```

## See Also
- [`database.*`](database.md)
- [`@Entity` & `repository`](../oop/entity-and-repository.md)
