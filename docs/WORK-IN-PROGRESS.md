# Work in progress

The whole picture is in [STATUS.md](STATUS.md). Here: what is being built, on which branch, and what still has to be retried. `main` only gets work that passed every check.

| Branch | What | State | Next |
|---|---|---|---|
| `wip/schema`, `wip/reports`, `wip/time` | Data models, dashboards that open to their records, calendar with booking links and holidays | Done, tested | On `main` |
| `wip/guide` | Invoice designs, preview, PDF, Word and web page, email to the client; merges | Done, tested | On `main` |
| `wip/context` | Context catalogue and graph of connections, for people and for agents with evidence | Done, tested | On `main` |
| `wip/reports` | Premium charts: colours, labels, renamed columns, settings, chart library, suggestions that fit the data | Done, tested | On `main` |
| `wip/reports` (next) | My week, ready to invoice, to send and to chase, leave balance, expected cost and margin of a project (migration 0031) | Done, tested | On `main` |
| `wip/api` | REST for any language, fast bulk import and export | Done, tested | On `main` |
| `wip/export` | Dashboards and reports as PDF, Excel, CSV and pictures, emails on a schedule, own addresses, history, log of openings (migration 0032) | Done, tested | On `main` |
| `wip/assistant` | Assistant with your own key: answers with evidence, dashboards from a sentence (migration 0034) | Done, tested | On `main` |
| `wip/money` | Capped contracts, milestone billing, client orders, approval rules, role grid on quotes (migration 0033) | Done, tested | On `main` |
| `wip/report-builder` | Report builder (migration 0035) | Done, tested | On `main` |
| `wip/formulas` | Formula fields in reports (migration 0036) | Done, tested | On `main` |
| `wip/dashboards` | Dashboard builder (migration 0037) | Done, tested | On `main` |
| `wip/logging` | Timesheet with assigned tasks, targets, bookings, meetings (migration 0038) | Done, tested | On `main` |
| `wip/guide` (next) | Changing values in reports; a task from its name, New menu, one-click finishing | Done, tested | On `main` |
| `wip/formulas` (next) | The company's context (migration 0039) | Built, last checks | Merge |
| `wip/safety` | Leavers, emergency stop, erased stays erased, backups and updates (migration 0040) | Being built | |
| `wip/bank` | Bank statements, supplier payments, client statements, tax overview, mileage (migration 0041) | Being built | |
| `wip/security` | Security pass, first part | Done, tested | On `main`. [What is left](SECURITY-CHECKS.md) |
| `wip/agents` | Agents with their own access, templates per role | Done, tested | On `main` |

What comes next, and in which order: [STATUS.md](STATUS.md).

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
| Install walk, `charts.cjs`, export menu of a report (three runs) | A menu closed while it was still coming in lingered; opened again in that moment it closed itself. Quick people could meet it in every menu | Fixed for all menus, popovers and dialogs, with a test that fails without the fix |
| `use-cases.cjs`, "Add a form view" | The test looked once after 0.9 s, too early on a busy machine | Fixed: waits for the form |
| `agreements.cjs` on 26 December | Three builds and three groups of tests at once | Passes 24 of 24 on a quiet machine. Not more than one full test run at a time |
| `security.cjs`, "rules are kept" | The test left the page before the last rule was saved | Fixed: waits for each save |
| Engine tests of the report builder with everything merged | The disk was full: test programs of three builders | Old test programs are removed when space gets low |
| `context.cjs`, where a field is used | A real fault: fields named "value_…" were taken for figures of a report | Fixed, with a test |

## Easier time logging (`wip/logging`, migration 0038)

Started 27 December. A comparison with how consultants log time every day showed what is already there and what isn't.

Already there: suggestions from meetings and bookings, timer, week grid, approval, conflicts, time off, holidays, planner with tentative bookings, finding a free time, booking pages.

Being built, in this order:

1. The timesheet shows the tasks and projects somebody is assigned to without adding rows, with one small box for time, note, type of work and billable.
2. Billable targets for the company, a role or a person, each with the date it starts.
3. Bookings in percent of a day, hours a day or hours in total.
4. Meetings with project, phase, task, contact, type of work, billable, video link, repeats, and rooms that can't be booked twice.
5. Ready-made reports that are missing, such as planned against actual by person and free hours in the coming weeks.
6. A walk through the whole chain as manager, consultant and somebody who must not see it.

## Fewer clicks for everybody

On `main`. `apps/web/e2e/clicks.cjs` does the daily jobs as consultant and project manager, counts the clicks and fails when a job takes more than it says. Still to count: finance, sales, client and contractor.

## The company's context

Already there: a catalogue that builds itself from the data, boards and what people write; words, rules, cautions and examples; where data comes from and what uses it; a graph of records; evidence behind figures; history and certification; export and import as Markdown, JSON, CSV and in the formats of open catalogues.

Next, right after the first part of formula fields:

1. Formulas kept for a table are part of the context, from the field to the report that uses them.
2. Systems outside Keystead can be described too: their tables, fields, links to ours, rules and figures. So the context of a company stays the same whichever products it uses. They are described only; there is no live data behind them, and the assistant says so.
3. Everything can be changed where it is read, one entry or many, and links can be drawn in the graph.
4. A company that starts with nothing answers a few questions and gets a first draft. Nothing counts as confirmed until a person agrees.

Every new feature has to bring its meaning, links and figures into the context, with a test.

## Looking after the application, and people who leave

There today: packages with known weaknesses are checked at every change and every Monday; versions are pinned; a backup and a restore script with checksums; database changes that apply themselves at an upgrade; history of records; switching a member off, which ends sessions and tokens; handing over open work; finding, exporting and erasing everything about a person, with a preview, legal holds and what the law makes one keep; retention rules.

Still to build, after reporting and time logging:

1. **Somebody leaves**: one guided action for what are four separate steps today. Hand over open work, end sessions, tokens, links and agents, remove the rest of the access, and keep or erase personal data by a rule. With a date in advance, a summary that says what was done, and a list of outside accounts to close by hand.
2. **Emergency stop** for owners: pause one project, all outside links and guests, all agents and automations, or everybody but the owners. Asked for twice, written in the log, undone in one place.
3. **Erased stays erased**: a list outside the backup, holding no names, of who was erased, so that a restore erases them again before anybody signs in.
4. **Backups seen in the app**: when the last one ran, how large, whether a practice restore worked, and a warning when it is late.
5. **Updates seen in the app**: which version runs, whether a newer one exists, what changes, and a script that takes a backup, updates, checks and goes back by itself if the check fails.
6. **Node 22 ends in April 2027**: move to the next long-term version before that, tested like any other change. The same goes for other big version jumps (TypeScript 7, sqlx 0.9): one at a time, by hand. Small updates and security fixes are proposed by themselves.

## Where it stands (28 December, 05:50 UTC)

- On `main`: everything above marked so. 748 engine tests, 310 web tests and 24 browser walks pass.
- Three builders work in parallel: `wip/formulas`, `wip/safety`, `wip/bank`. They are merged one at a time, each after a full run.
- After that: new pictures for the gallery, the remaining [security checks](SECURITY-CHECKS.md), connectors for mail.
- A full engine run needs about 20 GB of disk, so it runs in batches that clear up after themselves. Not more than two compile at once, or memory runs out.
- Browser checks: `security.cjs` tightens the sign-in rules of its company, so nothing can follow it in the same one; `workflows.cjs` needs a company the use cases haven't touched.
