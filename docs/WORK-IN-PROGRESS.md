# Work in progress

What is done and what is left: [STATUS.md](STATUS.md). There is one work branch, `wip/guide`; what passes every check goes from there to `main`.

Nothing is waiting on it at the moment. Open items are in [STATUS.md](STATUS.md) and [SECURITY-CHECKS.md](SECURITY-CHECKS.md).

## Failures, and what came of them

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
| Engine check of d101d89, `nothing_happens_twice` | A real fault: with several workers, a workflow could lie idle for up to two minutes | Fixed in f02b2b9, with a test that failed every time before |
| Engine tests on 494a545, `odd_values_never_break_a_route` | No route broke. The test counts how many tries got through, and too many had met a record changed by another try just before | Those count as well now |
| `tools/test.sh`, two programs crashed | The script started tests without the deeper stack the server has | Fixed in the script |

## For whoever runs the tests

- `tools/test.sh` runs everything. `tools/test-part.sh 0 4` runs a quarter, which is how GitHub deals them out to four machines.
- All engine tests at once need about 20 GB of disk. Not more than two builds at the same time, or memory runs out.
- `security.cjs` tightens the sign-in rules of its company, so nothing can follow it in the same one; `workflows.cjs` needs a company the use cases haven't touched; `clicks.cjs` and `onboarding.cjs` need their own.
