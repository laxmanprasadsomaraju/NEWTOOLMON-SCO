# Where Keystead stands

Last updated: 29 December 2026. This is the page to start from when picking the work up again.

- What was checked for security, and what is still to check: [SECURITY-CHECKS.md](SECURITY-CHECKS.md)
- Tests that failed once, and why: [WORK-IN-PROGRESS.md](WORK-IN-PROGRESS.md)

There are two branches. `main` has everything that passed every check: use that one. `wip/guide` holds what is still being tested, and is empty compared with `main` most of the time.

## Still to do

| What | State |
|---|---|
| Finish the security checks | [Three left](SECURITY-CHECKS.md#still-to-do-in-this-order) |
| Connect accounting software; card payments; chat messages out; meeting notes from a recording | Not started, on purpose: waits for a decision |
| Move from Node 22 to the next long-term version | Before April 2027 |

## Done and on `main`

- **Projects and boards**: tasks, subtasks, own columns, colours and statuses, tables, calendar, timeline and form views, tabs and split view, comments, files, previews
- **Own data model**: own tables, fields, links, lookups and formula columns, duplicate check and merging
- **Onboarding**: plans per role, numbered steps with documents, videos and questions, versions, progress, reports
- **Prices and cover**: a price per person, role and project with history, cost from salary, why a price applies; tasks and booked hours to colleagues during holidays, and back
- **Context**: what the company's data means, formulas and outside systems included, for people and agents
- **Bank**: statements matched to invoices, supplier payments with a second approver, client statements, tax overview, mileage
- **Safety**: leavers in one action, emergency stop, erasures that survive a restore, backups and updates seen in the app
- **Email**: people connect their own Gmail or Outlook, read and answer mail with a client on the client's page, put a mail into the shared history, bring contacts over
- **Time**: timesheets, conflicts, bank holidays, leave, reminders, connected calendars, booking links
- **Money**: quotes, invoices with own designs, PDF and Word, capped contracts, milestone billing, client orders, approval rules, costs and margin
- **Electronic invoices**: every invoice and credit note as a Peppol BIS Billing 3.0 file, with what is missing said beforehand; a supplier's file or PDF read in as a draft bill. Handing files to the Peppol network needs a provider and isn't built
- **Voice notes and screen recordings** in comments and task descriptions, up to 15 minutes, played where they stand
- **Scores**: points by rule for deals, contacts and companies, with the reasons a click away
- **Email series**: mails that follow each other from one's own mailbox until the person answers, with a check beforehand, a daily limit and a way out in every mail
- **Commission**: rules per person and role, on the invoice or when the client pays, of the amount or the margin; statements that are settled once and corrected on the next one
- **Scan to pay**: a code on euro invoices that fills in the transfer in a banking app, and account, name and reference to copy on the client's page. Card payments aren't built
- **Agreements**: templates, fields, signing, audit trail, forms, client rooms
- **Reports and dashboards**: ready-made reports, charts with own colours and labels, opening a figure to its records, filters, PDF, Excel, CSV and pictures, emails on a schedule, own addresses, history
- **Dashboard builder and formula fields**: panels from any report, live figures, locked filters, folders, access; values changed right in a report, with undo
- **Report builder**: drag, click or type; several figures in one report, fields of linked tables, filters on records and totals, subtotals, own names, saved layouts of the records behind a figure, dashboard filters that reach through links
- **Automation**: workflows, alerts, notifications, webhooks
- **People**: roles, bundles, limits to clients and projects, client portal, contractors with their own start page
- **Sign-in**: passwords, two-factor, passkeys, single sign-on, user sync, allowed networks, security log
- **Agents and AI**: agents with their own rights, approval before careful steps, context catalogue and graph, assistant with your own key that shows its sources
- **For developers**: REST for any language, MCP, command line, imports with mapping, export of everything, permanent names for every control

## Tests

| Test | State |
|---|---|
| Engine tests (1013), on `main` | All pass, on GitHub for every change |
| Web tests, types, code style, build, on `main` | All pass |
| Fresh install with Docker and browser walks through the main journeys, on `main` | All pass, on GitHub for every change |
| Moving a filled database up to the newest version | Passes with test data |
| Attack tests over every route: stranger, other company, guest | All pass |

### Never tried for real

These work against stand-ins or samples only. Try each one before relying on it.

- A real AI provider, mail server, SMS service, signing provider and calendar account
- A real Gmail or Microsoft mailbox: built from their published descriptions, tried against a stand-in
- Electronic invoices at a real receiver or delivery network: 21 samples keep all official rules, and all 44 official examples can be read (`tools/einvoice-check.sh`)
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
3. Never change a migration that is on `main`. A test compares each with `crates/server/migrations.sums`. The next free number is 0053.
4. Run one full test run at a time: several at once overload a small machine and make browser walks fail.
5. Merge to `main` only when everything passes, then update this page.
