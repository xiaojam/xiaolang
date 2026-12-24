# `mapper` (Custom Object Mappers)

`mapper` defines explicit transformations from a source class/entity to a target DTO or record.

## Example

```jam
mapper UserMapper from User to UserResponseDto {
    map fullName = source.firstName + " " + source.lastName
    map userBirthDate = source.birthDate
    ignore passwordHash
}

fixed dto = UserMapper.map(user)
fixed dtoList = UserMapper.mapList(users)
```

## See Also
- [`dto`](dto.md)
- [`@Entity` & `repository`](entity-and-repository.md)
