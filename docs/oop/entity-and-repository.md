# `@Entity` & `repository` (Lightweight ORM)

Model SQL tables as regular classes with `@Entity` and generate parameterized, SQL-injection-safe CRUD repositories with `repository ... for ...`.

## Entity, Column & Relationship Annotations

- `@Entity`, `@Table("table_name")`
- `@Id`, `@AutoIncrement`, `@GeneratedUuid`
- `@Column("col_name")` or `@Column({ name, creatable, updatable, nullable, length })`
- `@Unique`, `@Index`, `@CreatedAt`, `@UpdatedAt`, `@SoftDelete`
- Relationships: `@BelongsTo(Target, "fk")`, `@HasOne(Target)`, `@HasMany(Target)`, `@ManyToMany(Target, "join_table")`

## Example

```jam
@Entity
@Table("users")
@SoftDelete
@Data
@EmptyConstructor
class User {
    @Id
    @AutoIncrement
    set id: number

    @NotBlank
    set name: text

    @Required
    @Email
    @Unique
    set email: text

    @CreatedAt
    set createdAt: text
}

repository UserRepository for User {}

database.open("app.db")
database.syncSchema(User)

fixed u = make User()
u.setName("Budi")
u.setEmail("budi@example.com")
UserRepository.save(u)
```

## Repository Methods

- **Reads:** `findAll()`, `findById(id)`, `findWhere(filter)`, `findFirst(filter)`, `findAllById(ids)`, `existsById(id)`, `existsWhere(filter)`, `count(filter?)`, `findPage(page, limit, { where, sortBy, order }?)`
- **Writes:** `save(entity)`, `saveAll(entities)`, `upsert(entity, uniqueFields)`, `deleteById(id)`, `deleteAll(entities)`, `deleteAllById(ids)`

## See Also
- [`database.*`](../stdlib/database.md) — Raw SQL & `database.from(Entity)` query builder
- [`dto`](dto.md)
