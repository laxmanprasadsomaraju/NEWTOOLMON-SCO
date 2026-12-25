# Moving your data in

Three ways, easiest first:

1. **A file.** CSV, Excel or JSON, including the exports other tools produce. In the app: *Import*. In a terminal: `keystead import file tasks.csv --preview`, then without `--preview`.
2. **A live connection** to another tool. `keystead import sources` lists them; `keystead import service <name>` asks for an API key, pulls everything and forgets the key. Keys are never stored or logged.
3. **A bundle**: JSON you generate from any system. Use it to write your own importer.

All three are safe to repeat. Every imported record remembers its id in the old system, so running an import again updates what changed and leaves the rest alone. That lets you import early, keep working in the old tool, and import again on the day you switch.

## Before you start

**Hundreds of thousands of rows, or years of history?** *Import → Load a large file*, `keystead import hours.csv --into time_entries`, or `POST /bulk/jobs` take files up to 5 GB, thousands of rows a second, in the background:
- The first line names the fields, by the names you see in the app or by `--map "Client=company_id"`. People can be given by email, links by name or number. `created_at` and `created_by` are kept, so history keeps its dates and authors.
- Rows that don't fit come back as a file with the reason beside each: `--rejected fix.csv`. Correct it and load it the same way.
- `--source oldtool --upsert` with a column `external_id` makes a second load change what is there instead of adding it again.
- A zip with one file per list (`companies.csv`, `projects.csv`, `time_entries.csv`) goes in with `--into all`, in the order the lists need each other.
- After a broken connection or a restart it goes on where it stopped, and `keystead import job <id> --undo` takes it back.
Automations, webhooks and duplicate warnings don't run row by row; duplicates are found afterwards.

- **Invite people first.** Assignees and time entries are matched by email, then by unique name. Anyone not found is left off tasks, with a warning. Their time entries and expenses fail rather than being credited to you; pick a person for them in the People step.
- **Try a small export**, look at the result, and roll it back: *Undo* in the app or `keystead import rollback <id>`.

Rollback removes what that import created and keeps anything others have since built on. It does not revert changes made to records that already existed.

## How columns are understood

Types come from the values, not just the header. You can change every choice before importing.

| In the file | Becomes |
|---|---|
| `2026-01-31`, `31/01/2026`, `1/31/2026`, `Jan 31, 2026`, `12/Feb/26 10:30 AM` | date. Day/month order is worked out from the whole column; set `month_first` if it can't be |
| `1,234.50`, `1.234,50 €`, `$99`, `45%` | number, with its unit |
| `yes/no`, `true/false`, `x` | checkbox |
| Few different values, repeated | status, with an option per value |
| `a, b, c` drawn from few values | tags or multi-choice |
| Emails or names of members | people |
| Email addresses, links, phone numbers | email, link, phone |
| Everything else | text |

A board needs a name column. These headers are recognised: name/title/task/summary → item name; group/section/list → group; id/key → the outside id; parent → the parent item, by id or name; description/notes; comments.

A table that looks like companies, contacts, deals, products, documents or time entries is suggested as that record type. For these:

- **Linked records** are matched by outside id, then by name. Missing companies, contacts, projects, work types, job roles and teams are created.
- **Unknown columns** become custom fields. Only admins can add those; for others they are skipped.
- **Invoices and quotes**: repeat the document number on every line, or leave it empty below the first. Map the item columns to `line:name`, `line:quantity`, `line:unit_price`, `line:tax_rate`.
- **Existing records** are found; see below.

A value that doesn't fit is left out with a warning. A row fails only if it can't exist without the value. Empty cells never erase what is already there.

## Files

A live import from a service that hands over its files also copies them. The source list marks those with `files`. This covers files in file columns, on items and subitems, and those attached to updates. Rows come first, then files, up to 100 MB each. A file that can't be copied is a warning, and running the import again fetches only what is missing. Links to files elsewhere, such as Google Drive, go into a text column named after the file column.

The access key is never stored. It stays in memory until the files are copied, for two hours at most. If you confirm the import later than that, or the server restarts in between, the rows still arrive; connect again to get the files. Leave files out with the checkbox, `--no-files` or `"include_files": false`.

## Records that are already here

Companies, contacts, products, deals and projects are compared with what you have, by the rules under *Duplicates*. This happens in the preview, before anything is written.

1. The id from the old system, if you imported it before.
2. The `match_by` field, if you chose one.
3. The rules: same email, tax number, website, code or phone, then similar names.

| The preview says | It means |
|---|---|
| New | Nothing like it here |
| Already here | A strong key matches exactly one record and nothing speaks against it |
| Unsure | The name is close, a strong key matches but the name is different, or several records match. You decide per row; undecided rows are added as new, with a warning |
| Twice in the file | The same as an earlier row. The first row wins and later ones fill its gaps |

*When a record already exists* (`existing`, `--existing`) decides what happens to those already here: `update` them (the default), `skip` the row, `create` another without looking, or `ask`, which leaves out every match until you decide. Decisions per row go into `decisions`: `{"12": "create", "14": "skip", "20": "<record id>", "21": "row:3"}`. Row 1 is the first below the header.

The choice is remembered: each row keeps its outside id, so importing the same file again adds nothing. That holds for rows you matched by hand, for twins within the file, and for records merged since.

In a bundle, `existing` works the same way. Unsure records are listed in `unsure` with their candidates; put `"match": "create"`, `"skip"` or a record id on a record to settle it.

Limits: 50 MB per file, 200,000 rows, 500 columns. Uploaded rows are kept for up to 7 days so you can adjust and rerun.

## Bundles

`POST /api/v1/import/bundle` with a write token, or `keystead import bundle data.json`. Add `"dry_run": true` (`--dry-run`) to check everything and keep nothing.

```json
{
  "source": "old-crm",
  "records": [
    {"type": "company", "external_id": "c-1", "data": {"name": "Globex", "kind": "client", "custom": {"tier": "gold"}}},
    {"type": "contact", "external_id": "p-9", "data": {"first_name": "Ada", "email": "ada@globex.example"},
     "refs": {"company_id": {"type": "company", "external_id": "c-1"}}},

    {"type": "workspace", "external_id": "w", "data": {"name": "Delivery"}},
    {"type": "board", "external_id": "b", "data": {"name": "Website"}, "refs": {"workspace_id": {"type": "workspace", "external_id": "w"}}},
    {"type": "group", "external_id": "b/doing", "data": {"name": "Doing"}, "refs": {"board_id": {"type": "board", "external_id": "b"}}},
    {"type": "column", "external_id": "b/status", "data": {"name": "Status", "type": "status", "settings": {"options": ["To do", {"label": "Done", "color": "#30a46c", "done": true}]}},
     "refs": {"board_id": {"type": "board", "external_id": "b"}}},
    {"type": "column", "external_id": "b/client", "data": {"name": "Client", "type": "record", "settings": {"resource": "companies"}},
     "refs": {"board_id": {"type": "board", "external_id": "b"}}},

    {"type": "item", "external_id": "t-1", "data": {"name": "Home page", "description": "First draft\nthen review", "cells": {"Status": "To do"}},
     "refs": {"board_id": {"type": "board", "external_id": "b"}, "group_id": {"type": "group", "external_id": "b/doing"}, "cells.Client": {"type": "company", "external_id": "c-1"}}},
    {"type": "item", "external_id": "t-2", "data": {"name": "Hero image"},
     "refs": {"board_id": {"type": "board", "external_id": "b"}, "parent_id": {"type": "item", "external_id": "t-1"}}},
    {"type": "comment", "external_id": "m-1", "data": {"text": "Looks good", "author": "ada@globex.example", "created_at": "2026-01-02T09:00:00Z"},
     "refs": {"on": {"type": "item", "external_id": "t-1"}}}
  ]
}
```

- `source` names the old system. Keep it the same between runs: identity is `source` + `type` + `external_id`.
- `type` is any record type from `keystead schema` in the singular, or `board`, `group`, `column`, `item`, `comment`.
- `data` holds the fields listed by `keystead schema <type>`. People are emails. Item `cells` are keyed by column name or key and take option labels.
- `refs` links to other records by *their* outside id, in this bundle or an earlier one. Links on a board cell are `cells.<column>`, one or a list.
- Order doesn't matter, and records may refer to each other in circles.
- A record that fails is reported in `errors` with its index and field; the others are saved. A missing optional link is a warning.
- 5,000 records per request. For more, send several; later ones can refer to earlier ones.
- `existing` says what to do with records that are already here under another id: `update` (default), `skip`, `create` or `ask`.
- Existing boards, groups, columns and comments are left as they are. Items and records are updated.

## Writing your own importer

1. Read `GET /api/v1/schema` for the record types and fields.
2. Map each of your objects to a `type`, and use its real id as `external_id`.
3. Send people, companies and projects first if you split into several bundles, then boards, then items, time and documents.
4. Run with `dry_run` until `errors` is empty, then for real. Schedule the same script to stay in sync until you switch over.
