//! Pages come from the Typst compiler with one fixed template. People's text is handed over as data and never becomes
//! Typst source, and the compiler's world has no files, packages, network or clock: there is nothing to inject into or read.
use crate::fonts::{Fonts, current};
use crate::{Bill, Brand, Certificate, Doc, Error, Ink, Paper, Place, Rendered, Result, Signature, SignatureMark, image_info, input, label};
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use std::sync::{Arc, LazyLock};
use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Dict, Duration, Element, Value as TypstValue};
use typst::introspection::{Introspector, MetadataElem};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;

const MAX_CONTENT: usize = 2_000_000;
/// Typst stops at 64 nested show rules and a level here costs up to four.
const MAX_DEPTH: usize = 12;
const MAX_PAGES: usize = 1_000;
/// Layout recurses with the content; the default thread stack is too small for deep nesting in debug builds.
const STACK: usize = 64 << 20;

static TEMPLATE: LazyLock<Source> = LazyLock::new(|| {
    let path = RootedPath::new(VirtualRoot::Project, VirtualPath::new("template.typ").expect("a plain name"));
    Source::new(FileId::new(path), include_str!("template.typ").into())
});

struct Desk { library: LazyHash<Library>, fonts: Arc<Fonts> }
impl World for Desk {
    fn library(&self) -> &LazyHash<Library> { &self.library }
    fn book(&self) -> &LazyHash<FontBook> { &self.fonts.book }
    fn main(&self) -> FileId { TEMPLATE.id() }
    fn source(&self, id: FileId) -> FileResult<Source> { if id == TEMPLATE.id() { Ok(TEMPLATE.clone()) } else { Err(FileError::AccessDenied) } }
    fn file(&self, _: FileId) -> FileResult<Bytes> { Err(FileError::AccessDenied) }
    fn font(&self, index: usize) -> Option<Font> { self.fonts.fonts.get(index).cloned() }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> { None }
}

/// Bytes the template may use, by a key we choose.
#[derive(Default)]
pub(crate) struct Files(Dict, usize);
impl Files {
    fn add(&mut self, bytes: &[u8]) -> Result<(String, u32, u32)> {
        let (w, h) = image_info(bytes)?;
        let key = format!("i{}", self.0.len());
        self.1 += bytes.len();
        if self.1 > 60_000_000 { return Err(Error::TooLarge("the images add up to more than 60 MB")); }
        self.0.insert(key.as_str().into(), TypstValue::Bytes(Bytes::new(bytes.to_vec())));
        Ok((key, w, h))
    }
    /// A picture we drew ourselves, as shapes and words.
    pub(crate) fn drawing(&mut self, svg: &str) -> Result<String> {
        let key = format!("i{}", self.0.len()); self.1 += svg.len();
        if self.1 > 60_000_000 { return Err(Error::TooLarge("the images add up to more than 60 MB")); }
        self.0.insert(key.as_str().into(), TypstValue::Bytes(Bytes::new(svg.as_bytes().to_vec()))); Ok(key)
    }
    fn logo(&mut self, brand: &Brand) -> Result<Value> {
        let Some(l) = &brand.logo else { return Ok(Value::Null) };
        image_info(l)?;
        self.0.insert("logo".into(), TypstValue::Bytes(Bytes::new(l.clone())));
        Ok("logo".into())
    }
}

pub(crate) fn compile(data: Value, files: Files, tagged: bool) -> Result<Rendered> {
    let fonts = current();
    let mut data = data;
    data["families"] = json!(fonts.families);
    let data: TypstValue = serde_json::from_value(data).map_err(|e| Error::Render(e.to_string()))?;
    let mut inputs = Dict::new();
    inputs.insert("data".into(), data);
    inputs.insert("files".into(), TypstValue::Dict(files.0));
    let job = move || {
        let desk = Desk { library: LazyHash::new(Library::builder().with_inputs(inputs).build()), fonts };
        let out = typst::compile::<PagedDocument>(&desk).output;
        let say = |e: typst::ecow::EcoVec<typst::diag::SourceDiagnostic>| Error::Render(e.first().map(|d| d.message.to_string()).unwrap_or_default());
        let doc = out.map_err(say)?;
        if doc.pages().len() > MAX_PAGES { return Err(Error::TooLarge("more than 1,000 pages")); }
        let fields = places(&doc);
        let options = typst_pdf::PdfOptions { tagged, ..Default::default() };
        let pdf = typst_pdf::pdf(&doc, &options).map_err(say)?;
        // The compiler caches by input; a server renders something new each time, so keeping it would only grow.
        typst::comemo::evict(0);
        Ok(Rendered { pdf, fields })
    };
    // A bug in layout must fail this one document, not the server.
    std::thread::Builder::new().name("paper".into()).stack_size(STACK).spawn(job).map_err(|e| Error::Render(e.to_string()))?
        .join().unwrap_or_else(|_| Err(Error::Render("something in it can't be printed".into())))
}

fn places(doc: &PagedDocument) -> Vec<Place> {
    let mut out = vec![];
    for c in doc.introspector().query(&Element::of::<MetadataElem>().select()) {
        let (Some(m), Some(loc)) = (c.to_packed::<MetadataElem>(), c.location()) else { continue };
        let Ok(v) = serde_json::to_value(&m.value) else { continue };
        let Some(id) = v["field"].as_str() else { continue };
        let Some(at) = doc.introspector().position(loc) else { continue };
        let size = doc.pages()[at.page.get() - 1].frame.size();
        // Lengths serialise as text such as "190pt".
        let pt = |k: &str| v[k].as_str().and_then(|s| s.trim_end_matches("pt").parse::<f64>().ok()).unwrap_or(0.0);
        let (pw, ph) = (size.x.to_pt(), size.y.to_pt());
        out.push(Place { id: id.into(), page: at.page.get() as u32, x: at.point.x.to_pt() / pw, y: at.point.y.to_pt() / ph, w: pt("w") / pw, h: pt("h") / ph });
    }
    out
}

// --- Language -----------------------------------------------------------------------------------------------------------
/// `(lang, region)` as Typst wants them. Rejects anything that isn't a short tag, so a typo doesn't stop a document.
fn tag(s: &str) -> (String, Value) {
    let mut p = s.split(['-', '_']);
    let lang = p.next().unwrap_or("").to_ascii_lowercase();
    let ok = (2..=3).contains(&lang.len()) && lang.bytes().all(|b| b.is_ascii_alphabetic());
    let mut region = Value::Null;
    for x in p {
        if x.eq_ignore_ascii_case("hant") { region = "TW".into(); }
        if x.len() == 2 && x.bytes().all(|b| b.is_ascii_alphabetic()) { region = x.to_ascii_uppercase().into(); }
    }
    if ok { (lang, region) } else { ("en".into(), Value::Null) }
}
pub(crate) fn rtl_lang(l: &str) -> bool { matches!(l, "ar" | "he" | "fa" | "ur" | "ps" | "yi" | "ug" | "sd" | "ckb" | "dv") }
/// Language and direction of one piece of text: an Arabic paragraph reads right to left in an English document, and the
/// same Chinese character has a different shape in Japanese.
fn speak(node: &mut Value, text: &str, doc: &str) {
    let has = |a: u32, b: u32| text.chars().any(|c| (a..=b).contains(&(c as u32)));
    let strong = text.chars().find(|c| c.is_alphabetic());
    let rtl = strong.map(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff));
    let (dl, dr) = tag(doc);
    let (lang, region) = if has(0x3040, 0x30ff) { ("ja".into(), Value::Null) }
        else if has(0xac00, 0xd7a3) { ("ko".into(), Value::Null) }
        else if rtl == Some(true) && !rtl_lang(&dl) { (if has(0x590, 0x5ff) { "he" } else { "ar" }.into(), Value::Null) }
        else { (dl.clone(), dr) };
    node["rtl"] = rtl.unwrap_or(rtl_lang(&dl)).into();
    node["lang"] = lang.into();
    node["region"] = region;
}

/// Six hex digits, or nothing.
fn hex(c: Option<&str>) -> Option<String> {
    let c = c?.trim();
    if let Some(h) = c.strip_prefix('#') {
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        return match h.len() { 6 => Some(format!("#{h}")), 8 => Some(format!("#{}", &h[..6])), 3 => Some(h.chars().fold("#".into(), |mut a, c| { a.push(c); a.push(c); a })), _ => None };
    }
    let v: Vec<u8> = c.strip_prefix("rgb(")?.strip_suffix(')')?.split(',').filter_map(|n| n.trim().parse().ok()).collect();
    (v.len() == 3).then(|| format!("#{:02x}{:02x}{:02x}", v[0], v[1], v[2]))
}
/// Dark enough to read on white (4.5:1), whatever the brand says.
pub(crate) fn accent(c: Option<&str>) -> String {
    let h = hex(c).unwrap_or_else(|| "#1f3a5f".into());
    let mut v: Vec<f64> = (1..7).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0) as f64 / 255.0).collect();
    let lum = |v: &[f64]| { let f = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }; 0.2126 * f(v[0]) + 0.7152 * f(v[1]) + 0.0722 * f(v[2]) };
    while 1.05 / (lum(&v) + 0.05) < 4.5 { v.iter_mut().for_each(|c| *c *= 0.93); }
    format!("#{:02x}{:02x}{:02x}", (v[0] * 255.0) as u8, (v[1] * 255.0) as u8, (v[2] * 255.0) as u8)
}

// --- Rich content -------------------------------------------------------------------------------------------------------
struct Walk<'a> { doc: &'a Doc, files: Files, quote_shown: bool, images: Map<String, Value> }
impl Walk<'_> {
    fn image(&mut self, a: &Value) -> Result<Value> {
        let src = a["src"].as_str().unwrap_or("");
        let alt = ["alt", "title"].iter().find_map(|k| a[*k].as_str().filter(|s| !s.is_empty())).unwrap_or("");
        let mut n = json!({"t": "image", "key": null, "src": src, "alt": if alt.is_empty() { "Image" } else { alt }, "align": align(a).unwrap_or("start"), "w": 0});
        if let Some(b) = self.doc.images.get(src) {
            if !self.images.contains_key(src) { let (key, w, _) = self.files.add(b)?; self.images.insert(src.into(), json!([key, w])); }
            n["key"] = self.images[src][0].clone();
            n["w"] = a["width"].as_f64().or_else(|| a["width"].as_str().and_then(|s| s.trim_end_matches("px").parse().ok())).filter(|w| (1.0..=5000.0).contains(w)).map(Value::from).unwrap_or(self.images[src][1].clone());
        }
        Ok(n)
    }
    fn inline(&mut self, v: &Value, out: &mut Vec<Value>, text: &mut String, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH { return input("The document is nested too deeply"); }
        let a = &v["attrs"];
        match v["type"].as_str().unwrap_or("") {
            "text" => {
                let s = v["text"].as_str().unwrap_or("");
                text.push_str(s);
                let mut n = json!({"t": "text", "s": s});
                for m in v["marks"].as_array().into_iter().flatten() {
                    let a = &m["attrs"];
                    match m["type"].as_str().unwrap_or("") {
                        "bold" => n["b"] = true.into(), "italic" => n["i"] = true.into(), "strike" => n["x"] = true.into(), "underline" => n["u"] = true.into(),
                        "code" => n["code"] = true.into(), "subscript" => n["sub"] = true.into(), "superscript" => n["sup"] = true.into(),
                        "highlight" => n["hl"] = hex(a["color"].as_str()).unwrap_or_else(|| "#fff3b0".into()).into(),
                        "textStyle" => if let Some(c) = hex(a["color"].as_str()) { n["color"] = c.into() },
                        // A path on the site leads nowhere on paper.
                        "link" => if let Some(h) = a["href"].as_str().filter(|h| url::Url::parse(h).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto" | "tel"))) { n["href"] = h.into() },
                        _ => {}
                    }
                }
                out.push(n);
            }
            "hardBreak" => out.push(json!({"t": "br"})),
            "mention" => { let s = format!("@{}", a["label"].as_str().unwrap_or("")); text.push_str(&s); out.push(json!({"t": "text", "s": s, "b": true})); }
            "emoji" => { let s = a["name"].as_str().unwrap_or(""); let s = if s.is_ascii() { format!(":{s}:") } else { s.into() }; out.push(json!({"t": "text", "s": s})); }
            "image" => { let n = self.image(a)?; out.push(n); }
            "field" => out.push(field(a)),
            _ => for c in v["content"].as_array().into_iter().flatten() { self.inline(c, out, text, depth + 1)?; },
        }
        Ok(())
    }
    fn blocks(&mut self, v: &Value, depth: usize) -> Result<Vec<Value>> {
        let mut out = vec![];
        for c in v["content"].as_array().into_iter().flatten() { if let Some(b) = self.block(c, depth + 1)? { out.push(b); } }
        Ok(out)
    }
    fn block(&mut self, v: &Value, depth: usize) -> Result<Option<Value>> {
        if depth > MAX_DEPTH { return input("The document is nested too deeply"); }
        let a = &v["attrs"];
        let ty = v["type"].as_str().unwrap_or("");
        Ok(Some(match ty {
            "paragraph" | "heading" => {
                let (mut c, mut text) = (vec![], String::new());
                for n in v["content"].as_array().into_iter().flatten() { self.inline(n, &mut c, &mut text, depth + 1)?; }
                let mut n = if ty == "heading" { json!({"t": "h", "level": a["level"].as_u64().unwrap_or(1).clamp(1, 6), "c": c}) } else { json!({"t": "p", "c": c}) };
                if let Some(x) = align(a) { n["align"] = x.into(); }
                speak(&mut n, &text, &self.doc.language);
                n
            }
            "bulletList" | "orderedList" => {
                let mut items = vec![];
                for i in v["content"].as_array().into_iter().flatten() { items.push(json!({"c": self.blocks(i, depth + 1)?})); }
                if items.is_empty() { return Ok(None); }
                if ty == "bulletList" { json!({"t": "ul", "c": items}) } else { json!({"t": "ol", "start": a["start"].as_u64().unwrap_or(1).min(1_000_000), "c": items}) }
            }
            "taskList" => {
                let mut items = vec![];
                for i in v["content"].as_array().into_iter().flatten() { items.push(json!({"on": i["attrs"]["checked"] == true, "c": self.blocks(i, depth + 1)?})); }
                json!({"t": "todo", "c": items})
            }
            "blockquote" => json!({"t": "quote", "c": self.blocks(v, depth)?}),
            "callout" => {
                let tone = match ["variant", "kind"].iter().find_map(|k| a[*k].as_str()).unwrap_or("info") { "warning" | "warn" | "caution" => "warning", "danger" | "error" => "danger", "success" | "tip" => "success", _ => "info" };
                json!({"t": "note", "tone": tone, "c": self.blocks(v, depth)?})
            }
            "codeBlock" => { let mut s = String::new(); for c in v["content"].as_array().into_iter().flatten() { s.push_str(c["text"].as_str().unwrap_or("")); } json!({"t": "code", "s": s}) }
            "horizontalRule" => json!({"t": "hr"}),
            "pageBreak" => json!({"t": "break"}),
            "image" => self.image(a)?,
            "table" => return self.table(v, depth),
            "quoteTable" => { if self.doc.quote.is_none() { return Ok(None); } self.quote_shown = true; json!({"t": "quoteTable"}) }
            "field" => field(a),
            "text" | "hardBreak" | "mention" | "emoji" => { let (mut c, mut t) = (vec![], String::new()); self.inline(v, &mut c, &mut t, depth)?; let mut n = json!({"t": "p", "c": c}); speak(&mut n, &t, &self.doc.language); n }
            // A block we don't know still has words in it; losing them silently would change what people sign.
            _ if v["content"].is_array() => json!({"t": "note", "tone": "info", "c": self.blocks(v, depth)?}),
            _ => return input(format!("The document contains something that can't be printed: {}", ty.chars().take(40).collect::<String>())),
        }))
    }
    /// Spans that overlap or run past the edge would stop the layout, so cells are placed on a grid here first.
    fn table(&mut self, v: &Value, depth: usize) -> Result<Option<Value>> {
        let src: Vec<&Value> = v["content"].as_array().into_iter().flatten().filter(|r| r["type"] == "tableRow").collect();
        let mut taken: Vec<Vec<bool>> = vec![vec![]; src.len()];
        let mut rows = vec![]; let mut widths: Vec<f64> = vec![];
        for (y, r) in src.iter().enumerate() {
            let mut cells = vec![]; let mut x = 0;
            for c in r["content"].as_array().into_iter().flatten() {
                while taken[y].get(x) == Some(&true) { x += 1; }
                let span = |k: &str| c["attrs"][k].as_u64().unwrap_or(1).clamp(1, 60) as usize;
                let (mut w, h) = (span("colspan"), span("rowspan").min(src.len() - y));
                if let Some(free) = (1..w).find(|i| taken[y].get(x + i) == Some(&true)) { w = free; }
                if x + w > 60 { return input("A table can have up to 60 columns"); }
                for line in taken.iter_mut().skip(y).take(h) { if line.len() < x + w { line.resize(x + w, false); } line[x..x + w].fill(true); }
                if widths.len() < x + w { widths.resize(x + w, 0.0); }
                if let Some(cw) = c["attrs"]["colwidth"].as_array() { for (i, v) in cw.iter().take(w).enumerate() { if let Some(v) = v.as_f64().filter(|v| *v > 0.0 && *v < 1e5) { widths[x + i] = v; } } }
                cells.push(json!({"cols": w, "rows": h, "head": c["type"] == "tableHeader", "c": self.blocks(c, depth + 1)?}));
                x += w;
            }
            rows.push(cells);
        }
        if widths.is_empty() { return Ok(None); }
        // Columns without a width share evenly with those that have one.
        let known: Vec<f64> = widths.iter().copied().filter(|w| *w > 0.0).collect();
        let mean = if known.is_empty() { 1.0 } else { known.iter().sum::<f64>() / known.len() as f64 };
        for w in &mut widths { if *w == 0.0 { *w = mean; } }
        // Short rows are filled, or the next row's cells would slide up.
        for (y, cells) in rows.iter_mut().enumerate() { for x in 0..widths.len() { if taken[y].get(x) != Some(&true) { cells.push(json!({"cols": 1, "rows": 1, "head": false, "c": []})); } } }
        let head = rows.len() > 1 && !rows[0].is_empty() && rows[0].iter().all(|c| c["head"] == true && c["rows"] == 1);
        Ok(Some(json!({"t": "table", "widths": widths, "head": head, "rows": rows})))
    }
}
fn align(a: &Value) -> Option<&'static str> { ["textAlign", "align"].iter().find_map(|k| a[*k].as_str()).and_then(|x| ["left", "center", "right", "justify"].into_iter().find(|k| *k == x)) }
fn field(a: &Value) -> Value { json!({"t": "field", "id": a["id"].as_str().unwrap_or(""), "kind": a["kind"].as_str().unwrap_or("text"), "label": a["label"].as_str().unwrap_or("")}) }

// --- Documents ----------------------------------------------------------------------------------------------------------
fn paper(p: Paper) -> &'static str { match p { Paper::A4 => "a4", Paper::Letter => "us-letter" } }
pub(crate) fn base(mode: &str, title: &str, language: &str, p: Paper, brand: &Brand, files: &mut Files) -> Result<Value> {
    let (lang, region) = tag(language);
    let words: Map<String, Value> = ["item", "quantity", "unit_price", "discount", "tax", "amount", "subtotal", "total", "optional", "chosen", "not_chosen", "notes", "page", "certificate", "intro", "people", "events", "limits"]
        .into_iter().map(|k| (k.to_string(), label(language, k).into())).collect();
    Ok(json!({"mode": mode, "title": title, "lang": lang, "region": region, "paper": paper(p), "accent": accent(brand.color.as_deref()), "brand": brand.name, "logo": files.logo(brand)?, "words": words, "watermark": null, "footer": ""}))
}

/// The same input always gives the same bytes: there is no clock or random number in here.
pub fn render(doc: &Doc, brand: &Brand) -> Result<Rendered> {
    if doc.content.to_string().len() > MAX_CONTENT { return Err(Error::TooLarge("the text is longer than 2 MB")); }
    if doc.quote.as_ref().is_some_and(|q| q.lines.len() > 5_000) { return Err(Error::TooLarge("the quote has more than 5,000 lines")); }
    let mut files = Files::default();
    let mut data = base("agreement", &doc.title, &doc.language, doc.paper, brand, &mut files)?;
    let mut walk = Walk { doc, files, quote_shown: false, images: Map::new() };
    let mut content = walk.blocks(&doc.content, 0)?;
    if doc.quote.is_some() && !walk.quote_shown { content.push(json!({"t": "quoteTable"})); }
    data["content"] = content.into();
    data["quote"] = serde_json::to_value(&doc.quote).map_err(|e| Error::Render(e.to_string()))?;
    data["subtitle"] = json!(doc.subtitle);
    data["watermark"] = json!(doc.watermark);
    data["footer"] = json!(doc.footer.as_deref().unwrap_or(&doc.title));
    compile(data, walk.files, true)
}

/// One rich text as simple blocks, without pictures.
pub(crate) fn words(content: &Value) -> Result<Vec<Value>> {
    if content.to_string().len() > MAX_CONTENT { return Err(Error::TooLarge("the text is longer than 2 MB")); }
    let doc = Doc::default(); Walk { doc: &doc, files: Files::default(), quote_shown: true, images: Map::new() }.blocks(content, 0)
}
/// The texts above and below the lines as simple blocks, with their pictures.
pub(crate) fn bill_blocks(b: &Bill) -> Result<(Vec<Value>, Vec<Value>, Files)> {
    if b.before.to_string().len() + b.after.to_string().len() > MAX_CONTENT { return Err(Error::TooLarge("the text is longer than 2 MB")); }
    let rows = b.lines.rows.len() + b.annexes.iter().map(|a| a.rows.len()).sum::<usize>();
    if rows > 20_000 { return Err(Error::TooLarge("more than 20,000 lines")); }
    for t in std::iter::once(&b.lines).chain(&b.annexes) { if t.columns.len() < 2 || t.rows.iter().any(|r| r.cells.len() != t.columns.len()) { return Err(Error::Render("a table with uneven rows".into())); } }
    let doc = Doc { language: b.language.clone(), images: b.images.clone(), ..Default::default() };
    let mut walk = Walk { doc: &doc, files: Files::default(), quote_shown: false, images: Map::new() };
    let (before, after) = (walk.blocks(&b.before, 0)?, walk.blocks(&b.after, 0)?);
    Ok((before, after, walk.files))
}
/// An invoice, quote or other business document as a PDF.
pub fn bill(b: &Bill, brand: &Brand) -> Result<Vec<u8>> {
    let (before, after, mut files) = bill_blocks(b)?;
    let mut data = base("bill", &b.heading, &b.language, b.paper, brand, &mut files)?;
    let code = match &b.code { Some((t, p)) => json!({"text": t, "key": files.add(p)?.0}), None => Value::Null };
    data["watermark"] = json!(b.watermark);
    data["footer"] = json!(b.footer.as_deref().unwrap_or(&b.heading));
    data["bill"] = json!({"layout": b.layout, "size": if b.size > 0.0 { b.size.clamp(8.0, 13.0) } else { 10.0 }, "show_logo": b.show_logo && brand.logo.is_some(), "heading": b.heading, "state": b.state, "from": b.from, "to": b.to, "facts": b.facts,
        "title": b.title, "intro": b.intro, "before": before, "after": after, "lines": b.lines, "sums": b.sums, "notes": b.notes, "code": code, "annexes": b.annexes});
    Ok(compile(data, files, true)?.pdf)
}

/// Isolated, so its parts keep their order inside Arabic and Hebrew.
fn when(t: DateTime<Utc>) -> String { t.format("\u{2066}%Y-%m-%d %H:%M:%S UTC\u{2069}").to_string() }
fn mark(m: &SignatureMark, name: &str, files: &mut Files) -> Result<Value> {
    Ok(match m { SignatureMark::Typed(t) => json!({"kind": "typed", "text": t}), SignatureMark::Image(b) => json!({"kind": "image", "key": files.add(b)?.0, "alt": name}) })
}
/// Evidence as pages.
pub fn certificate(c: &Certificate, brand: &Brand) -> Result<Vec<u8>> {
    if c.events.len() > 20_000 || c.people.len() > 1_000 { return Err(Error::TooLarge("too many events")); }
    let l = |k: &str| label(&c.language, k);
    let mut files = Files::default();
    let mut data = base("certificate", &format!("{} – {}", l("certificate"), c.title), &c.language, c.paper, brand, &mut files)?;
    let level = match (c.level.as_str(), &c.provider) {
        // Only a provider can declare more, and then in its name.
        ("advanced", Some(p)) => l("level_advanced").replace("{provider}", p),
        ("qualified", Some(p)) => l("level_qualified").replace("{provider}", p),
        ("advanced" | "qualified", None) => return input("A stronger signature level needs the provider that declares it"),
        _ => l("level_simple"),
    };
    let mut facts = vec![json!([l("agreement"), c.title, false]), json!([l("number"), c.number, false]), json!([l("identifier"), c.agreement_id, true])];
    if let Some(t) = c.completed_at { facts.push(json!([l("completed"), when(t), false])); }
    facts.push(json!([l("level"), level, false]));
    facts.push(json!([l("content_hash"), c.content_hash, true]));
    if let Some(h) = &c.file_hash { facts.push(json!([l("file_hash"), h, true])); }
    facts.push(json!([l("evidence_hash"), c.evidence_hash, true]));
    data["facts"] = facts.into();
    let mut people = vec![];
    for p in &c.people {
        let known = |k: &str| if k.is_empty() { None } else { Some(l(k)) };
        let method = format!("auth_{}", p.auth);
        let method = if l(&method) == method { p.auth.clone() } else { l(&method) };
        let proves = format!("proves_{}", p.auth);
        let signed = p.signed_at.is_some();
        let rows = [("role", known(&p.role)), ("email", p.email.clone()), ("checked_by", Some(method).filter(|m| !m.is_empty())), ("meaning", p.meaning.as_deref().and_then(known)),
            ("sent", p.sent_at.map(when)), ("viewed", p.viewed_at.map(when)), ("signed", p.signed_at.map(when)), ("consent", p.consent.clone()),
            ("ip", p.ip.clone().or_else(|| signed.then(|| l("not_kept")))), ("device", p.agent.clone())];
        people.push(json!({
            "name": p.name, "mark": p.mark.as_ref().map(|m| mark(m, &p.name, &mut files)).transpose()?,
            "facts": rows.into_iter().filter_map(|(k, v)| v.map(|v| json!([l(k), v, false]))).collect::<Vec<_>>(),
            "proves": if signed && l(&proves) != proves { json!(l(&proves)) } else { Value::Null },
        }));
    }
    data["people"] = people.into();
    data["events"] = c.events.iter().map(|e| json!({"at": when(e.at), "text": e.text, "hash": e.hash.chars().take(16).collect::<String>()})).collect();
    data["notes"] = json!(c.notes);
    data["footer"] = format!("{} · {}", c.number, c.title).into();
    Ok(compile(data, files, true)?.pdf)
}

/// Transparent sheets with only the marks on them, one per page asked for. Sizes and places in points.
pub(crate) struct Sheet<'a> { pub w: f64, pub h: f64, pub marks: Vec<(&'a crate::Mark, [f64; 4])> }
pub(crate) fn sheets(sheets: &[Sheet]) -> Result<Vec<u8>> {
    let mut files = Files::default();
    let mut data = base("overlay", "", "en", Paper::A4, &Brand::default(), &mut files)?;
    let mut pages = vec![];
    for s in sheets {
        let mut marks = vec![];
        for (m, [x, y, w, h]) in &s.marks {
            let lang = m.language.as_deref().unwrap_or("en");
            let (mut v, text) = match &m.ink {
                Ink::Empty => continue,
                Ink::Text(t) => (json!({"kind": "text", "text": t, "tall": t.contains('\n') || *h > 40.0}), t.clone()),
                Ink::Check(on) => (json!({"kind": "check", "on": on}), String::new()),
                Ink::Image(b) => (json!({"kind": "image", "key": files.add(b)?.0}), String::new()),
                Ink::Signature(Signature { mark: sm, name, at, meaning }) => (json!({"kind": "signature", "mark": mark(sm, name, &mut files)?, "name": name, "at": at, "meaning": label(lang, meaning)}), name.clone()),
            };
            for (k, n) in [("x", x), ("y", y), ("w", w), ("h", h)] { v[k] = (*n).into(); }
            speak(&mut v, &text, lang);
            marks.push(v);
        }
        pages.push(json!({"w": s.w, "h": s.h, "marks": marks}));
    }
    data["pages"] = pages.into();
    Ok(compile(data, files, false)?.pdf)
}
