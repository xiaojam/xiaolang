# Validation & Boilerplate Annotations

Generate getters, setters, constructors, and builders automatically, and validate incoming data declaratively.

## Class Boilerplate Annotations

- `@Getter` — Auto-generates `getField()` methods
- `@Setter` — Auto-generates `setField(val)` methods
- `@Constructor` — Auto-generates `create(field1, field2, ...)`
- `@EmptyConstructor` — Auto-generates zero-arg `create()`
- `@Data` — Combines `@Getter`, `@Setter`, `@Constructor`, `toText()` (respecting `secret`), and `equals(other)`
- `@Builder` — Auto-generates `ClassName.builder().field(val).build()`
- `@Immutable` — Marks all fields `fixed` (read-only) after construction

## Field Validation Annotations

- `@Required` — Must not be `null` / `nil`
- `@NotEmpty` — Must not be `null`, `""`, `[]`, or `{}`
- `@NotBlank` — Text must not be `null`, `""`, or whitespace-only
- `@Email` — Must be a valid email address
- `@Min(n)` / `@Max(n)` — Numeric bound or text/list length bound
- `@Size(min, max)` — Inclusive length range for `text` or `list`
- `@Pattern("regex")` — Text must match regex
- `@Valid(DtoClass)` — Validates route request body and returns HTTP `400` on failure

## Example

```jam
@Data
@Builder
class CreateUserDto {
    @NotBlank
    @Size(2, 50)
    set name: text

    @Required
    @Email
    set email: text

    @Min(18)
    @Max(120)
    set age: number
}

fixed user = CreateUserDto.builder()
    .name("Budi")
    .email("budi@example.com")
    .age(25)
    .build()
```

You can also validate a record directly with `validate(body, { name: "required|min:2", email: "email" })`.

## See Also
- [`dto`](../oop/dto.md)
- [`@Entity` & `repository`](../oop/entity-and-repository.md)
