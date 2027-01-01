# Keystead

One open-source system for running work and the business around it. Tasks, clients, projects, time, money and agreements live on one connected data model, so a won deal becomes a quote, a quote becomes a project, and tracked hours become an invoice without retyping anything.

## How it looks

![A dashboard in Keystead](docs/pictures/dashboard.webp)

<table>
<tr><td width="50%"><img src="docs/pictures/board.webp" alt="Boards"><br><sub>Boards</sub></td><td width="50%"><img src="docs/pictures/board-dark.webp" alt="Light or dark"><br><sub>Light or dark</sub></td></tr>
<tr><td width="50%"><img src="docs/pictures/calendar.webp" alt="Calendar"><br><sub>Calendar</sub></td><td width="50%"><img src="docs/pictures/deals.webp" alt="Deals"><br><sub>Deals</sub></td></tr>
<tr><td width="50%"><img src="docs/pictures/invoice.webp" alt="Invoices from tracked hours"><br><sub>Invoices from tracked hours</sub></td><td width="50%"><img src="docs/pictures/graph.webp" alt="How everything connects"><br><sub>How everything connects</sub></td></tr>
</table>

[All pictures](docs/GALLERY.md), with onboarding, the client portal, planner, bank, reports and phone.

## The website

[![The website: an arch built of the parts of a business, with the product behind its door](docs/pictures/website.webp)](docs/WEBSITE.md)

Every installation has a public website at `/welcome` that explains the whole thing in motion. [How to change it](docs/WEBSITE.md).

## What's in it

| | |
|---|---|
| **Work** | Boards with typed columns, subitems, dependencies, sprints, baselines and forms. Table, kanban, calendar, timeline, Gantt, workload, map and chart views. Voice notes and screen recordings in comments. Docs, goals, My work, Inbox. |
| **Sell** | Companies, contacts, deal pipelines, quotes clients accept from a link, products and rate cards. Scores that say which deal to follow up first, email series that stop when somebody answers, mail from your own Gmail or Outlook, sales commission. |
| **Deliver** | Projects with budgets, a resource planner, retainers, time off, and cover for holidays: tasks and booked hours go to colleagues and come back. |
| **Bill** | Timesheets that show assigned tasks by themselves, targets, prices per person, role and project, expenses with approval, invoices from tracked work, milestones and capped contracts, recurring invoices, electronic invoices written and read, a code on invoices to scan and pay, bank statements matched to invoices, supplier payments with a second approver, profitability. |
| **Agree** | Agreements, signing, sealed PDFs and evidence. [Which rules apply where](docs/COMPLIANCE.md). |
| **Bring on board** | A plan per role with pages, recordings and quizzes; one page for whoever is new, and figures on where people get stuck. |
| **Share** | Access bundles decide which clients and projects each person sees. Clients get one login that shows only what you share: projects, tasks, documents, agreements and messages. Contractors see their own tasks and nothing else. |
| **Report** | Ready-made reports, a drag-and-drop builder with several figures from linked tables, formula fields, and dashboards with shared filters. Change values right in a report. Save, schedule, email, or take out as PDF, Excel, CSV and pictures. |
| **Protect** | Two-factor sign-in, passkeys, single sign-on, provisioning (SCIM), allowed networks, session rules, notices about new devices, an emergency stop, leavers in one action, locked backups and a tamper-evident security log. |
| **Automate** | Ready-made recipes, and workflows with waits, branches, repeats and approvals. Alerts when a figure crosses a line. Everyone chooses what reaches them and when. Webhooks. |
| **Shape** | Your own columns, colours, statuses, fields, tables and links between them, lookups and formulas, on the screen where you need them. A catalogue of what your data means that people and agents can use, export and import. |
| **Ask** | An assistant on every page that works with your own AI key, or a model on your own server. It answers from your records, shows where each figure comes from, draws dashboards from a sentence and asks before it changes anything. |
| **Connect** | REST API with OpenAPI, a command line, an MCP server for AI agents, and imports from spreadsheets, files and other tools. |

Your own fields and record types appear in the API, the command line, imports and agent tools the moment you add them.

## Run it

**[Step-by-step installation](INSTALL.md)**, with sample data, updates and what to do when something doesn’t work. In short:

You need Docker with Compose.

```bash
git clone https://github.com/laxmanprasadsomaraju/NEWTOOLMON-SCO.git keystead && cd keystead && cp .env.example .env
```

Fill in the empty secrets in `.env` (`openssl rand -hex 32` makes a good one), then:

```bash
docker compose up -d --build
```

Open http://localhost:3000. The first person to register owns the organisation; everyone else is invited. For real use, put an HTTPS proxy in front, set `PUBLIC_URL` to the `https://` address and `TRUSTED_PROXIES=1`.

To look around with realistic data, start with `OPEN_SIGNUP=true` and run this. It prints the sign-ins it made.

```bash
node tools/demo.mjs http://localhost:3000
```

**Back up** with `deploy/backup.sh` and put it back with `deploy/restore.sh`. `BACKUP_KEY` locks backups so that the server itself can't open old ones. **Update** with `deploy/update.sh`, which goes back by itself if the new version doesn't start. [Running it yourself](docs/SELF-HOSTING.md) covers TLS, upgrades, monitoring, several instances, and single sign-on with OpenID Connect, or with SAML and LDAP through an optional sign-in server.

## Bring your data

**Import data** in the app reads CSV, Excel and JSON, or connects to another tool with its access token. You check the mapping, see which rows are new, known or unclear, and can undo an import afterwards. Importing the same data again creates nothing twice, and records that look alike are found every day so you can merge them. `keystead import --help` does the same from a terminal. Large files, up to 5 GB, are loaded in the background at thousands of rows a second: `keystead import hours.csv --into time_entries`. Whole lists and boards come out again as CSV, Excel, JSON, NDJSON or XML.

## Command line and agents

Create a token under Settings → API, then:

```bash
keystead login
```

```bash
keystead report profitability --from 2026-01-01 --group-by project
```

Agents connect to `<your address>/api/v1/mcp` with the same token, or run `keystead mcp` locally. A token can never do more than the person who made it, and can be read-only.

Every page has its own guide behind the question mark, and [61 use cases with pictures](docs/use-cases/README.md) show whole jobs from start to finish.

Agents that work in a browser can rely on the page itself: every button, field and option carries a permanent `data-action` id. `GET /ui-map?q=save report` finds the right one ([how it works](docs/FRONTEND.md#identifiers)).

## Develop

Rust, Node 22 and PostgreSQL 16, plus `poppler-utils` and `openssl` for the PDF tests.

```bash
tools/dev.sh
```

```bash
tools/test.sh
```

[Where it stands](docs/STATUS.md) · [Security checks](docs/SECURITY-CHECKS.md) · [Threat model](docs/THREAT-MODEL.md) · [OWASP list](docs/ASVS.md) · [Use cases with pictures](docs/use-cases/README.md) · [Architecture](docs/ARCHITECTURE.md) · [API](docs/API.md) · [Frontend](docs/FRONTEND.md) · [Agreements](docs/AGREEMENTS.md) · [Feature graph](knowledge/graph.md) · [Reporting a vulnerability](SECURITY.md)

`crates/server` (Rust, axum) owns the operational data. `apps/web` (Next.js) is the interface, with [Payload](https://payloadcms.com) for media, help, templates and branding.

## Good to know

- Some connections have only been tried against stand-ins so far, such as a real bank, mail server or signing provider. [The list](docs/STATUS.md#never-tried-for-real) says which; try them before relying on them.
- No outside specialist has tested the security yet. Have that done before real client data goes in.
- The signing rules in the product are a guide, not legal advice. Ask a lawyer before relying on a signature for something important.
- Keystead seals documents itself. Advanced and qualified signatures come from a certified provider that you connect.

## Licence

[Apache-2.0](LICENSE). Bundled fonts are under the SIL Open Font License.
