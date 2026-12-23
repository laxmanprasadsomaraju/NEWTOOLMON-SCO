# Log

## [2026-12-23] filters | Typos must not match everything
An untagged serde enum with an empty `All {}` variant accepted any object, so a misspelt nested filter matched every row. `Empty` now denies unknown fields.

## [2026-12-23] documents | One path for every state change
Status rules live in the CRUD hooks and the action endpoints are ordinary updates, so `PATCH status` can't get round them. The number is drawn last and in the same transaction: a refused or rolled-back send never leaves a gap.

## [2026-12-23] conversions | What is left to bill is derived, never stored
Each line points at the line it came from. Conversions of one family take an advisory lock and add up live descendants, so voiding or deleting a document frees its share without bookkeeping.

## [2026-12-23] permissions | Hidden means absent
Commercial fields are removed from rows, labels, schema, filters, sorting, queries and event data. Refusing to sort or filter matters as much as not showing: otherwise the value can be found by halving.

## [2026-12-23] reports | One definition of project money
`project_financials` in 0003 is the only place that defines revenue, cost and margin; the project page and every report read it. Change it there or the numbers stop agreeing.
