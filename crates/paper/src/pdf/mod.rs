//! Reading and extending PDF files. Written here because the job is small and the input is hostile: every read is bounded
//! by depth, count, size and time, and existing bytes are never rewritten, only added to.
mod inspect;
mod merge;
mod object;
mod read;
mod write;

pub use inspect::inspect;
pub use merge::merge;
pub(crate) use inspect::{PageBox, page_boxes, signature_fields};
pub(crate) use object::{Dict, Lexer, Obj, dict, name, text as pdf_string};
pub(crate) use read::{Pdf, find};
pub(crate) use write::{Update, text as pdf_text};
pub(crate) use merge::Copier;
