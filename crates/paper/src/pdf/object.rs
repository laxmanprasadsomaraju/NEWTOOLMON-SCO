//! PDF values and the reader for them.
use crate::{Error, Result};
use std::collections::BTreeMap;
use std::sync::Arc;

const MAX_DEPTH: usize = 64;
pub(crate) type Dict = BTreeMap<Vec<u8>, Obj>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Obj {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Str(Vec<u8>),
    Name(Vec<u8>),
    Arr(Vec<Obj>),
    Dict(Dict),
    /// The bytes are still encoded as `Filter` says.
    Stream(Dict, Arc<[u8]>),
    Ref(u32, u16),
}
impl Obj {
    pub fn num(&self) -> Option<f64> { match self { Obj::Int(i) => Some(*i as f64), Obj::Real(r) => Some(*r), _ => None } }
    pub fn int(&self) -> Option<i64> { if let Obj::Int(i) = self { Some(*i) } else { None } }
    pub fn arr(&self) -> Option<&[Obj]> { if let Obj::Arr(a) = self { Some(a) } else { None } }
    pub fn dict(&self) -> Option<&Dict> { match self { Obj::Dict(d) | Obj::Stream(d, _) => Some(d), _ => None } }
    pub fn str(&self) -> Option<&[u8]> { if let Obj::Str(s) = self { Some(s) } else { None } }
    pub fn is_name(&self, n: &str) -> bool { matches!(self, Obj::Name(x) if x == n.as_bytes()) }
}
pub(crate) fn name(n: &str) -> Obj { Obj::Name(n.as_bytes().to_vec()) }
pub(crate) fn dict<const N: usize>(items: [(&str, Obj); N]) -> Dict { items.into_iter().map(|(k, v)| (k.as_bytes().to_vec(), v)).collect() }

pub(crate) fn is_space(b: u8) -> bool { matches!(b, 0 | 9 | 10 | 12 | 13 | 32) }
fn is_delim(b: u8) -> bool { matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%') }
fn hexval(b: u8) -> Option<u8> { (b as char).to_digit(16).map(|d| d as u8) }
fn bad<T>() -> Result<T> { Err(Error::Malformed("an object in it is broken")) }

pub(crate) struct Lexer<'a> { pub data: &'a [u8], pub pos: usize }
impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8], pos: usize) -> Self { Lexer { data, pos: pos.min(data.len()) } }
    pub fn peek(&self) -> Option<u8> { self.data.get(self.pos).copied() }
    pub fn skip(&mut self) {
        while let Some(b) = self.peek() {
            if is_space(b) { self.pos += 1; } else if b == b'%' { while self.peek().is_some_and(|b| b != 10 && b != 13) { self.pos += 1; } } else { break; }
        }
    }
    /// The next bare word: a number, keyword or operator.
    pub fn word(&mut self) -> &'a [u8] {
        self.skip();
        let start = self.pos;
        while self.peek().is_some_and(|b| !is_space(b) && !is_delim(b)) { self.pos += 1; }
        &self.data[start..self.pos]
    }
    pub fn eat(&mut self, w: &[u8]) -> bool {
        let at = self.pos;
        if self.word() == w { return true; }
        self.pos = at; false
    }
    pub fn uint(&mut self) -> Option<u64> {
        let at = self.pos; let w = self.word();
        let n = std::str::from_utf8(w).ok().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).and_then(|s| s.parse().ok());
        if n.is_none() { self.pos = at; }
        n
    }
    pub fn object(&mut self) -> Result<Obj> { self.value(0) }
    fn value(&mut self, depth: usize) -> Result<Obj> {
        if depth > MAX_DEPTH { return Err(Error::Malformed("its objects are nested too deeply")); }
        self.skip();
        match self.peek() {
            None => bad(),
            Some(b'/') => { self.pos += 1; Ok(Obj::Name(self.name_bytes())) }
            Some(b'(') => self.text(),
            Some(b'<') if self.data.get(self.pos + 1) == Some(&b'<') => {
                self.pos += 2;
                let mut d = Dict::new();
                loop {
                    self.skip();
                    match self.peek() {
                        Some(b'>') if self.data.get(self.pos + 1) == Some(&b'>') => { self.pos += 2; return Ok(Obj::Dict(d)); }
                        Some(b'/') => { self.pos += 1; let k = self.name_bytes(); let v = self.value(depth + 1)?; d.insert(k, v); }
                        _ => return bad(),
                    }
                }
            }
            Some(b'<') => {
                self.pos += 1;
                let (mut out, mut half) = (vec![], None);
                loop {
                    let Some(b) = self.peek() else { return bad() };
                    self.pos += 1;
                    if b == b'>' { break; }
                    if is_space(b) { continue; }
                    let Some(v) = hexval(b) else { return bad() };
                    match half.take() { None => half = Some(v), Some(h) => out.push(h << 4 | v) }
                }
                if let Some(h) = half { out.push(h << 4); }
                Ok(Obj::Str(out))
            }
            Some(b'[') => {
                self.pos += 1;
                let mut a = vec![];
                loop { self.skip(); match self.peek() { Some(b']') => { self.pos += 1; return Ok(Obj::Arr(a)); } None => return bad(), _ => a.push(self.value(depth + 1)?) } }
            }
            Some(b) if b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.') => self.number(),
            Some(_) => match self.word() { b"true" => Ok(Obj::Bool(true)), b"false" => Ok(Obj::Bool(false)), b"null" => Ok(Obj::Null), _ => bad() },
        }
    }
    fn number(&mut self) -> Result<Obj> {
        if let Some(n) = self.uint() {
            let at = self.pos;
            if let (Ok(n), Some(g)) = (u32::try_from(n), self.uint()) && let Ok(g) = u16::try_from(g) && self.eat(b"R") { return Ok(Obj::Ref(n, g)); }
            self.pos = at;
            return Ok(i64::try_from(n).map(Obj::Int).unwrap_or(Obj::Real(n as f64)));
        }
        let w = std::str::from_utf8(self.word()).unwrap_or("");
        if let Ok(i) = w.parse::<i64>() { return Ok(Obj::Int(i)); }
        // "1e9", "inf" and "nan" are Rust's idea of a number, not PDF's.
        if w.bytes().any(|b| !(b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+'))) { return bad(); }
        w.parse::<f64>().map(Obj::Real).or(bad())
    }
    fn name_bytes(&mut self) -> Vec<u8> {
        let mut out = vec![];
        while let Some(b) = self.peek().filter(|b| !is_space(*b) && !is_delim(*b)) {
            self.pos += 1;
            if b == b'#' && let (Some(h), Some(l)) = (self.data.get(self.pos).copied().and_then(hexval), self.data.get(self.pos + 1).copied().and_then(hexval)) { out.push(h << 4 | l); self.pos += 2; } else { out.push(b); }
        }
        out
    }
    fn text(&mut self) -> Result<Obj> {
        self.pos += 1;
        let (mut out, mut open) = (vec![], 1);
        loop {
            let Some(b) = self.peek() else { return bad() };
            self.pos += 1;
            match b {
                b'(' => { open += 1; out.push(b); }
                b')' => { open -= 1; if open == 0 { return Ok(Obj::Str(out)); } out.push(b); }
                b'\\' => {
                    let Some(e) = self.peek() else { return bad() };
                    self.pos += 1;
                    match e {
                        b'n' => out.push(10), b'r' => out.push(13), b't' => out.push(9), b'b' => out.push(8), b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = (e - b'0') as u32;
                            for _ in 0..2 { if let Some(d @ b'0'..=b'7') = self.peek() { v = v * 8 + (d - b'0') as u32; self.pos += 1; } }
                            out.push(v as u8);
                        }
                        13 => if self.peek() == Some(10) { self.pos += 1; },
                        10 => {}
                        e => out.push(e),
                    }
                }
                b => out.push(b),
            }
        }
    }
}

/// Text strings are UTF-16 with a mark, UTF-8 with a mark, or something close to Latin-1.
pub(crate) fn text(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xfe, 0xff]) { return String::from_utf16_lossy(&r.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()); }
    if let Some(r) = b.strip_prefix(&[0xef, 0xbb, 0xbf]) { return String::from_utf8_lossy(r).into_owned(); }
    b.iter().map(|b| *b as char).collect()
}
