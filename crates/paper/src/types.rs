use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Result<T> = std::result::Result<T, Error>;

/// Messages are written for the person who uploaded or asked; they never quote file content.
#[derive(Debug, Clone, thiserror::Error, PartialEq)]
pub enum Error {
    #[error("This isn't a PDF we can read: {0}")]
    Malformed(&'static str),
    #[error("This PDF is protected with a password or permissions. Save an unprotected copy and try again.")]
    Encrypted,
    #[error("This PDF is already signed. Changing it would break that signature.")]
    Signed,
    #[error("Too large: {0}")]
    TooLarge(&'static str),
    #[error("{0}")]
    Input(String),
    #[error("The document couldn't be laid out: {0}")]
    Render(String),
    #[error("{0}")]
    Key(String),
    #[error("The signing provider refused: {message}")]
    Provider { status: u16, code: String, message: String },
    #[error("{0}")]
    Network(String),
}
pub(crate) fn input<T>(m: impl Into<String>) -> Result<T> { Err(Error::Input(m.into())) }

/// The organisation's look. `logo` is PNG or JPEG bytes.
#[derive(Debug, Clone, Default)]
pub struct Brand {
    pub name: String,
    /// `#rrggbb`; anything else falls back to a neutral ink.
    pub color: Option<String>,
    pub logo: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper { #[default] A4, Letter }

/// What goes on the page. `content` is the editor's document (the nodes `richtext.rs` allows) plus three of our own:
/// `{"type":"field","attrs":{"id","kind","label"}}`, inline or as a block, keeps an empty place for a value;
/// `{"type":"quoteTable"}` shows `quote` (a quote without such a node goes at the end); `{"type":"pageBreak"}`.
/// Variables must already be filled in.
#[derive(Debug, Clone, Default)]
pub struct Doc {
    pub title: String,
    /// Small line above the title, e.g. "Proposal · KS-0042".
    pub subtitle: Option<String>,
    /// BCP 47, e.g. `en`, `ar`, `zh-TW`. Decides reading direction and which Chinese/Japanese/Korean shapes are used.
    pub language: String,
    pub paper: Paper,
    pub content: serde_json::Value,
    pub quote: Option<Quote>,
    /// Bytes for the `src` of image nodes. The library never fetches; an image missing here prints its description.
    pub images: BTreeMap<String, Vec<u8>>,
    /// Printed faintly across every page, e.g. "Draft".
    pub watermark: Option<String>,
    /// Left side of the footer; page numbers are on the right.
    pub footer: Option<String>,
}
/// `fields` says where every field landed, so values can be put on exactly these bytes with [`crate::overlay`].
/// The same input always gives the same bytes.
#[derive(Debug, Clone, Default)]
pub struct Rendered { pub pdf: Vec<u8>, pub fields: Vec<Place> }
/// Fractions (0 to 1) of the page from the top left; the first page is 1. An id used twice in the content appears twice.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Place { pub id: String, pub page: u32, pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

/// The linked quote with amounts already formatted: they have one implementation and it isn't here.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Quote {
    pub currency: String,
    pub lines: Vec<QuoteLine>,
    pub subtotal: Option<String>,
    pub discount: Option<String>,
    pub tax: Option<String>,
    pub total: String,
    pub notes: Option<String>,
}
/// A column nobody uses isn't printed. A new `section` starts a heading row.
#[derive(Debug, Clone, Default, Serialize)]
pub struct QuoteLine {
    pub section: Option<String>,
    pub name: String,
    pub description: Option<String>,
    pub quantity: Option<String>,
    pub unit: Option<String>,
    pub unit_price: Option<String>,
    pub discount: Option<String>,
    pub tax: Option<String>,
    pub amount: String,
    pub optional: bool,
    /// Only looked at when `optional`.
    pub selected: bool,
}

/// The evidence as pages. Labels, and what each way of checking a signer does and doesn't prove, are ours in 14 languages;
/// times print in UTC.
#[derive(Debug, Clone, Default)]
pub struct Certificate {
    pub language: String,
    pub paper: Paper,
    /// The agreement's title.
    pub title: String,
    pub number: String,
    pub agreement_id: String,
    pub completed_at: Option<DateTime<Utc>>,
    /// SHA-256 of what was shown to the signers.
    pub content_hash: String,
    /// SHA-256 of the finished file, when it exists already.
    pub file_hash: Option<String>,
    /// Last hash of the evidence chain.
    pub evidence_hash: String,
    /// `simple`, `advanced` or `qualified`; the last two only with `provider`, whose declaration it is.
    pub level: String,
    pub provider: Option<String>,
    pub people: Vec<Person>,
    pub events: Vec<Event>,
    /// Extra remarks, e.g. a fit check that was overridden and why.
    pub notes: Vec<String>,
}
#[derive(Debug, Clone, Default)]
pub struct Person {
    pub name: String,
    pub email: Option<String>,
    /// `signer`, `approver`, `viewer` or `cc`; anything else prints as it is.
    pub role: String,
    /// `signed`, `approved`, `witnessed`, `reviewed`, `acknowledged`; anything else prints as it is.
    pub meaning: Option<String>,
    /// `link`, `access_code`, `email_code`, `sms_code` or `account`.
    pub auth: String,
    pub ip: Option<String>,
    pub agent: Option<String>,
    /// Version and language of the disclosure agreed to.
    pub consent: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    pub viewed_at: Option<DateTime<Utc>>,
    pub signed_at: Option<DateTime<Utc>>,
    pub mark: Option<SignatureMark>,
}
#[derive(Debug, Clone, Default)]
pub struct Event { pub at: DateTime<Utc>, pub text: String, /** Hash of the chain at this event. */ pub hash: String }

/// Something to put on an existing page. Fractions (0 to 1) of the page as a person sees it, from the top left.
#[derive(Debug, Clone, Default)]
pub struct Mark {
    /// The first page is 1.
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub ink: Ink,
    /// Language of the text, when known: picks the right shapes for Chinese, Japanese and Korean and translates `meaning`.
    pub language: Option<String>,
}
#[derive(Debug, Clone, Default)]
pub enum Ink {
    #[default]
    Empty,
    /// Shrinks to fit, then wraps.
    Text(String),
    Check(bool),
    /// PNG or JPEG.
    Image(Vec<u8>),
    Signature(Signature),
}
/// A signature as people see it: the mark plus who, when and in what sense (21 CFR 11.50).
#[derive(Debug, Clone)]
pub struct Signature {
    pub mark: SignatureMark,
    pub name: String,
    /// Already formatted, with its time zone.
    pub at: String,
    /// As [`Person::meaning`].
    pub meaning: String,
}
#[derive(Debug, Clone)]
pub enum SignatureMark {
    Typed(String),
    /// PNG or JPEG of a drawn or uploaded signature.
    Image(Vec<u8>),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PdfInfo {
    /// Empty when the file is encrypted.
    pub pages: Vec<PageInfo>,
    pub encrypted: bool,
    /// Already carries a digital signature.
    pub signed: bool,
    /// Runs scripts or launches things when opened.
    pub active: bool,
    pub fields: Vec<FormField>,
}
/// Size as a person sees it (after rotation and cropping), in points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageInfo { pub w: f64, pub h: f64, pub rotation: u16 }
/// A form field already in the file, placed like a [`Mark`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormField {
    pub name: String,
    /// `text`, `checkbox`, `radio`, `select`, `button` or `signature`.
    pub kind: String,
    pub value: Option<String>,
    pub required: bool,
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Algorithm { RsaSha256, EcdsaP256Sha256 }

/// Holds a private key, here or at a provider.
#[async_trait::async_trait]
pub trait Signer: Send + Sync {
    /// DER certificates, the signer's own first.
    fn chain(&self) -> &[Vec<u8>];
    fn algorithm(&self) -> Algorithm;
    /// Signs `message` with SHA-256. A remote signer hashes it here and sends only the hash.
    async fn sign(&self, message: &[u8]) -> Result<Vec<u8>>;
}

/// Written into the signature so readers show it. The time is this server's claim; only a timestamp proves it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SealInfo {
    pub at: DateTime<Utc>,
    pub name: Option<String>,
    pub reason: Option<String>,
    pub location: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Stop reading after this many bytes.
    pub max_response: usize,
}
#[derive(Debug, Clone)]
pub struct HttpResponse { pub status: u16, pub body: Vec<u8> }
/// The only way out of this library. The server puts its egress guard and timeout behind it; it must not follow redirects.
#[async_trait::async_trait]
pub trait Http: Send + Sync {
    async fn send(&self, request: HttpRequest) -> Result<HttpResponse>;
}

/// One signature in a file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SealReport {
    /// The signed bytes are unchanged and the signature belongs to `certificate`. Says nothing about who may be trusted,
    /// nor about bytes outside the signed part: look at `covers_whole_file` too, or use [`crate::intact`].
    pub ok: bool,
    /// The signed bytes still have the hash that was signed.
    pub digest_ok: bool,
    /// Nothing was added after this signature. An earlier one of several is never the whole file.
    pub covers_whole_file: bool,
    /// Why something above is false, for people.
    pub problems: Vec<String>,
    pub certificate: Option<CertificateInfo>,
    /// The issuers sent along, nearest first.
    pub issuers: Vec<CertificateInfo>,
    /// Each certificate sent along really was signed by the next. There is no trust list behind this.
    pub chain_ok: bool,
    /// Made by its own holder: proves the file is unchanged, not who sealed it.
    pub self_made: bool,
    /// The signer's own claim.
    pub claimed_at: Option<DateTime<Utc>>,
    pub reason: Option<String>,
    pub timestamp: Option<TimestampReport>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimestampReport { pub ok: bool, pub at: Option<DateTime<Utc>>, pub authority: Option<String>, pub problem: Option<String> }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CertificateInfo {
    pub common_name: String,
    pub organization: Option<String>,
    pub subject: String,
    pub issuer: String,
    pub serial: String,
    pub from: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub sha256: String,
    /// What the certificate's QcStatements say. Declared by its issuer, not checked against a trusted list: anyone can write
    /// these words into a certificate of their own.
    pub declares: Option<crate::Level>,
}

/// How an invoice, quote or other business document is laid out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout { #[default] Classic, Modern, Compact, Letter }
#[derive(Debug, Clone, Default, Serialize)]
pub struct Party { pub label: String, pub name: String, pub lines: Vec<String> }
/// `end` columns hold figures and sit on the right; `wide` ones share the space that is left.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Column { pub label: String, pub end: bool, pub wide: bool }
/// A `section` row is a heading: its first cell is the name, its last one the sum.
#[derive(Debug, Clone, Default, Serialize)]
pub struct TableRow { pub section: bool, pub cells: Vec<String>, pub note: Option<String>, pub muted: bool }
/// At least two columns; every row has a cell for each.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Table { pub title: Option<String>, pub columns: Vec<Column>, pub rows: Vec<TableRow> }
#[derive(Debug, Clone, Default, Serialize)]
pub struct Sum { pub label: String, pub value: String, pub strong: bool }

/// An invoice, quote or other business document with every amount and label already written out.
/// The same value gives the PDF, the Word file and the web page, so they can't say different things.
#[derive(Debug, Clone, Default)]
pub struct Bill {
    pub layout: Layout,
    pub language: String,
    pub paper: Paper,
    /// Body size in points, 8 to 13.
    pub size: f64,
    pub show_logo: bool,
    /// "Invoice INV-0012".
    pub heading: String,
    /// "Draft", "Void".
    pub state: Option<String>,
    pub from: Party,
    pub to: Party,
    pub facts: Vec<(String, String)>,
    pub title: Option<String>,
    pub intro: Option<String>,
    /// The editor's documents, shown above and below the lines.
    pub before: serde_json::Value,
    pub after: serde_json::Value,
    pub lines: Table,
    pub sums: Vec<Sum>,
    /// Headed texts under the total, such as terms and payment details.
    pub notes: Vec<(String, String)>,
    /// What the code to scan is for, and the code as a picture.
    pub code: Option<(String, Vec<u8>)>,
    /// Tables on pages of their own at the end, such as the hours behind the invoice.
    pub annexes: Vec<Table>,
    pub images: BTreeMap<String, Vec<u8>>,
    pub watermark: Option<String>,
    pub footer: Option<String>,
}
