//! Lists of any length on their way out. Rows are read a page at a time and sent as they come, so half a million
//! take no more memory than a thousand.
use crate::{crud::{self, ListQ}, ctx::{Ctx, Tx}, error::{Error, Result, bad}, platform::custom, wire::format::{Format, csv_cell, csv_line, plain, sheet_cell, xml}};
use axum::{body::{Body, Bytes}, extract::{Path, Query}, http::header, response::{IntoResponse, Response}};
use keystead_core::registry::Kind;
use rust_xlsxwriter::{Format as Style, Workbook};
use serde_json::{Map, Value};
use tokio::sync::mpsc;

pub const PAGE: usize = 2000;
/// What a sheet holds, heading included.
const SHEET: usize = 1_048_576;
type Chunk = std::result::Result<Bytes, std::io::Error>;
enum Book { Rows(Vec<String>), Page(Vec<Vec<Value>>) }

pub type Filling<'a> = std::pin::Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;
pub struct Out { f: Format, tx: mpsc::Sender<Chunk>, head: Vec<String>, first: bool, open: bool, book: Option<std::sync::mpsc::SyncSender<Book>> }
impl Out {
    async fn send(&mut self, b: impl Into<Bytes>) -> Result<()> { let b = b.into(); if b.is_empty() { return Ok(()); } self.tx.send(Ok(b)).await.map_err(|_| Error::Bad("Nobody is listening any more".into())) }
    pub async fn text(&mut self, s: &str) -> Result<()> { self.send(s.to_string()).await }
    pub async fn start(&mut self, head: &[String]) -> Result<()> {
        self.head = head.to_vec(); self.open = true;
        match self.f { Format::Csv => { let l = csv_line(head.iter().map(|h| crate::boards::export::safe(h))); self.send(format!("\u{feff}{l}")).await } Format::Json => self.text("[").await, Format::Xml => self.text("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<response>").await, Format::Xlsx => self.book(Book::Rows(head.to_vec())).await, Format::Ndjson => Ok(()) }
    }
    async fn book(&mut self, p: Book) -> Result<()> { let Some(b) = self.book.clone() else { return Ok(()) }; tokio::task::spawn_blocking(move || b.send(p)).await.map_err(anyhow::Error::from)?.map_err(|_| Error::Internal(anyhow::anyhow!("the workbook stopped"))) }
    /// Rows under the heading.
    pub async fn rows(&mut self, rows: Vec<Vec<Value>>) -> Result<()> {
        match self.f {
            Format::Csv => { let s: String = rows.iter().map(|r| csv_line(r.iter().map(csv_cell))).collect(); self.send(s).await }
            Format::Xlsx => self.book(Book::Page(rows)).await,
            _ => { let v = rows.into_iter().map(|r| Value::Object(self.head.iter().cloned().zip(r).collect::<Map<_, _>>())).collect(); self.values(v).await }
        }
    }
    /// Whole objects, for the formats that can hold them.
    pub async fn values(&mut self, rows: Vec<Value>) -> Result<()> {
        let mut s = String::new();
        for r in rows { match self.f { Format::Json => { if !std::mem::take(&mut self.first) { s.push(','); } s += &r.to_string(); } Format::Ndjson => { s += &r.to_string(); s.push('\n'); } _ => xml(&mut s, "item", &r) } }
        self.send(s).await
    }
    pub async fn close(&mut self) -> Result<()> { if !std::mem::take(&mut self.open) { return Ok(()); } match self.f { Format::Json => self.text("]").await, Format::Xml => self.text("</response>").await, _ => Ok(()) } }
}

/// Runs `fill` while its output is on the way. Whatever fails after the first byte cuts the download off, so half a file never looks like a whole one.
pub async fn stream<F>(tx: Tx, f: Format, name: &str, fill: F) -> Result<Response> where F: for<'a> FnOnce(&'a mut Tx, &'a mut Out) -> Filling<'a> + Send + 'static {
    let (send, mut rx) = mpsc::channel::<Chunk>(4); let (book, sheet) = if f == Format::Xlsx { let (a, b) = std::sync::mpsc::sync_channel(2); (Some(a), Some(b)) } else { (None, None) };
    let writer = sheet.map(|s| { let to = send.clone(); tokio::task::spawn_blocking(move || workbook(s, to)) });
    let mut out = Out { f, tx: send.clone(), head: vec![], first: true, open: false, book }; let mut tx = tx;
    let work = tokio::spawn(async move { let r = async { fill(&mut tx, &mut out).await?; out.close().await }.await; drop(out); match r { Ok(()) => tx.commit().await, Err(e) => Err(e) } });
    tokio::spawn(async move {
        let r = match work.await { Ok(r) => r, Err(e) => Err(Error::Internal(anyhow::anyhow!("export: {e}"))) };
        let r = match (r, writer) { (Ok(()), Some(w)) => w.await.unwrap_or_else(|e| Err(Error::Internal(anyhow::anyhow!("workbook: {e}")))), (r, _) => r };
        if let Err(e) = r { if e.parts().0.is_server_error() { tracing::error!(error = ?e, "export failed"); } let _ = send.send(Err(std::io::Error::other(e.parts().2))).await; }
    });
    // Something wrong with the question itself is still answered as an error.
    let first = match rx.recv().await { Some(Err(e)) => return Err(Error::Bad(e.to_string())), Some(Ok(b)) => Some(Ok(b)), None => None };
    let body = Body::from_stream(futures::stream::iter(first).chain(tokio_stream::wrappers::ReceiverStream::new(rx)));
    Ok(([(header::CONTENT_TYPE, f.mime().to_string()), (header::CONTENT_DISPOSITION, crate::boards::files::disposition(true, &format!("{name}.{}", f.ext())))], body).into_response())
}
use futures::StreamExt;

/// Written to disk row by row and sent when it is whole; a second sheet begins where the first is full.
fn workbook(rx: std::sync::mpsc::Receiver<Book>, to: mpsc::Sender<Chunk>) -> Result<()> {
    let e = |e: rust_xlsxwriter::XlsxError| Error::Internal(e.into()); let io = |e: std::io::Error| Error::Internal(e.into());
    let (bold, date) = (Style::new().set_bold(), Style::new().set_num_format("yyyy-mm-dd")); let mut w = Workbook::new(); let mut head: Vec<String> = vec![]; let (mut n, mut y) = (0, SHEET);
    for p in rx { match p {
        Book::Rows(h) => head = h,
        Book::Page(rows) => for r in rows {
            if y >= SHEET { sheet(&mut w, &mut n, &head, &bold).map_err(e)?; y = 1; }
            let s = w.worksheet_from_index(n - 1).map_err(e)?; for (x, v) in r.iter().enumerate() { sheet_cell(s, y as u32, x as u16, v, &date).map_err(e)?; } y += 1;
        }
    } }
    if n == 0 { sheet(&mut w, &mut n, &head, &bold).map_err(e)?; }
    let mut f = tempfile::tempfile().map_err(io)?; w.save_to_writer(&mut f).map_err(e)?;
    use std::io::{Read, Seek}; f.rewind().map_err(io)?;
    loop { let mut b = vec![0; 1 << 17]; let k = f.read(&mut b).map_err(io)?; if k == 0 { return Ok(()); } b.truncate(k); if to.blocking_send(Ok(b.into())).is_err() { return Ok(()); } }
}
fn sheet(w: &mut Workbook, n: &mut usize, head: &[String], bold: &Style) -> std::result::Result<(), rust_xlsxwriter::XlsxError> {
    *n += 1; let s = w.add_worksheet_with_constant_memory()?; s.set_name(if *n == 1 { "Rows".to_string() } else { format!("Rows {n}") })?; s.set_freeze_panes(1, 0)?;
    for (x, h) in head.iter().enumerate() { s.write_string_with_format(0, x as u16, h, bold)?; } Ok(())
}

/// `GET /r/{resource}/export?format=&filter=&q=&sort=&updated_since=&include_deleted=`: the whole list as one file.
pub async fn export_h(ctx: Ctx, Path(res): Path<String>, Query(lq): Query<ListQ>, axum::extract::RawQuery(raw): axum::extract::RawQuery) -> Result<Response> {
    ctx.may("exports")?; let r = crud::resource(&res)?;
    let asked = crate::wire::param(raw.as_deref().unwrap_or_default(), "format"); let f = match asked { Some(f) => match Format::named(&f) { Some(f) => f, None => return bad("`format` must be csv, xlsx, json, ndjson or xml") }, None => match crate::wire::hints().format { Format::Json => Format::Csv, f => f } };
    let mut tx = ctx.tx().await?; let ids = crud::ids(&mut tx, r, &lq).await?; let who = tx.who.clone();
    crate::security::log::add(&mut tx, "exported", r.key, None, r.label, serde_json::json!({"format": f.ext(), "rows": ids.len()}));
    stream(tx, f, r.key, move |tx, out| Box::pin(async move {
        if matches!(f, Format::Json | Format::Ndjson | Format::Xml) { out.start(&[]).await?; for p in ids.chunks(PAGE) { let rows = crud::by_ids(tx, r, p).await?; out.values(rows).await?; } return Ok(()); }
        let defs = custom::definitions(tx, r.key).await?; let mut head: Vec<(String, u8)> = vec![("id".into(), 0)];
        for x in r.fields.iter().filter(|x| !crud::hides(&who, r, x.name)) { head.push((x.name.into(), 0)); if matches!(x.kind, Kind::Ref(_)) { head.push((x.name.into(), 1)); } }
        head.extend(defs.iter().map(|d| (d.0.clone(), 2))); head.extend(["created_at", "created_by", "updated_at"].map(|k| (k.to_string(), 0)));
        out.start(&head.iter().map(|(k, w)| match w { 1 => format!("{k}.label"), 2 => format!("custom.{k}"), _ => k.clone() }).collect::<Vec<_>>()).await?;
        for p in ids.chunks(PAGE) {
            let rows = crud::by_ids(tx, r, p).await?;
            out.rows(rows.into_iter().map(|mut v| head.iter().map(|(k, w)| cell(match w { 1 => v["_labels"][k.as_str()].take(), 2 => v["custom"][k.as_str()].take(), _ => v[k.as_str()].take() })).collect()).collect()).await?;
        }
        Ok(())
    })).await
}
fn cell(v: Value) -> Value { match v { Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => a.iter().map(plain).collect::<Vec<_>>().join("; ").into(), v @ (Value::Array(_) | Value::Object(_)) => v.to_string().into(), v => v } }
