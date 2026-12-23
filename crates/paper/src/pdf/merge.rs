//! Appends the pages of other files to the first one.
use super::inspect::{page_boxes, signature_fields};
use super::object::{Dict, Obj, dict, name};
use super::read::Pdf;
use super::write::Update;
use crate::{Error, Result, input};
use std::collections::HashMap;

/// Brings objects of one file into an update of another, once each.
pub(crate) struct Copier<'s, 'a> { pub from: &'s Pdf<'a>, pub map: HashMap<u32, Obj> }
impl<'s, 'a> Copier<'s, 'a> {
    pub fn new(from: &'s Pdf<'a>) -> Self { Copier { from, map: HashMap::new() } }
    pub fn copy(&mut self, o: &Obj, to: &mut Update) -> Result<Obj> {
        let mut todo = vec![];
        let out = self.swap(o, to, &mut todo);
        while let Some(n) = todo.pop() {
            self.from.tick()?;
            let o = self.from.get(&Obj::Ref(n, 0))?;
            let new = self.swap(&o, to, &mut todo);
            to.set(&self.map[&n].clone(), new);
        }
        Ok(out)
    }
    fn swap(&mut self, o: &Obj, to: &mut Update, todo: &mut Vec<u32>) -> Obj {
        let each = |d: &Dict, me: &mut Self, to: &mut Update, todo: &mut Vec<u32>| d.iter().map(|(k, v)| (k.clone(), me.swap(v, to, todo))).collect::<Dict>();
        match o {
            Obj::Ref(n, _) => self.map.entry(*n).or_insert_with(|| { todo.push(*n); to.reserve() }).clone(),
            Obj::Arr(a) => Obj::Arr(a.iter().map(|x| self.swap(x, to, todo)).collect()),
            Obj::Dict(d) => Obj::Dict(each(d, self, to, todo)),
            Obj::Stream(d, b) => Obj::Stream(each(d, self, to, todo), b.clone()),
            o => o.clone(),
        }
    }
}

/// One file with all pages in order. The first keeps everything it had (tags for screen readers, form, bookmarks); of the
/// others only the pages come along.
pub fn merge(parts: &[&[u8]]) -> Result<Vec<u8>> {
    let Some((first, rest)) = parts.split_first() else { return input("Nothing to merge") };
    let base = Pdf::open(first)?;
    if base.trailer.contains_key(b"Encrypt".as_slice()) { return Err(Error::Encrypted); }
    if !signature_fields(&base)?.is_empty() { return Err(Error::Signed); }
    let mut count = page_boxes(&base)?.len();
    if rest.is_empty() { return Ok(first.to_vec()); }
    let mut up = Update::new(&base);
    let tree = up.reserve();
    let mut root = up.catalog()?;
    let old = root.get(b"Pages".as_slice()).cloned().ok_or(Error::Malformed("it has no pages"))?;
    if let Some(d) = base.get(&old)?.dict() { let mut d = d.clone(); d.insert(b"Parent".to_vec(), tree.clone()); up.set(&old, Obj::Dict(d)); }
    let mut kids = vec![old];
    for p in rest {
        let src = Pdf::open(p)?;
        if src.trailer.contains_key(b"Encrypt".as_slice()) { return Err(Error::Encrypted); }
        let pages = page_boxes(&src)?;
        let mut c = Copier::new(&src);
        // Known before copying, so a link to another page of the same file finds it.
        let places: Vec<Obj> = pages.iter().map(|_| up.reserve()).collect();
        for (p, to) in pages.iter().zip(&places) { if let Obj::Ref(n, _) = p.at { c.map.insert(n, to.clone()); } }
        // Anything pointing up into the old tree or its tags would drag the whole file along.
        for n in [src.catalog()?.get(b"Pages".as_slice()), src.catalog()?.get(b"StructTreeRoot".as_slice()), src.trailer.get(b"Root".as_slice())].into_iter().flatten() { if let Obj::Ref(n, _) = n { c.map.insert(*n, Obj::Null); } }
        for (p, to) in pages.iter().zip(&places) {
            let mut d = p.dict.clone();
            for k in ["Parent", "StructParents", "AA", "B"] { d.remove(k.as_bytes()); }
            let Obj::Dict(mut d) = c.copy(&Obj::Dict(d), &mut up)? else { continue };
            d.insert(b"Parent".to_vec(), tree.clone());
            up.set(to, Obj::Dict(d));
            kids.push(to.clone());
        }
        count += pages.len();
    }
    up.set(&tree, Obj::Dict(dict([("Type", name("Pages")), ("Kids", Obj::Arr(kids)), ("Count", Obj::Int(count as i64))])));
    root.insert(b"Pages".to_vec(), tree);
    up.set_catalog(root);
    Ok(up.finish())
}
