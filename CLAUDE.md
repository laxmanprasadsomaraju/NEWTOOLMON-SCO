# Working on Keystead
Read `docs/ARCHITECTURE.md` (rules) and `docs/API.md` (contract) first. They are the spec: change them in the same commit as the code.

- Before editing a feature: `node tools/graph.mjs impact <feature>` shows what it can break and which tests to run.
- After adding a route or table: claim it in `knowledge/<area>.json`, then `node tools/graph.mjs check`.
- After adding a button, field or menu entry: `node tools/ui-ids.mjs write` gives it a permanent id. Never rename an existing `data-action`.
- Record durable decisions and surprises in `knowledge/log.md`, one dated entry each (`## [YYYY-MM-DD] area | title`). `knowledge/index.md` is the map.
- Tests: `cargo test` needs Postgres; each test gets its own database (`TEST_DATABASE_URL`, a non-superuser role with CREATEDB). Drop leftovers with `tools/drop-test-dbs.sh`.
- Test behaviour through the HTTP router, not internals. Write the failing test first.
- Prefer deletion to addition. No speculative abstraction. Comments say why, not what.
