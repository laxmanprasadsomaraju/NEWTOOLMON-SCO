//! What a line on a statement most likely pays for. It only proposes: a person confirms, and `certain` is kept for lines where
//! the number of the document and the amount both agree.
use crate::dedupe;
use chrono::NaiveDate;
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

/// Something still open, or a payment somebody entered by hand that the statement now shows.
#[derive(Debug, Clone, Default)]
pub struct Open {
    pub id: Uuid, /** Already entered: the line only has to be tied to it. */ pub entered: bool, /** Money comes in for it. */ pub income: bool,
    /// Numbers that name it: ours, the supplier's, the one on a payment order.
    pub numbers: Vec<String>, pub label: String,
    pub party: Option<Uuid>, pub party_name: String, pub currency: String, /** Above zero. */ pub left: Decimal, pub on: Option<NaiveDate>,
    /// The payment run it was paid with; some banks show one line for all of it.
    pub run: Option<(Uuid, String)>,
}
#[derive(Debug, Clone, Default)]
pub struct Line<'a> { pub on: NaiveDate, pub amount: Decimal, pub currency: &'a str, pub name: &'a str, pub text: &'a str, /** Whose account number or saved words these are. */ pub party: Option<Uuid>, pub because: &'a str }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)] #[serde(rename_all = "snake_case")]
pub enum Level { Possible, Likely, Certain }
#[derive(Debug, Clone, PartialEq)]
pub struct Part { pub at: usize, /** In the currency of the account. */ pub amount: Decimal, /** In the currency of the document. */ pub own: Decimal }
#[derive(Debug, Clone, PartialEq)]
pub struct Guess { pub level: Level, pub parts: Vec<Part>, pub why: Vec<String>, /** What the parts leave of the line. */ pub over: Decimal }

/// [`Open`] things, made ready to be looked up by many lines.
pub struct Book<'a> { open: &'a [Open], keys: Vec<Vec<(Vec<char>, bool)>>, parties: BTreeMap<Uuid, Vec<String>> }
fn chars(s: &str) -> Vec<char> { super::squash(s).chars().collect() }
impl<'a> Book<'a> {
    pub fn new(open: &'a [Open]) -> Self {
        let keys = open.iter().map(|o| { let mut k: Vec<(Vec<char>, bool)> = vec![]; for n in &o.numbers {
            let c = chars(n); let digits = c.iter().filter(|c| c.is_ascii_digit()).count(); if digits < 2 || c.len() < 4 || digits == c.len() && digits < 5 { continue; }
            // "2026-0007" is how people shorten INV-2026-0007: a hint, not proof.
            let tail: Vec<char> = c.iter().copied().skip_while(|c| !c.is_ascii_digit()).collect(); if tail.len() < c.len() && tail.len() >= 6 { k.push((tail, false)); } k.push((c, true));
        } k }).collect();
        let mut parties = BTreeMap::new(); for o in open { if let Some(p) = o.party { parties.entry(p).or_insert_with(|| dedupe::name_words(&o.party_name)); } }
        Book { open, keys, parties }
    }
    /// Some(true): the whole number is there.
    fn named(&self, i: usize, hay: &[char]) -> Option<bool> { let mut weak = None; for (k, strong) in &self.keys[i] { if holds(hay, k) { if *strong { return Some(true); } weak = Some(false); } } weak }

    pub fn guess(&self, l: &Line) -> Option<Guess> {
        let amount = l.amount.abs(); let income = l.amount > Decimal::ZERO; let hay: Vec<char> = dedupe::fold(&format!("{} {}", l.text, l.name)).to_uppercase().chars().collect();
        let near = |o: &Open| !o.entered || o.left == amount && o.currency == l.currency && o.on.is_some_and(|d| (d - l.on).num_days().abs() <= 30);
        let fit: Vec<usize> = (0..self.open.len()).filter(|i| { let o = &self.open[*i]; o.income == income && o.left > Decimal::ZERO && near(o) }).collect();
        let full = |i: &usize| Part { at: *i, amount: self.open[*i].left, own: self.open[*i].left };
        let out = |level, parts: Vec<Part>, why: Vec<String>| { let over = amount - parts.iter().map(|p| p.amount).sum::<Decimal>(); Some(Guess { level, parts, why, over }) };
        let words = dedupe::fold(&format!("{} {}", l.name, l.text)); let words: Vec<&str> = words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect(); let joined = words.concat();
        let says = |p: &Uuid| self.parties.get(p).is_some_and(|t| !t.is_empty() && (t.iter().map(String::len).sum::<usize>() >= 3) && (t.iter().all(|t| words.contains(&t.as_str())) || t.concat().len() >= 6 && joined.contains(&t.concat())));

        // One line for a whole run of payments.
        let mut runs: BTreeMap<Uuid, Vec<usize>> = BTreeMap::new(); for i in &fit { if let Some(r) = &self.open[*i].run { runs.entry(r.0).or_default().push(*i); } }
        for v in runs.values().filter(|v| v.len() > 1) { if v.iter().map(|i| self.open[*i].left).sum::<Decimal>() == amount { let label = self.open[v[0]].run.as_ref().map(|r| r.1.clone()).unwrap_or_default(); let named = holds(&hay, &chars(&label)); return out(if named { Level::Certain } else { Level::Likely }, v.iter().map(full).collect(), vec![format!("The total of payment run {label}")]); } }

        let named: Vec<(usize, bool)> = fit.iter().filter_map(|i| self.named(*i, &hay).map(|s| (*i, s))).collect(); let strong = named.iter().any(|n| n.1);
        let mut named: Vec<usize> = named.into_iter().filter(|n| n.1 || !strong).map(|n| n.0).collect();
        // Both the invoice and a payment somebody typed in for it: the one that is already there comes first.
        if let Some(e) = named.iter().find(|i| self.open[**i].entered).copied() { named = vec![e]; }
        if !named.is_empty() {
            named.sort_by_key(|i| (self.open[*i].on, *i)); let label = named.iter().map(|i| self.open[*i].label.clone()).collect::<Vec<_>>().join(", ");
            if named.iter().any(|i| self.open[*i].currency != l.currency) { let o = &self.open[named[0]]; if named.len() > 1 { return None; } return out(Level::Likely, vec![Part { at: named[0], amount, own: o.left }], vec![format!("Names {label}"), format!("Pays {} {} with {amount} {}", o.left, o.currency, l.currency)]); }
            let sum: Decimal = named.iter().map(|i| self.open[*i].left).sum(); let one = named.iter().map(|i| self.open[*i].party).collect::<std::collections::BTreeSet<_>>(); let theirs = one.len() == 1;
            let other = l.party.is_some_and(|p| !one.contains(&Some(p)));
            if sum == amount { let sure = strong && theirs && !other || theirs && one.iter().flatten().any(&says); let mut why = vec![format!("Names {label}"), "The amount fits".to_string()]; if self.open[named[0]].entered { why.push("Already entered as paid".into()); }
            if other { why.push(format!("But {} belongs to somebody else", l.because)); } return out(if sure { Level::Certain } else { Level::Likely }, named.iter().map(full).collect(), why); }
            if sum > amount { let mut left = amount; let parts = named.iter().filter_map(|i| { let a = self.open[*i].left.min(left); left -= a; (a > Decimal::ZERO).then_some(Part { at: *i, amount: a, own: a }) }).collect(); return out(if theirs { Level::Likely } else { Level::Possible }, parts, vec![format!("Names {label}"), format!("Pays {amount} of {sum}")]); }
            return out(if theirs { Level::Likely } else { Level::Possible }, named.iter().map(full).collect(), vec![format!("Names {label}"), format!("{} more than is open", amount - sum)]);
        }

        let here: Vec<usize> = fit.iter().copied().filter(|i| self.open[*i].currency == l.currency).collect();
        let theirs: Vec<Uuid> = match l.party { Some(p) => vec![p], None => { let mut v: Vec<Uuid> = here.iter().filter_map(|i| self.open[*i].party).filter(|p| says(p)).collect(); v.sort(); v.dedup(); v } };
        let who = if l.party.is_some() { l.because.to_string() } else { "The name".into() };
        if !theirs.is_empty() {
            let mut mine: Vec<usize> = here.iter().copied().filter(|i| self.open[*i].party.is_some_and(|p| theirs.contains(&p))).collect(); mine.sort_by_key(|i| (!self.open[*i].entered, self.open[*i].on, *i));
            let same: Vec<usize> = mine.iter().copied().filter(|i| self.open[*i].left == amount).collect();
            if let Some(i) = same.first() { let mut why = vec![format!("{who} and the amount fit")]; if self.open[*i].entered { why.push("Already entered as paid".into()); } else if same.len() > 1 { why.push(format!("{} of theirs come to this amount; this is the oldest", same.len())); } return out(if same.len() == 1 || self.open[*i].entered { Level::Likely } else { Level::Possible }, vec![full(i)], why); }
            mine.retain(|i| !self.open[*i].entered);
            if theirs.len() == 1 && let Some(v) = together(&mine.iter().map(|i| self.open[*i].left).collect::<Vec<_>>(), amount) { return out(Level::Likely, v.iter().map(|k| full(&mine[*k])).collect(), vec![format!("{who} fits"), format!("Together they come to {amount}")]); }
            if let [i] = mine[..] && self.open[i].left > amount { return out(Level::Possible, vec![Part { at: i, amount, own: amount }], vec![format!("{who} fits"), format!("Would pay {amount} of {}", self.open[i].left)]); }
            return None;
        }
        let same: Vec<usize> = here.iter().copied().filter(|i| self.open[*i].left == amount).collect();
        if let [i] = same[..] { return out(Level::Possible, vec![full(&i)], vec!["Only the amount fits".into()]); }
        None
    }
}

/// Finds a number however it was broken up by spaces, dashes or the end of a line, but never as part of a longer one.
fn holds(hay: &[char], key: &[char]) -> bool {
    if key.is_empty() { return false; }
    (0..hay.len()).any(|s| {
        if hay[s] != key[0] || s > 0 && (key[0].is_ascii_digit() && hay[s - 1].is_ascii_digit() || key[0].is_ascii_alphabetic() && hay[s - 1].is_ascii_alphabetic()) { return false; }
        let (mut i, mut k) = (s, 0); while i < hay.len() && k < key.len() { if hay[i] == key[k] { k += 1; } else if hay[i].is_alphanumeric() { return false; } i += 1; }
        k == key.len() && !(key[key.len() - 1].is_ascii_digit() && hay.get(i).is_some_and(char::is_ascii_digit))
    })
}
/// The one set of open amounts that adds up. Two ways to get there say nothing.
fn together(v: &[Decimal], want: Decimal) -> Option<Vec<usize>> {
    let v: Vec<i64> = v.iter().take(14).map(|d| (d * Decimal::ONE_HUNDRED).to_i64()).collect::<Option<_>>()?; let want = (want * Decimal::ONE_HUNDRED).to_i64()?; if v.len() < 2 { return None; }
    let all = (1u32 << v.len()) - 1; let mut found = None;
    for m in 1..=all { let sum = v.iter().enumerate().filter(|(i, _)| m >> i & 1 == 1).try_fold(0i64, |s, (_, x)| s.checked_add(*x)); if sum == Some(want) { if m == all && v.len() > 1 { return Some((0..v.len()).collect()); }
    if found.is_some() { found = Some(0); break; } found = Some(m); } }
    // Everything they owe at once is the plain answer even when another set comes to the same.
    if v.iter().sum::<i64>() == want { return Some((0..v.len()).collect()); }
    found.filter(|m| m.count_ones() > 1).map(|m| (0..v.len()).filter(|i| m >> i & 1 == 1).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> Decimal { s.parse().unwrap() } fn id(n: u128) -> Uuid { Uuid::from_u128(n) }
    fn inv(n: u128, number: &str, party: u128, name: &str, left: &str) -> Open { Open { id: id(n), income: true, numbers: vec![number.into()], label: number.into(), party: Some(id(party)), party_name: name.into(), currency: "EUR".into(), left: d(left), on: NaiveDate::from_ymd_opt(2026, 11, n as u32), ..Default::default() } }
    fn line<'a>(amount: &str, name: &'a str, text: &'a str) -> Line<'a> { Line { on: NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(), amount: d(amount), currency: "EUR", name, text, ..Default::default() } }
    fn got(o: &[Open], l: &Line) -> Option<(Level, Vec<(usize, Decimal)>)> { Book::new(o).guess(l).map(|g| (g.level, g.parts.iter().map(|p| (p.at, p.amount)).collect())) }
    #[test]
    fn number_and_amount_are_certain() {
        let o = [inv(1, "INV-2026-0007", 9, "Globex GmbH", "119"), inv(2, "INV-2026-0070", 9, "Globex GmbH", "119"), inv(3, "INV-2026-0008", 8, "Initech Ltd", "50")];
        for t in ["Payment INV-2026-0007", "inv 2026 0007 thanks", "INV20260007", "RE INV-2026-00 07/12"] { assert_eq!(got(&o, &line("119", "x", t)), Some((Level::Certain, vec![(0, d("119"))])), "{t}"); }
        assert_eq!(got(&o, &line("119", "Globex", "2026-0007")).unwrap().0, Level::Certain); assert_eq!(got(&o, &line("119", "Somebody", "2026-0007")).unwrap().0, Level::Likely);
        assert_eq!(got(&o, &line("169", "", "INV-2026-0007 INV-2026-0008")).unwrap().0, Level::Likely, "two clients");
        assert_eq!(got(&o, &line("-119", "", "INV-2026-0007")), None, "money out never pays an invoice");
    }
    #[test]
    fn parts_and_several() {
        let o = [inv(1, "INV-2026-0001", 9, "Globex", "100"), inv(2, "INV-2026-0002", 9, "Globex", "60"), inv(3, "INV-2026-0003", 9, "Globex", "25")];
        assert_eq!(got(&o, &line("160", "", "INV-2026-0001 + INV-2026-0002")), Some((Level::Certain, vec![(0, d("100")), (1, d("60"))]))); assert_eq!(got(&o, &line("40", "", "INV-2026-0001")), Some((Level::Likely, vec![(0, d("40"))])));
        let g = Book::new(&o).guess(&line("103", "", "INV-2026-0001")).unwrap(); assert_eq!((g.level, g.over), (Level::Likely, d("3")));
        assert_eq!(got(&o, &line("85", "GLOBEX LTD", "")), Some((Level::Likely, vec![(1, d("60")), (2, d("25"))]))); assert_eq!(got(&o, &line("185", "Globex", "")).unwrap().1.len(), 3); assert_eq!(got(&o, &line("60", "Globex", "")), Some((Level::Likely, vec![(1, d("60"))]))); assert_eq!(got(&o, &line("60", "", "")).unwrap().0, Level::Possible); assert_eq!(got(&o, &line("61", "", "")), None);
        assert_eq!(together(&[d("1"), d("2"), d("3"), d("9")], d("3")), None); assert_eq!(together(&[d("10"), d("20"), d("30"), d("5")], d("30")), None);
    }
    #[test]
    fn known_accounts_entered_payments_and_currencies() {
        let mut o = vec![inv(1, "INV-2026-0001", 9, "Globex", "100"), inv(2, "INV-2026-0002", 8, "Initech", "100")];
        let l = Line { party: Some(id(8)), because: "The account number", ..line("100", "J Smith", "") }; assert_eq!(got(&o, &l), Some((Level::Likely, vec![(1, d("100"))])));
        let l = Line { party: Some(id(8)), because: "The account number", ..line("100", "", "INV-2026-0001") }; assert_eq!(got(&o, &l).unwrap().0, Level::Likely, "the number says one client, the account another");
        o.push(Open { entered: true, on: NaiveDate::from_ymd_opt(2026, 12, 1), ..inv(3, "INV-2026-0001", 9, "Globex", "100") }); assert_eq!(got(&o, &line("100", "", "INV-2026-0001")), Some((Level::Certain, vec![(2, d("100"))])));
        o[1].currency = "USD".into(); let g = Book::new(&o).guess(&line("91.50", "", "INV-2026-0002")).unwrap(); assert_eq!((g.level, g.parts[0].amount, g.parts[0].own), (Level::Likely, d("91.50"), d("100")));
    }
    #[test]
    fn a_run_comes_as_one_line() {
        let r = Some((id(7), "PAY-2026-0001".to_string())); let o = [Open { income: false, run: r.clone(), ..inv(1, "B 4411", 1, "A", "10") }, Open { income: false, run: r, ..inv(2, "PAY-2026-0001-2", 2, "B", "20") }];
        assert_eq!(got(&o, &line("-30", "", "PAY-2026-0001")).unwrap(), (Level::Certain, vec![(0, d("10")), (1, d("20"))])); assert_eq!(got(&o, &line("-30", "", "")).unwrap().0, Level::Likely); assert_eq!(got(&o, &line("-20", "", "KS PAY-2026-0001-2")), Some((Level::Certain, vec![(1, d("20"))])));
    }
}
