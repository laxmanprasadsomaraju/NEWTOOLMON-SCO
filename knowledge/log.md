# Log

## [2026-12-23] filters | Typos must not match everything
An untagged serde enum with an empty `All {}` variant accepted any object, so a misspelt nested filter matched every row. `Empty` now denies unknown fields.
