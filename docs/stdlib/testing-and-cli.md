# Testing & CLI Reference

## Built-in Testing (`test`, `mock`, Assertions)

Run tests with `xiao test <file.jam>` (`server.listen` and `@Schedule` are automatically skipped during tests):

```jam
test("user service returns mocked user", function() {
    fixed repo = mock({ findById: function(id) { return null } })
    repo.when("findById", [1]).returns({ id: 1, name: "Budi" })

    fixed user = repo.findById(1)
    assertEquals(user.name, "Budi")
    assertTrue(user is not null)
    repo.verify("findById", 1)

    assertThrows(function() {
        fromJson("{bad json")
    })
})
```

## `xiao` CLI Commands & Aliases

| Command | Alias | Description |
| :--- | :---: | :--- |
| `xiao run <file.jam>` | `-r` | Auto-loads config & `.jamc` cache and runs `<file.jam>` |
| `xiao dev [entry.jam]` | `-d` | Hot-reloading dev server watching `.jam`, `.env`, and `config/app*.yml` |
| `xiao check <file.jam>` | `-k` | Checks syntax, types, and `@PathVariable` bindings |
| `xiao test <file.jam>` | `-t` | Runs `test(...)` suites |
| `xiao format <file.jam>` | `-f` | Formats `.jam` source files |
| `xiao lint [path]` | `-n` | Runs static analysis (unused vars, hardcoded secrets, raw SQL, etc.) |
| `xiao build [--native\|--bundle] <file.jam>` | `-b` | Compiles `.jamc` bytecode cache, native artifact, or standalone single-exe bundle |
| `xiao clean [install [--skip-tests]]` | `-c` | Cleans `.jamc` caches (or clean + install + check + test) |
| `xiao list` | `-l` | Lists workspace `.jam` files, `[dependencies]`, and `[plugins]` |
| `xiao update` | `-u` | Restores/updates packages from `xiao.toml` |
| `xiao doctor` | `-o` | Checks `xiao`, `git`, `xiao.toml`, and config health |
| `xiao init <name> [--template <t>]` | — | Scaffolds `basic`, `rest-api`, `redis-api`, `worker`, or `microservice` |
| `xiao get [<lang>] <repo[@ver]>` / `add` | — | Installs a pure `.jam` package or cross-language WASM plugin |
| `xiao install` / `remove <repo>` | — | Restores or removes packages in `.xiao_packages/` |
| `xiao migrate <up\|down\|status> [db]` | — | Applies or reverts SQL migrations |
| `xiao dockerfile` / `lsp` / `repl` | — | Generates Dockerfile, starts LSP, or opens REPL |
| `xiao version` / `help` | `-v` / `-h` | Prints CLI version or command help |

Cross-shell flags (Bash, WSL, PowerShell, CMD): `-p / --profile <name>`, `-e / --env <KEY=VALUE>`, `--port <num>`.

## See Also
- [Config, Resources & Production Ops](config-resources-ops.md)
