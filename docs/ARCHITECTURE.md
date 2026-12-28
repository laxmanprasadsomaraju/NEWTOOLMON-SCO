# Architecture

Keystead is one system for running work and the business around it: boards and tasks, CRM, projects, resourcing, time, quotes, invoices and profitability, on one connected data model.

```
 browser ──► apps/web  Next.js + Payload (UI, admin panel, media, templates, help, branding, website)
                │ /api/v1/* same-origin proxy
 CLI, MCP ──────┤
                ▼
        crates/server  axum ── auth, permissions, engine, workers, SSE, /mcp
                │ crates/core  pure domain logic (registry, formula, filters, money, schedule)
                ▼
        PostgreSQL   schema `core` (owned by Rust) · schema `payload` (owned by Payload)
```

## Decisions

| Decision | Why |
|---|---|
| Rust owns operational data; Payload owns content | One writer per table. Payload edits media, templates, help, branding and the public website; it never writes `core`. |
| Resource registry (`crates/core/src/registry.rs`) | One declaration yields REST, permissions, ontology, OpenAPI, MCP, CLI and import targets. |
| Row-level security, forced, non-superuser role | A forgotten `where org_id` cannot leak another tenant's data. |
| Event spine (`events`) | Written in the same transaction as the change. Activity, realtime, automations and webhooks all read it. |
| Workflow runs (`automation_runs`, `automation_run_steps`) | One transaction and one unique row per step, taken under a lease: a crash or a second worker can't repeat a step. A run follows the version it started with and reads values and rights anew at each step. |
| Delivery (`platform/delivery.rs`) | Every notification passes through one place that applies each person's kinds, digest and quiet hours. Mail people can't switch off goes round it. |
| Board cells as validated JSONB keyed by column key | Any shape of board without DDL; typed by `keystead-core`, GIN-indexed. |
| One `documents` table for quotes → bills | Conversion lineage is a `source_id`; totals have one implementation. |
| Merged ids stay valid (`merged_into(id)`) | Links, API calls and imports by the old id reach the kept record. A new id column must be moved by a merge or listed in `duplicates/refs.rs` with the reason; a test enforces it. |
| Links are data | Every relation is an ontology link, so the graph is queryable across modules. |
| Security rules asked for on every request | `org_gate()` returns an organisation's networks, session limits and sign-in rule with the session, so a change holds at once. |
| OpenID Connect only | SAML and LDAP go through an optional sign-in server, so there is no XML signature code of ours. A provider's word counts in its own organisation only. |
| What an hour is sold for and costs is found by one SQL function, `work_rates` (0044) | Time, bookings, forecasts, quotes and reports all ask it, thousands of rows at once. Prices of people are rows with a first day; `rate_reasons` tells how a price came about, and a test holds the two together. |
| An onboarding plan is one document in versions; a journey is rows (`business/onboarding`) | A plan is edited, compared and undone as a whole, so its draft and every published version are JSON. What somebody still has to do is asked for by due day, person and state, so each step of a journey is a row with what its version said. Bringing people along is a comparison of the two, never a side effect of publishing. |
| Agents have rights of their own, below their person's (`crates/core/src/agents.rs`) | One table says which right each call needs. The gate in front of every route, the MCP tools and work that runs later all read it, so there is no second way in. What isn't in the table is refused, and a test fails for a route or tool without a line. |
| The assistant is an agent of whoever asks (`crates/server/src/assistant/`) | It reaches data only through `agents::run_tool`, so rights, limits, questions and history are the same as for every other agent. What it may not do by itself it asks for. Figures in an answer are looked up in the tool results, never trusted. Keys are sealed and calls to a provider go through `egress`. |

## Rules for every feature
1. Mutate through `Tx`; emit an event through `events::emit` (generic CRUD does it for you).
2. New table: use `std()`; add it to the registry unless it needs bespoke endpoints.
3. Domain rules attach to CRUD in `hooks.rs` as one-line calls into the owning module.
4. Money is `numeric` / `Decimal`, never float. Round half away from zero at 2 dp, per line.
5. Check references with `crud::check_ref`; check boards with SQL `board_access(id)`.
6. New route or tool: give it its line in `CALLS` (`crates/core/src/agents.rs`), or agents are refused it and the tests fail.
7. Update `knowledge/features.json`; `node tools/graph.mjs check` fails if a route or table has no owner.
