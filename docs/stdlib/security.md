# `security` (Passwords, JWT, OIDC & OWASP Helpers)

`security.*` provides password hashing, JWT signing/verification, Keycloak/OIDC helpers, and OWASP security utilities.

## Password Hashing (`bcrypt` & `argon2`)

```jam
fixed hash = security.hashPassword("my-password", { algorithm: "bcrypt", cost: 10 })
// Or: security.hashPassword("my-password", { algorithm: "argon2", cost: 3 })

fixed ok = security.verifyPassword("my-password", hash) // true
```

## JWT (HS256 & RS256 / OIDC)

```jam
fixed jwtSecret = secret(settings.get("JWT_SECRET", "dev-secret"))
fixed token = security.signJwt({ sub: "user-1", role: "admin" }, jwtSecret)
fixed claims = security.verifyJwt(token, jwtSecret)

// RS256 / JWKS or Keycloak OIDC:
// security.verifyJwtRs256(token, jwksOrPem)
// fixed oidc = security.oidc({ issuer: "https://auth.example.com/realms/app", clientId: "api", clientSecret: "..." })
// oidc.verifyToken(token)
```

## OWASP Helpers

```jam
fixed safeHtml = security.escapeHtml("<script>alert(1)</script>")
fixed match = security.safeEquals(sigA, sigB) // constant-time compare
fixed tokenHex = security.randomToken(32)
fixed allowed = security.isSafeUrl("https://api.example.com/data") // blocks private/loopback IPs
```

## See Also
- [`secret`](../types/secret.md)
- [`@Auth` & `@Role`](decorators.md)
