# `dto` (Data Transfer Objects)

`dto` defines a lightweight, JSON-backed data transfer object separate from database `@Entity` models.

## Declaring & Validating a `dto`

```jam
dto CreateUserDto {
    @NotBlank
    @Size(2, 50)
    name: text

    @Required
    @Email
    email: text
}

dto UserResponseDto {
    id: uuid
    name: text
    email: text
}
```

## Converting Between Entities & DTOs

```jam
fixed user = make User()
user.name = "Budi"
user.email = "budi@example.com"

fixed dtoObj = user.toDto(UserResponseDto)
fixed entityBack = dtoObj.toEntity(User)
fixed dtoList = users.toDtoList(UserResponseDto)
```

## See Also
- [`mapper`](mapper.md)
- [`@Valid` & Validation Annotations](../stdlib/validation-and-boilerplate.md)
- [`@JsonName`, `@JsonIgnore`, `@JsonStyle`](../stdlib/json-and-serialization.md)
