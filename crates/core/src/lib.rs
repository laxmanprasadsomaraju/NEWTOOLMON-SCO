//! Pure domain logic. No IO: everything here is a function of its inputs and unit-testable.
pub mod caps;
pub mod columns;
pub mod dedupe;
pub mod filter;
pub mod filter_eval;
pub mod formula;
pub mod ical;
pub mod infer;
pub mod matching;
pub mod money;
pub mod recur;
pub mod registry;
pub mod schedule;
pub mod slots;
pub mod timesheet;
pub mod tools;
pub mod value;
