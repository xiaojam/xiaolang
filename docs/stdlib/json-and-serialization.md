# JSON & Serialization

Convert between Xiaolang values and JSON text, and customize JSON field naming with Jackson-style annotations.

## `toJson` & `fromJson`

```jam
fixed data = { name: "Budi", roles: ["admin"] }
fixed jsonText = toJson(data)
fixed parsed = fromJson(jsonText)
show(parsed.name) // Budi
```

Inside HTTP routes, `toJson(data, statusCode)` returns an HTTP JSON response with a custom status code (e.g. `toJson({ ok: true }, 201)`).

## JSON Annotations

- `@JsonName("birth_date")` — Override JSON key name
- `@JsonIgnore` — Exclude field from JSON serialization and deserialization
- `@JsonStyle("snake_case" | "camelCase")` — Convert all JSON field names on a `dto` or `class`
- `@DateFormat("yyyy-MM-dd")` — Control date/time formatting in JSON

```jam
@JsonStyle("snake_case")
dto UserProfileDto {
    fullName: text

    @JsonName("dob")
    @DateFormat("yyyy-MM-dd")
    birthDate: date

    @JsonIgnore
    internalNote: text
}
```

## See Also
- [`record`](../types/record.md)
- [`dto`](../oop/dto.md)
