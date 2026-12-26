# Where Keystead stands

Last updated: 26 December 2026. This is the page to start from when picking the work up again.

- What was checked for security, and what is still to check: [SECURITY-CHECKS.md](SECURITY-CHECKS.md)
- Branches, and tests that failed once and why: [WORK-IN-PROGRESS.md](WORK-IN-PROGRESS.md)

`main` only gets work that passed every check. Work that isn't finished is on a `wip/` branch.

## Being built now

| What | Where | State |
|---|---|---|
| **Report builder**: build by drag, click or keyboard, several figures in one report, fields of linked tables, filters on records and on totals, grouping of rows, own names for columns, charts that fit the question, duplicate, saved layouts of the records behind a figure, dashboard filters that reach through links | `wip/report-builder` (migration 0035) | Built. Engine tests passed on the version merged with `main`. Browser walks, security review and merge still to do |
| **Formula fields** | After that | Not started. See below |
| **Dashboard builder** | After that | Not started. See below |
| **Security pass** | `wip/security` | Begun. See [SECURITY-CHECKS.md](SECURITY-CHECKS.md) |

## Next: reporting, in this order

1. **Finish and merge the report builder.** It also closes a known privacy gap, see the security page.
2. **Formula fields**
   - Pick from a list, type, or describe in words; help that knows which functions and fields fit
   - Slots and nesting, and a live check on real rows
   - Per record, or on the totals
   - More functions for dates, numbers and text
   - Kept for one report or for the whole table
   - Hidden fields never show through a formula
3. **Dashboard builder**
   - One "Add" panel: saved reports by folder, text, picture, web page
   - Filters set up in one view: help text, the field each widget uses, order, a lock the server enforces
   - Preview, and "See as…" another person
   - Lists with folders, search, trash, and several at once
   - The same access choices for reports as for dashboards
   - A switch for live figures, and changing values in the table behind a figure
4. **All of it for agents too**: every option through REST, MCP and the command line, with a table "option, screen, API, MCP, command line" in [CHARTS.md](CHARTS.md) and a test that fails when an option has no agent tool.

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
2. Take the first open item from "Next: reporting".
3. Never change a migration that is on `main`. 0035 belongs to the report builder; the next free number is 0036.
4. Run one full test run at a time: several at once overload a small machine and make browser walks fail.
5. Merge to `main` only when everything passes, then update this page.
