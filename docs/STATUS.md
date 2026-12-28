# Where Keystead stands

Last updated: 27 December 2026. This is the page to start from when picking the work up again.

- What was checked for security, and what is still to check: [SECURITY-CHECKS.md](SECURITY-CHECKS.md)
- What gets built for reporting, and how: [PLAN-REPORTING.md](PLAN-REPORTING.md)
- Branches, and tests that failed once and why: [WORK-IN-PROGRESS.md](WORK-IN-PROGRESS.md)

`main` only gets work that passed every check. Work that isn't finished is on a `wip/` branch.

## Being built now

| What | Where | State | Next step |
|---|---|---|---|
| **Dashboard builder** (migration 0037) | `wip/dashboards` | Written in good part, being tested: Add panel, linked reports, pictures, locked filters, live figures, folders, lists with trash, access for reports | Pass the tests; then preview, changing values behind a figure, option table for agents |
| **Formula fields** (migration 0036) | `wip/formulas` | Written in good part, being tested: new functions, translation to the database, live check, formula box with list, kept for a table, suggestions | Pass the tests; then describe in words, option table for agents |
| **Security pass** | `main` | First part done | See [SECURITY-CHECKS.md](SECURITY-CHECKS.md) |

## Next: reporting

The report builder, formula fields and the first part of the dashboard builder are on `main`. What is in them, how they are built, their steps and what counts as done: [PLAN-REPORTING.md](PLAN-REPORTING.md).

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
- **Bank**: statements matched to invoices, supplier payments with a second approver, client statements, tax overview, mileage
- **Safety**: leavers in one action, emergency stop, erasures that survive a restore, backups and updates seen in the app
- **Time**: timesheets, conflicts, bank holidays, leave, reminders, connected calendars, booking links
- **Money**: quotes, invoices with own designs, PDF and Word, capped contracts, milestone billing, client orders, approval rules, costs and margin
- **Agreements**: templates, fields, signing, audit trail, forms, client rooms
- **Reports and dashboards**: ready-made reports, charts with own colours and labels, opening a figure to its records, filters, PDF, Excel, CSV and pictures, emails on a schedule, own addresses, history
- **Report builder**: drag, click or type; several figures in one report, fields of linked tables, filters on records and totals, subtotals, own names, saved layouts of the records behind a figure, dashboard filters that reach through links
- **Automation**: workflows, alerts, notifications, webhooks
- **People**: roles, bundles, limits to clients and projects, client portal, outside people
- **Sign-in**: passwords, two-factor, passkeys, single sign-on, user sync, allowed networks, security log
- **Agents and AI**: agents with their own rights, approval before careful steps, context catalogue and graph, assistant with your own key that shows its sources
- **For developers**: REST for any language, MCP, command line, imports with mapping, export of everything, permanent names for every control

## Tests

| Test | State |
|---|---|
| Engine tests (671), on `main` | All pass |
| Web tests, types, code style, build, on `main` | All pass |
| Fresh install with Docker and browser walks through the main journeys, on `main` | All pass, on GitHub for every change |
| Moving a filled database up to the newest version | Passes with test data |
| Attack tests over every route: stranger, other company, guest | All pass |

### Never tried for real

These work against stand-ins or samples only. Try each one before relying on it.

- A real AI provider, mail server, SMS service, signing provider and calendar account
- SAML and LDAP through the optional sign-in server
- A payment file at a real bank, and statements as real banks write them
- An update from an older release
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
3. Never change a migration that is on `main`. A test compares each with `crates/server/migrations.sums`. The next free number is 0043.
4. Run one full test run at a time: several at once overload a small machine and make browser walks fail.
5. Merge to `main` only when everything passes, then update this page.
