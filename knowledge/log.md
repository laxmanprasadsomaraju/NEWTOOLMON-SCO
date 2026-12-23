# Log

## [2026-12-23] filters | Typos must not match everything
An untagged serde enum with an empty `All {}` variant accepted any object, so a misspelt nested filter matched every row. `Empty` now denies unknown fields.

## [2026-12-23] boards | Restricted columns are enforced where cells leave the server
Values pass through `Column.visible` (this caller) or `is_restricted` (event log, forms, saved templates). A formula reading a hidden column returns an error, not a number. Any new output of cells must use one of the two.

## [2026-12-23] boards | Finished sprints keep their items
Completing a sprint copies open items onward but leaves its own rows, because reports are rebuilt from them and the event log.
