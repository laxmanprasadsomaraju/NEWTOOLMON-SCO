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

## Figures
Written as `written` does: money with its symbol, at most two digits, short from 10,000 on an axis or label (`€12K`), in full in a table. Minutes are hours (`7:30`, on an axis `8 h`). A period is `Mar 26`, `Q2 26`, `6 Apr`. What has no figure stays empty; a period without anything between two others is zero, unless `gaps` says otherwise.

## Axes
Steps are 1, 2, 2.5, 5 or 10 times a power of ten, whole numbers for what can only be counted and whole hours for time. Bars, stacks and areas start at zero; lines and dots may start elsewhere when `value_axis.min` says so. A stack puts what is below zero under the line. Lines to compare with (`lines`, `target`) are always within reach.

## Too much for the room
Names are shortened, then slanted, then only some are shown, never on top of each other. A label that has no room is left out. A chart in a file draws the first 60 groups at most and says that the table has them all.

## In a file
Every kind is drawn except tables, lists, calendars and goals, which are tables, and timelines, workload, activity and other web pages, which are named with where to see them. A kind that has no drawing yet falls back to its table and says "Shown as a table". Files use light colours unless dark is asked for, and nothing in them loads or runs anything.
