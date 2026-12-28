//! Files of any length as rows, a few hundred at a time: CSV, one JSON object per line, spreadsheets, and zips of those.
use crate::{error::{Error, Result, bad}, migrate::files, wire::{body::unguard, format::{Format, nest}}};
use calamine::{Reader as _, Xlsx};
use serde_json::{Map, Value, json};
use std::{fs::File, io::{BufRead, BufReader, Cursor, Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicU64, Ordering}}};
use tokio::sync::mpsc;

/// One row as it came. `body` is an explanation when it can't even be read.
pub struct Raw { pub no: u64, /** The file in a zip, without its ending. */ pub part: Arc<str>, /** Every value is text. */ pub flat: bool, pub body: std::result::Result<Map<String, Value>, String>, pub shown: Value }
pub struct Source { pub path: PathBuf, pub format: String, pub sheet: Option<String>, /** Dots in headings are names of nested fields; on a board they are just dots. */ pub nested: bool, /** Rows dealt with before. */ pub skip: u64, /** Bytes read so far, for showing progress. */ pub read: Arc<AtomicU64>, /** The first heading, in its own order. */ pub head: Arc<std::sync::OnceLock<Vec<String>>> }
impl Source { /** The first sheet of a small workbook, read from its start. */ pub fn sheet(path: PathBuf) -> Source { Source { path, format: "xlsx".into(), sheet: None, nested: false, skip: 0, read: Default::default(), head: Default::default() } } }
pub const BATCH: usize = 500;
/// What a zip may unpack to. Far beyond any honest export, and short of filling a disk.
const UNPACKED: u64 = 50 * 1024 * 1024 * 1024;
const WHOLE: u64 = 50 * 1024 * 1024;
const LINE: u64 = 10 * 1024 * 1024;

struct Out { tx: mpsc::Sender<Result<Vec<Raw>>>, rows: Vec<Raw>, no: u64, skip: u64, head: Arc<std::sync::OnceLock<Vec<String>>> }
impl Out {
    /// `false` once nobody listens any more.
    fn row(&mut self, part: &Arc<str>, flat: bool, make: impl FnOnce() -> (std::result::Result<Map<String, Value>, String>, Value)) -> bool {
        self.no += 1; if self.no <= self.skip { return true; }
        let (body, shown) = make(); self.rows.push(Raw { no: self.no, part: part.clone(), flat, body, shown });
        self.rows.len() < BATCH || self.flush()
    }
    fn flush(&mut self) -> bool { self.rows.is_empty() || self.tx.blocking_send(Ok(std::mem::take(&mut self.rows))).is_ok() }
}
struct Count { f: File, n: Arc<AtomicU64> }
impl Read for Count { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { let k = self.f.read(b)?; self.n.fetch_add(k as u64, Ordering::Relaxed); Ok(k) } }
impl Seek for Count { fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> { self.f.seek(p) } }

pub fn open(s: Source) -> mpsc::Receiver<Result<Vec<Raw>>> {
    let (tx, rx) = mpsc::channel(4);
    tokio::task::spawn_blocking(move || {
        let mut out = Out { tx: tx.clone(), rows: vec![], no: 0, skip: s.skip, head: s.head.clone() };
        match all(&s, &mut out) { Ok(()) => { out.flush(); } Err(e) => { out.flush(); let _ = tx.blocking_send(Err(e)); } }
    });
    rx
}
fn io(e: std::io::Error) -> Error { Error::Bad(format!("The file can't be read: {e}")) }
fn all(s: &Source, out: &mut Out) -> Result<()> {
    let f = Count { f: File::open(&s.path).map_err(|_| Error::Bad("The file is gone. Send it again.".into()))?, n: s.read.clone() };
    let name: Arc<str> = "".into();
    if s.format == "zip" { zipped(s, f, out) } else { one(s, &s.format, &name, BufReader::with_capacity(1 << 18, f), out).map(|_| ()) }
}
fn one(s: &Source, format: &str, part: &Arc<str>, r: impl Read, out: &mut Out) -> Result<bool> {
    match format {
        "csv" => csv(r, s.nested, part, out),
        "ndjson" => lines(r, part, out),
        "json" => { let mut b = vec![]; r.take(WHOLE + 1).read_to_end(&mut b).map_err(io)?; if b.len() as u64 > WHOLE { return bad("A JSON file can have at most 50 MB. Send larger ones as one JSON object per line."); } let v: Value = serde_json::from_slice(&b).map_err(|e| Error::Bad(format!("This isn't JSON: {e}")))?; for r in crate::wire::format::rows(&v) { if !out.row(part, false, || object(r.clone())) { return Ok(false); } } Ok(true) }
        "xlsx" => { let mut r = r; let mut t = tempfile::tempfile().map_err(io)?; std::io::copy(&mut r, &mut t).map_err(io)?; t.seek(SeekFrom::Start(0)).map_err(io)?; sheet(s, part, BufReader::new(t), out) }
        _ => bad("Files are csv, ndjson, json, xlsx, or a zip of those"),
    }
}
fn object(v: Value) -> (std::result::Result<Map<String, Value>, String>, Value) { match v { Value::Object(m) => { let shown = Value::Object(m.clone()); (Ok(m), shown) } v => (Err("Each row is a JSON object".into()), v) } }

/// Files that others refer to come first: clients before projects, projects before time.
fn zipped(s: &Source, f: Count, out: &mut Out) -> Result<()> {
    let mut z = zip::ZipArchive::new(BufReader::new(f)).map_err(|_| Error::Bad("This isn't a readable zip".into()))?;
    let mut list: Vec<(usize, usize, String, String)> = vec![];
    for i in 0..z.len().min(10_000) {
        let e = z.by_index(i).map_err(|_| Error::Bad("This zip is damaged".into()))?; let Ok(name) = e.name() else { continue }; if e.is_dir() || name.contains("__MACOSX") { continue; } let p = PathBuf::from(name.as_ref());
        let (Some(stem), Some(ext)) = (p.file_stem().and_then(|x| x.to_str()), p.extension().and_then(|x| x.to_str())) else { continue };
        let ext = match ext.to_lowercase().as_str() { "csv" | "tsv" | "txt" => "csv", "ndjson" | "jsonl" => "ndjson", "json" => "json", "xlsx" => "xlsx", _ => continue };
        list.push((super::order(stem), i, stem.into(), ext.into()));
    }
    if list.is_empty() { return bad("This zip holds no CSV, NDJSON, JSON or XLSX file"); }
    list.sort(); let mut left = UNPACKED;
    for (_, i, stem, ext) in list {
        let e = z.by_index(i).map_err(|_| Error::Bad("This zip is damaged".into()))?; let name: Arc<str> = stem.into();
        let mut r = Meter { r: e, left: &mut left }; if !one(s, &ext, &name, &mut r, out)? { return Ok(()); }
    }
    Ok(())
}
struct Meter<'a, R> { r: R, left: &'a mut u64 }
impl<R: Read> Read for Meter<'_, R> { fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { let n = self.r.read(b)?; *self.left = self.left.checked_sub(n as u64).ok_or_else(|| std::io::Error::other("it is too large once unpacked"))?; Ok(n) } }

/// UTF-8, or what older spreadsheets write; decided cell by cell, so one odd name doesn't spoil the rest.
fn text(b: &[u8]) -> String { match std::str::from_utf8(b) { Ok(s) => s.into(), Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned() } }
fn csv(mut r: impl Read, nested: bool, part: &Arc<str>, out: &mut Out) -> Result<bool> {
    let mut start = vec![]; r.by_ref().take(1 << 16).read_to_end(&mut start).map_err(io)?;
    if start.starts_with(&[0xff, 0xfe]) || start.starts_with(&[0xfe, 0xff]) { return bad("This CSV is UTF-16. Save it as UTF-8 and send it again."); }
    if start.starts_with(&[0xef, 0xbb, 0xbf]) { start.drain(..3); }
    let mut sep = None; if start.starts_with(b"sep=") { sep = start.get(4).copied(); let n = start.iter().position(|b| *b == b'\n').map_or(start.len(), |n| n + 1); start.drain(..n); }
    let sep = sep.unwrap_or_else(|| files::delimiter(&text(&start)));
    let mut rd = ::csv::ReaderBuilder::new().delimiter(sep).flexible(true).has_headers(false).buffer_capacity(1 << 16).from_reader(Cursor::new(start).chain(r));
    let mut rec = ::csv::ByteRecord::new(); let wrong = |e: ::csv::Error| Error::Bad(format!("The CSV can't be read: {e}"));
    let head: Vec<String> = loop { if !rd.read_byte_record(&mut rec).map_err(wrong)? { return Ok(true); }
    if rec.iter().any(|c| !c.is_empty()) { break rec.iter().map(|h| unguard(text(h).trim()).to_string()).collect(); } };
    headings(&head)?; let _ = out.head.set(head.clone());
    while rd.read_byte_record(&mut rec).map_err(wrong)? {
        if rec.iter().all(|c| c.iter().all(u8::is_ascii_whitespace)) { continue; }
        let go = out.row(part, true, || {
            let cells: Vec<(String, Value)> = head.iter().zip(rec.iter()).filter(|(h, _)| !h.is_empty()).map(|(h, c)| (h.clone(), Value::String(unguard(text(c).trim()).into()))).collect();
            let more = rec.len() > head.len() && rec.iter().skip(head.len()).any(|c| !c.is_empty());
            let shown = Value::Object(cells.iter().cloned().collect());
            (if more { Err(format!("This row has {} cells, the heading {}. A cell with the separator in it needs quotes", rec.len(), head.len())) } else { Ok(body(cells, nested)) }, shown)
        });
        if !go { return Ok(false); }
    }
    Ok(true)
}
fn headings(h: &[String]) -> Result<()> {
    if h.iter().all(String::is_empty) { return bad("The first row names the columns; here it is empty"); }
    for (i, x) in h.iter().enumerate() { if !x.is_empty() && h[..i].contains(x) { return bad(format!("The column “{x}” is there twice")); } }
    Ok(())
}
/// Empty cells say nothing. An update that should empty a field sends JSON, where `null` says so.
fn body(cells: Vec<(String, Value)>, nested: bool) -> Map<String, Value> { let c = cells.into_iter().filter(|c| c.1 != "" && !c.1.is_null()); if nested { nest(c.collect()) } else { c.collect() } }

fn lines(r: impl Read, part: &Arc<str>, out: &mut Out) -> Result<bool> {
    let mut r = BufReader::with_capacity(1 << 18, r); let mut l = vec![];
    loop {
        l.clear(); if r.by_ref().take(LINE).read_until(b'\n', &mut l).map_err(io)? == 0 { return Ok(true); }
        if l.len() as u64 == LINE { return bad("A line is longer than 10 MB. Is this one JSON object per line?"); }
        let t = l.trim_ascii(); let t = t.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(t); if t.is_empty() { continue; }
        if !out.row(part, false, || match serde_json::from_slice(t) { Ok(v) => object(v), Err(e) => (Err(format!("This line isn't JSON: {e}")), json!({"line": text(t).chars().take(2000).collect::<String>()})) }) { return Ok(false); }
    }
}
fn sheet(s: &Source, part: &Arc<str>, r: impl Read + Seek, out: &mut Out) -> Result<bool> {
    let no = |e: calamine::XlsxError| Error::Bad(format!("This workbook can't be read: {e}"));
    let mut wb: Xlsx<_> = Xlsx::new(r).map_err(no)?; let names = wb.sheet_names();
    // A long table goes on in a second sheet with the same heading, as our own exports do.
    let names: Vec<String> = match &s.sheet { Some(n) => match names.iter().find(|x| x.eq_ignore_ascii_case(n)) { Some(x) => vec![x.clone()], None => return bad(format!("There is no sheet “{n}”. There are {}", names.join(", "))) }, None => { let base = names.first().cloned().unwrap_or_default(); names.into_iter().enumerate().filter(|(i, n)| *i == 0 || *n == format!("{base} {}", i + 1)).map(|x| x.1).collect() } };
    for n in names {
        let mut rd = wb.worksheet_cells_reader(&n).map_err(no)?; let mut head: Option<Vec<String>> = None; let mut at = 0u32; let mut row: Vec<Value> = vec![];
        let mut done = false;
        while !done {
            let c = rd.next_cell().map_err(no)?; let pos = c.as_ref().map(|c| c.get_position()); done = c.is_none();
            if pos.is_none_or(|p| p.0 != at) {
                let full = std::mem::take(&mut row);
                if full.iter().any(|v| !v.is_null()) { match &head {
                    None => { let h: Vec<String> = full.iter().map(|v| crate::wire::format::plain(v).trim().to_string()).collect(); headings(&h)?; let _ = out.head.set(h.clone()); head = Some(h); }
                    Some(h) => { let go = out.row(part, true, || { let cells: Vec<(String, Value)> = h.iter().zip(full).filter(|(h, _)| !h.is_empty()).map(|(h, v)| (h.clone(), v)).collect(); let shown = Value::Object(cells.iter().cloned().collect()); (Ok(body(cells, s.nested)), shown) }); if !go { return Ok(false); } }
                } }
                if let Some(p) = pos { at = p.0; }
            }
            let (Some(c), Some(p)) = (c, pos) else { break }; let Some(v) = files::cell_of(c.get_value()) else { continue }; let k = p.1 as usize; if k >= 2000 { continue; }
            if row.len() <= k { row.resize(k + 1, Value::Null); } row[k] = v;
        }
    }
    Ok(true)
}

/// The kind of file, by its first bytes and then by its name.
pub fn detect(p: &Path, name: &str) -> Result<&'static str> {
    let mut b = vec![]; File::open(p).map_err(io)?.take(8192).read_to_end(&mut b).map_err(io)?;
    if b.starts_with(b"PK") {
        let z = zip::ZipArchive::new(BufReader::new(File::open(p).map_err(io)?)).map_err(|_| Error::Bad("This isn't a readable zip or spreadsheet".into()))?;
        let book = z.file_names().any(|n| n.is_ok_and(|n| n == "xl/workbook.xml")); return Ok(if book { "xlsx" } else { "zip" });
    }
    if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) { return bad("This is an old .xls file. Save it as .xlsx or CSV first."); }
    let first = b.iter().find(|c| !c.is_ascii_whitespace() && !matches!(c, 0xef | 0xbb | 0xbf)); let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    Ok(match first { Some(b'[') if ext != "csv" => "json", Some(b'{') if ext == "json" && !b.contains(&b'\n') || ext == "json" && serde_json::from_slice::<Value>(b.split(|c| *c == b'\n').next().unwrap_or_default()).is_err() => "json", Some(b'{') => "ndjson", _ => "csv" })
}
pub fn format(s: &str) -> Option<&'static str> { Some(match Format::named(s) { Some(Format::Csv) => "csv", Some(Format::Ndjson) => "ndjson", Some(Format::Json) => "json", Some(Format::Xlsx) => "xlsx", _ if s == "zip" => "zip", _ => return None }) }
