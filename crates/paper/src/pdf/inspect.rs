//! What an uploaded file is: pages, form fields, and whether it is safe to write on.
use super::object::{Dict, Obj, text};
use super::read::Pdf;
use crate::{Error, FormField, PageInfo, PdfInfo, Result};
use std::collections::HashSet;
use std::rc::Rc;

const MAX_PAGES: usize = 5_000;
const MAX_FIELDS: usize = 10_000;

/// A page with what it inherits filled in.
pub(crate) struct PageBox { pub at: Obj, pub dict: Dict, pub rect: [f64; 4], pub rotation: u16 }
impl PageBox {
    /// Width and height as seen.
    pub fn size(&self) -> (f64, f64) { let [a, b, c, d] = self.rect; if self.rotation.is_multiple_of(180) { (c - a, d - b) } else { (d - b, c - a) } }
    /// Takes a point measured from the bottom left of the page as seen to the page's own coordinates.
    pub fn matrix(&self) -> [f64; 6] {
        let [x0, y0, x1, y1] = self.rect;
        match self.rotation { 90 => [0.0, 1.0, -1.0, 0.0, x1, y0], 180 => [-1.0, 0.0, 0.0, -1.0, x1, y1], 270 => [0.0, -1.0, 1.0, 0.0, x0, y1], _ => [1.0, 0.0, 0.0, 1.0, x0, y0] }
    }
    /// A rectangle in the page's coordinates as `[x, y, w, h]` fractions from the top left as seen.
    fn place(&self, r: [f64; 4]) -> [f64; 4] {
        let [x0, y0, x1, y1] = self.rect; let (w, h) = self.size();
        let see = |x: f64, y: f64| match self.rotation { 90 => (y - y0, x1 - x), 180 => (x1 - x, y1 - y), 270 => (y1 - y, x - x0), _ => (x - x0, y - y0) };
        let ((ax, ay), (bx, by)) = (see(r[0], r[1]), see(r[2], r[3]));
        [ax.min(bx) / w, 1.0 - ay.max(by) / h, (ax - bx).abs() / w, (ay - by).abs() / h]
    }
}
fn rect(pdf: &Pdf, o: &Obj) -> Option<[f64; 4]> {
    let o = pdf.get(o).ok()?; let a = o.arr()?;
    let v: Vec<f64> = a.iter().filter_map(|x| pdf.get(x).ok()?.num()).filter(|x| x.abs() < 1e7).collect();
    let [a, b, c, d] = v[..] else { return None };
    Some([a.min(c), b.min(d), a.max(c), b.max(d)])
}

pub(crate) fn page_boxes(pdf: &Pdf) -> Result<Vec<PageBox>> {
    const INHERIT: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];
    let root = pdf.catalog()?;
    let mut out = vec![]; let mut seen = HashSet::new();
    let mut todo: Vec<(Obj, Rc<Dict>, usize)> = vec![(root.get(b"Pages".as_slice()).cloned().unwrap_or(Obj::Null), Rc::new(Dict::new()), 0)];
    while let Some((at, above, depth)) = todo.pop() {
        pdf.tick()?;
        if depth > 64 { return Err(Error::Malformed("its pages are nested too deeply")); }
        if let Obj::Ref(n, _) = at && !seen.insert(n) { return Err(Error::Malformed("its pages go round in circles")); }
        let o = pdf.get(&at)?;
        let Some(d) = o.dict() else { continue };
        let mut have = (*above).clone();
        for k in INHERIT { if let Some(v) = d.get(k) { have.insert(k.to_vec(), v.clone()); } }
        let kids = pdf.key(d, "Kids")?;
        if let Some(kids) = kids.arr() {
            let have = Rc::new(have);
            if todo.len() + kids.len() > 100_000 { return Err(Error::TooLarge("more than 5,000 pages")); }
            for k in kids.iter().rev() { todo.push((k.clone(), have.clone(), depth + 1)); }
            continue;
        }
        if out.len() >= MAX_PAGES { return Err(Error::TooLarge("more than 5,000 pages")); }
        let mut d = d.clone(); d.extend(have);
        let sane = |r: &[f64; 4]| r[2] - r[0] >= 1.0 && r[3] - r[1] >= 1.0;
        let media = d.get(b"MediaBox".as_slice()).and_then(|o| rect(pdf, o)).filter(sane).unwrap_or([0.0, 0.0, 612.0, 792.0]);
        // The part of the crop box inside the page is what people see.
        let crop = d.get(b"CropBox".as_slice()).and_then(|o| rect(pdf, o)).map(|c| [c[0].max(media[0]), c[1].max(media[1]), c[2].min(media[2]), c[3].min(media[3])]).filter(sane).unwrap_or(media);
        let rotation = pdf.key(&d, "Rotate")?.num().unwrap_or(0.0) as i64;
        out.push(PageBox { at, dict: d, rect: crop, rotation: if rotation % 90 == 0 { rotation.rem_euclid(360) as u16 } else { 0 } });
    }
    if out.is_empty() { return Err(Error::Malformed("it has no pages")); }
    Ok(out)
}

/// Every end field of the form with what it inherits: full name, dictionary, own object.
pub(crate) fn form_fields(pdf: &Pdf) -> Result<Vec<(String, Dict, Obj)>> {
    let root = pdf.catalog()?;
    let form = pdf.key(&root, "AcroForm")?;
    let Some(form) = form.dict() else { return Ok(vec![]) };
    let top = pdf.key(form, "Fields")?;
    let mut out = vec![]; let mut seen = HashSet::new();
    let mut todo: Vec<(Obj, String, Dict, usize)> = top.arr().unwrap_or(&[]).iter().rev().map(|o| (o.clone(), String::new(), Dict::new(), 0)).collect();
    while let Some((at, prefix, above, depth)) = todo.pop() {
        pdf.tick()?;
        if let Obj::Ref(n, _) = at && !seen.insert(n) { continue; }
        if depth > 32 || out.len() > MAX_FIELDS || todo.len() > 100_000 { return Err(Error::TooLarge("it has too many form fields")); }
        let o = pdf.get(&at)?; let Some(d) = o.dict() else { continue };
        let mut full = above; full.extend(d.iter().filter(|(k, _)| k.as_slice() != b"Kids" && k.as_slice() != b"Parent").map(|(k, v)| (k.clone(), v.clone())));
        let part = pdf.key(d, "T")?.str().map(text);
        let nm = match (&part, prefix.is_empty()) { (Some(p), true) => p.clone(), (Some(p), false) => format!("{prefix}.{p}"), (None, _) => prefix };
        let kids = pdf.key(d, "Kids")?;
        match kids.arr().filter(|k| !k.is_empty()) {
            Some(kids) => for k in kids.iter().rev() { todo.push((k.clone(), nm.clone(), full.clone(), depth + 1)); },
            None => out.push((nm, full, at)),
        }
    }
    Ok(out)
}
/// Name and signature dictionary of every signed signature field, with the reference to the dictionary.
pub(crate) fn signature_fields(pdf: &Pdf) -> Result<Vec<(String, Dict)>> {
    let mut out = vec![];
    for (n, d, _) in form_fields(pdf)? {
        if pdf.key(&d, "FT")?.is_name("Sig") && let Some(v) = pdf.key(&d, "V")?.dict() { out.push((n, v.clone())); }
    }
    Ok(out)
}

/// Jumping to a page and opening a web address are fine, and so is what follows them if it is no more than that. Anything else does something.
fn harmless(pdf: &Pdf, action: &Obj) -> Result<bool> {
    let mut todo = vec![action.clone()]; let mut left = 100;
    while let Some(o) = todo.pop() {
        if left == 0 { return Ok(false); } left -= 1;
        let o = pdf.get(&o)?;
        // A list here is a place in the file, except under "Next", where it is taken apart below.
        let Some(d) = o.dict() else { continue };
        let kind = pdf.key(d, "S")?;
        let fine = if kind.is_name("URI") {
            // Readers skip spaces and line breaks in front of an address and inside its scheme.
            let u: Vec<u8> = pdf.key(d, "URI")?.str().unwrap_or_default().iter().filter(|b| **b > 32).map(u8::to_ascii_lowercase).collect();
            !["javascript:", "data:", "vbscript:", "file:"].iter().any(|s| u.starts_with(s.as_bytes()))
        } else { kind.is_name("GoTo") || kind.is_name("Named") };
        if !fine { return Ok(false); }
        let next = pdf.key(d, "Next")?; match &*next { Obj::Arr(a) => todo.extend(a.iter().cloned()), Obj::Null => {} o => todo.push(o.clone()) }
    }
    Ok(true)
}
/// Whether the file does something by itself or when clicked: scripts, starting programs, sending what was filled in, films and sounds,
/// or a form of the kind that is drawn by a program (XFA). Such a file can look different later from what was signed.
fn acts(pdf: &Pdf, root: &Dict, pages: &[PageBox]) -> Result<bool> {
    let has = |d: &Dict, k: &str| -> Result<bool> { Ok(!matches!(&*pdf.key(d, k)?, Obj::Null)) };
    if has(root, "AA")? || !harmless(pdf, root.get(b"OpenAction".as_slice()).unwrap_or(&Obj::Null))? { return Ok(true); }
    if let Some(n) = pdf.key(root, "Names")?.dict() && has(n, "JavaScript")? { return Ok(true); }
    if let Some(f) = pdf.key(root, "AcroForm")?.dict() && has(f, "XFA")? { return Ok(true); }
    let does = |d: &Dict| -> Result<bool> { Ok(has(d, "AA")? || !harmless(pdf, d.get(b"A".as_slice()).unwrap_or(&Obj::Null))?) };
    for p in pages {
        if has(&p.dict, "AA")? { return Ok(true); }
        for a in pdf.key(&p.dict, "Annots")?.arr().unwrap_or(&[]) {
            pdf.tick()?; let a = pdf.get(a)?; let Some(d) = a.dict() else { continue }; let kind = pdf.key(d, "Subtype")?;
            if does(d)? || ["RichMedia", "Screen", "Movie", "Sound", "3D"].iter().any(|k| kind.is_name(k)) { return Ok(true); }
        }
    }
    // Fields hand their actions down to their parts, and a field needn't be on a page.
    for (_, d, _) in form_fields(pdf)? { if does(&d)? { return Ok(true); } }
    // Bookmarks can carry actions too.
    let mut todo = vec![pdf.key(root, "Outlines")?.dict().and_then(|d| d.get(b"First".as_slice())).cloned().unwrap_or(Obj::Null)]; let mut seen = HashSet::new();
    while let Some(o) = todo.pop() {
        pdf.tick()?; if let Obj::Ref(n, _) = o && !seen.insert(n) { continue; }
        if seen.len() > 100_000 { return Err(Error::TooLarge("it has too many bookmarks")); }
        let o = pdf.get(&o)?; let Some(d) = o.dict() else { continue }; if does(d)? { return Ok(true); }
        // Only what is a reference: something written out in full can't go round in circles, but it isn't allowed here either.
        for k in ["First", "Next"] { if let Some(r @ Obj::Ref(..)) = d.get(k.as_bytes()) { todo.push(r.clone()); } }
    }
    Ok(false)
}

/// Reads a file somebody uploaded. Broken ones are refused; an encrypted one is reported, not opened.
pub fn inspect(pdf: &[u8]) -> Result<PdfInfo> {
    let pdf = Pdf::open(pdf)?;
    if pdf.trailer.contains_key(b"Encrypt".as_slice()) { return Ok(PdfInfo { encrypted: true, ..Default::default() }); }
    let pages = page_boxes(&pdf)?;
    let root = pdf.catalog()?;
    let active = acts(&pdf, &root, &pages)?;
    let mut info = PdfInfo { active, ..Default::default() };
    let mut widget_page = std::collections::HashMap::new();
    for (i, p) in pages.iter().enumerate() {
        let (w, h) = p.size();
        info.pages.push(PageInfo { w, h, rotation: p.rotation });
        for a in pdf.key(&p.dict, "Annots")?.arr().unwrap_or(&[]) { if let Obj::Ref(n, _) = a { widget_page.insert(*n, i); } }
    }
    for (name, d, at) in form_fields(&pdf)? {
        let flags = pdf.key(&d, "Ff")?.int().unwrap_or(0);
        let kind = match &*pdf.key(&d, "FT")? {
            Obj::Name(n) => match n.as_slice() { b"Tx" => "text", b"Ch" => "select", b"Sig" => "signature", b"Btn" if flags & 1 << 16 != 0 => "button", b"Btn" if flags & 1 << 15 != 0 => "radio", b"Btn" => "checkbox", _ => continue },
            _ => continue,
        };
        let v = pdf.key(&d, "V")?;
        if kind == "signature" && v.dict().is_some() { info.signed = true; }
        let Obj::Ref(n, _) = at else { continue };
        let (Some(i), Some(r)) = (widget_page.get(&n), d.get(b"Rect".as_slice()).and_then(|r| rect(&pdf, r))) else { continue };
        let [x, y, w, h] = pages[*i].place(r);
        let value = match &*v { Obj::Str(s) => Some(text(s)), Obj::Name(n) => Some(text(n)), _ => None };
        info.fields.push(FormField { name, kind: kind.into(), value, required: flags & 2 != 0, page: *i as u32 + 1, x, y, w, h });
    }
    Ok(info)
}
