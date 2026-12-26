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
| `wip/export` | Dashboards and reports as PDF, Excel, CSV and pictures, emails on a schedule, own addresses, history, log of openings (migration 0032) | Done, tested | On `main` |
| `wip/assistant` | Assistant with your own key: answers with evidence, dashboards from a sentence (migration 0034) | Being built | Review, then merge |
| `wip/money` | Capped contracts, milestone billing, client orders, approval rules, role grid on quotes (migration 0033) | Being built | Review, then merge |
| `wip/agents` | Agents with their own access, templates per role | Done, tested | On `main` |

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
| `access.cjs`, a client's message | The walk moved on before the message was sent: it found the text in the box itself | The walk waits for the answer |
| `workflows.cjs`, publishing | A tab took its name from the status in the heading, not from the name being typed | Fixed in the app, and checked in the walk |
| `privacy_person`, nothing half erased | Same content, but the test listed the tables in a changing order | Fixed order; passes six times in a row |
| Engine on 22ce1f9, `a_filled_database_moves_over_whole` | The upgrade passed; deleting the test database by force met the database's own cleaning process | Deleted the normal way |
| Install walk on c88e5c5, `charts.cjs`, export menu of a report | Did not open once. Not found: about 700 repeats here without a failure | Open. The check was repeated, and the walk now says what the page shows when a step fails |
