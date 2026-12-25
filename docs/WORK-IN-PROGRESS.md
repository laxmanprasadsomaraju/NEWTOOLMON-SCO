# Work in progress

What is being built, on which branch, and what still has to be retried. `main` only gets work that passed every check.

| Branch | What | State | Next |
|---|---|---|---|
| `wip/schema`, `wip/reports`, `wip/time` | Data models, dashboards that open to their records, calendar with booking links and holidays | Done, tested | On `main` |
| `wip/guide` | Invoice designs, preview, PDF, Word and web page, email to the client; merges | Done, tested | On `main` |
| `wip/context` | Context catalogue and graph of connections, for people and for agents with evidence | Done, tested | On `main` |
| `wip/reports` | Premium charts: colours, labels, renamed columns, settings, chart library, suggestions that fit the data | Done, tested | On `main` |
| `wip/reports` (next) | My week, ready to invoice, to send and to chase, leave balance, expected cost and margin of a project (migration 0031) | Done, tested | On `main` |
| `wip/api` | REST for any language, fast bulk import and export | Done, tested | On `main` |
| `wip/export` | Whole dashboards and reports as PDF, Excel and pictures; schedules; own addresses and embedding; history with restore; zoom, radar, brand palettes; full control by chat; a log of every view and export (migration 0032) | Being built | Review, then merge |
| `wip/agents` | Agents with their own access, templates per role | Being built | Review, then merge |

## Not started, in this order

1. Capped contracts, milestone billing, client orders with drawdown.
2. Approval rules by discount, margin or total. Role grid on quotes.
3. Assistant with your own key. Mail connection for Gmail and Microsoft.

## Failures to retry

| What failed | Why | What to do |
|---|---|---|
| `apps/web/e2e/agreements.cjs` | Two buttons with the same name since the block palette, and a loose text match. The walk was not part of the automatic checks | Fixed, all steps pass, now part of the automatic checks |
| Automatic check of 5dff5f7, "a changed layout becomes a view of its own" | The test clicked while a menu was closing | Fixed in 24a4148, that step passed |
| Automatic check of 24a4148, "open an item and comment" | The test typed before the text box was ready | Fixed, passes |
| `access.cjs`, "the team answers and previews what the client sees" | Failed once in about six runs, cause unknown | Watch it; keep the picture if it happens again |
| `ids.cjs` on 77d0478 | Totals of several groups shared one address | Fixed in 1c5fb93 |
| `guides.cjs` on 77d0478 | Six hints pointed at controls that are not on the page | Fixed in 1c5fb93 |
| Engine tests on 1c5fb93, `automation_engine` | One long test needed slightly more than 2 MB of stack | Server threads and tests now get 8 MB |
| Engine tests on b8c7a80, `time_calendar` | The test database had 64 MB of shared memory, and tests left their databases behind | More memory; each test now removes its own database |
| Install walk on d983fa0, `agreements.cjs` | It ran after the security walk, which gives the owner a passkey, so a password alone was rightly refused | The security walk now runs last on its account |
| Install walk on 24f2d93, `charts.cjs`, keys on a bar chart | At the last bar the arrow keys did not bring a hidden box back, a fault in the chart itself; a closing menu could also take the focus | Fixed in the chart, and the walk now tests both ends |
