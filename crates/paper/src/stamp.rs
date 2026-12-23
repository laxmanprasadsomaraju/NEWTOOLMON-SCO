//! Puts marks on existing pages. Each page's marks are laid out as one transparent sheet (so any script works) and laid on
//! top; what was there stays byte for byte.
use crate::pdf::{Copier, Dict, Lexer, Obj, PageBox, Pdf, Update, dict, name, page_boxes, signature_fields};
use crate::render::{Sheet, sheets};
use crate::{Error, Ink, Mark, Result, input};
use std::collections::BTreeMap;

/// Writes `marks` onto `pdf` by adding to the end of the file. On a file that already carries a signature the marks become
/// locked annotations instead of page content, so the earlier signature keeps holding for its part of the file. Checkers
/// show such an addition as a change made later, and strict ones dislike it: when it can be done, put all marks on first
/// and seal afterwards.
pub fn overlay(pdf: &[u8], marks: &[Mark]) -> Result<Vec<u8>> {
    let pdf = Pdf::open(pdf)?;
    if pdf.trailer.contains_key(b"Encrypt".as_slice()) { return Err(Error::Encrypted); }
    let signed = !signature_fields(&pdf)?.is_empty();
    // Rewriting a broken index is fine for a plain file, but would leave a signature nobody can check.
    if signed && pdf.repaired { return Err(Error::Signed); }
    // The first signer may have allowed nothing more than filling in and signing.
    if signed && crate::seal::certified(&pdf)?.is_some_and(|p| p < 3) { return Err(Error::Signed); }
    let pages = page_boxes(&pdf)?;
    let mut by_page: BTreeMap<usize, Vec<&Mark>> = BTreeMap::new();
    for m in marks {
        if m.page == 0 || m.page as usize > pages.len() { return input(format!("There is no page {}", m.page)); }
        if ![m.x, m.y, m.w, m.h].iter().all(|v| v.is_finite() && (-0.001..=1.001).contains(v)) || m.x + m.w > 1.01 || m.y + m.h > 1.01 { return input("A field lies outside the page"); }
        if !matches!(m.ink, Ink::Empty) && m.w > 0.0 && m.h > 0.0 { by_page.entry(m.page as usize - 1).or_default().push(m); }
    }
    if by_page.is_empty() { return Ok(pdf.data.to_vec()); }
    let laid: Vec<Sheet> = by_page.iter().map(|(p, ms)| { let (w, h) = pages[*p].size(); Sheet { w, h, marks: ms.iter().map(|m| (*m, [m.x * w, m.y * h, m.w * w, m.h * h])).collect() } }).collect();
    let ink = sheets(&laid)?;
    let ink = Pdf::open(&ink)?;
    let ink_pages = page_boxes(&ink)?;
    if ink_pages.len() != by_page.len() { return Err(Error::Render("a mark doesn't fit on its page".into())); }
    let mut up = Update::new(&pdf);
    let mut copy = Copier::new(&ink);
    for (i, sheet) in by_page.keys().zip(&ink_pages) {
        let page = &pages[*i];
        let form = form(&ink, sheet, page, &mut copy, &mut up)?;
        let d = if signed { annotate(&mut up, page, form)? } else { draw(&mut up, page, form)? };
        up.set(&page.at, Obj::Dict(d));
    }
    Ok(up.finish())
}

/// The sheet as a reusable drawing that lands on the page the way it is seen.
fn form(ink: &Pdf, sheet: &PageBox, page: &PageBox, copy: &mut Copier, up: &mut Update) -> Result<Obj> {
    let mut body = vec![];
    let c = ink.key(&sheet.dict, "Contents")?;
    let parts = match &*c { Obj::Arr(a) => a.iter().map(|x| ink.get(x)).collect::<Result<Vec<_>>>()?, _ => vec![c.clone()] };
    for p in parts { if let Obj::Stream(d, raw) = &*p { body.extend(ink.decode(d, raw)?); body.push(b'\n'); } }
    let (w, h) = page.size();
    let res = sheet.dict.get(b"Resources".as_slice()).cloned().unwrap_or(Obj::Dict(Dict::new()));
    let d = dict([("Type", name("XObject")), ("Subtype", name("Form")), ("BBox", Obj::Arr(vec![Obj::Int(0), Obj::Int(0), Obj::Real(w), Obj::Real(h)])),
        ("Matrix", Obj::Arr(page.matrix().iter().map(|v| Obj::Real(*v)).collect())), ("Resources", copy.copy(&res, up)?), ("Group", Obj::Dict(dict([("S", name("Transparency"))]))), ("Filter", name("FlateDecode"))]);
    Ok(up.add(Obj::Stream(d, pack(&body).into())))
}
fn pack(b: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
    let _ = e.write_all(b);
    e.finish().unwrap_or_default()
}
fn annotate(up: &mut Update, page: &PageBox, form: Obj) -> Result<Dict> {
    let mut d = up.get(&page.at)?.dict().cloned().unwrap_or_default();
    let mut list = match d.get(b"Annots".as_slice()) { Some(o) => up.get(o)?.arr().map(<[Obj]>::to_vec).unwrap_or_default(), None => vec![] };
    let rect = Obj::Arr(page.rect.iter().map(|v| Obj::Real(*v)).collect());
    // Print, read-only, locked, contents locked.
    let a = dict([("Type", name("Annot")), ("Subtype", name("Stamp")), ("Rect", rect), ("F", Obj::Int(4 | 64 | 128 | 512)), ("AP", Obj::Dict(dict([("N", form)]))), ("P", page.at.clone())]);
    list.push(up.add(Obj::Dict(a)));
    d.insert(b"Annots".to_vec(), Obj::Arr(list));
    Ok(d)
}
fn draw(up: &mut Update, page: &PageBox, form: Obj) -> Result<Dict> {
    let mut d = page.dict.clone();
    let mut res = match d.get(b"Resources".as_slice()) { Some(o) => up.get(o)?.dict().cloned().unwrap_or_default(), None => Dict::new() };
    let mut xs = match res.get(b"XObject".as_slice()) { Some(o) => up.get(o)?.dict().cloned().unwrap_or_default(), None => Dict::new() };
    let key = (0..).map(|i| format!("KsMark{i}")).find(|k| !xs.contains_key(k.as_bytes())).unwrap_or_default();
    xs.insert(key.clone().into_bytes(), form);
    res.insert(b"XObject".to_vec(), Obj::Dict(xs));
    d.insert(b"Resources".to_vec(), Obj::Dict(res));
    let old = match d.get(b"Contents".as_slice()) { Some(o @ Obj::Ref(..)) => match &*up.get(o)? { Obj::Arr(a) => a.clone(), Obj::Stream(..) => vec![o.clone()], _ => vec![] }, Some(Obj::Arr(a)) => a.clone(), _ => vec![] };
    let (under, over) = balance(up, &old);
    let plain = |s: String| Obj::Stream(Dict::new(), s.into_bytes().into());
    // The page's own drawing may leave the coordinates moved or clipped, by accident or on purpose; ours starts clean.
    let mut c = vec![up.add(plain("q ".repeat(under + 1)))];
    c.extend(old);
    c.push(up.add(plain(format!("\n{}Q q /{key} Do Q\n", "Q ".repeat(over)))));
    d.insert(b"Contents".to_vec(), Obj::Arr(c));
    Ok(d)
}
/// How many more times the page restores than it saved, and how many saves it leaves open.
fn balance(up: &Update, parts: &[Obj]) -> (usize, usize) {
    let mut body = vec![];
    for p in parts {
        match up.get(p).as_deref() { Ok(Obj::Stream(d, raw)) => match up.pdf.decode(d, raw) { Ok(b) => { body.extend(b); body.push(b'\n'); } Err(_) => return (0, 0) }, _ => return (0, 0) }
    }
    let mut lx = Lexer::new(&body, 0);
    let (mut now, mut low) = (0i64, 0i64);
    loop {
        lx.skip();
        let Some(b) = lx.peek() else { break };
        if matches!(b, b'/' | b'(' | b'<' | b'[') { if lx.object().is_err() { lx.pos += 1; } continue; }
        let at = lx.pos;
        match lx.word() {
            b"q" => now += 1,
            b"Q" => { now -= 1; low = low.min(now); }
            // Picture data can contain anything; carry on after its end.
            b"ID" => while lx.pos < body.len() && !(body[lx.pos..].starts_with(b"EI") && body[lx.pos - 1].is_ascii_whitespace() && body.get(lx.pos + 2).is_none_or(|b| b.is_ascii_whitespace())) { lx.pos += 1; },
            _ => if lx.pos == at { lx.pos += 1; },
        }
    }
    let cap = |n: i64| n.clamp(0, 10_000) as usize;
    (cap(-low), cap(now - low))
}
