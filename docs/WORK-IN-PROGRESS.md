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
| `wip/formulas` (next) | The company's context: formulas, outside systems, links, guided start (migration 0039) | Done, tested | On `main` |
| `wip/safety` | Leavers, emergency stop, erased stays erased, backups and updates (migrations 0040, 0042) | Done, tested | On `main` |
| `wip/bank` | Bank statements, supplier payments, client statements, tax overview, mileage (migration 0041) | Done, tested | On `main` |
| `wip/cover` | Cover for holidays: tasks and booked hours to one or several colleagues, and back. Migration 0043 | Done, tested | On `main` |
| `wip/rates` | Rates per person: level, history, project, cost from salary, why a price applies. Migration 0044 | Done, tested | On `main` |
| `wip/onboarding` | Bringing people on board: plans per role, numbered steps with documents and videos, questions, versions, progress, reports. Migration 0045 | Done, engine tests passed | Browser checks, then `main` |
| `wip/security` | Security pass, first and second part | Done, tested | On `main`. [What is left](SECURITY-CHECKS.md) |
| `wip/agents` | Agents with their own access, templates per role | Done, tested | On `main` |

What comes next, and in which order: [STATUS.md](STATUS.md).

## Failures to retry

| What failed | Why | What to do |
|---|---|---|
| Automatic check of 0622d28, the backup in Docker | Since containers run with fewer rights, the backup could not read the key file. It said so and stopped | Fixed in d64c433, tried in a real Docker installation: backup, practice, restore, a damaged backup |
| `safety.cjs`, somebody leaves | Ending access and failing calls to other systems waited for each other | Fixed in 58bbd9c, with a test that lets 12 people go in that moment |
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
| Full check of 28 December | The context work had edited migration 0036, which was out already: existing installations would not have started | Put back. A test now fails when a released migration is edited |
| Engine check of e6662e5, `context` | A test looks for the number 4711 where it must not be, and a random id contained it. Nothing leaked | All such tests ignore ids and times now |
| `automation_webhooks` | Two deliveries go out at once, the test expected an order | Fixed, and said in the API documentation |
| Cover, booked hours | They stayed with the helper when the helper took a day off or had passed them on | Found in review, fixed, with tests |
| Planner, prices, timesheets | Open pages did not follow what a colleague changed | Fixed |
| Invoices, quotes and contracts | Address, logo, tax number and how to pay could only be set through the API; no screen asked for them | Found by looking as a client. Settings, Company details, with checks, a word to the other admins, and a warning before an invoice goes out without them |
| Supplier bills | An approved bill past its day never became overdue | Fixed, with a test |
| Panel of a deal | Ran off the screen, so “Lost” could not be reached | Fixed; a walk now measures all side panels |
| Payment runs | Whoever changed a run somebody else had prepared could approve it | Found in review, closed, with a test |

## Bringing people on board (`wip/onboarding`, migration 0045)

A company writes a plan once per role; a journey is one person going through one or several plans.

- Phases with numbered steps: read, watch, do, confirm, questions, upload, meet, sign. Each for the newcomer, the buddy, the manager or a role such as IT, due so many working days from the first day.
- Documents, files and videos open in the page. Questions stay with the step, and good answers help the next person.
- Plans have versions; people under way keep theirs until somebody brings them along after a look at what changes.
- Overview of everybody as cards, table or board; reports about days to finish, late and slow steps, and whether a new version made it quicker.
- Agents draft plans and read progress; publishing and starting somebody wait for a yes. A plan never opens a private document.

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

On `main`. `apps/web/e2e/clicks.cjs` does the daily jobs as consultant and project manager, counts the clicks and fails when a job takes more than it says. Finance, sales and the client are counted too. Still to count: the contractor.

## Looking after the application

Everything planned is on `main`: leavers in one action, the emergency stop, a list that keeps erased people erased after a restore, backups and updates seen in the app. Still to do: **Node 22 ends in April 2027**, so move to the next long-term version before that, and take other big version jumps one at a time, by hand.

## Where it stands (28 December)

- On `main`: everything above marked so.
- Next: the remaining [security checks](SECURITY-CHECKS.md), the daily jobs of contractors, connectors for mail.
- Not tried yet: a payment file at a real bank, statements of real banks, an update from an older release.
- A full engine run needs about 20 GB of disk, so it runs in batches that clear up after themselves. Not more than two compile at once, or memory runs out.
- Browser checks: `security.cjs` tightens the sign-in rules of its company, so nothing can follow it in the same one; `workflows.cjs` needs a company the use cases haven't touched.
