//! Files into tables: CSV in any common dialect, Excel workbooks and JSON, plus the export layouts of other tools.
//! Uploaded files are untrusted: sizes are counted while reading, never taken from what the file claims.
use super::{Col, Comment, MAX_COLUMNS, MAX_ROWS, Row, Table};
use crate::error::{Error, Result, bad};
use calamine::{DataRef, Reader, Xlsx};
use keystead_core::infer::slug;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, io::{Cursor, Read}};

const MAX_UNZIPPED: u64 = 300 * 1024 * 1024;
const MAX_TEXT: usize = 200 * 1024 * 1024;
type Parsed = Vec<(Table, Vec<Row>)>;

fn is_zip(b: &[u8]) -> bool { b.starts_with(b"PK\x03\x04") }
fn looks_json(b: &[u8]) -> bool { b.iter().find(|c| !c.is_ascii_whitespace() && !matches!(c, 0xEF | 0xBB | 0xBF)).is_some_and(|c| matches!(c, b'{' | b'[')) }

/// Which tool a file came from: what the user said, else what its shape says, else its format.
pub fn detect(name: &str, b: &[u8], said: Option<String>) -> String {
    // File and live imports of one tool share a name, and so recognise each other's records.
    if let Some(s) = said.filter(|s| !matches!(s.as_str(), "csv" | "json" | "xlsx")) { return match s.as_str() { "clickup_csv" => "clickup", "asana_file" => "asana", "monday_excel" => "monday", o => o }.into(); }
    if is_zip(b) || name.to_lowercase().ends_with(".xlsx") { return "xlsx".into(); }
    if looks_json(b) {
        // Keys are looked for in the text: parsing 50 MB twice to peek isn't worth it.
        let has = |k: &str| b.windows(k.len()).any(|w| w == k.as_bytes());
        if has("\"idList\"") && has("\"lists\"") { return "trello".into(); }
        if has("\"gid\"") && has("\"data\"") { return "asana".into(); }
        return "json".into();
    }
    let head = decode(&b[..b.len().min(64 * 1024)]);
    let first: Vec<String> = head.lines().next().unwrap_or_default().split([',', ';', '\t']).map(slug).collect();
    let has = |xs: &[&str]| xs.iter().all(|x| first.iter().any(|h| h == x));
    if has(&["issue_key", "summary"]) { "jira" } else if has(&["task_id", "section_column"]) { "asana" } else if has(&["task_id", "task_name"]) { "clickup" } else { "csv" }.into()
}

/// Tables, and the source they are filed under. A workbook only shows whose layout it has once it is read, and the
/// same export must be recognised whether or not the user said where it came from.
pub fn parse(source: &str, name: &str, b: &[u8]) -> Result<(String, Parsed)> {
    let p = tables(source, name, b)?;
    Ok((if source == "xlsx" && p.iter().any(|t| t.0.key.starts_with("board/")) { "monday" } else { source }.into(), p))
}
fn tables(source: &str, name: &str, b: &[u8]) -> Result<Parsed> {
    let stem = name.rsplit_once('.').map_or(name, |x| x.0).trim(); let stem = if stem.is_empty() { "Import" } else { stem };
    if is_zip(b) { return workbook(stem, source, b); }
    if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) { return bad("This is an old .xls file. Save it as .xlsx or CSV first."); }
    if source == "trello" { return trello(&json_of(b)?); }
    if looks_json(b) { let v = json_of(b)?; return if source == "asana" { asana_json(stem, &v) } else { generic_json(stem, &v) }; }
    csv_table(stem, source, b).map(|t| vec![t])
}
fn json_of(b: &[u8]) -> Result<Value> { serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).map_err(|e| Error::Bad(format!("This isn't valid JSON: {e}"))) }

/// UTF-8, UTF-16 with a byte-order mark, else Windows-1252, which is what old spreadsheets write.
fn decode(b: &[u8]) -> String {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(b) { return enc.decode(b).0.into_owned(); }
    match std::str::from_utf8(b) { Ok(s) => s.into(), Err(e) if b.len() - e.valid_up_to() < 4 => String::from_utf8_lossy(b).into_owned(), Err(_) => encoding_rs::WINDOWS_1252.decode(b).0.into_owned() }
}

/// The separator that splits the first lines into the most columns consistently.
pub fn delimiter(s: &str) -> u8 {
    let sample: String = s.lines().take(50).collect::<Vec<_>>().join("\n");
    b",;\t|".iter().copied().max_by_key(|d| {
        let mut widths: Vec<usize> = csv::ReaderBuilder::new().delimiter(*d).flexible(true).has_headers(false).from_reader(sample.as_bytes()).records().take(20).filter_map(|r| r.ok().map(|r| r.len())).collect();
        let first = widths.first().copied().unwrap_or(0); let same = widths.iter().filter(|w| **w == first).count(); widths.clear();
        if first < 2 { 0 } else { same * 1000 + first }
    }).unwrap_or(b',')
}

fn csv_table(name: &str, source: &str, b: &[u8]) -> Result<(Table, Vec<Row>)> {
    let s = decode(b);
    // Excel's "sep=;" hint line.
    let (s, forced) = match s.strip_prefix("sep=") { Some(r) => (r.split_once('\n').map_or("", |x| x.1), r.bytes().next()), None => (s.as_str(), None) };
    let mut rd = csv::ReaderBuilder::new().delimiter(forced.unwrap_or_else(|| delimiter(s))).flexible(true).has_headers(false).from_reader(s.as_bytes());
    let mut grid: Vec<Vec<Value>> = vec![];
    for r in rd.records() {
        let r = r.map_err(|e| Error::Bad(format!("This CSV can't be read: {e}")))?;
        if r.len() > MAX_COLUMNS { return bad(format!("Files can have at most {MAX_COLUMNS} columns")); }
        if grid.len() > MAX_ROWS { return bad(format!("Files can have at most {MAX_ROWS} rows")); }
        grid.push(r.iter().map(|x| Value::String(x.trim().to_string())).collect());
    }
    tabular(name, source, grid)
}

fn blank(r: &[Value]) -> bool { r.iter().all(super::values::is_blank) }
fn cell_text(v: Option<&Value>) -> String { v.map(super::values::text).unwrap_or_default() }

/// A header row plus data. Title lines above the header are skipped, repeated headers become one multi-value column.
fn tabular(name: &str, source: &str, grid: Vec<Vec<Value>>) -> Result<(Table, Vec<Row>)> {
    let width = grid.iter().take(200).map(|r| r.iter().filter(|v| !super::values::is_blank(v)).count()).max().unwrap_or(0);
    let Some(h) = grid.iter().take(20).position(|r| { let n = r.iter().filter(|v| !super::values::is_blank(v)).count(); n > 0 && n * 2 >= width }) else { return bad(format!("“{name}” has no rows")) };
    let (cols, at) = header(&grid[h]);
    if cols.is_empty() { return bad(format!("“{name}” has no column headers")); }
    let mut rows = vec![];
    for r in grid.into_iter().skip(h + 1) { if !blank(&r) { rows.push(Row { cells: cells(&cols, &at, r), ..Default::default() }); } }
    let mut t = Table { key: format!("{name}#{}", signature(&cols)), name: name.into(), cols, ..Default::default() };
    preset(source, &mut t, &mut rows);
    Ok((t, rows))
}
/// Two exports called "export.csv" are the same table only if they have the same columns.
fn signature(cols: &[Col]) -> String { crate::ctx::hash_token(&cols.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join("\u{1f}"))[..12].to_string() }

/// Columns, and for each grid position the column it feeds.
fn header(r: &[Value]) -> (Vec<Col>, Vec<Option<usize>>) {
    let mut cols: Vec<Col> = vec![];
    let at = r.iter().enumerate().map(|(i, v)| {
        let n: String = cell_text(Some(v)).chars().take(120).collect();
        let n = if n.is_empty() { if r[i..].iter().all(super::values::is_blank) { return None; } format!("Column {}", i + 1) } else { n };
        if let Some(j) = cols.iter().position(|c| c.name == n) { return Some(j); }
        cols.push(Col::new(n.clone(), n, "", "")); Some(cols.len() - 1)
    }).collect();
    (cols, at)
}
fn cells(cols: &[Col], at: &[Option<usize>], r: Vec<Value>) -> Map<String, Value> {
    let mut m = Map::new();
    for (i, v) in r.into_iter().enumerate() {
        let Some(c) = at.get(i).copied().flatten().map(|j| &cols[j]) else { continue };
        if super::values::is_blank(&v) { continue; }
        match m.get_mut(&c.key) { None => { m.insert(c.key.clone(), v); } Some(Value::Array(a)) => a.push(v), Some(x) => { let old = x.take(); *x = json!([old, v]); } }
    }
    m
}

/// Column roles and quirks of known exports.
fn preset(source: &str, t: &mut Table, rows: &mut [Row]) {
    let mut set = |header: &str, target: &str, ty: &str| if let Some(c) = t.cols.iter_mut().find(|c| slug(&c.name) == header) { if c.target.is_empty() { c.target = target.into(); }
    if !ty.is_empty() { c.ty = ty.into(); } true } else { false };
    match source {
        "jira" => {
            // Parents are given by numeric id unless the export has "Parent key".
            let by_key = set("parent_key", "parent", "text");
            if by_key { set("issue_key", "id", "text"); set("issue_id", "skip", "text"); set("parent_id", "skip", "text"); set("parent", "skip", "text"); }
            else { let by_id = set("parent_id", "parent", "text") || set("parent", "parent", "text"); if by_id && set("issue_id", "id", "text") { set("issue_key", "new", "text"); } else { set("issue_key", "id", "text"); } }
            set("summary", "name", "text"); set("description", "description", "long_text"); set("issue_type", "new", "status"); set("status", "new", "status"); set("priority", "new", "status"); set("assignee", "new", "people"); set("reporter", "new", "people"); set("labels", "new", "tags"); set("sprint", "new", "tags"); set("comment", "comment", "long_text");
            for noise in ["assignee_id", "reporter_id", "creator_id", "project_type", "project_lead_id", "status_category_changed", "votes", "watchers_id"] { set(noise, "skip", "text"); }
            // "date;author id;text"
            if t.cols.iter().any(|c| c.name == "Comment") { for r in rows.iter_mut() { let raw = r.cells.shift_remove("Comment").unwrap_or_default(); for (i, c) in (if let Value::Array(a) = raw { a } else { vec![raw] }).iter().enumerate() {
                let s = super::values::text(c); if s.is_empty() { continue; } let mut p = s.splitn(3, ';');
                let (at, who, body) = (p.next().unwrap_or_default(), p.next().unwrap_or_default(), p.next());
                r.comments.push(match body { Some(b) => Comment { id: i.to_string(), author: who.into(), text: b.into(), at: keystead_core::infer::date(at, Default::default()).map(|(d, t)| d.and_time(t.unwrap_or_default()).and_utc().to_rfc3339()), parent: None }, None => Comment { id: i.to_string(), text: s.clone(), ..Default::default() } });
            } } t.cols.retain(|c| c.name != "Comment"); }
            t.global_ids = true;
        }
        "asana" => { set("task_id", "id", "text"); set("name", "name", "text"); set("section_column", "group", "text"); set("notes", "description", "long_text"); set("parent_task", "parent", "text"); set("tags", "new", "tags"); set("assignee_email", "new", "people"); if t.cols.iter().any(|c| c.name == "Assignee Email") { let c = t.cols.iter_mut().find(|c| c.name == "Assignee"); if let Some(c) = c { c.target = "skip".into(); }
        if let Some(c) = t.cols.iter_mut().find(|c| c.name == "Assignee Email") { c.name = "Assignee".into(); }
        if let Some(i) = t.cols.iter().position(|c| c.name == "Assignee" && c.target == "skip") { t.cols.remove(i); } } t.global_ids = true; }
        "clickup" => { set("task_id", "id", "text"); set("task_custom_id", "new", "text"); set("task_name", "name", "text"); set("task_content", "description", "long_text"); set("parent_id", "parent", "text"); set("status", "new", "status"); set("priority", "new", "status"); set("assignees", "new", "people"); set("assignee", "new", "people"); set("tags", "new", "tags"); set("list_name", "group", "text"); set("comments", "skip", "text");
            for r in rows.iter_mut() { if r.cells.get("Parent ID").is_some_and(|v| matches!(v.as_str(), Some("null" | "0"))) { r.cells.remove("Parent ID"); } r.cells.retain(|_, v| !matches!(v.as_str(), Some("null" | "[]"))); }
            t.global_ids = true; }
        "notion" => for r in rows.iter_mut() { for v in r.cells.values_mut() { if let Value::String(s) = v { *s = unlink(s); } } },
        _ => {}
    }
}
/// "Page name (https://…)" → "Page name", for every page in the list.
fn unlink(s: &str) -> String {
    if !s.contains(" (http") && !s.contains(" (../") { return s.into(); }
    let mut out = String::new(); let mut rest = s;
    while let Some(i) = rest.find(" (http").or_else(|| rest.find(" (../")) { out.push_str(&rest[..i]); rest = rest[i..].split_once(')').map_or("", |x| x.1); }
    out + rest
}

/// A spreadsheet cell as a value; empty ones are `None`.
pub fn cell_of(c: &DataRef) -> Option<Value> {
    let v = match c {
        DataRef::Empty | DataRef::Error(_) => return None,
        DataRef::String(x) => x.trim().into(), DataRef::SharedString(x) => x.trim().into(), DataRef::DateTimeIso(x) | DataRef::DurationIso(x) => x.as_str().into(),
        DataRef::Int(i) => json!(i), DataRef::Bool(b) => json!(b),
        DataRef::Float(f) => if f.fract() == 0.0 && f.abs() < 9e15 { json!(*f as i64) } else { json!(f) },
        DataRef::DateTime(d) => match d.as_datetime() { Some(x) => json!(if x.time() == chrono::NaiveTime::MIN { x.format("%Y-%m-%d").to_string() } else { x.format("%Y-%m-%d %H:%M").to_string() }), None => json!(d.as_f64()) },
    };
    (v != "").then_some(v)
}
fn workbook(name: &str, source: &str, b: &[u8]) -> Result<Parsed> {
    let no = |_| Error::Bad("This isn't a readable .xlsx file".into());
    let mut z = zip::ZipArchive::new(Cursor::new(b)).map_err(no)?;
    if z.len() > 5000 { return bad("This workbook has too many parts"); }
    let mut left = MAX_UNZIPPED;
    for i in 0..z.len() { let f = z.by_index(i).map_err(no)?; left -= std::io::copy(&mut f.take(left), &mut std::io::sink()).map_err(|_| Error::Bad("This workbook is damaged".into()))?; if left == 0 { return bad("This workbook is too large once unpacked"); } }
    let mut wb: Xlsx<_> = Xlsx::new(Cursor::new(b)).map_err(|e| Error::Bad(format!("This workbook can't be read: {e}")))?;
    let sheets = wb.sheet_names(); let many = sheets.len() > 1;
    let (mut out, mut text) = (Parsed::new(), 0usize);
    for s in sheets {
        // Cells are streamed: a sheet's stated size may be a million columns wide with two cells in it.
        let Ok(mut rd) = wb.worksheet_cells_reader(&s) else { continue };
        let mut grid: Vec<Vec<Value>> = vec![];
        while let Some(c) = rd.next_cell().map_err(|e| Error::Bad(format!("Sheet “{s}” can't be read: {e}")))? {
            let (r, k) = (c.get_position().0 as usize, c.get_position().1 as usize);
            let Some(v) = cell_of(c.get_value()) else { continue };
            if let Value::String(x) = &v { text += x.len(); if text > MAX_TEXT { return bad("This workbook has too much text to import at once"); } }
            if r > MAX_ROWS + 20 { return bad(format!("Sheets can have at most {MAX_ROWS} rows")); }
            if k >= MAX_COLUMNS { continue; }
            if grid.len() <= r { grid.resize_with(r + 1, Vec::new); }
            if grid[r].len() <= k { grid[r].resize(k + 1, Value::Null); }
            grid[r][k] = v;
        }
        if grid.iter().all(|r| blank(r)) { continue; }
        let title = if many { s.clone() } else { name.to_string() };
        if let Some(t) = grouped(&title, &grid) { out.push(t); } else { let (mut t, rows) = tabular(&title, source, grid)?; t.key = format!("{name}/{}", t.key); if many && slug(&s) == "updates" { t.target = "skip".into(); } out.push((t, rows)); }
    }
    if out.is_empty() { return bad("This workbook is empty"); }
    Ok(out)
}

/// The board-export layout: board title, then per group a title row, a header row starting with "Name", its items
/// and, under an item, a "Subitems" header with rows indented by one column.
fn grouped(sheet: &str, grid: &[Vec<Value>]) -> Option<(Table, Vec<Row>)> {
    let filled = |r: &[Value]| r.iter().filter(|v| !super::values::is_blank(v)).count();
    let is_header = |i: usize| cell_text(grid[i].first()) == "Name" && filled(&grid[i]) > 1 && i > 0;
    let heads: Vec<usize> = (0..grid.len()).filter(|i| is_header(*i)).collect();
    // One header under a title is an ordinary sheet unless a group title sits between them.
    let group_row = |h: usize| (0..h).rev().take(2).find(|i| filled(&grid[*i]) > 0).filter(|i| filled(&grid[*i]) == 1 && !cell_text(grid[*i].first()).is_empty());
    let first = *heads.first()?; let first_group = group_row(first)?;
    let title = (0..first_group).find(|i| filled(&grid[*i]) > 0).map(|i| cell_text(grid[i].first())).filter(|t| !t.is_empty());
    if heads.len() < 2 && title.is_none() { return None; }
    let name = title.unwrap_or_else(|| sheet.into());
    let mut t = Table { key: format!("board/{name}"), name, target: "board".into(), cols: vec![Col::new("~group", "Group", "text", "group"), Col::new("~parent", "Parent", "text", "parent"), Col::new("~id", "Row", "text", "id"), Col::new("Name", "Name", "text", "name")], ..Default::default() };
    let mut rows: Vec<Row> = vec![];
    let (mut head, mut sub_head, mut group, mut parent): (Vec<String>, Vec<String>, String, String) = (vec![], vec![], String::new(), String::new());
    let mut seen: HashMap<String, usize> = HashMap::new();
    let col = |t: &mut Table, name: &str, sub: bool| { let key = if sub { format!("~sub:{name}") } else { name.to_string() }; if !t.cols.iter().any(|c| c.key == key) { let ty = match slug(name).as_str() { "status" | "priority" => "status", "person" | "people" | "owner" => "people", _ => "" }; let target = if name == "Item ID" || name.starts_with("Item ID") { "skip" } else { "new" }; t.cols.push(Col { sub, ..Col::new(key, name, ty, target) }); } };
    let mut i = first_group;
    while i < grid.len() {
        let r = &grid[i];
        if is_header(i) { head = r.iter().map(|v| cell_text(Some(v))).collect(); sub_head.clear(); for h in head.iter().skip(1).filter(|h| !h.is_empty() && *h != "Subitems") { col(&mut t, h, false); } i += 1; continue; }
        if heads.iter().any(|h| *h > i && group_row(*h) == Some(i)) { group = cell_text(r.first()); t.groups.push(json!({"name": group})); parent.clear(); sub_head.clear(); i += 1; continue; }
        let a = cell_text(r.first()); let b = cell_text(r.get(1));
        if a == "Subitems" && b == "Name" { sub_head = r.iter().map(|v| cell_text(Some(v))).collect(); for h in sub_head.iter().skip(2).filter(|h| !h.is_empty()) { col(&mut t, h, true); } i += 1; continue; }
        let sub = a.is_empty() && !sub_head.is_empty() && !b.is_empty() && !parent.is_empty();
        // Rows without a name are the group's totals.
        if head.is_empty() || (a.is_empty() && !sub) { i += 1; continue; }
        let mut m = Map::new(); let this = if sub { b } else { a };
        // No ids in this layout: a row is known by where it is, so exporting again updates it.
        let base = if sub { format!("{parent}/{this}") } else { format!("{group}/{this}") };
        let n = seen.entry(base.clone()).or_insert(0); *n += 1; let id = format!("{base}#{n}");
        m.insert("~id".into(), id.clone().into()); m.insert("Name".into(), this.into()); m.insert("~group".into(), group.clone().into());
        if sub { m.insert("~parent".into(), parent.clone().into()); } else { parent = id; sub_head.clear(); }
        let (names, skip) = if sub { (&sub_head, 2) } else { (&head, 1) };
        for (k, v) in r.iter().enumerate().skip(skip) { if let Some(h) = names.get(k).filter(|h| !h.is_empty() && *h != "Subitems") && !super::values::is_blank(v) { m.insert(if sub { format!("~sub:{h}") } else { h.clone() }, v.clone()); } }
        // Exports that include the item id can match rows even after they were renamed or moved.
        if !sub && let Some(real) = head.iter().find(|h| h.starts_with("Item ID")).and_then(|h| m.get(h)).map(super::values::text) { m.insert("~id".into(), real.clone().into()); parent = real; }
        rows.push(Row { cells: m, ..Default::default() }); i += 1;
    }
    if !rows.iter().any(|r| r.cells.contains_key("~parent")) { t.cols.retain(|c| c.key != "~parent"); }
    (!rows.is_empty()).then_some((t, rows))
}

/// An array of objects, `{data:[…]}`, or an object holding several arrays (one table each).
fn generic_json(name: &str, v: &Value) -> Result<Parsed> {
    let objects = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_object));
    if v.get("records").is_some_and(objects) && v.get("source").is_some_and(Value::is_string) { return bad("This is an import bundle. Send it to POST /api/v1/import/bundle, or run `keystead import bundle <file>`."); }
    let tables: Vec<(String, &Value)> = if objects(v) { vec![(name.into(), v)] } else { v.as_object().into_iter().flatten().filter(|(_, x)| objects(x)).map(|(k, x)| (if k == "data" { name.to_string() } else { k.clone() }, x)).collect() };
    if tables.is_empty() { return bad("Expected a list of records: [{…}, {…}] or {\"name\": [{…}]}"); }
    tables.into_iter().map(|(n, a)| {
        let (mut cols, mut rows): (Vec<Col>, Vec<Row>) = (vec![], vec![]);
        for o in a.as_array().into_iter().flatten() {
            let mut m = Map::new(); flatten(o, "", &mut m);
            for k in m.keys() { if !cols.iter().any(|c| c.key == *k) { cols.push(Col::new(k.clone(), k.clone(), "", "")); } }
            if cols.len() > MAX_COLUMNS { return bad(format!("“{n}” has more than {MAX_COLUMNS} fields")); }
            rows.push(Row { cells: m, ..Default::default() });
        }
        Ok((Table { key: format!("{name}/{n}#{}", signature(&cols)), name: n, cols, ..Default::default() }, rows))
    }).collect()
}
/// `{"address":{"city":"Oslo"}}` → `address.city`. Lists of plain values stay lists.
fn flatten(v: &Value, prefix: &str, out: &mut Map<String, Value>) {
    for (k, x) in v.as_object().into_iter().flatten() {
        let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
        match x { Value::Null => {} Value::Object(_) if prefix.matches('.').count() < 3 => flatten(x, &key, out), Value::Object(_) => { out.insert(key, x.to_string().into()); } _ => { out.insert(key, x.clone()); } }
    }
}

fn s(v: &Value) -> String { v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() }) }
fn put(m: &mut Map<String, Value>, k: &str, v: Value) { if !super::values::is_blank(&v) { m.insert(k.into(), v); } }

/// A whole-board JSON export: lists → groups, cards → items, checklist entries → subitems.
fn trello(v: &Value) -> Result<Parsed> {
    let arr = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let (lists, cards) = (arr("lists"), arr("cards"));
    if lists.is_empty() { return bad("This doesn't look like a board export: it has no lists"); }
    let members: HashMap<String, String> = arr("members").iter().map(|m| (s(&m["id"]), s(&m["fullName"]))).collect();
    let color = |c: &Value| match s(c).split('_').next().unwrap_or_default() { "green" | "lime" => "#30a46c", "yellow" => "#ffc53d", "orange" => "#f76b15", "red" => "#e5484d", "purple" => "#8e4ec6", "blue" | "sky" => "#0091ff", "pink" => "#e93d82", "black" => "#1c2024", _ => "#8b8d98" };
    let mut t = Table { key: format!("board/{}", s(&v["id"])), name: s(&v["name"]), target: "board".into(), item_name: Some("Card".into()), global_ids: true,
        groups: { let mut l = lists.clone(); l.sort_by(|a, b| a["pos"].as_f64().unwrap_or(0.0).total_cmp(&b["pos"].as_f64().unwrap_or(0.0))); l.iter().filter(|l| l["closed"] != true).map(|l| json!({"id": l["id"], "name": l["name"]})).collect() },
        cols: vec![Col::new("id", "ID", "text", "id"), Col::new("name", "Name", "text", "name"), Col::new("group", "List", "text", "group"), Col::new("parent", "Parent card", "text", "parent"), Col::new("desc", "Description", "long_text", "description"),
            Col { settings: json!({"multiple": true}), ..Col::new("members", "Members", "people", "new") }, Col { settings: json!({"multiple": true, "options": arr("labels").iter().filter(|l| !s(&l["name"]).is_empty()).map(|l| json!({"label": l["name"], "color": color(&l["color"])})).collect::<Vec<_>>()}), ..Col::new("labels", "Labels", "tags", "new") },
            Col::new("start", "Start date", "date", "new"), Col::new("due", "Due date", "date", "new"), Col::new("done", "Done", "checkbox", "new"), Col::new("url", "Original card", "link", "skip")], ..Default::default() };
    let fields = arr("customFields");
    for f in &fields { t.cols.push(Col::new(s(&f["id"]), s(&f["name"]), match f["type"].as_str() { Some("number") => "number", Some("date") => "date", Some("checkbox") => "checkbox", Some("list") => "status", _ => "text" }, "new")); }
    let mut comments: HashMap<String, Vec<Comment>> = HashMap::new();
    for a in arr("actions").iter().rev().filter(|a| a["type"] == "commentCard") { comments.entry(s(&a["data"]["card"]["id"])).or_default().push(Comment { id: s(&a["id"]), author: s(&a["memberCreator"]["fullName"]), text: s(&a["data"]["text"]), at: a["date"].as_str().map(Into::into), parent: None }); }
    let list_name = |id: &Value| lists.iter().find(|l| l["id"] == *id).map(|l| json!({"id": l["id"], "name": l["name"]}));
    let mut rows = vec![];
    let mut sorted: Vec<&Value> = cards.iter().filter(|c| c["closed"] != true).collect(); sorted.sort_by(|a, b| a["pos"].as_f64().unwrap_or(0.0).total_cmp(&b["pos"].as_f64().unwrap_or(0.0)));
    for c in sorted {
        let mut m = Map::new(); let people = |ids: &Value| json!(ids.as_array().into_iter().flatten().filter_map(|i| members.get(&s(i))).collect::<Vec<_>>());
        put(&mut m, "id", c["id"].clone()); put(&mut m, "name", c["name"].clone()); put(&mut m, "group", list_name(&c["idList"]).unwrap_or_default()); put(&mut m, "desc", c["desc"].clone()); put(&mut m, "members", people(&c["idMembers"]));
        put(&mut m, "labels", json!(c["labels"].as_array().into_iter().flatten().map(|l| json!({"label": if s(&l["name"]).is_empty() { s(&l["color"]) } else { s(&l["name"]) }, "color": color(&l["color"])})).collect::<Vec<_>>()));
        put(&mut m, "start", c["start"].clone()); put(&mut m, "due", c["due"].clone()); if !c["due"].is_null() { m.insert("done".into(), c["dueComplete"].clone()); } put(&mut m, "url", c["shortUrl"].clone());
        for f in c["customFieldItems"].as_array().into_iter().flatten() {
            let id = s(&f["idCustomField"]);
            // List fields point at an option; the others hold {"text"|"number"|"date"|"checked": "…"}.
            let val = match f["idValue"].as_str() { Some(o) => fields.iter().find(|x| x["id"] == f["idCustomField"]).and_then(|x| x["options"].as_array()?.iter().find(|y| y["id"] == o).map(|y| y["value"]["text"].clone())).unwrap_or_default(), None => f["value"].as_object().and_then(|m| m.values().next().cloned()).unwrap_or_default() };
            put(&mut m, &id, val);
        }
        rows.push(Row { cells: m, comments: comments.remove(&s(&c["id"])).unwrap_or_default(), ..Default::default() });
        for l in arr("checklists").iter().filter(|l| l["idCard"] == c["id"]) { for i in l["checkItems"].as_array().into_iter().flatten() {
            let mut m = Map::new(); for (k, v) in [("id", i["id"].clone()), ("name", i["name"].clone()), ("parent", c["id"].clone()), ("due", i["due"].clone()), ("members", people(&json!([i["idMember"]])))] { put(&mut m, k, v); } m.insert("done".into(), json!(i["state"] == "complete"));
            rows.push(Row { cells: m, ..Default::default() });
        } }
    }
    Ok(vec![(t, rows)])
}

/// `{"data":[task…]}` as the task-list export writes it, subtasks nested.
fn asana_json(name: &str, v: &Value) -> Result<Parsed> {
    let Some(tasks) = v["data"].as_array() else { return bad("Expected {\"data\": [tasks]}") };
    let mut t = super::services::asana::table(name, name);
    let mut rows = vec![];
    fn walk(tasks: &[Value], parent: Option<&Value>, t: &mut Table, rows: &mut Vec<Row>) {
        for x in tasks { let mut r = super::services::asana::task(x, t, None); if let Some(p) = parent { r.cells.insert("parent".into(), p.clone()); } rows.push(r); if let Some(sub) = x["subtasks"].as_array() { walk(sub, Some(&x["gid"]), t, rows); } }
    }
    walk(tasks, None, &mut t, &mut rows);
    Ok(vec![(t, rows)])
}
