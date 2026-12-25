# Work in progress

What is being built, on which branch, and what still has to be retried. `main` only gets work that passed every check.

| Branch | What | State | Next |
|---|---|---|---|
| `wip/guide` | Quotes, agreements, templates, clauses, rooms and dates on one page; block palette and pictures in the agreement editor; making a quote from an agreement | Done, every walk passed | On `main` |
| `wip/schema` | Custom tables that link and look up into each other, table tabs, schema canvas, totals | Being built | Review, then merge first |
| `wip/time` | Calendar beside open tasks, left panel, find a time, booking links (migration 0029) | Calendar and task list ready at 393663c, rest being built | Review, merge after schema |
| `wip/reports` | Drill-down, global filters, dashboards per role | Being built | Review, merge after schema |
| `wip/context` | Graph of how everything connects, for people and for agents with evidence | Started | Finish graph service, then the page |
| `wip/api` | REST for any language, fast bulk import and export | Paused | Resume after schema is merged |
| `wip/agents` | Agents with their own access, templates per role | Paused | Resume after the API |

## Not started, in this order

1. Invoice builder: several designs, columns, grouping of hours, own text and HTML blocks, live preview, PDF, Word and HTML files, hours list attached, email templates with CC and BCC.
2. Three daily pages: my week (employees), ready to invoice (project managers), to send and to chase (finance).
3. Leave allowance and balance, week filled in from bookings and meetings.
4. Expected cost and margin at the end of a project, capped contracts, milestone billing, client orders with drawdown.
5. Approval rules by discount, margin or total. Role grid on quotes.
6. Assistant with your own key. Mail connection for Gmail and Microsoft.

## Failures to retry

| What failed | Why | What to do |
|---|---|---|
| `apps/web/e2e/agreements.cjs` | Two buttons with the same name since the block palette, and a loose text match. The walk was not part of the automatic checks | Fixed, all steps pass, now part of the automatic checks |
| Automatic check of 5dff5f7, "a changed layout becomes a view of its own" | The test clicked while a menu was closing | Fixed in 24a4148, that step passed |
| Automatic check of 24a4148, "open an item and comment" | The test typed before the text box was ready | Fixed, passes |
| `access.cjs`, "the team answers and previews what the client sees" | Failed once in about six runs, cause unknown | Watch it; keep the picture if it happens again |
