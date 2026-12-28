# Plan: report builder, formula fields, dashboard builder

Last updated: 27 December 2026. Three pieces of work that run side by side: what gets built, how, and when it counts as done. The plan can change while building; this page is then changed with it. The state of everything else is in [STATUS.md](STATUS.md).

| Piece | Branch | Database change | State |
|---|---|---|---|
| 1. Report builder | `main` | 0035 | Done |
| 2. Formula fields | `wip/formulas` | 0036 | Being tested |
| 3. Dashboard builder | `wip/dashboards` | 0037 | Being tested |

## The way we do it

- **Easy first.** A useful report from two clicks. Everything finer is there, but one step further in.
- **Three ways to do everything.** Drag, click or keyboard on the screen; and the same through the API, an AI agent (MCP), the command line, or a sentence to the assistant.
- **One question, one engine.** A report, a widget, an export and an agent all send the same question to the same part of the engine, so they show the same figure.
- **The reader's rights decide.** Every linked table, formula and folder is read with the rights of the person looking. What they may not see is not shown, counted, sorted by or named in an error.
- **Figures open to their records.** Whatever is shown as a total can be opened, and the records add up to it.
- **Nothing old breaks.** Reports and dashboards saved before keep their figures.

## 1. Report builder

**Built**
- Drag, click or type fields into figures, groups, filters and sorting
- Several figures in one report, each with its own name, format and way of adding up
- Fields of linked tables, up to three links away, for example the owner of the client of a project
- Filters on records and on totals, with and, or and brackets
- Grouping of rows with subtotals worked out from the records, not from the rows above
- Own names for columns and values, in that report only
- The chart follows from the fields until somebody picks one
- Duplicate; the layout of the records behind a figure is kept, and a new report starts with the last one
- Dashboard filters that reach through links, only when switched on

**How**
- A linked field is joined through the same row rules as if its table were asked by itself. A row is never counted twice.
- Figures of different units get their own axis, one below the other, so none lies flat.
- Database change 0035 also narrows who sees approval rules, and keeps the checks themselves complete.

Done, reviewed for security and on `main`.

## 2. Formula fields

**What**
- "Add a formula" beside the fields, written in three ways: pick from a list, type with completion, or describe it in words
- A list of functions and fields that puts first what fits the place, with a short explanation and example
- A live check: a plain message at the right spot, and the answer for a few real records before saving
- Per record ("days between two dates") or on totals ("sum of cost divided by sum of value"), chosen by itself and said in words
- More functions: add and take off days to years, first and last day of a period, differences in a chosen unit, names and numbers of weeks, months and years, count distinct, median, parts of text, sums and counts with a condition
- A formula works like any field: show, group, filter, sort, chart, open, export
- "Keep for this table" to use it in every report, with who may change it and where it is used
- Suggestions from the fields of a table, such as margin, days overdue, billable share, age; by rules, without AI

**How**
- Boards already have formulas. Reports use the same language, so there is one to learn.
- A formula is read into a tree first, and only that tree becomes a database question. Text somebody typed never does; values are always passed separately.
- The same formulas are tried on boards and in reports, and the answers have to match.
- A share is divided after adding up, never averaged from percentages. Dividing by zero gives an empty value in a report.
- Limits on length, depth, links and running time.
- Kept formulas know which others they use, so circles are refused and a change shows what it touches.

**Steps**
1. Engine: new functions, both levels, live check; formula box with list and completion
2. Keep for a table, suggestions, describe in words
3. Table of options for agents, and its test

**Security tests**: typed-in database code, very deep nesting, circles, fields the reader may not see, another company, a member limited to one client, an agent with fewer rights.

## 3. Dashboard builder

**What**
- One "Add" panel: saved reports by folder, ready-made widgets, text, picture, web page; drag it in, or press Enter to put it in the next free place
- A saved report stays linked, so its changes follow, or becomes a copy
- Filters set up in one view: name, help text, which widgets follow and by which field, why one can't, order
- A locked filter: readers see it and can't change it
- Preview as a reader, and "See as…" a named person
- Lists of dashboards and reports with folders, search, sorting, own columns, trash, and several at once
- Access for reports as for dashboards: private, everyone may look, change or share, or named people and teams
- A switch for live figures, to arrange a heavy dashboard without waiting
- Changing values in the table behind a figure, one or several at once, with undo
  - In every table that shows records: the builder's preview, saved reports, dashboards and the table behind a figure
  - Whoever makes the report chooses which fields can be changed. Fields that can't be changed are listed with the reason
  - The change is saved in the record itself, with the rights and rules of the person making it, never those of the report's maker
  - Typing, pasting from a spreadsheet, filling down and changing many lines at once
  - If two people change the same value, the second sees both and chooses
  - Never through public links, emails to people outside, or files

**How**
- A lock is kept by the server, for links, emails, exports, opened figures and the API too, not only by the screen.
- A folder can pass access on, but never opens more than the item itself allows.
- A linked report a reader may not see says so in its place, without its name or figures.
- "See as…" only for people who may share the dashboard and manage members; it only reads, is written to the log, and never shows more than the viewer may see. If that can't be guaranteed, it is left out. It is left out: what two people may both see depends on reach, hidden fields, private pages and each board together, and there is no simple rule that is certain to give exactly the overlap. "See it as a reader does" shows the page without the means to build, with one's own figures.
- Web pages open in a closed frame and only over https.

**Steps**
1. Add panel, filter set-up with locks, live figures switch
2. Folders, lists, trash, access for reports
3. Preview, "See as…", changing values behind a figure
4. Table of options for agents, and its test

**Security tests**: getting round a lock through a link, export or the API; folders that open too much; linked reports out of sight; guest, limited member, another company, agent with fewer rights.

## When a piece is done

1. Engine tests, web tests, types and code style pass
2. A browser walk of its own does the job from start to finish
3. Every option can be done by an agent, and a test fails when one is forgotten
4. A security review of the changes, with what was found fixed
5. Help, use cases and pictures are updated
6. Everything passes together with `main`, then it is merged and this page and [STATUS.md](STATUS.md) are changed

**Order of merging**: report builder first, because the other two build on it. Then whichever of the others is ready.

## Risks

| Risk | What we do |
|---|---|
| Three builders change the same files | Own branches, own database change each, new things in new files, merge the report builder in often |
| Heavy tests on one machine | One at a time; the report builder goes first |
| Work stops at a usage limit | Saved to GitHub after every finished piece, picked up again by an hourly check |
| Slow reports with many links or formulas | Limits, a time limit per question, and a test with many records before the merge |

## After these three

Finish the [security pass](SECURITY-CHECKS.md), then the open items in [STATUS.md](STATUS.md).
