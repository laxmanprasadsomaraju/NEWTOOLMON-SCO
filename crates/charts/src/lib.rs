//! Charts and tables from an engine answer plus a look, without a browser: for PDF, pictures, spreadsheets and mail.
//! The web app draws the same description itself. What both must agree on is written in `docs/CHARTS.md` and held by `tests/rules.json`.
pub mod draw;
pub mod figures;
pub mod look;
pub mod arrange;
pub mod page;
pub mod plot;
pub mod svg;
pub use draw::{Drawn, draw};
pub use figures::{Table, Widget, table};
