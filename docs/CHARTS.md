# How charts are drawn

A chart is drawn twice: by the web app on the page (`apps/web/src/lib/look.ts`, `lib/widgets.ts`, `components/charts*.tsx`) and by the engine in files (`crates/charts`: PDF, pictures, spreadsheets, mail). Both follow this page. The rules with one right answer are cases in `crates/charts/tests/rules.json`; `apps/web/src/lib/rules.test.ts` and `crates/charts/tests/rules.rs` answer them all. Change a rule in both places, then write the answers anew with `RULES=write npx vitest run src/lib/rules.test.ts`, read the difference, and run the Rust test.

## Who does what
The engine filters, sorts, keeps the largest groups and puts the rest under Other, renames and orders columns, and says which place each value has (`slots`). The drawing side only chooses colours, writes figures and sets marks. So a chart, its table and its file never show different figures.

## Colours
1. A colour set for the value itself wins: the chart's `values` or `series`, then the dashboard's `values`.
2. Then the first rule that fits the figure, except on a whole series.
3. Then the colour of the status, where the chart has room for one per bar.
4. Then the palette, by the value's place in `slots`, so a client keeps its colour when a filter hides another.
Other is always grey. A colour that can't be seen on the page (contrast under 3 to 1 with the background) is moved towards black or white until it can. Letters on a colour are black or white, whichever reads better. Figures without a group take one colour.

A palette can be of the organisation (`brand:<key>`); it is looked up when the chart is drawn, so a changed palette changes every chart. Colours somebody picked are held to the same 3 to 1. What fills up a short palette never repeats a colour that is in it.

## Figures
Written as `written` does: money with its symbol, at most two digits, short from 10,000 on an axis or label (`€12K`), in full in a table. Minutes are hours (`7:30`, on an axis `8 h`). A period is `Mar 26`, `Q2 26`, `6 Apr`. What has no figure stays empty; a period without anything between two others is zero, unless `gaps` says otherwise.

## Several figures
One question can ask for several figures (`measures`). Figures with the same unit and similar size share one picture: a colour each in the order they were chosen, bars side by side, lines on one axis. Figures of different units, or so different in size that one would lie flat on the axis, are drawn one under the other with the same groups, each with its own axis. A pie, gauge, single number or heatmap takes one figure only and says so instead of being offered. In a table every figure is a column, and subtotals come from the engine: an average or a distinct count of a group is worked out from its records, never from the rows above it.

The kind of chart follows from the fields until somebody picks one (`best` in `apps/web/src/lib/ask.ts`): no figure, plain rows; a date first, a line; two groups, stacked bars; else bars. What was picked stays as long as it can show the question.

## Axes
Steps are 1, 2, 2.5, 5 or 10 times a power of ten, whole numbers for what can only be counted and whole hours for time. Bars, stacks and areas start at zero; lines and dots may start elsewhere when `value_axis.min` says so. A stack puts what is below zero under the line. Lines to compare with (`lines`, `target`) are always within reach.

## Too much for the room
Names are shortened, then slanted, then only some are shown, never on top of each other. A label that has no room is left out. A chart in a file draws the first 60 groups at most and says that the table has them all.

A line of more than 400 points is thinned (`thin`): the line is cut in equal parts and each keeps its lowest and highest point, the first and the last. So no peak goes missing, and the file or page says how many points there are. In the app a time line of 40 points or more has a strip underneath: drag its ends or use the arrow keys to see a part.
A radar needs three groups and shows at most 16. With fewer it is drawn as bars, and says so.

## Tables
`apps/web/src/lib/arrange.ts` and `crates/charts/src/arrange.rs` do the same: search in every shown column, then the filters of columns, then sort (several keys, empty last), then groups with subtotals. Averages and shares are left out of subtotals, because they can't be added.

## On a dashboard
A saved report added to a dashboard stays linked unless "Keep it linked" is off: the widget keeps only the report's id, and the report is read with the rights of whoever looks. If it was deleted or isn't open to them, the widget says so without its name, and doesn't say which of the two it is. "Turn into a copy" ends the link.
A locked filter keeps the value stored with the dashboard for everybody, editors included. The server puts it back over whatever a page, address, link, email, file, drill or API call sends. It is a setting and not a right: who may open a record is decided by the record.
"See it as a reader does" hides the means to build. The figures stay those of the person looking.

## In a file
Every kind is drawn except tables, lists, calendars and goals, which are tables, and timelines, workload, activity and other web pages, which are named with where to see them. A kind that has no drawing yet falls back to its table and says "Shown as a table". Files use light colours unless dark is asked for, and nothing in them loads or runs anything.

## Formulas
A formula is a field somebody writes: `(SUM({value}) - SUM({cost})) / SUM({value})`. One language serves board columns and reports (`crates/core/src/formula.rs`, the functions in `functions.rs`). A report translates the parsed tree to SQL (`crates/server/src/insight/formulas/sql.rs`); nothing typed ever becomes SQL, and every value is bound.

- **Two levels, found by themselves.** Without a total it is worked out for each record and can be shown, grouped, filtered, sorted and added up. With one (`SUM`, `AVG`, `COUNT`, `COUNT_DISTINCT`, `COUNT_RECORDS`, `MIN`, `MAX`, `MEDIAN`, `SUMIF`, `COUNTIF`, `AVGIF`) it is worked out on totals, once for each group and again for each subtotal, so a share stays right. With several values the same names work on one record: `MAX({a}, {b})`. Mixing both levels, and adding up percentages, is refused with the way to write it.
- **Empty.** Dividing by zero, a date that isn't there and what can't be worked out leave an empty answer in a report. So does a product or quotient that grows past what a board can hold (28 digits before the point), so one odd record never fails a report. A board keeps its message for such a cell, and counts from a missing date as from zero.
- **Where it lives.** In the question itself (`formulas`), so in the report or widget; or kept for a table for every report on it, also through links as `project_id.formula.days_late`. A report's own formula wins over a kept one with the same key.
- **Who sees it.** Someone without the right to one of its fields is told what they would be told about a formula that doesn't exist: in values, totals, filters, order, lists and mistakes. A kept formula in use is changed or deleted only after its uses were shown; uses out of sight are counted, not named. A circle names only the formulas the reader may open.
- **Versions.** Every change to the formula, its name or kind, and its deletion, gets the next number and its author (`formula_authors`). `formulas/kept.rs` `behind` names every kept formula a page stands on, through other formulas and links too.
- **Limits.** 4,000 characters, 40 fields, 20 formulas in a report, 200 for a table, twelve formulas deep, 60,000 characters of SQL, 30 seconds (8 while it is written). All SQL of one question together: 500,000 characters, so many long formulas in one report are refused.

| Option | Screen | API | MCP | CLI |
|---|---|---|---|---|
| Functions and examples | `reports.formula.option` | `GET /formulas/functions` | `list_formula_functions` | `formula functions` |
| Check one, with examples: `source` `formula` `name` `kind` `key` `formulas` `filter` `examples` | `reports.formula.text` | `POST /formulas/check` | `check_formula` | `formula check` |
| Ideas for a table | `reports.formula.suggestion` | `GET /formulas/suggestions` | `suggest_formulas` | `formula suggest` |
| From a sentence | `reports.formula.describe` | `POST /formulas/describe` | an agent writes it itself | `formula describe` |
| In one report: `key` `name` `formula` `kind` | `reports.formula.save` | `POST /query` | `query_data` | `query --formula` |
| Kept ones | `reports.formula.edit` | `GET /formulas` | `list_formulas` | `formula list` |
| One of them | `reports.formula.edit` | `GET /formulas/{id}` | `get_formula` | `formula show` |
| Where it is used | `reports.formula.use` | `GET /formulas/{id}/uses` | `list_formula_uses` | `formula show` |
| Keep for a table: `source` `name` `formula` `kind` `key` `description` `editors` | `reports.formula.keep` | `POST /formulas` | `keep_formula` | `formula keep` |
| Change: `name` `formula` `kind` `description` `editors` `anyway` | `reports.formula.save` | `PATCH /formulas/{id}` | `change_formula` | `formula change` |
| Delete: `anyway` | `reports.formula.remove` | `DELETE /formulas/{id}` | `delete_formula` | `formula delete` |

`every_option_of_a_formula_has_its_way` in `crates/server/tests/formulas.rs` reads this table and compares it with the engine, so an option without an agent tool fails.
