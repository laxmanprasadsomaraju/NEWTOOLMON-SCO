//! A formula as SQL. Only the parsed tree gets here: names of functions and fields choose among pieces written below, and
//! everything a person typed between quotes or as a number goes into `lits`, which is bound as one parameter.
//!
//! What a board shows as an error is null here. So a value knows whether null means "nothing filled in" (`blank`, which counts
//! as 0 or "") or "couldn't be worked out" (`fails`, which stays empty all the way up).
use crate::{boards::model::Clock, insight::fields::{Field, Label}, sqlfilter::Ty};
use keystead_core::{formula::{At, Formula, Node, Op, Unit, UNITS, Wrong, months_in}, value::{Val, parse_date, parse_num}};
use serde_json::{Map, Value};
use std::collections::HashMap;

pub type R<T> = Result<T, Wrong>;
#[derive(Debug, Clone, Copy, PartialEq)] pub enum T { Null, Num, Text, Bool, Date, Time, List }
impl T { fn said(self) -> &'static str { match self { T::Null => "nothing", T::Num => "a number", T::Text => "text", T::Bool => "yes or no", T::Date => "a date", T::Time => "a date with a time", T::List => "a list" } } }
/// What a number counts. `Ratio`: one amount divided by another of the same kind.
#[derive(Debug, Clone, Copy, PartialEq)] pub enum U { Plain, Money, Minutes, Hours, Percent, Count, Ratio }
/// A piece of SQL and what is known about its value.
#[derive(Debug, Clone)] pub struct E { pub sql: String, pub ty: T, pub unit: U, /** The result of a division, so 0.5 may be meant as 50 %. */ pub share: bool, blank: bool, fails: bool, /** Choices of the field, id → name. */ options: Option<Map<String, Value>>, /** The id behind a name, for telling two of the same name apart. */ id: Option<String> }
/// The longest SQL one formula may become. Pieces used twice double, so this also ends formulas that would grow without end.
const LONGEST: usize = 60_000;

/// A formula that is ready to be read by others.
#[derive(Clone)] pub struct Made { pub formula: Formula, pub kind: Option<String>, pub row: Option<E> }
pub struct Reader<'a> {
    pub field: &'a dyn Fn(&str) -> Option<Field>, pub label: &'a dyn Fn(&Label, &str) -> Option<String>, pub made: &'a HashMap<String, Made>, pub clock: &'a Clock,
    pub lits: &'a mut Vec<String>, /** On totals: what the records have to supply, `<column>_0`, `<column>_1`. */ pub picks: Vec<String>, pub column: String, total: bool, deep: usize,
}
fn no<T>(at: At, m: impl Into<String>) -> R<T> { Err(Wrong { message: m.into(), at }) }
const WITHIN: &str = "formula.";
/// Functions that add up records when they get one value, or a condition and one value.
pub fn adds_up(f: &str, n: usize) -> bool { match f { "SUM" | "AVG" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "COUNT" | "COUNT_DISTINCT" | "COUNTIF" => n == 1, "SUMIF" | "AVGIF" => n == 2, "COUNT_RECORDS" => true, _ => false } }
/// Whether a formula is worked out on totals: it adds up records, or reads a formula that does.
pub fn on_totals(n: &Node, other: &dyn Fn(&str) -> bool) -> bool { match n { Node::Lit(..) => false, Node::Ref(r, ..) => other(r), Node::Neg(a) => on_totals(a, other), Node::Bin(_, a, b, _) => on_totals(a, other) || on_totals(b, other), Node::Call(f, a, _) => adds_up(f, a.len()) || a.iter().any(|x| on_totals(x, other)) } }

impl E {
    fn new(sql: impl Into<String>, ty: T) -> E { E { sql: sql.into(), ty, unit: U::Plain, share: false, blank: false, fails: false, options: None, id: None } }
    fn like(mut self, from: &[&E]) -> E { self.fails |= from.iter().any(|e| e.fails); self }
    fn may_fail(mut self) -> E { self.fails = true; self }
    fn unit(mut self, u: U, share: bool) -> E { self.unit = u; self.share = share; self }
    /// As it is, with nothing filled in standing for `none`.
    fn or(&self, none: &str) -> String { if self.blank && !self.fails { format!("coalesce({}, {none})", self.sql) } else { self.sql.clone() } }
    fn as_text(&self) -> String { match self.ty { T::Text => self.sql.clone(), T::Null => "null::text".into(), T::Num => format!("trim_scale({})::text", self.sql), T::Bool => format!("({})::text", self.sql), T::Date => format!("to_char({}, 'YYYY-MM-DD')", self.sql), T::Time => format!("to_char({}, 'YYYY-MM-DD HH24:MI')", self.sql), T::List => format!("(select string_agg(l.v, ', ') from jsonb_array_elements_text({}) l(v))", self.sql) } }
    fn text(&self) -> String { E { sql: self.as_text(), ..self.clone() }.or("''") }
    /// Whether it counts as true, as `IF` sees it.
    fn truth(&self) -> String { match self.ty { T::Bool => self.or("false"), T::Null => "false".into(), T::Num => format!("({} <> 0)", self.or("0")), T::Text => format!("(lower({}) not in ('', 'false'))", self.or("''")), T::List => format!("(coalesce({}, '[]') <> '[]')", self.sql), T::Date | T::Time => format!("({} is not null)", self.sql) } }
    fn empty(&self) -> String { match self.ty { T::Text => format!("(coalesce({}, '') = '')", self.sql), T::List => format!("(coalesce({}, '[]') = '[]')", self.sql), T::Null => "true".into(), _ => format!("({} is null)", self.sql) } }
    fn cast(&self, to: T) -> String { match (self.ty, to) { (a, b) if a == b => self.sql.clone(), (T::Null, T::Num) => "null::numeric".into(), (T::Null, T::Bool) => "null::boolean".into(), (T::Null, T::Date) => "null::date".into(), (T::Null, T::Time) => "null::timestamp".into(), (T::Null, T::List) => "null::jsonb".into(), (T::Date, T::Time) => format!("({})::timestamp", self.sql), (T::Time, T::Date) => format!("({})::date", self.sql), _ => self.as_text() } }
}
/// The one type several answers have in common: text if nothing else.
fn common(l: &[&E]) -> T { l.iter().map(|e| e.ty).filter(|t| *t != T::Null).fold(T::Null, |a, b| match (a, b) { (T::Null, b) => b, (a, b) if a == b => a, (T::Date, T::Time) | (T::Time, T::Date) => T::Time, _ => T::Text }) }
fn units(l: &[&E]) -> U { let mut n = l.iter().filter(|e| e.ty == T::Num).map(|e| e.unit); let Some(a) = n.next() else { return U::Plain }; n.fold(a, |a, b| if a == b { a } else if a == U::Plain { b } else if b == U::Plain { a } else { U::Plain }) }
fn literal(n: &Node) -> Option<&Val> { match n { Node::Lit(v, _) => Some(v), _ => None } }

impl<'a> Reader<'a> {
    pub fn new(field: &'a dyn Fn(&str) -> Option<Field>, label: &'a dyn Fn(&Label, &str) -> Option<String>, made: &'a HashMap<String, Made>, clock: &'a Clock, lits: &'a mut Vec<String>) -> Self { Reader { field, label, made, clock, lits, picks: vec![], column: String::new(), total: false, deep: 0 } }
    /// SQL of a formula for each record.
    pub fn row(&mut self, f: &Formula) -> R<E> { self.total = false; self.node(f.node()) }
    /// SQL over the lines of a group. `column` names what it needs from each record.
    pub fn over(&mut self, f: &Formula, column: &str) -> R<E> { self.total = true; self.column = column.into(); let r = self.node(f.node()); self.total = false; r }

    /// Bound with the others as one array, so nothing typed is ever part of the SQL.
    fn lit(&mut self, v: &str) -> String { let i = self.lits.iter().position(|l| l == v).unwrap_or_else(|| { self.lits.push(v.into()); self.lits.len() - 1 }) + 1; if self.total || !self.column.is_empty() { format!("(select v[{i}] from fq)") } else { format!("fx.v[{i}]") } }
    fn node(&mut self, n: &Node) -> R<E> {
        let e = match n {
            Node::Lit(v, _) => self.value(v),
            Node::Ref(r, part, at) => self.name(r, part, *at)?,
            Node::Neg(a) => { let e = self.num(a)?; E::new(format!("(-{})", e.or("0")), T::Num).like(&[&e]).unit(e.unit, e.share) }
            Node::Bin(op, a, b, at) => self.bin(*op, a, b, *at)?,
            Node::Call(f, a, at) => if self.total && adds_up(f, a.len()) { self.sum(f, a, *at)? } else if adds_up(f, a.len()) { return no(*at, "This adds up records that are already being added up. Use one total at a time, side by side"); } else { self.call(f, a, *at)? },
        };
        if e.sql.len() > LONGEST { return no(n.at(), "This formula is too much at once. Split it into two"); } Ok(e)
    }
    fn value(&mut self, v: &Val) -> E {
        match v {
            Val::Num(d) => E::new(format!("({})::numeric", self.lit(&d.normalize().to_string())), T::Num), Val::Bool(b) => E::new(if *b { "true" } else { "false" }, T::Bool),
            v => { let t = v.text(); E::new(self.lit(&t), T::Text) }
        }
    }
    fn name(&mut self, r: &str, part: &str, at: At) -> R<E> {
        if let Some(m) = self.made.get(r.strip_prefix(WITHIN).unwrap_or("")) {
            return match (&m.row, self.total) {
                (Some(e), false) => Ok(E { options: None, id: None, ..e.clone() }), (Some(_), true) => self.loose(r, at), (None, false) => no(at, format!("`{{{r}}}` is worked out on totals, so it can't be used for a single record")),
                (None, true) => { if self.deep > 12 { return no(at, "These formulas build on each other too deeply"); } self.deep += 1; let m = m.clone(); let e = self.node(m.formula.node()).map_err(|w| Wrong { at, ..w })?; self.deep -= 1; self.shaped(e, m.kind.as_deref(), at) }
            };
        }
        let whole = if part.is_empty() || part == "days" { r.to_string() } else { format!("{r}.{part}") };
        let Some(f) = (self.field)(&whole) else { return no(at, format!("There is no field `{whole}` you can use here")) };
        if self.total { return self.loose(r, at); }
        if part == "days" { let end = (self.field)(&format!("{r}.end")).ok_or_else(|| Wrong { message: format!("`{r}` has no start and end"), at })?; return Ok(E::new(format!("({} - {} + 1)::numeric", end.target.expr, f.target.expr), T::Num).blank()); }
        Ok(self.of(&f))
    }
    fn loose<X>(&self, r: &str, at: At) -> R<X> { no(at, format!("`{{{r}}}` differs from record to record, but this formula is worked out on totals. Put it in a total, such as SUM({{{r}}}) or AVG({{{r}}})")) }
    /// A field as people read it: names instead of ids, and times on the organisation's clock.
    fn of(&mut self, f: &Field) -> E {
        let x = &f.target.expr;
        let mut e = match (f.target.ty, &f.label) {
            // Whole numbers would be divided without a rest.
            (Ty::Num, _) => E::new(format!("({x})::numeric"), T::Num).unit(match f.format { Some("money") => U::Money, Some("percent") => U::Percent, Some("minutes") => U::Minutes, Some("hours") => U::Hours, _ => U::Plain }, false),
            (Ty::Bool, _) => E::new(x, T::Bool), (Ty::Date, _) => E::new(x, T::Date), (Ty::Datetime, _) => { let tz = self.lit(&self.clock.tz.clone()); E::new(format!("({x} at time zone {tz})"), T::Time) }
            (Ty::List, l) => { let (v, options) = match l { Label::Options(o) => { let o = names(o); let m = self.lit(&Value::Object(o.clone()).to_string()); (format!("coalesce({m}::jsonb->>l.v, l.v)"), Some(o)) } l => ((self.label)(l, "l.v").unwrap_or_else(|| "l.v".into()), None) }; let mut e = E::new(format!("(select coalesce(jsonb_agg(to_jsonb({v})), '[]') from jsonb_array_elements_text(coalesce({x}, '[]')) l(v))"), T::List); e.options = options; e }
            (_, Label::Options(o)) => { let o = names(o); let m = self.lit(&Value::Object(o.clone()).to_string()); let mut e = E::new(format!("coalesce({m}::jsonb->>({x})::text, ({x})::text)"), T::Text); e.options = Some(o); e }
            (_, Label::Words) => E::new(format!("f_words(({x})::text)"), T::Text),
            (_, Label::None) => E::new(format!("({x})::text"), T::Text), (_, l) => E::new((self.label)(l, x).unwrap_or_else(|| "null::text".into()), T::Text),
        };
        e.id = Some(x.clone()); e.blank = f.target.ty != Ty::Bool; e
    }

    // ───────────── what a slot takes ─────────────
    fn num(&mut self, n: &Node) -> R<E> {
        if let Some(Val::Str(t)) = literal(n) { return match parse_num(t) { Some(d) => Ok(self.value(&Val::Num(d))), None => no(n.at(), format!("`{}` isn't a number", t.chars().take(40).collect::<String>())) }; }
        let e = self.node(n)?; match e.ty { T::Num => Ok(e), T::Null => Ok(E::new("0::numeric", T::Num)), T::Bool => Ok(E::new(format!("({})::int::numeric", e.or("false")), T::Num).like(&[&e])), t => no(n.at(), format!("A number goes here, and this is {}", t.said())) }
    }
    fn n(&mut self, n: &Node) -> R<(String, E)> { let e = self.num(n)?; Ok((e.or("0"), e)) }
    /// A date, and whether it can be missing. A date that isn't there is never guessed.
    fn date(&mut self, n: &Node, time: bool) -> R<E> {
        if let Some(Val::Str(t)) = literal(n) { return match parse_date(t.trim()) { Some(d) => { let l = self.lit(&d.to_string()); Ok(E::new(format!("({l})::{}", if time { "timestamp" } else { "date" }), if time { T::Time } else { T::Date })) } None => no(n.at(), "Write a date as \"2026-03-31\"") }; }
        let e = self.node(n)?; match e.ty { T::Date | T::Time => { let to = if time { T::Time } else { T::Date }; let mut d = E::new(e.cast(to), to).like(&[&e]); d.fails |= e.blank; Ok(d) } t => no(n.at(), format!("A date goes here, and this is {}", t.said())) }
    }
    fn words(&mut self, n: &Node) -> R<(String, E)> { let e = self.node(n)?; Ok((e.text(), e)) }
    fn truth(&mut self, n: &Node) -> R<(String, E)> { let e = self.node(n)?; Ok((e.truth(), e)) }

    fn bin(&mut self, op: Op, a: &Node, b: &Node, at: At) -> R<E> {
        match op {
            Op::Eq | Op::Ne => { let e = self.same(a, b, at)?; return Ok(if op == Op::Ne { E { sql: format!("(not {})", e.sql), ..e } } else { e }); }
            Op::Lt | Op::Le | Op::Gt | Op::Ge => return self.order(op, a, b, at),
            Op::Cat => { let ((x, p), (y, q)) = (self.words(a)?, self.words(b)?); return Ok(E::new(format!("f_short({x} || {y})"), T::Text).like(&[&p, &q])); }
            Op::Add | Op::Sub => {
                let is = |e: &E| matches!(e.ty, T::Date | T::Time); let (p, q) = (self.node(a)?, self.node(b)?);
                if is(&p) && is(&q) && op == Op::Sub { return Ok(E::new(format!("({} - {})::numeric", p.cast(T::Date), q.cast(T::Date)), T::Num).may_fail()); }
                if is(&p) && !is(&q) { let (k, e) = self.n(b)?; return Ok(E::new(format!("f_days({}, {}({k}))", p.cast(T::Date), if op == Op::Sub { "-" } else { "" }), T::Date).like(&[&e]).may_fail()); }
                if is(&q) && !is(&p) && op == Op::Add { let (k, e) = self.n(a)?; return Ok(E::new(format!("f_days({}, {k})", q.cast(T::Date)), T::Date).like(&[&e]).may_fail()); }
                if is(&p) || is(&q) { return no(at, "Dates can be subtracted from each other, or moved by a number of days"); }
                if op == Op::Add && (p.ty == T::Text || q.ty == T::Text) && !(literal(a).is_some() && literal(b).is_some()) { return no(at, "To put text together use & instead of +"); }
            }
            _ => {}
        }
        let ((x, p), (y, q)) = (self.n(a)?, self.n(b)?); let out = |sql: String| E::new(sql, T::Num).like(&[&p, &q]);
        Ok(match op {
            Op::Add => out(format!("({x} + {y})")).unit(units(&[&p, &q]), (p.share || q.share) && p.unit != U::Percent && q.unit != U::Percent), Op::Sub => out(format!("({x} - {y})")).unit(units(&[&p, &q]), (p.share || q.share) && p.unit != U::Percent && q.unit != U::Percent),
            Op::Mul => { let (x, y) = (self.held(a, x), self.held(b, y)); let mut e = out(format!("({} * {})", x.0, y.0)).unit(product(p.unit, q.unit), p.share && q.share); e.fails |= x.1 || y.1; e } Op::Div => { let (x, y) = (self.held(a, x), self.held(b, y)); let held = x.1 || y.1; let (x, y) = (x.0, y.0); let whole = matches!(literal(b), Some(Val::Num(_))); let mut e = divide(&x, &p, &y, &q, whole); e.fails |= held; e }
            Op::Mod => out(format!("f_mod({x}, {y})")).may_fail(), _ => out(format!("f_power({x}, {y})")).may_fail(),
        })
    }
    /// One side of * or /. Whatever was worked out already stays within the numbers a board can hold, or is empty, so a long chain never grows past what a number may be.
    fn held(&self, n: &Node, x: String) -> (String, bool) { match n { Node::Lit(..) | Node::Ref(..) => (x, false), Node::Call(f, a, _) if self.total && adds_up(f, a.len()) => (x, false), _ => (format!("f_held({x})"), true) } }
    /// Equal as people mean it: capitals don't count, and nothing filled in is the same as "", 0 and no.
    fn same(&mut self, a: &Node, b: &Node, at: At) -> R<E> {
        if literal(a).is_some() && literal(b).is_none() { return self.same(b, a, at); }
        let p = self.node(a)?; let e = self.same_as(&p, b, at)?; Ok(e)
    }
    fn same_as(&mut self, p: &E, b: &Node, at: At) -> R<E> {
        if let Some(Val::Str(t)) = literal(b) {
            // The key of a choice works as well as its name.
            if let Some(name) = p.options.as_ref().and_then(|o| o.get(t)).and_then(Value::as_str) { let l = self.lit(name); return Ok(E::new(format!("(lower({}) = lower({l}))", p.text()), T::Bool).like(&[p])); }
            if t.is_empty() { return Ok(E::new(match p.ty { T::Num => format!("({} = 0)", p.or("0")), T::Bool => format!("(not {})", p.or("false")), _ => p.empty() }, T::Bool).like(&[p])); }
        }
        let q = match p.ty { T::Num if literal(b).is_some() => self.num(b)?, T::Date | T::Time if literal(b).is_some() => { let e = self.date(b, false)?; return Ok(E::new(format!("({} is not distinct from {})", p.cast(T::Date), e.sql), T::Bool).like(&[p])); } _ => self.node(b)? };
        let day = |e: &E| matches!(e.ty, T::Date | T::Time);
        Ok(match (p.ty, q.ty) {
            (T::Num, T::Num) => E::new(format!("({} = {})", p.or("0"), q.or("0")), T::Bool), (T::Bool, T::Bool) => E::new(format!("({} = {})", p.or("false"), q.or("false")), T::Bool), (T::Bool, T::Num) | (T::Num, T::Bool) => { let n = |e: &E| if e.ty == T::Bool { format!("({})::int::numeric", e.or("false")) } else { e.or("0") }; E::new(format!("({} = {})", n(p), n(&q)), T::Bool) }
            _ if day(p) && day(&q) => { let to = if p.ty == T::Time && q.ty == T::Time { T::Time } else { T::Date }; if p.fails || q.fails { E::new(format!("({} = {})", p.cast(to), q.cast(to)), T::Bool) } else { E::new(format!("({} is not distinct from {})", p.cast(to), q.cast(to)), T::Bool) } }
            _ if day(p) || day(&q) || ((p.ty == T::Num) != (q.ty == T::Num)) => return no(at, format!("This compares {} with {}", p.ty.said(), q.ty.said())),
            _ => E::new(format!("(lower({}) = lower({}))", p.text(), q.text()), T::Bool),
        }.like(&[p, &q]))
    }
    fn order(&mut self, op: Op, a: &Node, b: &Node, at: At) -> R<E> {
        let sign = match op { Op::Lt => "<", Op::Le => "<=", Op::Gt => ">", _ => ">=" }; let day = |e: &E| matches!(e.ty, T::Date | T::Time);
        let (p, q) = (self.node(a)?, self.node(b)?);
        if day(&p) || day(&q) { let both = p.ty == T::Time && q.ty == T::Time; let (p, q) = (self.date(a, both)?, self.date(b, both)?); return Ok(E::new(format!("({} {sign} {})", p.sql, q.sql), T::Bool).like(&[&p, &q])); }
        if p.ty != T::Text && q.ty != T::Text || literal(a).is_some() != literal(b).is_some() && (p.ty == T::Num || q.ty == T::Num) { let ((x, p), (y, q)) = (self.n(a)?, self.n(b)?); return Ok(E::new(format!("({x} {sign} {y})"), T::Bool).like(&[&p, &q])); }
        if p.ty != q.ty { return no(at, format!("This compares {} with {}", p.ty.said(), q.ty.said())); }
        Ok(E::new(format!("(lower({}) collate \"C\" {sign} lower({}) collate \"C\")", p.text(), q.text()), T::Bool).like(&[&p, &q]))
    }

    // ───────────── adding up records ─────────────
    fn pick(&mut self, sql: String) -> String { let c = format!("{}_{}", self.column, self.picks.len()); if let Some(i) = self.picks.iter().position(|p| *p == sql) { return format!("{}_{i}", self.column); } self.picks.push(sql); c }
    /// One value of each record, worked out before the records are added up.
    fn each(&mut self, n: &Node) -> R<E> { self.total = false; let e = self.node(n); self.total = true; e }
    fn sum(&mut self, f: &str, a: &[Node], at: At) -> R<E> {
        if f == "COUNT_RECORDS" { return Ok(E::new("count(*)::numeric", T::Num).unit(U::Count, false)); }
        if self.picks.len() > 40 { return no(at, "This formula adds up too many different things"); }
        let only = if f.ends_with("IF") { let e = self.each(&a[0])?; let c = self.pick(e.truth()); if f == "COUNTIF" { return Ok(E::new(format!("(count(*) filter (where {c}))::numeric"), T::Num).unit(U::Count, false)); } format!(" filter (where {c})") } else { String::new() };
        let arg = &a[a.len() - 1]; let mut e = self.each(arg)?;
        if f == "COUNT" { let c = self.pick(match e.ty { T::Bool => e.sql.clone(), _ => format!("(not {})", e.empty()) }); return Ok(E::new(format!("(count(*) filter (where {c}))::numeric"), T::Num).unit(U::Count, false)); }
        if f == "COUNT_DISTINCT" { if e.ty == T::List { return no(arg.at(), "A list holds several values, so different ones can't be counted"); } let c = self.pick(e.id.unwrap_or_else(|| if e.ty == T::Text { format!("nullif({}, '')", e.sql) } else { e.sql.clone() })); return Ok(E::new(format!("count(distinct {c})::numeric"), T::Num)); }
        if e.ty == T::Bool { e = E::new(format!("({})::int::numeric", e.sql), T::Num).like(&[&e]); }
        if !(e.ty == T::Num || matches!(f, "MIN" | "MAX") && matches!(e.ty, T::Date | T::Time)) { return no(arg.at(), format!("{f} needs a number, and this is {}", e.ty.said())); }
        // Percentages of single records have no sum that means anything.
        if matches!(f, "SUM" | "SUMIF") && (e.unit == U::Percent || e.unit == U::Ratio) { return no(at, "Percentages can't be added up. Add up the two amounts and divide the totals"); }
        let c = self.pick(e.sql.clone()); let (sql, ty) = match f { "SUM" | "SUMIF" => (format!("coalesce(sum({c}){only}, 0)"), T::Num), "AVG" | "AVERAGE" | "AVGIF" => (format!("avg({c}){only}"), T::Num), "MIN" => (format!("min({c})"), e.ty), "MAX" => (format!("max({c})"), e.ty), _ => (format!("(percentile_cont(0.5) within group (order by f_float({c})))::numeric"), T::Num) };
        let mut out = E::new(sql, ty).unit(e.unit, e.share); out.fails = !matches!(f, "SUM" | "SUMIF"); Ok(out)
    }

    // ───────────── functions ─────────────
    fn call(&mut self, f: &str, a: &[Node], at: At) -> R<E> {
        let ok = |sql: String, ty: T, from: &[&E]| E::new(sql, ty).like(from);
        Ok(match f {
            "TRUE" => E::new("true", T::Bool), "FALSE" => E::new("false", T::Bool),
            "IF" => { let c = self.truth(&a[0])?; let (x, y) = (self.node(&a[1])?, a.get(2).map(|n| self.node(n)).transpose()?); choose(vec![(c, x)], y) }
            "IFS" => { let mut l = vec![]; let mut last = None; for p in a.chunks(2) { if p.len() < 2 { last = Some(self.node(&p[0])?); } else { l.push((self.truth(&p[0])?, self.node(&p[1])?)); } } choose(l, last) }
            "SWITCH" => { let v = self.node(&a[0])?; let mut l = vec![]; let mut last = None; for p in a[1..].chunks(2) { if p.len() < 2 { last = Some(self.node(&p[0])?); } else { let s = self.same_as(&v, &p[0], p[0].at())?; l.push(((s.sql.clone(), s), self.node(&p[1])?)); } } choose(l, last) }
            "AND" | "OR" => { let l = a.iter().map(|n| self.truth(n)).collect::<R<Vec<_>>>()?; let j = l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(if f == "AND" { " and " } else { " or " }); ok(format!("({j})"), T::Bool, &l.iter().map(|x| &x.1).collect::<Vec<_>>()) }
            "XOR" => { let l = a.iter().map(|n| self.truth(n)).collect::<R<Vec<_>>>()?; let j = l.iter().map(|x| format!("({})::int", x.0)).collect::<Vec<_>>().join(" + "); ok(format!("(({j}) % 2 = 1)"), T::Bool, &l.iter().map(|x| &x.1).collect::<Vec<_>>()) }
            "NOT" => { let (x, e) = self.truth(&a[0])?; ok(format!("(not {x})"), T::Bool, &[&e]) }
            "IFERROR" => { let (x, y) = (self.node(&a[0])?, self.node(&a[1])?); if !x.fails { return Ok(x); } let t = common(&[&x, &y]); let mut e = E::new(format!("coalesce({}, {})", x.cast(t), y.cast(t)), t).unit(units(&[&x, &y]), x.share); e.fails = y.fails; e.blank = y.blank; e }
            "ISERROR" => { let e = self.node(&a[0])?; E::new(if e.fails { format!("({} is null)", e.sql) } else { "false".into() }, T::Bool) }
            "ISBLANK" => { let e = self.node(&a[0])?; E::new(e.empty(), T::Bool) } "ISNUMBER" => { let e = self.node(&a[0])?; E::new(if e.ty == T::Num { format!("({} is not null)", e.sql) } else { "false".into() }, T::Bool) }
            "COALESCE" => { let l = a.iter().map(|n| self.node(n)).collect::<R<Vec<_>>>()?; let r: Vec<&E> = l.iter().collect(); let t = common(&r); let j = l.iter().map(|e| match t { T::Text => format!("nullif({}, '')", e.cast(t)), T::List => format!("nullif({}, '[]')", e.cast(t)), _ => e.cast(t) }).collect::<Vec<_>>().join(", "); let mut e = ok(format!("coalesce({j})"), if t == T::Null { T::Text } else { t }, &r).unit(units(&r), l.iter().any(|e| e.share)); e.blank = l.iter().all(|e| e.blank); e }

            "COUNTIF" => { let l = a.iter().map(|n| self.truth(n)).collect::<R<Vec<_>>>()?; let j = l.iter().map(|x| format!("({})::int", x.0)).collect::<Vec<_>>().join(" + "); ok(format!("({j})::numeric"), T::Num, &l.iter().map(|x| &x.1).collect::<Vec<_>>()) }
            "SUMIF" | "AVGIF" => { if a.len() % 2 == 1 { return no(at, format!("{f} needs a condition and a number, in pairs")); } let mut l = vec![]; let mut from = vec![]; for p in a.chunks(2) { let (c, e) = self.truth(&p[0])?; let x = self.num(&p[1])?; l.push(format!("case when {c} then {} end", x.sql)); from.push(e); from.push(x); } let r: Vec<&E> = from.iter().collect(); let mut e = ok(if f == "SUMIF" { format!("({})", l.iter().map(|x| format!("coalesce({x}, 0)")).collect::<Vec<_>>().join(" + ")) } else { format!("f_avg(array[{}]::numeric[])", l.join(", ")) }, T::Num, &r).unit(units(&r), false); e.blank = f != "SUMIF"; e }
            "SUM" | "PRODUCT" | "AVG" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" => {
                let first = self.node(&a[0])?; let l = if matches!(f, "MIN" | "MAX") && matches!(first.ty, T::Date | T::Time) { a.iter().map(|n| self.date(n, first.ty == T::Time)).collect::<R<Vec<_>>>()? } else { a.iter().map(|n| self.num(n)).collect::<R<Vec<_>>>()? }; let r: Vec<&E> = l.iter().collect(); let t = l[0].ty;
                let j = |none: Option<&str>, with: &str| l.iter().map(|e| none.map_or(e.sql.clone(), |n| e.or(n))).collect::<Vec<_>>().join(with);
                let mut e = E::new(match f { "SUM" => format!("({})", j(Some("0"), " + ")), "PRODUCT" => l.iter().map(|e| e.or("1")).reduce(|x, y| format!("f_held({x} * f_held({y}))")).unwrap_or_default(), "MIN" => format!("least({})", j(None, ", ")), "MAX" => format!("greatest({})", j(None, ", ")), "MEDIAN" => format!("f_median(array[{}])", j(None, ", ")), _ => format!("f_avg(array[{}])", j(None, ", ")) }, t).unit(units(&r), l.iter().any(|e| e.share));
                // An empty date among several is left out here, as an empty number is.
                e.fails = t == T::Num && (l.iter().any(|e| e.fails) || f == "PRODUCT" && l.len() > 1); e.blank = !matches!(f, "SUM" | "PRODUCT"); e
            }
            "COUNT" => { let l = a.iter().map(|n| self.node(n)).collect::<R<Vec<_>>>()?; ok(format!("({})::numeric", l.iter().map(|e| format!("(not {})::int", e.empty())).collect::<Vec<_>>().join(" + ")), T::Num, &l.iter().collect::<Vec<_>>()) }
            "COUNT_DISTINCT" => { let l = a.iter().map(|n| self.node(n)).collect::<R<Vec<_>>>()?; ok(format!("f_distinct(array[{}])", l.iter().map(E::as_text).collect::<Vec<_>>().join(", ")), T::Num, &l.iter().collect::<Vec<_>>()) }

            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => { let (x, e) = self.n(&a[0])?; let (p, q) = match a.get(1) { Some(n) => self.n(n)?, None => ("0".into(), E::new("0", T::Num)) }; ok(match f { "ROUND" => format!("round({x}, f_places({p}))"), "ROUNDUP" => format!("f_round_up({x}, {p})"), _ => format!("trunc({x}, f_places({p}))") }, T::Num, &[&e, &q]).unit(e.unit, e.share) }
            "CEILING" | "FLOOR" => { let (x, e) = self.n(&a[0])?; let (m, q) = match a.get(1) { Some(n) => self.n(n)?, None => ("1".into(), E::new("1", T::Num)) }; ok(format!("f_step({x}, {m}, {})", f == "CEILING"), T::Num, &[&e, &q]).unit(e.unit, false) }
            "ABS" | "INT" | "TRUNC" | "SIGN" => { let (x, e) = self.n(&a[0])?; ok(format!("{}({x})", match f { "ABS" => "abs", "INT" => "floor", "TRUNC" => "trunc", _ => "sign" }), T::Num, &[&e]).unit(if f == "SIGN" { U::Plain } else { e.unit }, e.share && f != "SIGN") }
            "SQRT" | "EXP" | "LN" => { let (x, _) = self.n(&a[0])?; E::new(format!("f_{}({x})", f.to_lowercase()), T::Num).may_fail() }
            "LOG" => { let (x, _) = self.n(&a[0])?; let b = match a.get(1) { Some(n) => self.n(n)?.0, None => "10".into() }; E::new(format!("round(f_ln({x}) / nullif(f_ln({b}), 0), 12)"), T::Num).may_fail() }
            "MOD" => return self.bin(Op::Mod, &a[0], &a[1], at), "POWER" => return self.bin(Op::Pow, &a[0], &a[1], at), "DIVIDE" => return self.bin(Op::Div, &a[0], &a[1], at), "MULTIPLY" => return self.bin(Op::Mul, &a[0], &a[1], at), "MINUS" => return self.bin(Op::Sub, &a[0], &a[1], at),
            "NUMBER" | "VALUE" => { let (x, _) = self.words(&a[0])?; E::new(format!("f_number({x})"), T::Num).may_fail() }

            "CONCAT" | "CONCATENATE" => { let l = a.iter().map(|n| self.words(n)).collect::<R<Vec<_>>>()?; ok(format!("f_short({})", l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" || ")), T::Text, &l.iter().map(|x| &x.1).collect::<Vec<_>>()) }
            "JOIN" | "TEXTJOIN" => { let l = a.iter().map(|n| self.words(n)).collect::<R<Vec<_>>>()?; ok(format!("f_short(concat_ws({}, {}))", l[0].0, l[1..].iter().map(|x| format!("nullif({}, '')", x.0)).collect::<Vec<_>>().join(", ")), T::Text, &l.iter().map(|x| &x.1).collect::<Vec<_>>()) }
            "LEFT" | "RIGHT" => { let (x, e) = self.words(&a[0])?; let (k, q) = match a.get(1) { Some(n) => self.n(n)?, None => ("1".into(), E::new("1", T::Num)) }; ok(if f == "LEFT" { format!("left({x}, greatest(f_int({k}), 0))") } else { format!("f_right({x}, {k})") }, T::Text, &[&e, &q]) }
            "MID" => { let ((x, e), (s, p), (k, q)) = (self.words(&a[0])?, self.n(&a[1])?, self.n(&a[2])?); ok(format!("f_middle({x}, {s}, {k})"), T::Text, &[&e, &p, &q]) }
            "LEN" => { let (x, e) = self.words(&a[0])?; ok(format!("length({x})::numeric"), T::Num, &[&e]) }
            "UPPER" | "LOWER" | "PROPER" | "TRIM" => { let (x, e) = self.words(&a[0])?; ok(match f { "UPPER" => format!("upper({x})"), "LOWER" => format!("lower({x})"), "PROPER" => format!("initcap({x})"), _ => format!("btrim(regexp_replace({x}, '\\s+', ' ', 'g'))") }, T::Text, &[&e]) }
            "SUBSTITUTE" => { let ((x, e), (y, p), (z, q)) = (self.words(&a[0])?, self.words(&a[1])?, self.words(&a[2])?); ok(format!("f_swap({x}, {y}, {z})"), T::Text, &[&e, &p, &q]).may_fail() }
            "REPLACE" => { let ((x, e), (s, p), (k, q), (y, r)) = (self.words(&a[0])?, self.n(&a[1])?, self.n(&a[2])?, self.words(&a[3])?); ok(format!("f_splice({x}, {s}, {k}, {y})"), T::Text, &[&e, &p, &q, &r]) }
            "SEARCH" | "FIND" => { let ((x, e), (y, p)) = (self.words(&a[0])?, self.words(&a[1])?); let (k, q) = match a.get(2) { Some(n) => self.n(n)?, None => ("1".into(), E::new("1", T::Num)) }; let fold = |s: &str| if f == "SEARCH" { format!("lower({s})") } else { s.to_string() }; ok(format!("f_position({}, {}, {k})", fold(&x), fold(&y)), T::Num, &[&e, &p, &q]) }
            "CONTAINS" => { let e = self.node(&a[0])?; let (y, q) = self.words(&a[1])?; ok(if e.ty == T::List { format!("(exists (select 1 from jsonb_array_elements_text({}) l(v) where lower(l.v) = lower({y})))", e.sql) } else { format!("(strpos(lower({}), lower({y})) > 0)", e.text()) }, T::Bool, &[&e, &q]) }
            "STARTSWITH" | "ENDSWITH" => { let ((x, e), (y, q)) = (self.words(&a[0])?, self.words(&a[1])?); ok(if f == "STARTSWITH" { format!("starts_with(lower({x}), lower({y}))") } else { format!("starts_with(reverse(lower({x})), reverse(lower({y})))") }, T::Bool, &[&e, &q]) }
            "EXACT" => { let ((x, e), (y, q)) = (self.words(&a[0])?, self.words(&a[1])?); ok(format!("({x} = {y})"), T::Bool, &[&e, &q]) }
            "REPT" => { let ((x, e), (k, q)) = (self.words(&a[0])?, self.n(&a[1])?); ok(format!("f_repeat({x}, {k})"), T::Text, &[&e, &q]).may_fail() }
            "TEXT" => { let e = self.node(&a[0])?; match (e.ty, a.get(1)) { (_, None) => ok(e.text(), T::Text, &[&e]), (T::Date | T::Time, Some(p)) => return self.pattern(&a[0], Some(p)), (T::Num, Some(p)) => self.figure(&e, p)?, _ => return no(a[0].at(), "A pattern works on numbers and dates") } }

            "TODAY" => { let d = self.lit(&self.clock.today().to_string()); E::new(format!("({d})::date"), T::Date) } "NOW" => { let d = self.lit(&self.clock.env.now.format("%Y-%m-%d %H:%M:%S").to_string()); E::new(format!("({d})::timestamp"), T::Time) }
            "DATE" => { let (y, m, d) = (self.n(&a[0])?.0, self.n(&a[1])?.0, self.n(&a[2])?.0); E::new(format!("f_date({y}, {m}, {d})"), T::Date).may_fail() }
            "DAYS" => { let (z, x) = (self.date(&a[0], false)?, self.date(&a[1], false)?); ok(format!("({} - {})::numeric", z.sql, x.sql), T::Num, &[&z, &x]) }
            "WORKDAYS" => { let (z, x) = (self.date(&a[0], false)?, self.date(&a[1], false)?); let w = self.workdays(); ok(format!("f_workdays({}, {}, {w})", z.sql, x.sql), T::Num, &[&z, &x]) }
            "ADD_WORKDAYS" => { let x = self.date(&a[0], false)?; let k = self.n(&a[1])?.0; let w = self.workdays(); E::new(format!("f_add_workdays({}, {k}, {w})", x.sql), T::Date).may_fail() }
            "ADD_DAYS" | "SUBTRACT_DAYS" | "ADD_WEEKS" | "SUBTRACT_WEEKS" => { let x = self.date(&a[0], false)?; let k = self.n(&a[1])?.0; let by = if f.ends_with("WEEKS") { 7 } else { 1 } * if f.starts_with("ADD") { 1 } else { -1 }; E::new(format!("f_days({}, trunc({k}) * {by})", x.sql), T::Date).may_fail() }
            "ADD_MONTHS" | "ADD_QUARTERS" | "ADD_YEARS" | "SUBTRACT_MONTHS" | "SUBTRACT_QUARTERS" | "SUBTRACT_YEARS" => { let x = self.date(&a[0], false)?; let k = self.n(&a[1])?.0; E::new(format!("f_months({}, trunc({k}) * {})", x.sql, months_in(f)), T::Date).may_fail() }
            "DATE_DIFF" => {
                let Some(u) = literal(&a[2]).and_then(|v| Unit::of(&v.text())) else { return no(a[2].at(), format!("Write the unit in quotes: {UNITS}")) }; let clock = matches!(u, Unit::Hours | Unit::Minutes); let (x, z) = (self.date(&a[0], clock)?, self.date(&a[1], clock)?); let (p, q) = (&x.sql, &z.sql);
                ok(match u { Unit::Minutes => format!("f_minutes({p}, {q})"), Unit::Hours => format!("round(f_minutes({p}, {q}) / 60, 2)"), Unit::Days => format!("({q} - {p})::numeric"), Unit::Weeks => format!("trunc(({q} - {p}) / 7.0)"), Unit::Months => format!("f_months_between({p}, {q})"), Unit::Quarters => format!("trunc(f_months_between({p}, {q}) / 3)"), Unit::Years => format!("trunc(f_months_between({p}, {q}) / 12)") }, T::Num, &[&x, &z])
            }
            "HOURS_DIFF" => { let (z, x) = (self.date(&a[0], true)?, self.date(&a[1], true)?); ok(format!("round(f_minutes({}, {}) / 60, 2)", x.sql, z.sql), T::Num, &[&z, &x]).unit(U::Hours, false) }
            "FORMAT_DATE" => return self.pattern(&a[0], a.get(1)),
            "YEAR" | "QUARTER" | "MONTH" | "DAY" | "WEEKDAY" | "WEEKNUM" => { let x = self.date(&a[0], false)?; ok(format!("extract({} from {})", match f { "WEEKDAY" => "isodow", "WEEKNUM" => "week", "YEAR" => "year", "QUARTER" => "quarter", "MONTH" => "month", _ => "day" }, x.sql), T::Num, &[&x]) }
            "HOUR" | "MINUTE" => { let x = self.date(&a[0], true)?; ok(format!("extract({} from {})", f.to_lowercase(), x.sql), T::Num, &[&x]) }
            "EOMONTH" => { let x = self.date(&a[0], false)?; let k = match a.get(1) { Some(n) => self.n(n)?.0, None => "0".into() }; E::new(format!("f_days(f_months(f_first({}, 1), trunc({k}) + 1), -1)", x.sql), T::Date).may_fail() }
            "START_OF_WEEK" => { let x = self.date(&a[0], false)?; let w = self.clock.week_start; ok(format!("f_days({0}, -f_week_day({0}, {w}))", x.sql), T::Date, &[&x]) } "END_OF_WEEK" => { let x = self.date(&a[0], false)?; let w = self.clock.week_start; ok(format!("f_days({0}, 6 - f_week_day({0}, {w}))", x.sql), T::Date, &[&x]) }
            "START_OF_MONTH" | "START_OF_QUARTER" | "START_OF_YEAR" => { let x = self.date(&a[0], false)?; ok(format!("f_first({}, {})", x.sql, months_in(f)), T::Date, &[&x]) }
            "END_OF_MONTH" | "END_OF_QUARTER" | "END_OF_YEAR" => { let x = self.date(&a[0], false)?; let k = months_in(f); ok(format!("f_days(f_months(f_first({}, {k}), {k}), -1)", x.sql), T::Date, &[&x]) }
            "WEEK_IN_MONTH" => { let x = self.date(&a[0], false)?; let w = self.clock.week_start; ok(format!("trunc((extract(day from {0}) - 1 + f_week_day(f_first({0}, 1), {w})) / 7 + 1)", x.sql), T::Num, &[&x]) }
            "DAY_NAME" => { let x = self.date(&a[0], false)?; ok(format!("to_char({}, 'FMDay')", x.sql), T::Text, &[&x]) } "MONTH_NAME" => { let x = self.date(&a[0], false)?; ok(format!("to_char({}, 'FMMonth')", x.sql), T::Text, &[&x]) }
            _ => return no(at, format!("{f} works on boards, not in reports")),
        })
    }
    fn workdays(&mut self) -> String { use keystead_core::schedule::Calendar; let c: Calendar = self.clock.env.calendar; let monday = chrono::NaiveDate::from_ymd_opt(2024, 1, 1).unwrap_or_default(); let l: Vec<String> = (0..7).filter(|i| c.is_workday(monday + chrono::Days::new(*i))).map(|i| (i + 1).to_string()).collect(); format!("({})::int[]", self.lit(&format!("{{{}}}", l.join(",")))) }
    /// A date in words. The pattern is rewritten piece by piece, and what isn't a piece of a date stays as typed.
    fn pattern(&mut self, x: &Node, p: Option<&Node>) -> R<E> {
        const PARTS: [(&str, &str); 20] = [("YYYY", "YYYY"), ("YY", "YY"), ("MMMM", "FMMonth"), ("MMM", "Mon"), ("MM", "MM"), ("M", "FMMM"), ("DDDD", "FMDay"), ("dddd", "FMDay"), ("DDD", "Dy"), ("ddd", "Dy"), ("DD", "DD"), ("D", "FMDD"), ("HH", "HH24"), ("H", "FMHH24"), ("hh", "HH12"), ("h", "FMHH12"), ("mm", "MI"), ("ss", "SS"), ("A", "AM"), ("Q", "Q")];
        let e = self.date(x, true)?; let said = match p { None => "MMM D, YYYY".to_string(), Some(p) => match literal(p) { Some(v) if v.text().len() <= 60 => v.text(), Some(_) => return no(p.at(), "This pattern is too long"), None => return no(p.at(), "Write the pattern in quotes, such as \"MMM D, YYYY\"") } };
        let (mut out, mut rest) = (String::new(), said.as_str());
        'next: while let Some(c) = rest.chars().next() { for (k, v) in PARTS { if let Some(r) = rest.strip_prefix(k) { out.push_str(v); rest = r; continue 'next; } } if matches!(c, '"' | '\\') { out.push_str(if c == '"' { "\\\"" } else { "\"\\\\\"" }); } else { out.push('"'); out.push(c); out.push('"'); } rest = &rest[c.len_utf8()..]; }
        let l = self.lit(&out); Ok(E::new(format!("to_char({}, {l})", e.sql), T::Text).like(&[&e]))
    }
    /// `#,##0.00`, as `format_num` reads it.
    fn figure(&mut self, e: &E, p: &Node) -> R<E> {
        let Some(v) = literal(p) else { return no(p.at(), "Write the pattern in quotes, such as \"#,##0.00\"") }; let pat = v.text(); let is = |c: char| matches!(c, '0' | '#' | ',' | '.'); let (Some(a), Some(b)) = (pat.find(is), pat.rfind(is)) else { return Ok(E::new(e.text(), T::Text).like(&[e])) };
        let core = &pat[a..=b]; let places = core.split_once('.').map_or(0, |x| x.1.len().min(20)); let (before, after) = (self.lit(&pat[..a]), self.lit(&pat[b + 1..]));
        Ok(E::new(format!("f_format({}, {places}, {}, {}, {before}, {after})", if e.blank { e.sql.clone() } else { e.or("0") }, core.contains(','), pat[b + 1..].trim_start().starts_with('%')), T::Text).like(&[e]))
    }

    // ───────────── the answer ─────────────
    /// The value in the kind that was chosen, or the one the formula has by itself.
    pub fn shaped(&mut self, e: E, kind: Option<&str>, at: At) -> R<E> {
        let kind = kind.unwrap_or_else(|| guess(&e)); let wrong = |want: &str| no(at, format!("This gives {}, so it can't be shown as {want}", e.ty.said())); let (fails, blank) = (e.fails, e.blank);
        let mut out = match (kind, e.ty) {
            ("text", _) => E::new(e.as_text(), T::Text), ("yes_no", T::Bool) => E::new(e.sql, T::Bool), ("yes_no", _) => return wrong("yes or no"),
            ("date", T::Date | T::Time) => E::new(e.sql, e.ty), ("date", _) => return wrong("a date"),
            (k, T::Num) => { let u = match k { "money" => U::Money, "percent" => U::Percent, "time" => U::Minutes, _ => if e.unit == U::Hours { U::Hours } else { U::Plain } }; E::new(format!("f_num({}{})", e.sql, if k == "percent" && e.share { " * 100" } else { "" }), T::Num).unit(u, false) }
            _ => return wrong("a number"),
        };
        out.fails = fails || kind != "text" && out.ty == T::Num; out.blank = blank; if out.ty == T::Num { out.fails = fails; } Ok(out)
    }
    /// As a field of a question.
    pub fn field(&mut self, name: &str, e: &E) -> Field {
        let (expr, ty) = match e.ty { T::Num => (e.sql.clone(), Ty::Num), T::Bool => (e.sql.clone(), Ty::Bool), T::Date => (e.sql.clone(), Ty::Date), T::Time => { let tz = self.lit(&self.clock.tz.clone()); (format!("({} at time zone {tz})", e.sql), Ty::Datetime) } _ => (e.as_text(), Ty::Text) };
        Field { name: name.into(), target: crate::sqlfilter::Target { expr, ty }, label: if ty == Ty::Bool { Label::YesNo } else { Label::None }, format: match ty { Ty::Num => Some(match e.unit { U::Money => "money", U::Percent => "percent", U::Minutes => "minutes", U::Hours => "hours", _ => "number" }), Ty::Date | Ty::Datetime => Some("date"), _ => None } }
    }
}
impl E { fn blank(mut self) -> E { self.blank = true; self } }
/// What kind of answer a formula gives when nobody says.
pub fn guess(e: &E) -> &'static str { match e.ty { T::Num => match e.unit { U::Money => "money", U::Percent | U::Ratio => "percent", U::Minutes => "time", _ => "number" }, T::Bool => "yes_no", T::Date | T::Time => "date", _ => "text" } }
fn names(o: &Value) -> Map<String, Value> { o.as_array().into_iter().flatten().filter_map(|o| Some((o["id"].as_str()?.to_string(), o["label"].clone()))).filter(|x| x.1.is_string()).collect() }
/// Hours or a number of things times a price is money.
fn product(a: U, b: U) -> U { match (a, b) { (U::Money, U::Percent | U::Plain | U::Count | U::Hours | U::Ratio) | (U::Percent | U::Plain | U::Count | U::Hours | U::Ratio, U::Money) => U::Money, (U::Minutes, U::Ratio) | (U::Ratio, U::Minutes) => U::Minutes, (U::Hours, U::Ratio) | (U::Ratio, U::Hours) => U::Hours, _ => U::Plain } }
fn divide(x: &str, p: &E, y: &str, q: &E, by_number: bool) -> E {
    let unit = match (p.unit, q.unit) { (U::Money, U::Money) | (U::Minutes, U::Minutes) | (U::Hours, U::Hours) | (U::Count, U::Count) => U::Ratio, (U::Money, _) => U::Money, (U::Count, _) | (_, U::Count) | (U::Plain, U::Plain) => U::Plain, (U::Hours, U::Plain) => U::Hours, _ => U::Plain };
    let mut e = E::new(format!("({x} / nullif({y}, 0))"), T::Num).like(&[p, q]).unit(unit, !by_number); if !by_number { e.fails = true; } e
}
/// Branches in order. A condition that can't be worked out leaves the answer empty, as it does on a board.
fn choose(l: Vec<((String, E), E)>, last: Option<E>) -> E {
    let all: Vec<&E> = l.iter().map(|x| &x.1).chain(last.iter()).collect(); let t = match common(&all) { T::Null => T::Text, t => t }; let (unit, share, blank, fails) = (units(&all), all.iter().any(|e| e.share), last.is_none() || all.iter().any(|e| e.blank), all.iter().any(|e| e.fails) || l.iter().any(|x| x.0.1.fails));
    let mut sql = last.map_or_else(|| E::new("null", T::Null).cast(t), |e| e.cast(t));
    for ((c, e), v) in l.iter().rev() { sql = if e.fails { format!("(case {c} when true then {} when false then {sql} end)", v.cast(t)) } else { format!("(case when {c} then {} else {sql} end)", v.cast(t)) }; }
    let mut e = E::new(sql, t).unit(unit, share); e.blank = blank; e.fails = fails; e
}
