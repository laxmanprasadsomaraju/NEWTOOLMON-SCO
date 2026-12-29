//! Documents on paper: turns agreements into PDFs, puts values and signatures on them, seals them and checks them.
//! No database, no file access and no network of its own: requests go through [`Http`], which the caller implements.
mod certs;
mod code;
mod csc;
mod der;
mod fonts;
mod identity;
mod image;
mod labels;
mod office;
mod pdf;
mod picture;
mod render;
mod report;
mod seal;
mod stamp;
mod tsa;
mod types;
mod verify;

pub use certs::{Level, describe};
pub use code::code_png;
pub use csc::{Authorization, AuthorizeRequest, Credential, Csc, CscSigner, Service, Token, pkce};
pub use fonts::{add_fonts, missing_glyphs};
pub use identity::{Identity, from_pkcs12, self_made};
pub use image::image_info;
pub use labels::label;
pub use office::{bill_html, bill_word};
pub use pdf::{inspect, merge};
pub use picture::to_png;
pub use report::{Block, Card, Grid, Report, report};
pub use render::{bill, certificate, render};
pub use seal::{Prepared, finish, prepare, seal};
pub use stamp::overlay;
pub use tsa::Tsa;
pub use types::*;
pub use verify::{intact, verify};
