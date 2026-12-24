# `secret` (Auto-Masking Sensitive Values)

`secret` wraps sensitive text (passwords, API keys, JWT secrets) so it **automatically prints as `"***"`** in `show(...)`, `log.*`, `toJson(...)`, and audit logs—preventing accidental credential leaks.

## Examples

```jam
fixed apiKey = secret("sk-live-123456789")

show(apiKey)                   // "***"
show(toJson({ key: apiKey }))  // {"key":"***"}
log.info("Loaded key", { key: apiKey }) // logs key: "***"
```

## Using the Underlying Value Safely

`secret` values still work in comparisons, hashing, and JWT/auth calls:

```jam
fixed hashed = security.hashPassword(apiKey)
fixed token = security.signJwt({ sub: "user-1" }, apiKey)
```

## See Also
- [`text`](text.md)
- [`security.*`](../stdlib/security.md)
- [`@Audited`](../stdlib/decorators.md)
