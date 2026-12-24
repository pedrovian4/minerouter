# Contribuindo

Obrigado pelo interesse. O minerouter é Rust (edition 2024).

## Preparar

```bash
git clone <repo>
cd minerouter
cargo test
```

## Convenções

- `cargo test` e `cargo clippy --all-targets` passam antes de abrir um PR.
- O estado da TUI fica em `app.rs` (puro); a E/S fica em `runner.rs`.
- Cada capacidade aparece no MCP (`mcp.rs`) além da TUI.
- Commits em português, no imperativo, sem `Co-Authored-By`.
- Mudanças grandes vão numa branch e viram PR para `develop`; releases fecham em `main`.

## Testando

```bash
cargo test
cargo run -p motion -- capture   # refaz as telas para os GIFs
```
