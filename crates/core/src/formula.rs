//! Formula columns. `IF({Status} = "Done", {Hours} * 100, 0)` is parsed once per query and evaluated per item.
//!
//! Errors are values, never panics: a broken formula shows a message in its cell and nothing else fails.
//! Input is limited in length, nesting and output size because anyone who can edit a board can write one.
#![allow(clippy::possible_missing_else, clippy::type_complexity)] // guards read best one per phrase, on one line
use crate::{schedule::Calendar, value::{Val, aggregate, parse_num}};
use chrono::{Datelike, Days, Months, NaiveDate, NaiveDateTime, Timelike};
use rust_decimal::{Decimal, MathematicalOps, RoundingStrategy::*, prelude::ToPrimitive};
use std::{cell::RefCell, collections::HashMap};

const MAX_LEN: usize = 8_000;
const MAX_DEPTH: usize = 64;
const MAX_TEXT: usize = 50_000;
type R<T> = Result<T, String>;

#[derive(Debug, Clone, PartialEq)]
enum Node { Lit(Val), Ref(String, String), Neg(Box<Node>), Bin(Op, Box<Node>, Box<Node>), Call(String, Vec<Node>) }
#[derive(Debug, Clone, Copy, PartialEq)]
enum Op { Add, Sub, Mul, Div, Mod, Pow, Cat, Eq, Ne, Lt, Le, Gt, Ge }

#[derive(Debug, Clone, PartialEq)]
pub struct Formula(Node);

/// What the outside world looks like to a formula.
#[derive(Debug, Clone, Copy)]
pub struct Env { pub now: NaiveDateTime, pub calendar: Calendar }

// ───────────── lexer ─────────────
#[derive(Debug, Clone, PartialEq)]
enum Tok { Num(Decimal), Str(String), Ref(String), Id(String), Op(&'static str) }

fn lex(src: &str) -> R<Vec<Tok>> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() { i += 1; continue; }
        if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let s = i; while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') { i += 1; }
            let t: String = c[s..i].iter().collect();
            out.push(Tok::Num(t.parse().map_err(|_| format!("`{}` isn't a number", short(&t)))?)); continue;
        }
        if ch == '"' || ch == '\'' {
            let (mut s, mut closed) = (String::new(), false); i += 1;
            while i < c.len() {
                if c[i] == ch { if c.get(i + 1) == Some(&ch) { s.push(ch); i += 2; continue; } closed = true; i += 1; break; }
                if c[i] == '\\' && c.get(i + 1).is_some_and(|n| *n == ch || *n == '\\') { i += 1; }
                s.push(c[i]); i += 1;
            }
            if !closed { return Err("A piece of text is missing its closing quote".into()); }
            out.push(Tok::Str(s)); continue;
        }
        if ch == '{' {
            let end = c[i..].iter().position(|x| *x == '}').ok_or("A column reference is missing its closing }")? + i;
            let name = c[i + 1..end].iter().collect::<String>().trim().to_string();
            if name.is_empty() { return Err("Empty column reference {}".into()); }
            out.push(Tok::Ref(name)); i = end + 1; continue;
        }
        if ch.is_alphabetic() || ch == '_' {
            let s = i; while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') { i += 1; }
            out.push(Tok::Id(c[s..i].iter().collect::<String>().to_uppercase())); continue;
        }
        let two: String = c[i..(i + 2).min(c.len())].iter().collect();
        if let Some(op) = ["<>", "!=", "<=", ">=", "=="].iter().find(|o| **o == two) { out.push(Tok::Op(op)); i += 2; continue; }
        let op = ["+", "-", "*", "/", "%", "^", "&", "=", "<", ">", "(", ")", ","].iter().find(|o| o.starts_with(ch));
        out.push(Tok::Op(match (op, ch) { (Some(o), _) => o, (None, ';') => ",", _ => return Err(format!("Unexpected `{ch}`")) })); i += 1;
    }
    Ok(out)
}

// ───────────── parser (precedence climbing) ─────────────
struct Parser { t: Vec<Tok>, i: usize, depth: usize }
impl Parser {
    fn peek(&self) -> Option<&Tok> { self.t.get(self.i) }
    fn eat(&mut self, op: &str) -> bool { let hit = matches!(self.peek(), Some(Tok::Op(o)) if *o == op); if hit { self.i += 1; } hit }
    fn expr(&mut self, min: u8) -> R<Node> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { return Err("This formula is nested too deeply".into()); }
        let mut l = self.unary()?;
        let mut chain = 0;
        while let Some(Tok::Op(o)) = self.peek() {
            let (op, p) = match *o { "=" | "==" => (Op::Eq, 1), "<>" | "!=" => (Op::Ne, 1), "<" => (Op::Lt, 1), "<=" => (Op::Le, 1), ">" => (Op::Gt, 1), ">=" => (Op::Ge, 1), "&" => (Op::Cat, 2), "+" => (Op::Add, 3), "-" => (Op::Sub, 3), "*" => (Op::Mul, 4), "/" => (Op::Div, 4), "%" => (Op::Mod, 4), "^" => (Op::Pow, 6), _ => break };
            if p < min { break; }
            // Left-leaning trees recurse on evaluation too, so long chains are limited as well.
            chain += 1; if chain > 200 { return Err("This formula is too long".into()); }
            self.i += 1;
            let r = self.expr(if op == Op::Pow { p } else { p + 1 })?;
            l = Node::Bin(op, l.into(), r.into());
        }
        self.depth -= 1;
        Ok(l)
    }
    fn unary(&mut self) -> R<Node> {
        let mut neg = false;
        loop { if self.eat("-") { neg = !neg } else if !self.eat("+") { break } }
        if neg { return Ok(Node::Neg(self.expr(5)?.into())); } // `-2^2` is -(2^2)
        self.atom()
    }
    fn atom(&mut self) -> R<Node> {
        let t = self.peek().cloned().ok_or("The formula ends unexpectedly")?; self.i += 1;
        match t {
            Tok::Num(d) => Ok(Node::Lit(Val::Num(d))), Tok::Str(s) => Ok(Node::Lit(Val::Str(s))),
            Tok::Ref(r) => { let (n, part) = r.rsplit_once('#').map(|(a, b)| (a.trim().to_string(), b.trim().to_lowercase())).filter(|(_, p)| ["start", "end", "days"].contains(&p.as_str())).unwrap_or((r, String::new())); Ok(Node::Ref(n, part)) }
            Tok::Op("(") => { let e = self.expr(0)?; if !self.eat(")") { return Err("Missing )".into()); } Ok(e) }
            Tok::Id(name) => {
                if !self.eat("(") { return match name.as_str() { "TRUE" => Ok(Node::Lit(Val::Bool(true))), "FALSE" => Ok(Node::Lit(Val::Bool(false))), _ => Err(format!("`{}` isn't a column or function. Put column names in {{braces}}.", short(&name))) }; }
                let (_, lo, hi) = FUNCTIONS.iter().find(|f| f.0 == name).ok_or_else(|| format!("Unknown function {}", short(&name)))?;
                let mut args = vec![];
                if !self.eat(")") { loop { args.push(self.expr(0)?); if self.eat(")") { break; } if !self.eat(",") { return Err(format!("Missing , or ) in {name}")); } } }
                if args.len() < *lo || args.len() > *hi { return Err(match (lo, hi) { (l, h) if l == h => format!("{name} needs {l} value(s)"), (l, &ANY) => format!("{name} needs at least {l} value(s)"), (l, h) => format!("{name} needs {l} to {h} values") }); }
                Ok(Node::Call(name, args))
            }
            Tok::Op(o) => Err(format!("Unexpected `{o}`")),
        }
    }
}

const ANY: usize = usize::MAX;
/// Name, fewest and most arguments.
pub const FUNCTIONS: &[(&str, usize, usize)] = &[
    ("IF", 2, 3), ("IFS", 2, ANY), ("SWITCH", 3, ANY), ("AND", 1, ANY), ("OR", 1, ANY), ("XOR", 1, ANY), ("NOT", 1, 1), ("IFERROR", 2, 2), ("ISBLANK", 1, 1), ("ISERROR", 1, 1), ("ISNUMBER", 1, 1), ("COALESCE", 1, ANY), ("TRUE", 0, 0), ("FALSE", 0, 0),
    ("SUM", 1, ANY), ("AVG", 1, ANY), ("AVERAGE", 1, ANY), ("MIN", 1, ANY), ("MAX", 1, ANY), ("MEDIAN", 1, ANY), ("COUNT", 1, ANY), ("PRODUCT", 1, ANY), ("ROUND", 1, 2), ("ROUNDUP", 1, 2), ("ROUNDDOWN", 1, 2), ("ABS", 1, 1), ("CEILING", 1, 2), ("FLOOR", 1, 2), ("INT", 1, 1), ("TRUNC", 1, 1), ("MOD", 2, 2), ("POWER", 2, 2), ("SQRT", 1, 1), ("EXP", 1, 1), ("LN", 1, 1), ("LOG", 1, 2), ("SIGN", 1, 1), ("NUMBER", 1, 1), ("VALUE", 1, 1), ("DIVIDE", 2, 2), ("MULTIPLY", 2, 2), ("MINUS", 2, 2),
    ("CONCAT", 1, ANY), ("CONCATENATE", 1, ANY), ("JOIN", 2, ANY), ("TEXTJOIN", 2, ANY), ("LEFT", 1, 2), ("RIGHT", 1, 2), ("MID", 3, 3), ("LEN", 1, 1), ("UPPER", 1, 1), ("LOWER", 1, 1), ("PROPER", 1, 1), ("TRIM", 1, 1), ("SUBSTITUTE", 3, 3), ("REPLACE", 4, 4), ("SEARCH", 2, 3), ("FIND", 2, 3), ("CONTAINS", 2, 2), ("STARTSWITH", 2, 2), ("ENDSWITH", 2, 2), ("EXACT", 2, 2), ("REPT", 2, 2), ("TEXT", 1, 2),
    ("TODAY", 0, 0), ("NOW", 0, 0), ("DATE", 3, 3), ("DAYS", 2, 2), ("WORKDAYS", 2, 2), ("ADD_DAYS", 2, 2), ("SUBTRACT_DAYS", 2, 2), ("ADD_WEEKS", 2, 2), ("ADD_MONTHS", 2, 2), ("ADD_YEARS", 2, 2), ("ADD_WORKDAYS", 2, 2), ("FORMAT_DATE", 1, 2), ("YEAR", 1, 1), ("QUARTER", 1, 1), ("MONTH", 1, 1), ("DAY", 1, 1), ("WEEKDAY", 1, 1), ("WEEKNUM", 1, 1), ("HOUR", 1, 1), ("MINUTE", 1, 1), ("EOMONTH", 1, 2), ("HOURS_DIFF", 2, 2), ("START_OF_WEEK", 1, 1), ("START_OF_MONTH", 1, 1),
];

impl Formula {
    pub fn parse(src: &str) -> R<Formula> {
        if src.trim().is_empty() { return Err("Write a formula".into()); }
        if src.len() > MAX_LEN { return Err("This formula is too long".into()); }
        let mut p = Parser { t: lex(src.trim().trim_start_matches('='))?, i: 0, depth: 0 };
        let n = p.expr(0)?;
        if p.i < p.t.len() { return Err("Unexpected text after the end of the formula".into()); }
        Ok(Formula(n))
    }
    /// Rewrites every reference with `f` (column name → key). Names it doesn't know stay as written.
    pub fn bind(mut self, f: &dyn Fn(&str) -> Option<String>) -> Self {
        fn go(n: &mut Node, f: &dyn Fn(&str) -> Option<String>) { match n { Node::Ref(r, _) => if let Some(k) = f(r) { *r = k }, Node::Neg(a) => go(a, f), Node::Bin(_, a, b) => { go(a, f); go(b, f) } Node::Call(_, a) => a.iter_mut().for_each(|x| go(x, f)), Node::Lit(_) => {} } }
        go(&mut self.0, f); self
    }
    pub fn refs(&self) -> Vec<String> {
        fn go(n: &Node, out: &mut Vec<String>) { match n { Node::Ref(r, _) => if !out.contains(r) { out.push(r.clone()) }, Node::Neg(a) => go(a, out), Node::Bin(_, a, b) => { go(a, out); go(b, out) } Node::Call(_, a) => a.iter().for_each(|x| go(x, out)), Node::Lit(_) => {} } }
        let mut v = vec![]; go(&self.0, &mut v); v
    }
    /// `get(name, part)` supplies column values; `part` is "", "start", "end" or "days".
    pub fn eval(&self, get: &dyn Fn(&str, &str) -> R<Val>, env: &Env) -> R<Val> { eval(&self.0, get, env) }
}

/// Renames a column inside a formula's source, leaving everything else exactly as typed.
pub fn rename_ref(src: &str, old: &str, new: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(src.len()), src);
    while let Some(q) = rest.find(['{', '"', '\'']) {
        let ch = rest.as_bytes()[q] as char;
        let close = if ch == '{' { '}' } else { ch };
        let Some(e) = rest[q + 1..].find(close).map(|e| q + 1 + e) else { break };
        out.push_str(&rest[..q]);
        let (name, part) = rest[q + 1..e].rsplit_once('#').map(|(a, b)| (a, Some(b))).unwrap_or((&rest[q + 1..e], None));
        if ch == '{' && name.trim().to_lowercase() == old.trim().to_lowercase() { out.push('{'); out.push_str(new); if let Some(p) = part { out.push('#'); out.push_str(p); } out.push('}'); } else { out.push_str(&rest[q..=e]); }
        rest = &rest[e + 1..];
    }
    out.push_str(rest); out
}

/// Finds a loop in `column → columns it reads`, as a path to show the user.
pub fn cycle(deps: &HashMap<String, Vec<String>>) -> Option<Vec<String>> {
    fn go(k: &str, deps: &HashMap<String, Vec<String>>, path: &mut Vec<String>, done: &mut Vec<String>) -> Option<Vec<String>> {
        if done.iter().any(|d| d == k) { return None; }
        if let Some(i) = path.iter().position(|p| p == k) { let mut p = path[i..].to_vec(); p.push(k.into()); return Some(p); }
        path.push(k.into());
        for d in deps.get(k).into_iter().flatten() { if let Some(c) = go(d, deps, path, done) { return Some(c); } }
        path.pop(); done.push(k.into()); None
    }
    let mut done = vec![];
    let mut keys: Vec<&String> = deps.keys().collect(); keys.sort();
    keys.into_iter().find_map(|k| go(k, deps, &mut vec![], &mut done))
}

/// Evaluates every formula of one item. Formulas may read each other; a loop becomes an error in its cells.
pub fn eval_all(formulas: &[(String, R<Formula>)], base: &dyn Fn(&str, &str) -> R<Val>, env: &Env) -> Vec<R<Val>> {
    struct S<'a> { f: &'a [(String, R<Formula>)], memo: RefCell<Vec<Option<R<Val>>>>, busy: RefCell<Vec<usize>>, base: &'a dyn Fn(&str, &str) -> R<Val>, env: &'a Env }
    impl S<'_> {
        fn at(&self, i: usize) -> R<Val> {
            if let Some(v) = &self.memo.borrow()[i] { return v.clone(); }
            if self.busy.borrow().contains(&i) { return Err("Circular reference".into()); }
            if self.busy.borrow().len() > 24 { return Err("Too many formulas depend on each other".into()); }
            self.busy.borrow_mut().push(i);
            let v = match &self.f[i].1 { Err(e) => Err(e.clone()), Ok(f) => f.eval(&|n, p| self.get(n, p), self.env) };
            self.busy.borrow_mut().pop();
            self.memo.borrow_mut()[i] = Some(v.clone()); v
        }
        fn get(&self, n: &str, part: &str) -> R<Val> { match self.f.iter().position(|x| x.0 == n) { Some(i) => self.at(i), None => (self.base)(n, part) } }
    }
    let s = S { f: formulas, memo: RefCell::new(vec![None; formulas.len()]), busy: RefCell::new(vec![]), base, env };
    (0..formulas.len()).map(|i| s.at(i)).collect()
}

// ───────────── evaluation ─────────────
const OVERFLOW: &str = "That number is too large";
const RANGE: &str = "That date is out of range";
fn n(v: &Val) -> R<Decimal> { if v.is_empty() { return Ok(Decimal::ZERO); } v.as_num().ok_or_else(|| format!("`{}` isn't a number", short(&v.text()))) }
fn int(v: &Val) -> R<i64> { n(v)?.trunc().to_i64().ok_or_else(|| OVERFLOW.into()) }
fn d(v: &Val) -> R<NaiveDate> { v.as_date().ok_or_else(|| if v.is_empty() { "A date is empty".into() } else { format!("`{}` isn't a date", short(&v.text())) }) }
fn time(v: &Val) -> R<NaiveDateTime> { v.as_time().ok_or_else(|| if v.is_empty() { "A date is empty".into() } else { format!("`{}` isn't a time", short(&v.text())) }) }
fn short(s: &str) -> String { s.chars().take(40).collect() }
fn s(t: String) -> R<Val> { if t.len() > MAX_TEXT { Err("The result is too long".into()) } else { Ok(Val::Str(t)) } }
fn some(x: Option<Decimal>) -> R<Val> { x.map(Val::Num).ok_or_else(|| OVERFLOW.into()) }
fn div(a: Decimal, b: Decimal) -> R<Val> { if b.is_zero() { Err("Can't divide by zero".into()) } else { some(a.checked_div(b)) } }
fn power(a: Decimal, b: Decimal) -> R<Val> {
    if a.is_zero() { return if b.is_sign_negative() && !b.is_zero() { Err("Can't divide by zero".into()) } else { Ok(Val::Num(if b.is_zero() { 1 } else { 0 }.into())) }; }
    if a.is_sign_negative() && !b.fract().is_zero() { return Err("Can't take a fractional power of a negative number".into()); }
    if b.abs() > Decimal::from(1000) { return Err(OVERFLOW.into()); }
    if b.fract().is_zero() { some(a.checked_powi(b.to_i64().unwrap_or(0))) } else { some(a.checked_powd(b)) }
}
fn add_days(x: NaiveDate, k: i64) -> R<Val> { (if k >= 0 { x.checked_add_days(Days::new(k as u64)) } else { x.checked_sub_days(Days::new(k.unsigned_abs())) }).filter(|d| (1..=9999).contains(&d.year())).map(Val::Date).ok_or_else(|| RANGE.into()) }
fn add_months(x: NaiveDate, k: i64) -> R<Val> { let m = Months::new(k.unsigned_abs().min(120_000) as u32); (if k >= 0 { x.checked_add_months(m) } else { x.checked_sub_months(m) }).filter(|d| (1..=9999).contains(&d.year())).map(Val::Date).ok_or_else(|| RANGE.into()) }

fn dated(v: &Val) -> bool { matches!(v, Val::Date(_) | Val::Time(_)) }
pub(crate) fn same(a: &Val, b: &Val) -> bool {
    // A blank cell equals "", 0 and false, so `{Hours} = 0` holds before anyone fills it in.
    if a.is_empty() || b.is_empty() { let o = if a.is_empty() { b } else { a }; return o.is_empty() || matches!(o, Val::Num(x) if x.is_zero()) || *o == Val::Bool(false); }
    if let (Val::Time(_), Val::Time(_)) = (a, b) { return a == b; }
    if dated(a) || dated(b) { return a.as_date().is_some() && a.as_date() == b.as_date(); }
    if let (Some(x), Some(y)) = (a.as_num(), b.as_num()) { return x == y; }
    a.text().to_lowercase() == b.text().to_lowercase()
}
fn cmp(a: &Val, b: &Val) -> R<std::cmp::Ordering> {
    if let (Val::Time(x), Val::Time(y)) = (a, b) { return Ok(x.cmp(y)); }
    if dated(a) || dated(b) { return Ok(d(a)?.cmp(&d(b)?)); }
    let numeric = |v: &Val| v.is_empty() || v.as_num().is_some();
    if numeric(a) && numeric(b) { return Ok(n(a)?.cmp(&n(b)?)); }
    Ok(a.order(b))
}

fn eval(node: &Node, get: &dyn Fn(&str, &str) -> R<Val>, env: &Env) -> R<Val> {
    match node {
        Node::Lit(v) => Ok(v.clone()),
        Node::Ref(r, p) => get(r, p),
        Node::Neg(a) => Ok(Val::Num(-n(&eval(a, get, env)?)?)),
        Node::Bin(op, a, b) => bin(*op, eval(a, get, env)?, eval(b, get, env)?),
        Node::Call(f, a) => call(f, a, get, env),
    }
}
fn bin(op: Op, a: Val, b: Val) -> R<Val> {
    Ok(match op {
        Op::Add if dated(&a) => add_days(d(&a)?, int(&b)?)?, Op::Add if dated(&b) => add_days(d(&b)?, int(&a)?)?,
        Op::Sub if dated(&a) && dated(&b) => Val::Num((d(&a)? - d(&b)?).num_days().into()),
        Op::Sub if dated(&a) => add_days(d(&a)?, int(&b)?.checked_neg().ok_or(OVERFLOW)?)?,
        Op::Add => some(n(&a)?.checked_add(n(&b)?))?, Op::Sub => some(n(&a)?.checked_sub(n(&b)?))?, Op::Mul => some(n(&a)?.checked_mul(n(&b)?))?,
        Op::Div => div(n(&a)?, n(&b)?)?, Op::Pow => power(n(&a)?, n(&b)?)?, Op::Mod => modulo(n(&a)?, n(&b)?)?,
        Op::Cat => s(a.text() + &b.text())?,
        Op::Eq => Val::Bool(same(&a, &b)), Op::Ne => Val::Bool(!same(&a, &b)),
        Op::Lt => Val::Bool(cmp(&a, &b)?.is_lt()), Op::Le => Val::Bool(cmp(&a, &b)?.is_le()), Op::Gt => Val::Bool(cmp(&a, &b)?.is_gt()), Op::Ge => Val::Bool(cmp(&a, &b)?.is_ge()),
    })
}
/// The result takes the divisor's sign, as in a spreadsheet.
fn modulo(a: Decimal, b: Decimal) -> R<Val> { if b.is_zero() { return Err("Can't divide by zero".into()); } let r = a.checked_rem(b).ok_or(OVERFLOW)?; Ok(Val::Num(if !r.is_zero() && r.is_sign_negative() != b.is_sign_negative() { r + b } else { r })) }

fn call(f: &str, a: &[Node], get: &dyn Fn(&str, &str) -> R<Val>, env: &Env) -> R<Val> {
    let ev = |i: usize| eval(&a[i], get, env);
    // Lazy forms first: only the branch taken is evaluated, so `IF({x}=0, 0, 1/{x})` is safe.
    match f {
        "IF" => return if ev(0)?.truthy() { ev(1) } else if a.len() > 2 { ev(2) } else { Ok(Val::Null) },
        "IFS" => { for p in a.chunks(2) { if p.len() < 2 { return eval(&p[0], get, env); } if eval(&p[0], get, env)?.truthy() { return eval(&p[1], get, env); } } return Ok(Val::Null); }
        "SWITCH" => { let v = ev(0)?; for p in a[1..].chunks(2) { if p.len() < 2 { return eval(&p[0], get, env); } if same(&v, &eval(&p[0], get, env)?) { return eval(&p[1], get, env); } } return Ok(Val::Null); }
        "AND" => { for i in 0..a.len() { if !ev(i)?.truthy() { return Ok(Val::Bool(false)); } } return Ok(Val::Bool(true)); }
        "OR" => { for i in 0..a.len() { if ev(i)?.truthy() { return Ok(Val::Bool(true)); } } return Ok(Val::Bool(false)); }
        "IFERROR" => return ev(0).or_else(|_| ev(1)),
        "ISERROR" => return Ok(Val::Bool(ev(0).is_err())),
        "COALESCE" => { for i in 0..a.len() { let v = ev(i)?; if !v.is_empty() { return Ok(v); } } return Ok(Val::Null); }
        _ => {}
    }
    let v: Vec<Val> = (0..a.len()).map(ev).collect::<R<_>>()?;
    let t = |i: usize| v.get(i).map(Val::text).unwrap_or_default();
    let num_or = |i: usize, dflt: i64| v.get(i).map(int).unwrap_or(Ok(dflt));
    let agg = |k: &str| {
        let bad = |x: &&Val| !x.is_empty() && x.as_num().is_none() && !(matches!(k, "min" | "max") && dated(x));
        if let Some(x) = v.iter().find(bad) { return Err(format!("`{}` isn't a number", short(&x.text()))); }
        aggregate(k, &v).ok_or_else(|| OVERFLOW.to_string())
    };
    let round = |strategy| -> R<Val> {
        let (x, p) = (n(&v[0])?, num_or(1, 0)?);
        if p >= 0 { return Ok(Val::Num(x.round_dp_with_strategy(p.min(28) as u32, strategy))); }
        let scale = (0..p.unsigned_abs().min(27)).try_fold(Decimal::ONE, |a, _| a.checked_mul(Decimal::TEN)).ok_or(OVERFLOW)?;
        some(x.checked_div(scale).and_then(|y| y.round_dp_with_strategy(0, strategy).checked_mul(scale)))
    };
    let step = |up: bool| -> R<Val> { let (x, m) = (n(&v[0])?, v.get(1).map(n).unwrap_or(Ok(Decimal::ONE))?); if m.is_zero() { return Ok(Val::Num(m)); } let q = x.checked_div(m).ok_or(OVERFLOW)?; some((if up { q.ceil() } else { q.floor() }).checked_mul(m)) };
    let chars = |i: usize| t(i).chars().collect::<Vec<char>>();
    match f {
        "TRUE" => Ok(Val::Bool(true)), "FALSE" => Ok(Val::Bool(false)), "NOT" => Ok(Val::Bool(!v[0].truthy())), "XOR" => Ok(Val::Bool(v.iter().filter(|x| x.truthy()).count() % 2 == 1)),
        "ISBLANK" => Ok(Val::Bool(v[0].is_empty())), "ISNUMBER" => Ok(Val::Bool(matches!(v[0], Val::Num(_)))),
        "SUM" => agg("sum"), "AVG" | "AVERAGE" => agg("avg"), "MIN" => agg("min"), "MAX" => agg("max"), "MEDIAN" => agg("median"), "COUNT" => Ok(Val::Num(v.iter().filter(|x| !x.is_empty()).count().into())),
        "PRODUCT" => some(v.iter().filter(|x| !x.is_empty()).map(n).collect::<R<Vec<_>>>()?.into_iter().try_fold(Decimal::ONE, |a, b| a.checked_mul(b))),
        "ROUND" => round(MidpointAwayFromZero), "ROUNDUP" => round(AwayFromZero), "ROUNDDOWN" => round(ToZero),
        "ABS" => Ok(Val::Num(n(&v[0])?.abs())), "INT" => Ok(Val::Num(n(&v[0])?.floor())), "TRUNC" => Ok(Val::Num(n(&v[0])?.trunc())), "CEILING" => step(true), "FLOOR" => step(false),
        "SIGN" => { let x = n(&v[0])?; Ok(Val::Num(if x.is_zero() { 0 } else if x.is_sign_negative() { -1 } else { 1 }.into())) }
        "MOD" => modulo(n(&v[0])?, n(&v[1])?), "POWER" => power(n(&v[0])?, n(&v[1])?), "DIVIDE" => div(n(&v[0])?, n(&v[1])?), "MULTIPLY" => some(n(&v[0])?.checked_mul(n(&v[1])?)), "MINUS" => bin(Op::Sub, v[0].clone(), v[1].clone()),
        "SQRT" => n(&v[0])?.sqrt().map(Val::Num).ok_or_else(|| "Can't take the square root of a negative number".into()),
        "EXP" => { let x = n(&v[0])?; if x.abs() > Decimal::from(60) { return Err(OVERFLOW.into()); } some(x.checked_exp()) }
        "LN" => ln(&v[0]).map(Val::Num),
        "LOG" => { let b = v.get(1).map(ln).unwrap_or_else(|| ln(&Val::Num(Decimal::TEN)))?; match div(ln(&v[0])?, b)? { Val::Num(r) => Ok(Val::Num(r.round_dp(12))), o => Ok(o) } }
        "NUMBER" | "VALUE" => parse_num(t(0).trim_end_matches('%')).map(Val::Num).ok_or_else(|| format!("`{}` isn't a number", short(&t(0)))),
        "CONCAT" | "CONCATENATE" => s(v.iter().map(Val::text).collect()),
        "JOIN" | "TEXTJOIN" => s(v[1..].iter().filter(|x| !x.is_empty()).map(Val::text).collect::<Vec<_>>().join(&t(0))),
        "LEFT" => s(chars(0).into_iter().take(num_or(1, 1)?.max(0) as usize).collect()),
        "RIGHT" => { let c = chars(0); let k = (num_or(1, 1)?.max(0) as usize).min(c.len()); s(c[c.len() - k..].iter().collect()) }
        "MID" => s(chars(0).into_iter().skip(int(&v[1])?.saturating_sub(1).max(0) as usize).take(int(&v[2])?.max(0) as usize).collect()),
        "LEN" => Ok(Val::Num(chars(0).len().into())), "UPPER" => s(t(0).to_uppercase()), "LOWER" => s(t(0).to_lowercase()), "TRIM" => s(t(0).split_whitespace().collect::<Vec<_>>().join(" ")),
        "PROPER" => { let mut start = true; s(t(0).chars().flat_map(|c| { let u = start; start = !c.is_alphanumeric(); if u { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect() } }).collect()) }
        "SUBSTITUTE" => { let (x, from, to) = (t(0), t(1), t(2)); if from.is_empty() { return s(x); } if to.len().saturating_mul(x.matches(&from).count()) > MAX_TEXT { return Err("The result is too long".into()); } s(x.replace(&from, &to)) }
        "REPLACE" => { let c = chars(0); let st = (int(&v[1])?.saturating_sub(1).max(0) as usize).min(c.len()); let en = st.saturating_add(int(&v[2])?.max(0) as usize).min(c.len()); s(c[..st].iter().collect::<String>() + &t(3) + &c[en..].iter().collect::<String>()) }
        "SEARCH" | "FIND" => {
            let fold = |i| if f == "SEARCH" { t(i).to_lowercase() } else { t(i) };
            let (needle, hay) = (fold(0), fold(1)); let from = num_or(2, 1)?.saturating_sub(1).max(0) as usize;
            let off = hay.char_indices().nth(from).map(|x| x.0).unwrap_or(hay.len());
            Ok(Val::Num(hay[off..].find(&needle).map(|p| hay[..off + p].chars().count() + 1).unwrap_or(0).into()))
        }
        "CONTAINS" => Ok(Val::Bool(match &v[0] { Val::List(l) => l.iter().any(|x| x.to_lowercase() == t(1).to_lowercase()), x => x.text().to_lowercase().contains(&t(1).to_lowercase()) })),
        "STARTSWITH" => Ok(Val::Bool(t(0).to_lowercase().starts_with(&t(1).to_lowercase()))), "ENDSWITH" => Ok(Val::Bool(t(0).to_lowercase().ends_with(&t(1).to_lowercase()))), "EXACT" => Ok(Val::Bool(t(0) == t(1))),
        "REPT" => { let k = int(&v[1])?.max(0) as usize; if t(0).len().saturating_mul(k) > MAX_TEXT { return Err("The result is too long".into()); } s(t(0).repeat(k)) }
        "TEXT" => match &v[0] { x if dated(x) && v.len() > 1 => s(format_date(time(x)?, &t(1))), Val::Num(x) if v.len() > 1 => s(format_num(*x, &t(1))), x => s(x.text()) },
        "TODAY" => Ok(Val::Date(env.now.date())), "NOW" => Ok(Val::Time(env.now)),
        "DATE" => { let part = |i: usize| u32::try_from(int(&v[i])?).map_err(|_| "That isn't a real date".to_string()); let y = part(0)?; NaiveDate::from_ymd_opt(if (1..=9999).contains(&y) { y as i32 } else { return Err(RANGE.into()) }, part(1)?, part(2)?).map(Val::Date).ok_or_else(|| "That isn't a real date".into()) }
        "DAYS" => Ok(Val::Num((d(&v[0])? - d(&v[1])?).num_days().into())),
        // Both ends included, negative when the first date is earlier.
        "WORKDAYS" => { let (to, from, c) = (d(&v[0])?, d(&v[1])?, env.calendar); let span = |a: NaiveDate, b: NaiveDate| c.ordinal(b) + c.is_workday(b) as i64 - c.ordinal(a); Ok(Val::Num(if to >= from { span(from, to) } else { -span(to, from) }.into())) }
        "ADD_DAYS" => add_days(d(&v[0])?, int(&v[1])?), "SUBTRACT_DAYS" => add_days(d(&v[0])?, int(&v[1])?.checked_neg().ok_or(OVERFLOW)?), "ADD_WEEKS" => add_days(d(&v[0])?, int(&v[1])?.checked_mul(7).ok_or(OVERFLOW)?),
        "ADD_MONTHS" => add_months(d(&v[0])?, int(&v[1])?), "ADD_YEARS" => add_months(d(&v[0])?, int(&v[1])?.checked_mul(12).ok_or(OVERFLOW)?),
        "ADD_WORKDAYS" => { let (x, k, c) = (d(&v[0])?, int(&v[1])?, env.calendar); if k == 0 { return Ok(Val::Date(x)); } if k.unsigned_abs() > 4_000_000 { return Err(RANGE.into()); } c.date(c.ordinal(x) + k - (k > 0 && !c.is_workday(x)) as i64).map(Val::Date).ok_or_else(|| RANGE.into()) }
        "FORMAT_DATE" => s(format_date(time(&v[0])?, &if v.len() > 1 { t(1) } else { "MMM D, YYYY".into() })),
        "YEAR" => Ok(Val::Num(d(&v[0])?.year().into())), "MONTH" => Ok(Val::Num(d(&v[0])?.month().into())), "QUARTER" => Ok(Val::Num((d(&v[0])?.month0() / 3 + 1).into())), "DAY" => Ok(Val::Num(d(&v[0])?.day().into())),
        "WEEKDAY" => Ok(Val::Num(d(&v[0])?.weekday().number_from_monday().into())), "WEEKNUM" => Ok(Val::Num(d(&v[0])?.iso_week().week().into())),
        "HOUR" => Ok(Val::Num(time(&v[0])?.hour().into())), "MINUTE" => Ok(Val::Num(time(&v[0])?.minute().into())),
        "EOMONTH" => { let first = d(&v[0])?.with_day(1).ok_or(RANGE)?; add_days(d(&add_months(first, num_or(1, 0)?.checked_add(1).ok_or(OVERFLOW)?)?)?, -1) }
        "HOURS_DIFF" => some(Decimal::from((time(&v[0])? - time(&v[1])?).num_minutes()).checked_div(60.into()).map(|q| q.round_dp(2))),
        "START_OF_WEEK" => { let x = d(&v[0])?; add_days(x, -(x.weekday().num_days_from_monday() as i64)) } "START_OF_MONTH" => d(&v[0])?.with_day(1).map(Val::Date).ok_or_else(|| RANGE.into()),
        _ => Err(format!("Unknown function {f}")),
    }
}
fn ln(v: &Val) -> R<Decimal> { let x = n(v)?; if x <= Decimal::ZERO { return Err("Logarithms need a number above zero".into()); } x.checked_ln().ok_or_else(|| OVERFLOW.into()) }

/// `YYYY-MM-DD`, `MMM D`, `dddd HH:mm`. Our own expansion: chrono's formatter panics on patterns it dislikes.
pub fn format_date(x: NaiveDateTime, pat: &str) -> String {
    const MON: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DAY: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let (mon, day) = (MON[x.month0() as usize], DAY[x.weekday().num_days_from_monday() as usize]);
    let h12 = match x.hour() % 12 { 0 => 12, h => h };
    let table: [(&str, String); 20] = [("YYYY", format!("{:04}", x.year())), ("YY", format!("{:02}", x.year().rem_euclid(100))), ("MMMM", mon.into()), ("MMM", mon[..3].into()), ("MM", format!("{:02}", x.month())), ("M", x.month().to_string()), ("DDDD", day.into()), ("dddd", day.into()), ("DDD", day[..3].into()), ("ddd", day[..3].into()), ("DD", format!("{:02}", x.day())), ("D", x.day().to_string()), ("HH", format!("{:02}", x.hour())), ("H", x.hour().to_string()), ("hh", format!("{h12:02}")), ("h", h12.to_string()), ("mm", format!("{:02}", x.minute())), ("ss", format!("{:02}", x.second())), ("A", if x.hour() < 12 { "AM" } else { "PM" }.into()), ("Q", ((x.month0() / 3) + 1).to_string())];
    let (mut out, mut rest) = (String::new(), pat);
    'next: while let Some(c) = rest.chars().next() {
        for (k, v) in &table { if let Some(r) = rest.strip_prefix(k) { out.push_str(v); rest = r; continue 'next; } }
        out.push(c); rest = &rest[c.len_utf8()..];
    }
    out
}
/// `#,##0.00`, `0%`, `$0.0`: decimals from the digits after the point, a comma groups thousands, the rest is literal.
pub fn format_num(x: Decimal, pat: &str) -> String {
    let is = |c: char| matches!(c, '0' | '#' | ',' | '.');
    let (Some(a), Some(b)) = (pat.find(is), pat.rfind(is)) else { return x.normalize().to_string() };
    let core = &pat[a..=b];
    let dp = core.split_once('.').map(|(_, f)| f.len().min(20)).unwrap_or(0);
    let x = if pat[b + 1..].trim_start().starts_with('%') { x.checked_mul(Decimal::ONE_HUNDRED).unwrap_or(x) } else { x };
    let t = format!("{:.*}", dp, x.abs().round_dp_with_strategy(dp as u32, MidpointAwayFromZero));
    let (i, f) = t.split_once('.').map(|(i, f)| (i.to_string(), format!(".{f}"))).unwrap_or((t.clone(), String::new()));
    let i = if core.contains(',') { i.chars().enumerate().flat_map(|(k, c)| (k > 0 && (i.len() - k) % 3 == 0).then_some(',').into_iter().chain([c])).collect() } else { i };
    let zero = t.chars().all(|c| matches!(c, '0' | '.'));
    format!("{}{}{i}{f}{}", if x.is_sign_negative() && !zero { "-" } else { "" }, &pat[..a], &pat[b + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn env() -> Env { Env { now: NaiveDate::from_ymd_opt(2026, 3, 4).unwrap().and_hms_opt(9, 30, 0).unwrap(), calendar: Calendar::weekdays() } }
    fn row(k: &str, part: &str) -> R<Val> {
        Ok(match (k, part) { ("Hours", _) => Val::Num("7.5".parse().unwrap()), ("Rate", _) => Val::Num(120.into()), ("Status", _) => Val::Str("Done".into()), ("Due", _) => Val::Date(NaiveDate::from_ymd_opt(2026, 3, 10).unwrap()), ("Plan", "days") => Val::Num(5.into()), ("Empty", _) => Val::Null, ("Tags", _) => Val::List(vec!["Red".into(), "Blue".into()]), _ => return Err(format!("Unknown column {k}")) })
    }
    fn ev(src: &str) -> R<Val> { Formula::parse(src)?.eval(&row, &env()) }
    fn t(src: &str) -> String { match ev(src) { Ok(v) => v.text(), Err(e) => format!("!{e}") } }
    #[test]
    fn arithmetic_and_precedence() {
        for (src, want) in [("1+2*3", "7"), ("(1+2)*3", "9"), ("2^3^2", "512"), ("-2^2", "-4"), ("10-4-3", "3"), ("0.1+0.2", "0.3"), ("{Hours}*{Rate}", "900"), ("7%4", "3"), ("MOD(-1,3)", "2"), ("2*-3", "-6"), ("1/0", "!Can't divide by zero"), ("{Empty}+1", "1"), ("2^0.5*2^0.5 > 1.99", "true"), ("=1+1", "2"), ("ROUND(2.5)", "3"), ("ROUND(-2.5,0)", "-3"), ("ROUND(1234,-2)", "1200"), ("ROUNDUP(1.21,1)", "1.3"), ("CEILING(7,5)", "10"), ("FLOOR(7,5)", "5"), ("SUM(1,2,{Empty})", "3"), ("AVG(1,2,3)", "2"), ("SQRT(9)", "3"), ("SQRT(-1)", "!Can't take the square root of a negative number"), ("LOG(1000)", "3"), ("POWER(2,10)", "1024")] { assert_eq!(t(src), want, "{src}"); }
    }
    #[test]
    fn logic_is_lazy_and_text_works() {
        for (src, want) in [("IF({Status}=\"done\",\"yes\",\"no\")", "yes"), ("IF(1=1,0,1/0)", "0"), ("IF(FALSE,1)", ""), ("SWITCH({Status},\"Todo\",1,\"Done\",2,3)", "2"), ("SWITCH(9,1,1,7)", "7"), ("AND(TRUE,1>2)", "false"), ("OR(1>2,3>2)", "true"), ("NOT(TRUE)", "false"), ("IFERROR(1/0,\"n/a\")", "n/a"), ("IFS(1>2,\"a\",2>1,\"b\")", "b"),
            ("CONCAT(\"a\",1,'b')", "a1b"), ("\"x\"&\"y\"", "xy"), ("LEFT(\"héllo\",2)", "hé"), ("RIGHT(\"abc\",2)", "bc"), ("RIGHT(\"abc\",9)", "abc"), ("MID(\"abcdef\",2,3)", "bcd"), ("LEN(\"héé\")", "3"), ("UPPER(\"a\")", "A"), ("PROPER(\"ada lovelace\")", "Ada Lovelace"), ("SUBSTITUTE(\"a-b\",\"-\",\"+\")", "a+b"), ("SEARCH(\"L\",\"hello\")", "3"), ("CONTAINS({Tags},\"red\")", "true"), ("\"it\"\"s\"", "it\"s"), ("TEXT(1234.5,\"$#,##0.00\")", "$1,234.50"), ("TEXT(0.256,\"0%\")", "26%"), ("TEXT(-1234567,\"#,##0\")", "-1,234,567"), ("TEXTJOIN(\"-\",\"a\",\"\",\"b\")", "a-b"), ("ISBLANK({Empty})", "true"), ("{Empty}=0", "true"), ("COALESCE({Empty},5)", "5")] { assert_eq!(t(src), want, "{src}"); }
    }
    #[test]
    fn dates() {
        for (src, want) in [("TODAY()", "2026-03-04"), ("DAYS({Due},TODAY())", "6"), ("{Due}-TODAY()", "6"), ("{Due}+5", "2026-03-15"), ("ADD_DAYS(\"2026-01-31\",1)", "2026-02-01"), ("ADD_MONTHS(\"2026-01-31\",1)", "2026-02-28"), ("ADD_YEARS(\"2024-02-29\",1)", "2025-02-28"), ("WORKDAYS({Due},TODAY())", "5"), ("WORKDAYS(\"2026-03-08\",\"2026-03-07\")", "0"), ("ADD_WORKDAYS(\"2026-03-06\",1)", "2026-03-09"), ("ADD_WORKDAYS(\"2026-03-07\",1)", "2026-03-09"), ("ADD_WORKDAYS(\"2026-03-07\",-1)", "2026-03-06"), ("ADD_WORKDAYS(\"2026-03-09\",-1)", "2026-03-06"), ("FORMAT_DATE({Due},\"DD/MM/YYYY\")", "10/03/2026"), ("FORMAT_DATE({Due},\"dddd, MMM D\")", "Tuesday, Mar 10"), ("FORMAT_DATE({Due})", "Mar 10, 2026"), ("YEAR({Due})", "2026"), ("MONTH({Due})", "3"), ("WEEKDAY({Due})", "2"), ("QUARTER({Due})", "1"), ("EOMONTH(\"2026-02-03\")", "2026-02-28"), ("DATE(2026,2,30)", "!That isn't a real date"), ("{Due}>TODAY()", "true"), ("{Due}=\"2026-03-10\"", "true"), ("{Plan#Days}*2", "10"), ("ADD_DAYS({Empty},1)", "!A date is empty"), ("HOURS_DIFF(NOW(),TODAY())", "9.5"), ("MAX({Due},TODAY())", "2026-03-10")] { assert_eq!(t(src), want, "{src}"); }
    }
    #[test]
    fn hostile_input_is_an_error_not_a_crash() {
        for src in ["", "1+", "IF(", "FOO(1)", "{a", "\"x", "1 2", "IF(1)", "@", "Hours", ")", "()", ",", "1..2", "{}"] { assert!(Formula::parse(src).is_err(), "{src}"); }
        assert!(Formula::parse(&"(".repeat(5000)).is_err()); assert!(Formula::parse(&format!("{}1", "-(".repeat(500))).is_err());
        assert!(Formula::parse(&vec!["1"; 3000].join("+")).is_err()); assert!(Formula::parse(&"9".repeat(500)).is_err());
        for src in ["REPT(\"ab\",99999999999)", "SUBSTITUTE(REPT(\"a\",50000),\"a\",REPT(\"b\",50000))", "POWER(99999,99999)", "9999999999999999999999999999*99999", "EXP(5000)", "ADD_DAYS(TODAY(),99999999999)", "ADD_DAYS(TODAY(),-99999999)", "ADD_YEARS(TODAY(),9999999)", "ADD_WORKDAYS(TODAY(),9999999999)", "ADD_WORKDAYS(TODAY(),3999999)", "DATE(999999,1,1)", "EOMONTH(\"9999-12-31\",0)", "LN(0)", "LOG(5,1)", "POWER(0,-1)", "\"a\"*2", "SUM(\"a\")"] { let r = ev(src); assert!(r.is_err(), "{src} → {r:?}"); }
        for src in ["LEFT(\"a\",-5)", "MID(\"abc\",-9,99999999999)", "MID(\"abc\",-9223372036854775808,1)", "REPLACE(\"abc\",99,99,\"x\")", "ROUND(1.5,9999)", "ROUND(5,-9999999)", "FORMAT_DATE(TODAY(),\"%Q%~é\")", "TEXT(5,\"é0é\")", "SEARCH(\"é\",\"aéb\",9)"] { let r = ev(src); assert!(r.is_ok(), "{src} → {r:?}"); }
    }
    #[test]
    fn formulas_read_each_other_and_loops_are_reported() {
        let f = |k: &str, s: &str| (k.to_string(), Formula::parse(s));
        let r = eval_all(&[f("total", "{sub}*2"), f("sub", "{Hours}+1"), f("a", "{b}"), f("b", "{a}"), f("bad", "1+")], &row, &env());
        assert_eq!(r[0], Ok(Val::Num(17.into()))); assert_eq!(r[2], Err("Circular reference".into())); assert!(r[3].is_err() && r[4].is_err());
        let deps = HashMap::from([("a".into(), vec!["b".into()]), ("b".into(), vec!["c".into()]), ("c".into(), vec!["a".into()])]);
        assert_eq!(cycle(&deps).unwrap().len(), 4); assert_eq!(cycle(&HashMap::from([("a".into(), vec!["b".into()])])), None);
    }
    #[test]
    fn renaming_a_column_touches_only_references() {
        assert_eq!(rename_ref("IF({Due Date}>1,\"{Due Date}\",{due date#End})", "Due date", "Deadline"), "IF({Deadline}>1,\"{Due Date}\",{Deadline#End})");
        assert_eq!(Formula::parse("{A}+{B}*{A}").unwrap().bind(&|n| (n == "A").then(|| "a".into())).refs(), ["a", "B"]);
    }
}
