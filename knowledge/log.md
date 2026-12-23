# Log

## [2026-12-23] filters | Typos must not match everything
An untagged serde enum with an empty `All {}` variant accepted any object, so a misspelt nested filter matched every row. `Empty` now denies unknown fields.

## [2026-12-23] import | Imports never credit work to the wrong person
A time entry or expense whose person isn't a member fails instead of being saved: the column's default is the current user, so leaving it empty would credit the importer. The People step of the mapping resolves it.

## [2026-12-23] import | The source name is part of a record's identity
`external_ids` are keyed by source, so a file must get the same source whether it was picked by hand or detected, and a tool's file export and live import share one. Otherwise importing twice duplicates everything.

## [2026-12-23] import | Imported comments skip the event spine
They are written with their original author and time. Emitting events would notify people about years of old discussion.

## [2026-12-23] mcp | Tools re-enter the router
A tool call is an ordinary request with the caller's own credentials, made in-process. Permissions can't drift from REST, and a read-only token stays read-only.
## [2026-12-23] documents | One path for every state change
Status rules live in the CRUD hooks and the action endpoints are ordinary updates, so `PATCH status` can't get round them. The number is drawn last and in the same transaction: a refused or rolled-back send never leaves a gap.

## [2026-12-23] conversions | What is left to bill is derived, never stored
Each line points at the line it came from. Conversions of one family take an advisory lock and add up live descendants, so voiding or deleting a document frees its share without bookkeeping.

## [2026-12-23] permissions | Hidden means absent
Commercial fields are removed from rows, labels, schema, filters, sorting, queries and event data. Refusing to sort or filter matters as much as not showing: otherwise the value can be found by halving.

## [2026-12-23] reports | One definition of project money
`project_financials` in 0003 is the only place that defines revenue, cost and margin; the project page and every report read it. Change it there or the numbers stop agreeing.

## [2026-12-23] boards | Restricted columns are enforced where cells leave the server
Values pass through `Column.visible` (this caller) or `is_restricted` (event log, forms, saved templates). A formula reading a hidden column returns an error, not a number. Any new output of cells must use one of the two.

## [2026-12-23] boards | Finished sprints keep their items
Completing a sprint copies open items onward but leaves its own rows, because reports are rebuilt from them and the event log.
