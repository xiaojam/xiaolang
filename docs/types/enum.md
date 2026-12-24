# `enum` (Text-Backed Enumerations)

`enum` defines a fixed set of named values. In Xiaolang, enum values evaluate to their exact `text` name (e.g., `"ADMIN"`), making JSON serialization and SQL storage effortless.

## Declaration & Usage

```jam
enum Role {
    ADMIN,
    MEMBER,
    GUEST
}

set myRole: Role = Role.ADMIN
show(myRole) // "ADMIN"

fixed label = match myRole {
    Role.ADMIN => "Full access",
    Role.MEMBER => "Standard access",
    else => "Read-only"
}
show(label) // Full access
```

## See Also
- [`match`](../control-flow/match.md)
- [`dto`](../oop/dto.md) & [`@Entity`](../oop/entity-and-repository.md)
