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
