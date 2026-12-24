# `uuid` (UUID v4)

`uuid` provides built-in UUID v4 generation, validation, and automatic primary key generation for entities.

## Generating & Validating

```jam
fixed id: uuid = uuid.new()
show(id)
show(uuid.isValid(id))           // true
show(uuid.isValid("not-a-uuid")) // false
```

## Auto-Generated Entity Primary Keys

Use `@Id @GeneratedUuid` on an `@Entity` field so `repository.save(entity)` generates a UUID automatically on insert:

```jam
@Entity
@Data
@EmptyConstructor
class ApiKey {
    @Id
    @GeneratedUuid
    set id: uuid

    @NotBlank
    set label: text
}
```

## See Also
- [`@Entity` & `repository`](../oop/entity-and-repository.md)
