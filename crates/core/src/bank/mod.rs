//! What a bank and a consulting firm have to say to each other: reading statements, telling what a line pays for, and writing
//! the file a bank takes payments from. Nothing here talks to a bank.
pub mod iban;
pub mod scan;
pub mod read;
pub mod sepa;
pub mod suggest;

/// Upper-case letters and digits only, so "INV-2026/0007" and "inv 2026 0007" are the same.
pub fn squash(s: &str) -> String { crate::dedupe::fold(s).chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect() }
