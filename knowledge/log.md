# Log

## [2026-12-23] filters | Typos must not match everything
An untagged serde enum with an empty `All {}` variant accepted any object, so a misspelt nested filter matched every row. `Empty` now denies unknown fields.

## [2026-12-23] automations | The actor is the system, the authority is the author
Automations run as the organisation's system identity, so rights are checked when they are saved. Records and docs are additionally written with the rights the author has at that moment (`run_as`): people change role or leave, and finance data must not stay reachable through an old automation.

## [2026-12-23] automations | One transaction per event
An event is claimed, matched and marked processed in the transaction that holds its effects, so a crash repeats all of it or none. `dedupe_key` covers dates and schedules, which have no event. Each action has a savepoint; the first failure ends the chain and keeps what was done.

## [2026-12-23] automations | Dry runs are real runs, rolled back
A separate preview path would drift from what the actions really do.

## [2026-12-23] sharing | Public payloads are built field by field
Never `to_jsonb(row)` minus some keys: a column added later would leak. Same reason webhooks are redacted with their creator's rights.

## [2026-12-23] egress | User-supplied addresses go through crate::egress only
It resolves once, checks every address and pins the connection. A plain `reqwest` call would be open to DNS rebinding and redirects into the private network.

## [2026-12-23] docs | Conflicts are detected with If-Match
Autosave from two tabs otherwise overwrites silently. Without the header there is no check, so simple API clients keep working.
