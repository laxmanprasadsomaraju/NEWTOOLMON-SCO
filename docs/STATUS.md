# Where Keystead stands

Last updated: 26 December 2026. This is the page to start from when picking the work up again.

- What was checked for security, and what is still to check: [SECURITY-CHECKS.md](SECURITY-CHECKS.md)
- What gets built for reporting, and how: [PLAN-REPORTING.md](PLAN-REPORTING.md)
- Branches, and tests that failed once and why: [WORK-IN-PROGRESS.md](WORK-IN-PROGRESS.md)

`main` only gets work that passed every check. Work that isn't finished is on a `wip/` branch.

## Being built now

State of 26 December 2026, afternoon (UTC). Everything below is saved on GitHub.

| What | Where | State | Next step |
|---|---|---|---|
| **Report builder** (migration 0035) with the first part of the **security pass** | `wip/guide`, merged with `main` | Finished and reviewed for security. All attack tests pass, and 17 of 19 browser walks | The last points listed below, then `main` |
| **Dashboard builder** (migration 0037) | `wip/dashboards` | Written, **not tested**: Add panel, linked reports, pictures, locked filters, live figures; in the engine also folders and access for reports | Test these; then lists with trash, preview, changing values behind a figure, option table for agents |
| **Formula fields** (migration 0036) | `wip/formulas` | Engine written, **not tested**: new functions, translation to the database, live check, kept for a table, suggestions. Tests begun | Finish and run the tests; then the formula box on the screen, describe in words, option table for agents |

### Before the report builder goes to `main`

1. `crates/server/tests/attack_sweep.rs`: the code style check stops at one place in it
2. Walk `context.cjs`: "where a field comes from and goes" and the step after it fail. Find out whether the app or the test is wrong
3. Walk `guides.cjs`: hints of `/reports/new` point at controls that only show after a table is chosen
4. All engine tests on the merged state

## Next: reporting

The report builder, formula fields and the dashboard builder run side by side. What is in them, how they are built, their steps and what counts as done: [PLAN-REPORTING.md](PLAN-REPORTING.md).

## After reporting

| What | State |
|---|---|
| Finish the security pass | Begun |
| Check a full working day for each role: owner, project manager, consultant, finance, sales, client, outside person | Partly done |
| Compare with other work platforms once more and build what is missing | Partly done |
| Mail and contacts from Gmail and Microsoft | Not started |
| Choices for starting a project from a signed agreement (bookings, billing, maximum) on the screen | Only through the API so far |
| Pictures of the assistant and of contract billing in the [gallery](GALLERY.md) | Not started |
| Several people typing in one document at the same time | Not started |

## Done and on `main`

- **Projects and boards**: tasks, subtasks, own columns, colours and statuses, tables, calendar, timeline and form views, tabs and split view, comments, files, previews
- **Own data model**: own tables, fields, links, lookups and formula columns, duplicate check and merging
- **Time**: timesheets, conflicts, bank holidays, leave, reminders, connected calendars, booking links
- **Money**: quotes, invoices with own designs, PDF and Word, capped contracts, milestone billing, client orders, approval rules, costs and margin
- **Agreements**: templates, fields, signing, audit trail, forms, client rooms
- **Reports and dashboards**: ready-made reports, charts with own colours and labels, opening a figure to its records, filters, PDF, Excel, CSV and pictures, emails on a schedule, own addresses, history
- **Automation**: workflows, alerts, notifications, webhooks
- **People**: roles, bundles, limits to clients and projects, client portal, outside people
- **Sign-in**: passwords, two-factor, passkeys, single sign-on, user sync, allowed networks, security log
- **Agents and AI**: agents with their own rights, approval before careful steps, context catalogue and graph, assistant with your own key that shows its sources
- **For developers**: REST for any language, MCP, command line, imports with mapping, export of everything, permanent names for every control

## Tests

| Test | State |
|---|---|
| Engine tests (638), on `main` | All pass |
| Web tests, types, code style, build, on `main` | All pass |
| Fresh install with Docker and browser walks through the main journeys, on `main` | All pass, automatic run for commit 880d888 |
| Moving a filled database up to the newest version | Passes with test data |
| Engine tests, report builder branch | Reported passing; to be run again before the merge |
| Browser walks, report builder branch | To do |

### Never tried for real

These work against stand-ins or samples only. Try each one before relying on it.

- A real AI provider, mail server, SMS service, signing provider and calendar account
- SAML and LDAP through the optional sign-in server
- Imports from real accounts, for every tool except the first one built; dashboards and automations of other tools aren't imported
- Contract billing with very many lines, and its database change (0033) on a real company's data
- Many people working at the same time, for hours

### Needs a person, not code

- A security test by an outside specialist
- A lawyer for signing and privacy rules in each country you sell to
- Clearance of the name Keystead

## Picking it up again

1. Read this page, then [WORK-IN-PROGRESS.md](WORK-IN-PROGRESS.md) and `CLAUDE.md`.
2. Take the first open step from [PLAN-REPORTING.md](PLAN-REPORTING.md).
3. Never change a migration that is on `main`. 0035 to 0037 belong to the three reporting pieces; the next free number is 0038.
4. Run one full test run at a time: several at once overload a small machine and make browser walks fail.
5. Merge to `main` only when everything passes, then update this page.
