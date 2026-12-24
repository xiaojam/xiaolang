# Config, Resources & Production Ops

## Layered Configuration (`settings.get`)

`settings.get(key, defaultVal)` resolves values in priority order (supporting `${ENV_VAR}` and `${ENV_VAR:default}`):
1. `config/app.yml` (or `.properties` fallback)
2. `config/app-<env>.yml` (`<env>` from `APP_ENV`, defaulting to `dev`)
3. OS Environment Variables / `.env` (highest priority)

```jam
fixed port = settings.get("server.port", 8080)
fixed dbUrl = settings.get("database.url", "app.db")
```

## `resources/`, Templates & i18n

```jam
fixed seed = resources.readJson("data/seed.json")
fixed html = template.render("templates/welcome.html", { name: "Budi" }) // auto-escapes XSS
fixed msg = i18n.t("greeting.hello", "id")
```

## Migrations (`migrate.*`) & Feature Flags (`features.*`)

```jam
migrate.runOnStartup() // runs resources/db/migrations/V1__*.sql with SHA-256 checksum verification

if features.isEnabled("new_checkout") {
    show("New checkout enabled!")
}
```

## Structured Logging & Built-in Endpoints

```jam
log.info("Server started", { port: port })
log.warn("Slow query", { ms: 250 })
log.error("Payment failed", { orderId: 101 })
```

Built-in HTTP endpoints:
- `GET /docs` — Interactive Swagger UI
- `GET /openapi.json` — OpenAPI 3.0.3 spec
- `GET /metrics` — Prometheus metrics
- `GET /health/live` & `GET /health/ready` — Kubernetes health probes

## See Also
- [Testing & CLI Reference](testing-and-cli.md)
