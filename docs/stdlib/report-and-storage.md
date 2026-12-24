# Reports, Storage & File I/O

## Document Export (`report.*`)

Export CSV, Excel (`.xlsx`), and PDF reports directly from route handlers:

```jam
@Get("/export/users.csv")
function exportCsv(req) {
    fixed rows = database.query("SELECT id, name, email FROM users", [])
    return report.csv("users.csv", rows)
}

@Get("/export/users.xlsx")
function exportExcel(req) {
    fixed rows = database.query("SELECT id, name, email FROM users", [])
    return report.excel("users.xlsx", rows, { sheetName: "Users" })
}

@Get("/export/users.pdf")
function exportPdf(req) {
    fixed rows = database.query("SELECT id, name, email FROM users", [])
    return report.pdf("users.pdf", {
        title: "Registered Users",
        headers: ["id", "name", "email"],
        rows: rows,
        watermark: null
    })
}
```

Or render an HTML report template from `resources/reports/`:

```jam
return report.fromTemplate("reports/statement.html", data, {
    format: "pdf",
    landscape: false,
    watermark: null
})
```

## Object Storage (`storage.*`)

S3 / MinIO-compatible interface:

```jam
storage.config({
    endpoint: settings.get("S3_ENDPOINT"),
    bucket: "uploads",
    accessKey: settings.get("S3_ACCESS_KEY"),
    secretKey: settings.get("S3_SECRET_KEY")
})

storage.upload("avatars/u1.png", bytes, "image/png")
fixed fileBytes = storage.download("avatars/u1.png")
storage.delete("avatars/u1.png")
```

## Safe Local File I/O (`file.*`, `path.*`)

```jam
fixed target = path.join("data", "notes.txt")
file.write(target, "Hello\n")
file.append(target, "World\n")
if file.exists(target) {
    show(file.read(target))
}
file.delete(target)
```

## See Also
- [Config & Resources](config-resources-ops.md)
