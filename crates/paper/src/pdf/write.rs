//! Adds to a file without touching what is there.
use super::object::{Dict, Obj, dict, name};
use super::read::Pdf;
use crate::Result;
use std::collections::BTreeMap;
use std::io::Write;
use std::rc::Rc;

pub(crate) struct Update<'p, 'a> { pub pdf: &'p Pdf<'a>, objects: BTreeMap<u32, Obj>, next: u32, root: Obj }
impl<'p, 'a> Update<'p, 'a> {
    pub fn new(pdf: &'p Pdf<'a>) -> Self { Update { pdf, objects: BTreeMap::new(), next: pdf.next(), root: pdf.trailer.get(b"Root".as_slice()).cloned().unwrap_or(Obj::Null) } }
    pub fn add(&mut self, o: Obj) -> Obj { let r = self.reserve(); self.set(&r, o); r }
    pub fn reserve(&mut self) -> Obj { let n = self.next; self.next += 1; Obj::Ref(n, 0) }
    pub fn set(&mut self, r: &Obj, o: Obj) { if let Obj::Ref(n, _) = r { self.objects.insert(*n, o); } }
    /// The value as it will be, including changes made here.
    pub fn get(&self, o: &Obj) -> Result<Rc<Obj>> { match o { Obj::Ref(n, _) if self.objects.contains_key(n) => Ok(Rc::new(self.objects[n].clone())), o => self.pdf.get(o) } }
    pub fn catalog(&self) -> Result<Dict> { Ok(self.get(&self.root)?.dict().cloned().unwrap_or_default()) }
    pub fn set_catalog(&mut self, d: Dict) { if matches!(self.root, Obj::Ref(..)) { let r = self.root.clone(); self.set(&r, Obj::Dict(d)); } else { self.root = self.add(Obj::Dict(d)); } }

    pub fn finish(self) -> Vec<u8> { self.finish_with(|_, _| {}) }
    /// `seen(object number, offset of its body)` lets a signature find its own place in the file.
    pub fn finish_with(self, mut seen: impl FnMut(u32, usize)) -> Vec<u8> {
        let mut out = self.pdf.data.to_vec();
        if !out.ends_with(b"\n") { out.push(b'\n'); }
        let mut offs = vec![];
        let mut keep = Dict::new();
        for k in ["Info", "ID"] { if let Some(v) = self.pdf.trailer.get(k.as_bytes()) { keep.insert(k.into(), v.clone()); } }
        keep.insert(b"Root".to_vec(), self.root);
        // A file whose index couldn't be used gets a complete new one instead of a pointer to the broken one.
        let mut objects = self.objects;
        if self.pdf.repaired { for n in self.pdf.numbers() { if let Some(o) = self.pdf.get(&Obj::Ref(n, 0)).ok().filter(|_| !objects.contains_key(&n)) && !o.dict().and_then(|d| d.get(b"Type".as_slice())).is_some_and(|t| t.is_name("XRef") || t.is_name("ObjStm")) { objects.insert(n, (*o).clone()); } } }
        else { keep.insert(b"Prev".to_vec(), Obj::Int(self.pdf.start as i64)); }
        for (n, o) in &objects {
            offs.push((*n, out.len()));
            let _ = writeln!(out, "{n} 0 obj");
            seen(*n, out.len());
            write(o, &mut out);
            out.extend_from_slice(b"\nendobj\n");
        }
        let start = out.len();
        let mut size = self.next;
        if self.pdf.stream_xref && !self.pdf.repaired {
            offs.push((size, start));
            let me = size; size += 1;
            let mut rows = vec![]; let mut index = vec![];
            for run in runs(&offs) { index.extend([Obj::Int(run[0].0 as i64), Obj::Int(run.len() as i64)]); for (_, o) in run { rows.push(1u8); rows.extend_from_slice(&(*o as u64).to_be_bytes()); rows.extend_from_slice(&[0, 0]); } }
            keep.extend(dict([("Type", name("XRef")), ("Size", Obj::Int(size as i64)), ("W", Obj::Arr(vec![Obj::Int(1), Obj::Int(8), Obj::Int(2)])), ("Index", Obj::Arr(index))]));
            let _ = writeln!(out, "{me} 0 obj");
            write(&Obj::Stream(keep, rows.into()), &mut out);
            out.extend_from_slice(b"\nendobj\n");
        } else {
            out.extend_from_slice(b"xref\n");
            // A complete table has to begin with object 0.
            if self.pdf.repaired { out.extend_from_slice(b"0 1\n0000000000 65535 f\r\n"); }
            for run in runs(&offs) { let _ = writeln!(out, "{} {}", run[0].0, run.len()); for (_, o) in run { let _ = writeln!(out, "{o:010} 00000 n\r"); } }
            keep.insert(b"Size".to_vec(), Obj::Int(size as i64));
            out.extend_from_slice(b"trailer\n"); write(&Obj::Dict(keep), &mut out); out.push(b'\n');
        }
        let _ = writeln!(out, "startxref\n{start}\n%%EOF");
        out
    }
}
fn runs(offs: &[(u32, usize)]) -> Vec<&[(u32, usize)]> { offs.chunk_by(|a, b| b.0 == a.0 + 1).collect() }

pub(crate) fn write(o: &Obj, out: &mut Vec<u8>) {
    match o {
        Obj::Null => out.extend_from_slice(b"null"),
        Obj::Bool(b) => out.extend_from_slice(if *b { b"true" } else { b"false" }),
        Obj::Int(i) => { let _ = write!(out, "{i}"); }
        Obj::Real(r) => { let s = format!("{r:.5}"); let s = s.trim_end_matches('0').trim_end_matches('.'); out.extend_from_slice(if s.is_empty() || s == "-" || s == "-0" { b"0" } else { s.as_bytes() }); }
        Obj::Str(s) => { out.push(b'<'); for b in s { let _ = write!(out, "{b:02X}"); } out.push(b'>'); }
        Obj::Name(n) => { out.push(b'/'); for b in n { if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+' | b':' | b',' | b'*') { out.push(*b); } else { let _ = write!(out, "#{b:02X}"); } } }
        Obj::Arr(a) => { out.push(b'['); for (i, x) in a.iter().enumerate() { if i > 0 { out.push(b' '); } write(x, out); } out.push(b']'); }
        Obj::Dict(d) => { out.extend_from_slice(b"<<"); for (k, v) in d { write(&Obj::Name(k.clone()), out); out.push(b' '); write(v, out); } out.extend_from_slice(b">>"); }
        Obj::Stream(d, b) => {
            let mut d = d.clone(); d.insert(b"Length".to_vec(), Obj::Int(b.len() as i64));
            write(&Obj::Dict(d), out); out.extend_from_slice(b"\nstream\n"); out.extend_from_slice(b); out.extend_from_slice(b"\nendstream");
        }
        Obj::Ref(n, g) => { let _ = write!(out, "{n} {g} R"); }
    }
}
/// PDF text string that any reader understands.
pub(crate) fn text(s: &str) -> Obj {
    if s.is_ascii() { return Obj::Str(s.as_bytes().to_vec()); }
    Obj::Str([0xfe, 0xff].into_iter().chain(s.encode_utf16().flat_map(|u| u.to_be_bytes())).collect())
}
