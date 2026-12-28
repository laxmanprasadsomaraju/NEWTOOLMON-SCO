//! Finds objects in a file through its cross-reference data, lazily and within a budget.
use super::object::{Dict, Lexer, Obj, is_space};
use crate::{Error, Result};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::rc::Rc;
use std::time::{Duration, Instant};

const MAX_FILE: usize = 100 << 20;
const MAX_OBJECTS: usize = 1_000_000;
/// Far above what any file has, far enough below the end that numbers for new objects never run out.
const MAX_NUMBER: u32 = 1_000_000_000;
const MAX_UNPACKED: usize = 200 << 20;
const MAX_TIME: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy)]
enum At { Offset(usize), Packed(u32) }

pub(crate) struct Pdf<'a> {
    pub data: &'a [u8],
    pub trailer: Dict,
    /// Where the newest cross-reference section starts; the next one points back to it.
    pub start: usize,
    /// The newest section is a stream, so the next must be one too.
    pub stream_xref: bool,
    /// The cross-reference data was unusable and objects were found by scanning.
    pub repaired: bool,
    at: HashMap<u32, At>,
    seen: RefCell<HashMap<u32, Rc<Obj>>>,
    packs: RefCell<HashMap<u32, Rc<Pack>>>,
    busy: RefCell<HashSet<u32>>,
    unpacked: Cell<usize>,
    until: Instant,
}
struct Pack { data: Vec<u8>, at: HashMap<u32, usize> }

impl<'a> Pdf<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self> {
        // Mail and web servers sometimes leave a few bytes in front; every reader skips them.
        let data = &data[find(&data[..data.len().min(1024)], b"%PDF-").unwrap_or(0)..];
        match Self::strict(data) {
            Ok(p) if p.catalog().is_ok_and(|c| c.contains_key(b"Pages".as_slice())) => Ok(p),
            Err(e @ Error::TooLarge(_)) => Err(e),
            _ => Self::scan(data),
        }
    }
    /// No repairing: for checking signatures, where a file that needs guessing must not pass.
    pub fn strict(data: &'a [u8]) -> Result<Self> {
        let mut p = Self::empty(data)?;
        let tail = data.len().saturating_sub(2048);
        let i = rfind(&data[tail..], b"startxref").ok_or(Error::Malformed("its end is missing"))? + tail;
        let start = Lexer::new(data, i + 9).uint().ok_or(Error::Malformed("its index is missing"))? as usize;
        p.start = start;
        let (mut next, mut visited) = (Some(start), HashSet::new());
        while let Some(at) = next {
            if !visited.insert(at) || visited.len() > 5_000 { return Err(Error::Malformed("its index goes round in circles")); }
            p.tick()?;
            let (t, stream) = p.section(at)?;
            next = t.get(b"Prev".as_slice()).and_then(Obj::num).map(|n| n as usize);
            // A classic file may keep its packed objects in an extra section, which ranks before the older ones.
            if let Some(x) = t.get(b"XRefStm".as_slice()).and_then(Obj::int) { p.section(x as usize)?; }
            if visited.len() == 1 { p.stream_xref = stream; p.trailer = t; }
        }
        if !p.trailer.contains_key(b"Root".as_slice()) { return Err(Error::Malformed("its index has no root")); }
        Ok(p)
    }
    fn empty(data: &'a [u8]) -> Result<Self> {
        if data.len() > MAX_FILE { return Err(Error::TooLarge("PDFs may have up to 100 MB")); }
        if !data.starts_with(b"%PDF-") { return Err(Error::Malformed("it doesn't start like one")); }
        Ok(Pdf { data, trailer: Dict::new(), start: 0, stream_xref: false, repaired: false, at: HashMap::new(), seen: Default::default(), packs: Default::default(), busy: Default::default(), unpacked: Cell::new(0), until: Instant::now() + MAX_TIME })
    }
    pub fn tick(&self) -> Result<()> { if Instant::now() > self.until { Err(Error::TooLarge("it takes too long to read")) } else { Ok(()) } }

    fn put(&mut self, n: u32, at: Option<At>, known: &mut HashSet<u32>) -> Result<()> {
        // The newest section is read first and wins, also when it says "deleted".
        if known.len() > MAX_OBJECTS { return Err(Error::TooLarge("it has more than a million objects")); }
        if n > MAX_NUMBER { return Err(Error::Malformed("its index is broken")); }
        if !self.at.contains_key(&n) && known.insert(n) { self.at.insert(n, at.unwrap_or(At::Offset(usize::MAX))); }
        Ok(())
    }
    fn section(&mut self, at: usize) -> Result<(Dict, bool)> {
        let bad = Error::Malformed("its index is broken");
        if at >= self.data.len() { return Err(bad); }
        let mut lx = Lexer::new(self.data, at);
        let mut known = HashSet::new();
        if !lx.eat(b"xref") {
            let (_, o) = self.indirect(at)?;
            let Obj::Stream(d, raw) = &o else { return Err(bad) };
            if !d.get(b"Type".as_slice()).is_some_and(|t| t.is_name("XRef")) { return Err(bad); }
            let body = self.decode(d, raw)?;
            let w: Vec<usize> = d.get(b"W".as_slice()).and_then(Obj::arr).ok_or(bad.clone())?.iter().filter_map(|x| x.int().filter(|x| (0..=8).contains(x)).map(|x| x as usize)).collect();
            let size = w.iter().sum::<usize>();
            if w.len() != 3 || size == 0 { return Err(bad); }
            let whole = [Obj::Int(0), Obj::Int((body.len() / size) as i64)];
            let index = d.get(b"Index".as_slice()).and_then(Obj::arr).unwrap_or(&whole);
            let mut rows = body.chunks_exact(size);
            for pair in index.as_chunks::<2>().0 {
                let (Some(first), Some(count)) = (pair[0].int(), pair[1].int()) else { return Err(bad) };
                for n in first..first.saturating_add(count) {
                    let Some(r) = rows.next() else { break };
                    let f = |a: usize, b: usize| r[a..a + b].iter().fold(0u64, |v, x| v << 8 | *x as u64);
                    let kind = if w[0] == 0 { 1 } else { f(0, w[0]) };
                    let b = f(w[0], w[1]);
                    let Ok(n) = u32::try_from(n) else { return Err(bad) };
                    let e = match kind { 1 => Some(At::Offset(b as usize)), 2 => Some(At::Packed(b as u32)), _ => None };
                    self.put(n, e, &mut known)?;
                }
            }
            return Ok((d.clone(), true));
        }
        loop {
            if lx.eat(b"trailer") { break; }
            let (Some(first), Some(count)) = (lx.uint(), lx.uint()) else { return Err(bad) };
            for i in 0..count {
                let (Some(off), Some(_)) = (lx.uint(), lx.uint()) else { return Err(bad) };
                let used = match lx.word() { b"n" => true, b"f" => false, _ => return Err(bad) };
                let Ok(n) = u32::try_from(first.saturating_add(i)) else { return Err(bad) };
                self.put(n, used.then_some(At::Offset(off as usize)), &mut known)?;
            }
        }
        match lx.object()? { Obj::Dict(d) => Ok((d, false)), _ => Err(bad) }
    }
    /// Broken index: take every "n g obj" in the file, the last one of each number.
    fn scan(data: &'a [u8]) -> Result<Self> {
        let mut p = Self::empty(data)?;
        p.repaired = true;
        let mut i = 0; let mut streams = vec![];
        while let Some(j) = find(&data[i..], b"obj") {
            let k = i + j; i = k + 3;
            if data[..k].ends_with(b"end") { continue; }
            // Walk back over "12 0 ".
            let back = |mut e: usize| { while e > 0 && is_space(data[e - 1]) { e -= 1; } let end = e; while e > 0 && data[e - 1].is_ascii_digit() { e -= 1; } (e, end) };
            let (g, ge) = back(k); let (n, ne) = back(g);
            if g == ge || n == ne || ne == g { continue; }
            let Some(num) = std::str::from_utf8(&data[n..ne]).ok().and_then(|s| s.parse::<u32>().ok()).filter(|n| *n <= MAX_NUMBER) else { continue };
            if p.at.len() > MAX_OBJECTS { return Err(Error::TooLarge("it has more than a million objects")); }
            p.at.insert(num, At::Offset(n));
            streams.push((num, n));
        }
        let mut i = 0;
        while let Some(j) = find(&data[i..], b"trailer") { i += j + 7; if let Ok(Obj::Dict(d)) = Lexer::new(data, i).object() { p.trailer.extend(d); } }
        for (num, at) in streams {
            p.tick()?;
            let Ok((_, o)) = p.indirect(at) else { continue };
            let Some(d) = o.dict() else { continue };
            match d.get(b"Type".as_slice()) {
                Some(t) if t.is_name("XRef") => for k in ["Root", "Info", "Encrypt", "ID"] { if let Some(v) = d.get(k.as_bytes()) { p.trailer.insert(k.into(), v.clone()); } },
                Some(t) if t.is_name("ObjStm") => if let Ok(pack) = p.pack(num) { for n in pack.at.keys().copied().filter(|n| *n <= MAX_NUMBER).collect::<Vec<_>>() { p.at.entry(n).or_insert(At::Packed(num)); } },
                Some(t) if t.is_name("Catalog") => { p.trailer.entry(b"Root".to_vec()).or_insert(Obj::Ref(num, 0)); }
                _ => {}
            }
        }
        if p.catalog().is_err() { return Err(Error::Malformed("it has no pages")); }
        Ok(p)
    }

    fn indirect(&self, at: usize) -> Result<(u32, Obj)> {
        let bad = Error::Malformed("an object in it is broken");
        let mut lx = Lexer::new(self.data, at);
        let n = lx.uint().and_then(|n| u32::try_from(n).ok()).ok_or(bad.clone())?;
        if lx.uint().is_none() || !lx.eat(b"obj") { return Err(bad); }
        let o = lx.object()?;
        let Obj::Dict(d) = &o else { return Ok((n, o)) };
        if !lx.eat(b"stream") { return Ok((n, o)); }
        if lx.peek() == Some(13) { lx.pos += 1; }
        if lx.peek() == Some(10) { lx.pos += 1; }
        let from = lx.pos;
        let len = match d.get(b"Length".as_slice()) { Some(Obj::Int(n)) => Some(*n as usize), Some(r @ Obj::Ref(..)) => self.get(r).ok().and_then(|o| o.int()).map(|n| n as usize), _ => None };
        let fits = |l: &usize| from.checked_add(*l).is_some_and(|e| e <= self.data.len() && Lexer::new(self.data, e).eat(b"endstream"));
        let len = match len.filter(fits) {
            Some(l) => l,
            None => { let mut l = find(&self.data[from..], b"endstream").ok_or(bad)?; while l > 0 && matches!(self.data[from + l - 1], 10 | 13) { l -= 1; } l }
        };
        Ok((n, Obj::Stream(d.clone(), self.data[from..from + len].into())))
    }
    /// Follows a reference; anything else is returned as it is. A missing object is null, as the format says.
    pub fn get(&self, o: &Obj) -> Result<Rc<Obj>> {
        let Obj::Ref(n, _) = o else { return Ok(Rc::new(o.clone())) };
        if let Some(o) = self.seen.borrow().get(n) { return Ok(o.clone()); }
        self.tick()?;
        if !self.busy.borrow_mut().insert(*n) { return Err(Error::Malformed("its objects go round in circles")); }
        let r = self.load(*n);
        self.busy.borrow_mut().remove(n);
        let mut o = Rc::new(r?);
        // A reference to a reference isn't allowed but harmless, once.
        if let Obj::Ref(m, _) = &*o { if m == n { return Err(Error::Malformed("its objects go round in circles")); } o = self.get(&o)?; }
        self.seen.borrow_mut().insert(*n, o.clone());
        Ok(o)
    }
    fn load(&self, n: u32) -> Result<Obj> {
        match self.at.get(&n) {
            None | Some(At::Offset(usize::MAX)) => Ok(Obj::Null),
            Some(At::Offset(at)) => { let (m, o) = self.indirect(*at)?; if m == n { Ok(o) } else { Err(Error::Malformed("its index points to the wrong object")) } }
            Some(At::Packed(s)) => { let p = self.pack(*s)?; match p.at.get(&n) { Some(at) => Lexer::new(&p.data, *at).object(), None => Ok(Obj::Null) } }
        }
    }
    fn pack(&self, n: u32) -> Result<Rc<Pack>> {
        if let Some(p) = self.packs.borrow().get(&n) { return Ok(p.clone()); }
        let bad = Error::Malformed("an object in it is broken");
        // A pack must stand on its own; one inside another could nest without end.
        let Some(At::Offset(at)) = self.at.get(&n) else { return Err(bad) };
        let (_, o) = self.indirect(*at)?;
        let Obj::Stream(d, raw) = &o else { return Err(bad) };
        let data = self.decode(d, raw)?;
        let int = |k: &str| d.get(k.as_bytes()).and_then(Obj::int).filter(|i| *i >= 0).map(|i| i as usize);
        let (Some(count), Some(first)) = (int("N"), int("First")) else { return Err(bad) };
        let mut lx = Lexer::new(&data, 0); let mut at = HashMap::new();
        for _ in 0..count { let (Some(n), Some(o)) = (lx.uint(), lx.uint()) else { return Err(bad) }; if let Ok(n) = u32::try_from(n) { at.insert(n, first.saturating_add(o as usize)); } }
        let p = Rc::new(Pack { data, at });
        self.packs.borrow_mut().insert(n, p.clone());
        Ok(p)
    }
    pub fn numbers(&self) -> Vec<u32> { let mut v: Vec<u32> = self.at.keys().copied().collect(); v.sort_unstable(); v }
    pub fn key(&self, d: &Dict, k: &str) -> Result<Rc<Obj>> { match d.get(k.as_bytes()) { Some(o) => self.get(o), None => Ok(Rc::new(Obj::Null)) } }
    pub fn catalog(&self) -> Result<Dict> { self.key(&self.trailer, "Root")?.dict().cloned().ok_or(Error::Malformed("it has no root")) }
    /// One more than the highest object number in use.
    pub fn next(&self) -> u32 { let s = self.trailer.get(b"Size".as_slice()).and_then(Obj::int).unwrap_or(0).clamp(0, MAX_NUMBER as i64) as u32; s.max(self.at.keys().max().copied().unwrap_or(0).saturating_add(1)) }

    /// Unpacks a stream. Only Flate, which is all that structure needs; pictures are never opened.
    pub fn decode(&self, d: &Dict, raw: &[u8]) -> Result<Vec<u8>> {
        let one = |o: Rc<Obj>| match &*o { Obj::Arr(a) => a.iter().map(|x| self.get(x)).collect::<Result<Vec<_>>>(), Obj::Null => Ok(vec![]), _ => Ok(vec![o.clone()]) };
        let (filters, parms) = (one(self.key(d, "Filter")?)?, one(self.key(d, "DecodeParms")?)?);
        if filters.len() > 4 { return Err(Error::Malformed("it is packed in an odd way")); }
        let mut data = raw.to_vec();
        for (i, f) in filters.iter().enumerate() {
            if !(f.is_name("FlateDecode") || f.is_name("Fl")) { return Err(Error::Malformed("it is packed in a way we don't read")); }
            let room = MAX_UNPACKED.saturating_sub(self.unpacked.get());
            let mut out = vec![];
            // A damaged end still gives what came before it, as other readers do.
            let _ = flate2::read::ZlibDecoder::new(&data[..]).take(room as u64 + 1).read_to_end(&mut out);
            if out.len() > room { return Err(Error::TooLarge("it unpacks to more than 200 MB")); }
            self.unpacked.set(self.unpacked.get() + out.len());
            data = match parms.get(i).and_then(|p| p.dict()) { Some(p) => unpredict(out, p)?, None => out };
        }
        Ok(data)
    }
}
fn unpredict(data: Vec<u8>, p: &Dict) -> Result<Vec<u8>> {
    let int = |k: &str, d: i64| p.get(k.as_bytes()).and_then(Obj::int).unwrap_or(d);
    if int("Predictor", 1) < 10 { return if int("Predictor", 1) <= 1 { Ok(data) } else { Err(Error::Malformed("it is packed in a way we don't read")) }; }
    let (colors, bits, cols) = (int("Colors", 1).clamp(1, 32) as usize, int("BitsPerComponent", 8).clamp(1, 16) as usize, int("Columns", 1).clamp(1, 1 << 20) as usize);
    let (bpp, row) = ((colors * bits).div_ceil(8), (colors * bits * cols).div_ceil(8));
    let mut out: Vec<u8> = Vec::with_capacity(data.len());
    let mut prev = vec![0u8; row];
    for line in data.chunks(row + 1) {
        let mut cur = line[1..].to_vec(); cur.resize(row, 0);
        for i in 0..row {
            let (a, b, c) = (if i >= bpp { cur[i - bpp] } else { 0 }, prev[i], if i >= bpp { prev[i - bpp] } else { 0 });
            let add = match line[0] { 1 => a, 2 => b, 3 => ((a as u16 + b as u16) / 2) as u8, 4 => { let p = a as i16 + b as i16 - c as i16; let (x, y, z) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs()); if x <= y && x <= z { a } else if y <= z { b } else { c } } _ => 0 };
            cur[i] = cur[i].wrapping_add(add);
        }
        out.extend_from_slice(&cur); prev = cur;
    }
    Ok(out)
}
pub(crate) fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i + n.len() <= h.len() { i += h[i..=h.len() - n.len()].iter().position(|b| *b == n[0])?; if h[i..].starts_with(n) { return Some(i); } i += 1; }
    None
}
fn rfind(h: &[u8], n: &[u8]) -> Option<usize> { (0..=h.len().checked_sub(n.len())?).rev().find(|i| h[*i..].starts_with(n)) }
