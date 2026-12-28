//! Statement files as banks write them: CSV in any shape, camt.052/053/054, MT940 and OFX. One way in, one kind of line out.
//!
//! Files come from outside, so everything has a limit: size, number of lines, and for XML also depth, number of elements and
//! no document type at all.
use crate::infer::{self, Format};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_LINES: usize = 20_000;
const DEPTH: usize = 40;
const NODES: u32 = 1_500_000;

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Entry {
    pub on: NaiveDate, pub value_on: Option<NaiveDate>, /** Above zero: money came in. */ pub amount: Decimal, pub currency: Option<String>,
    /// Who it came from or went to.
    pub name: String, pub text: String, /** The bank's own reference, when it gave one. */ pub reference: String, pub iban: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Statement { pub format: &'static str, pub iban: Option<String>, pub currency: Option<String>, pub closing: Option<Decimal>, pub closing_on: Option<NaiveDate>, pub entries: Vec<Entry>, /** What was left out, and why. */ pub notes: Vec<String>, pub table: Option<Table> }

/// Which column is what, by position.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)] #[serde(default, deny_unknown_fields)]
pub struct Columns { pub date: Option<usize>, pub value_date: Option<usize>, pub amount: Option<usize>, pub money_in: Option<usize>, pub money_out: Option<usize>, /** Says debit or credit where the amount has no sign. */ pub direction: Option<usize>, pub name: Option<usize>, pub text: Vec<usize>, pub reference: Option<usize>, pub iban: Option<usize>, pub currency: Option<usize>,
    pub month_first: Option<bool>, pub decimal: Option<char>, /** The row with the names, counted from 0. */ pub header: Option<usize> }
/// How a CSV was understood, for the person to correct.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Table { pub heads: Vec<String>, pub sample: Vec<Vec<String>>, pub columns: Columns, /** What the file alone can't settle. */ pub unsure: Vec<&'static str>, pub missing: Vec<&'static str> }

/// Bytes to text. Banks still write Windows-1252 and UTF-16.
pub fn decode(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) { return String::from_utf8_lossy(r).into_owned(); }
    for (mark, big) in [([0xFF, 0xFE], false), ([0xFE, 0xFF], true)] { if let Some(r) = b.strip_prefix(&mark) { return char::decode_utf16(r.as_chunks::<2>().0.iter().map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })).map(|c| c.unwrap_or('\u{fffd}')).collect(); } }
    // The few places where Windows-1252 differs from Latin-1.
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match std::str::from_utf8(b) { Ok(s) => s.into(), Err(_) => b.iter().map(|b| if (0x80..0xA0).contains(b) { HIGH.chars().nth(usize::from(b - 0x80)).unwrap_or('?') } else { char::from(*b) }).collect() }
}

/// Reads whatever it is. `given` is what a person said about the columns of a CSV.
pub fn read(text: &str, given: Option<&Columns>) -> Result<Statement, String> {
    if text.len() > MAX_BYTES * 2 { return Err("This file is too large. Export a shorter period.".into()); }
    let t = text.trim_start_matches('\u{feff}').trim_start(); let start: String = t.chars().take(4000).collect(); let up = start.to_uppercase();
    if t.is_empty() { return Err("This file is empty".into()); }
    let mut s = if up.contains("OFXHEADER") || up.contains("<OFX>") { ofx(t) }
        else if t.starts_with('<') { camt(t) }
        else if start.lines().take(30).any(|l| l.trim_start().starts_with(":20:") || l.contains("{4:")) && t.contains(":61:") || t.starts_with(":20:") { mt940(t) }
        else if t.starts_with("%PDF") || t.starts_with("PK\u{3}") { Err("This is not a statement file a program can read. Download the statement as CSV, camt.053 or MT940.".into()) }
        else { csv(t, given) }?;
    if s.entries.len() > MAX_LINES { return Err(format!("This file has more than {MAX_LINES} lines. Export a shorter period.")); }
    let zero = s.entries.iter().filter(|e| e.amount.is_zero()).count(); if zero > 0 { s.notes.push(format!("{zero} lines without an amount were left out")); s.entries.retain(|e| !e.amount.is_zero()); }
    for e in &mut s.entries { e.name = tidy(&e.name, 200); e.text = tidy(&e.text, 1000); e.reference = tidy(&e.reference, 140); e.iban = e.iban.take().and_then(|i| super::iban::check(&i).ok()); e.currency = e.currency.take().map(|c| c.trim().to_uppercase()).filter(|c| c.len() == 3 && c.is_ascii()); }
    Ok(s)
}
fn tidy(s: &str, max: usize) -> String { s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").chars().take(max).collect() }
fn number(s: &str, decimal: Option<char>) -> Option<Decimal> { infer::number(s, Format { month_first: false, decimal }).map(|n| crate::money::round2(n.0)).filter(|n| n.abs() < Decimal::from(1_000_000_000_000i64)) }

/// The same line in two files is the same text. What tells lines apart when a bank gives no reference is all they say.
pub fn fingerprint(e: &Entry, currency: &str) -> String {
    let r = super::squash(&e.reference); let own = r.len() > 5 && !matches!(r.as_str(), "NONREF" | "NOTPROVIDED"); let (n, t) = (super::squash(&e.name), super::squash(&e.text));
    format!("{}|{}|{}|{}", e.on, e.amount.normalize(), currency, if own { r } else { format!("{n}|{t}") })
}

// ── camt ──
fn camt(t: &str) -> Result<Statement, String> {
    guard(t)?;
    let doc = roxmltree::Document::parse_with_options(t, roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: NODES, ..Default::default() }).map_err(|e| format!("This XML file can’t be read: {e}"))?;
    type N<'a, 'b> = roxmltree::Node<'a, 'b>;
    fn at<'a, 'b>(n: N<'a, 'b>, path: &str) -> Option<N<'a, 'b>> { path.split('/').try_fold(n, |n, p| n.children().find(|c| c.is_element() && c.tag_name().name() == p)) }
    fn say(n: N<'_, '_>, path: &str) -> String { at(n, path).and_then(|n| n.text()).unwrap_or_default().trim().to_string() }
    fn all<'a, 'b: 'a>(n: N<'a, 'b>, name: &'static str) -> impl Iterator<Item = N<'a, 'b>> { n.children().filter(move |c| c.is_element() && c.tag_name().name() == name) }
    fn day(n: N<'_, '_>, path: &str) -> Option<NaiveDate> { at(n, path).and_then(|d| { let s = say(d, "Dt"); let s = if s.is_empty() { say(d, "DtTm") } else { s }; crate::value::parse_date(&s) }) }
    fn money(n: N<'_, '_>) -> Option<(Decimal, String)> { let a: Decimal = n.text()?.trim().parse().ok()?; Some((crate::money::round2(a), n.attribute("Ccy").unwrap_or_default().to_string())) }
    let stmts: Vec<N> = doc.root_element().children().filter(|n| n.is_element()).flat_map(|m| m.children().filter(|c| c.is_element() && matches!(c.tag_name().name(), "Stmt" | "Rpt" | "Ntfctn"))).collect();
    if stmts.is_empty() { return Err("This XML file is not a bank statement. Banks call the right one camt.053.".into()); }
    let mut s = Statement { format: "camt", ..Default::default() }; let mut pending = 0; let mut other = 0;
    for st in stmts {
        let iban = Some(say(st, "Acct/Id/IBAN")).filter(|i| !i.is_empty()); let cur = Some(say(st, "Acct/Ccy")).filter(|i| !i.is_empty());
        // One account per file: a line must never land on another account.
        if s.iban.is_some() && iban.is_some() && s.iban != iban { other += 1; continue; }
        s.iban = s.iban.or(iban); s.currency = s.currency.or(cur.clone());
        for b in all(st, "Bal") { if say(b, "Tp/CdOrPrtry/Cd") == "CLBD" && let Some((a, _)) = at(b, "Amt").and_then(money) { let on = day(b, "Dt"); if on >= s.closing_on { s.closing = Some(if say(b, "CdtDbtInd") == "DBIT" { -a } else { a }); s.closing_on = on; } } }
        for e in all(st, "Ntry") {
            let sts = { let c = say(e, "Sts/Cd"); if c.is_empty() { say(e, "Sts") } else { c } }; if matches!(sts.as_str(), "PDNG" | "INFO") { pending += 1; continue; }
            let Some((amount, ccy)) = at(e, "Amt").and_then(money) else { continue }; let out = say(e, "CdtDbtInd") == "DBIT"; let sign = if out { Decimal::NEGATIVE_ONE } else { Decimal::ONE };
            let Some(on) = day(e, "BookgDt").or_else(|| day(e, "ValDt")) else { continue };
            let base = Entry { on, value_on: day(e, "ValDt"), amount: amount * sign, currency: Some(ccy.clone()).filter(|c| !c.is_empty()).or(cur.clone()), reference: say(e, "AcctSvcrRef"), text: say(e, "AddtlNtryInf"), ..Default::default() };
            let parts: Vec<N> = all(e, "NtryDtls").flat_map(|d| all(d, "TxDtls")).collect();
            let one = |tx: N, amount: Decimal| {
                let (who, acct) = if out { ("Cdtr", "CdtrAcct") } else { ("Dbtr", "DbtrAcct") }; let mut x = Entry { amount, ..base.clone() };
                for p in [format!("RltdPties/{who}/Nm"), format!("RltdPties/{who}/Pty/Nm")] { if x.name.is_empty() { x.name = say(tx, &p); } }
                x.iban = Some(say(tx, &format!("RltdPties/{acct}/Id/IBAN"))).filter(|i| !i.is_empty());
                let mut words: Vec<String> = vec![]; if let Some(r) = at(tx, "RmtInf") { words.extend(all(r, "Ustrd").filter_map(|u| u.text()).map(str::to_string)); for z in all(r, "Strd") { words.push(say(z, "CdtrRefInf/Ref")); words.extend(all(z, "RfrdDocInf").map(|d| say(d, "Nb"))); words.extend(all(z, "AddtlRmtInf").filter_map(|u| u.text()).map(str::to_string)); } }
                let end = say(tx, "Refs/EndToEndId"); if !end.is_empty() && end != "NOTPROVIDED" { words.push(end); }
                if words.iter().all(|w| w.is_empty()) { words.push(say(tx, "AddtlTxInf")); }
                words.retain(|w| !w.is_empty()); if !words.is_empty() { x.text = words.join(" "); }
                let r = say(tx, "Refs/AcctSvcrRef"); if !r.is_empty() { x.reference = r; } x
            };
            let each: Vec<Option<Decimal>> = parts.iter().map(|p| at(*p, "AmtDtls/TxAmt/Amt").or_else(|| at(*p, "Amt")).and_then(money).filter(|m| m.1.is_empty() || m.1 == ccy).map(|m| m.0)).collect();
            // A bundle is taken apart only when its parts add up to it.
            if parts.len() > 1 && each.iter().all(Option::is_some) && each.iter().flatten().sum::<Decimal>() == amount { for (p, a) in parts.iter().zip(&each) { s.entries.push(one(*p, a.unwrap_or_default() * sign)); } }
            else if parts.len() == 1 { s.entries.push(one(parts[0], base.amount)); }
            else { let mut x = base.clone(); if parts.len() > 1 { x.text = format!("{} {}", x.text, parts.iter().map(|p| one(*p, amount).text).collect::<Vec<_>>().join(" ")); } s.entries.push(x); }
            if s.entries.len() > MAX_LINES { return Ok(s); }
        }
    }
    if pending > 0 { s.notes.push(format!("{pending} lines the bank has not booked yet were left out")); }
    if other > 0 { s.notes.push("The file has several accounts. Only the first one was read.".into()); }
    Ok(s)
}
/// Before a parser sees it: no document type, no entities of its own, and not nested deeper than any statement is.
fn guard(t: &str) -> Result<(), String> {
    let b = t.as_bytes(); let (mut i, mut depth) = (0, 0usize);
    while let Some(p) = b[i..].iter().position(|c| *c == b'<') {
        i += p; let r = &t[i..];
        let skip = if r.starts_with("<!--") { r.find("-->").map(|e| e + 3) } else if r.starts_with("<![CDATA[") { r.find("]]>").map(|e| e + 3) } else if r.starts_with("<?") { r.find("?>").map(|e| e + 2) }
            else if r.starts_with("<!") { return Err("This XML file defines its own document type, which no bank statement does. It was not read.".into()) }
            else { let Some(e) = r.find('>') else { return Err("This XML file is cut off".into()) }; if r.starts_with("</") { depth = depth.saturating_sub(1); } else if !r[..e].ends_with('/') { depth += 1; if depth > DEPTH { return Err("This XML file is nested too deeply to be a bank statement. It was not read.".into()); } } Some(e + 1) };
        i += skip.ok_or("This XML file is cut off")?;
    }
    Ok(())
}

// ── MT940 ──
fn mt940(t: &str) -> Result<Statement, String> {
    let mut s = Statement { format: "mt940", ..Default::default() }; let mut tags: Vec<(String, String)> = vec![];
    for l in t.lines() {
        let l = l.trim_end(); let l = l.split_once("{4:").map_or(l, |x| x.1); if l.is_empty() || l.starts_with("-}") || l == "-" || l.starts_with('{') { continue; }
        if let Some((tag, rest)) = l.strip_prefix(':').and_then(|r| r.split_once(':')).filter(|(t, _)| (2..=3).contains(&t.len()) && t.as_bytes()[0].is_ascii_digit()) { tags.push((tag.into(), rest.into())); } else if let Some(p) = tags.last_mut() { p.1.push('\n'); p.1 += l; }
    }
    let ymd = |s: &str| NaiveDate::parse_from_str(s.get(..6)?, "%y%m%d").ok(); let amt = |s: &str| s.replace(',', ".").trim_end_matches('.').parse::<Decimal>().ok().map(crate::money::round2);
    let (mut first, mut skipping, mut other) = (true, false, false);
    for (tag, v) in &tags {
        match tag.as_str() {
            "25" => { let id = v.split('\n').next().unwrap_or_default().trim(); let iban = super::iban::check(id.split_once('/').map_or(id, |x| if x.0.len() > 11 { x.0 } else { x.1 }).trim_end_matches(|c: char| c.is_ascii_alphabetic())).ok(); if first { s.iban = iban; first = false; } else { skipping = s.iban.is_some() && iban.is_some() && s.iban != iban; other |= skipping; } }
            "60F" | "60M" if !skipping => if s.currency.is_none() { s.currency = v.get(7..10).map(str::to_string); },
            "62F" if !skipping => if let (Some(on), Some(a)) = (v.get(1..7).and_then(ymd), v.get(10..).and_then(|a| amt(a.trim()))) && Some(on) >= s.closing_on { s.closing_on = Some(on); s.closing = Some(if v.starts_with('D') { -a } else { a }); },
            "61" if !skipping => {
                let (Some(value), Some(r)) = (ymd(v), v.get(6..)) else { return Err("A line of this MT940 file can’t be read. Ask the bank for camt.053 or CSV instead.".into()) };
                let (booked, r) = match r.get(..4).filter(|x| x.bytes().all(|b| b.is_ascii_digit())) { Some(md) => { use chrono::Datelike; let y = value.year(); (["%Y%m%d"; 3].iter().zip([y, y + 1, y - 1]).filter_map(|(f, y)| NaiveDate::parse_from_str(&format!("{y}{md}"), f).ok()).min_by_key(|d| (*d - value).num_days().abs()), &r[4..]) } None => (None, r) };
                let (sign, r) = if let Some(x) = r.strip_prefix("RC") { (-1, x) } else if let Some(x) = r.strip_prefix("RD") { (1, x) } else if let Some(x) = r.strip_prefix('C') { (1, x) } else if let Some(x) = r.strip_prefix('D') { (-1, x) } else { continue };
                let r = r.strip_prefix(|c: char| c.is_ascii_uppercase()).unwrap_or(r); let end = r.find(|c: char| !c.is_ascii_digit() && c != ',').unwrap_or(r.len());
                let Some(a) = amt(&r[..end]) else { continue }; let rest = r[end..].split('\n').next().unwrap_or_default(); let own = rest.split_once("//").map(|x| x.1.trim().to_string()).unwrap_or_default(); let client = rest.split("//").next().unwrap_or_default().chars().skip(4).collect::<String>();
                s.entries.push(Entry { on: booked.unwrap_or(value), value_on: Some(value), amount: a * Decimal::from(sign), currency: s.currency.clone(), reference: own, text: if client.trim() == "NONREF" { String::new() } else { client.trim().into() }, ..Default::default() });
            }
            "86" if !skipping => if let Some(e) = s.entries.last_mut() && e.name.is_empty() && e.iban.is_none() { purpose(v, e); },
            _ => {}
        }
        if s.entries.len() > MAX_LINES { break; }
    }
    if other { s.notes.push("The file has several accounts. Only the first one was read.".into()); }
    if s.entries.is_empty() && tags.iter().any(|t| t.0 == "61") { return Err("The lines of this MT940 file can’t be read. Ask the bank for camt.053 or CSV instead.".into()); } Ok(s)
}
/// The free part of a line: numbered fields, words between slashes, or plain text.
fn purpose(v: &str, e: &mut Entry) {
    let flat = v.replace('\n', ""); let b = flat.as_bytes(); let coded = b.len() > 6 && b[..3].iter().all(u8::is_ascii_digit) && !b[3].is_ascii_alphanumeric() && !matches!(b[3], b' ' | b'/') && b[3].is_ascii();
    if coded {
        let sep = char::from(b[3]); let mut words = String::new();
        for f in flat[4..].split(sep) { let (Some(k), Some(x)) = (f.get(..2).and_then(|k| k.parse::<u32>().ok()), f.get(2..)) else { continue }; match k { 20..=29 | 60..=63 => words += x, 32 | 33 => e.name += x, 31 | 38 => { if let Ok(i) = super::iban::check(x) { e.iban = Some(i); } } _ => {} } }
        // SEPA fields inside: only what the payer wrote is of interest, the rest stays behind it.
        let w = words.trim(); let own = w.split_once("SVWZ+").map(|(_, r)| r.split(["ABWA+", "ABWE+", "IBAN+", "BIC+"].iter().find(|k| r.contains(**k)).unwrap_or(&"\u{0}")).next().unwrap_or(r)); let end = w.split_once("EREF+").map(|(_, r)| r.split(['+', ' ']).next().unwrap_or_default().trim_end_matches("KREF").trim_end_matches("MREF").trim_end_matches("SVWZ"));
        let words = match (own, end) { (Some(o), Some(x)) if x != "NOTPROVIDED" => format!("{o} {x}"), (Some(o), _) => o.to_string(), _ => w.to_string() }; e.text = format!("{words} {}", e.text).trim().to_string(); return;
    }
    let keys = ["/NAME/", "/REMI/", "/IBAN/", "/EREF/", "/TRTP/", "/BIC/", "/CSID/", "/MARF/", "/ORDP/", "/BENM/", "/ISDT/", "/PREF/", "/RTRN/", "/SVCL/", "/PURP/", "/ULTD/", "/ULTB/", "/CNTP/", "/USTD/", "/STRD/"];
    if keys.iter().any(|k| flat.contains(k)) {
        let cut = |k: &str| flat.split_once(k).map(|(_, r)| { let end = keys.iter().filter_map(|k| r.find(k)).min().unwrap_or(r.len()); r[..end].trim_matches('/').trim().to_string() }).filter(|x| !x.is_empty());
        if let Some(c) = cut("/CNTP/") { let p: Vec<&str> = c.split('/').collect(); e.iban = p.first().map(|x| x.to_string()); e.name = p.get(2).map(|x| x.to_string()).unwrap_or_default(); }
        if let Some(n) = cut("/NAME/") { e.name = n; }
        if let Some(i) = cut("/IBAN/") { e.iban = Some(i); } let mut w: Vec<String> = ["/REMI/", "/USTD/", "/STRD/", "/EREF/"].iter().filter_map(|k| cut(k)).filter(|x| x != "NOTPROVIDED").collect(); if w.is_empty() { w.push(flat.clone()); } e.text = w.join(" "); return;
    }
    e.text = format!("{} {}", v.replace('\n', " "), e.text).trim().to_string();
}

// ── OFX ──
fn ofx(t: &str) -> Result<Statement, String> {
    if t.to_uppercase().contains("<!DOCTYPE") || t.to_uppercase().contains("<!ENTITY") { return Err("This file defines its own document type, which no bank statement does. It was not read.".into()); }
    let plain = |s: &str| s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&nbsp;", " ").replace("&amp;", "&");
    let of = |b: &str, tag: &str| -> Option<String> { let k = format!("<{tag}>"); let r = &b[b.find(&k)? + k.len()..]; let v = plain(r[..r.find(['<', '\n', '\r']).unwrap_or(r.len())].trim()); (!v.is_empty()).then_some(v) };
    let day = |s: String| NaiveDate::parse_from_str(s.get(..8)?, "%Y%m%d").ok(); let amt = |s: &str| s.replace(',', ".").trim_start_matches('+').parse::<Decimal>().ok().map(crate::money::round2);
    let mut s = Statement { format: "ofx", currency: of(t, "CURDEF"), iban: of(t, "ACCTID").and_then(|i| super::iban::check(&i).ok()), closing: t.find("<LEDGERBAL>").and_then(|i| of(&t[i..], "BALAMT")).and_then(|a| amt(&a)), closing_on: t.find("<LEDGERBAL>").and_then(|i| of(&t[i..], "DTASOF")).and_then(day), ..Default::default() };
    for b in t.split("<STMTTRN>").skip(1).take(MAX_LINES + 1) {
        let b = b.split("</STMTTRN>").next().unwrap_or(b).split("</BANKTRANLIST>").next().unwrap_or_default();
        let (Some(on), Some(amount)) = (of(b, "DTPOSTED").and_then(day), of(b, "TRNAMT").and_then(|a| amt(&a))) else { continue };
        s.entries.push(Entry { on, amount, currency: s.currency.clone(), name: of(b, "NAME").or_else(|| of(b, "PAYEE")).unwrap_or_default(), text: [of(b, "MEMO"), of(b, "CHECKNUM"), of(b, "REFNUM")].into_iter().flatten().collect::<Vec<_>>().join(" "), reference: of(b, "FITID").unwrap_or_default(), ..Default::default() });
    }
    Ok(s)
}

// ── CSV ──
/// Words banks put over their columns. A heading counts when it is one of these or holds one as a whole word.
const WORDS: &[(&str, &[&str])] = &[
    ("value_date", &["value date", "valutadatum", "wertstellung", "date valeur", "date de valeur", "fecha valor", "data valuta", "rentedatum", "valuta date"]),
    ("date", &["booking date", "buchungstag", "buchungsdatum", "transaction date", "posting date", "date posted", "completed date", "operation date", "date operation", "date comptable", "fecha operacion", "fecha", "data contabile", "data operazione", "boekdatum", "boekingsdatum", "datum", "date", "data", "dato", "paiva", "kirjauspaiva"]),
    ("money_in", &["money in", "paid in", "credit amount", "credit", "haben", "gutschrift", "deposit", "deposits", "encaissement", "entrate", "accredito", "abono", "bij"]),
    ("money_out", &["money out", "paid out", "debit amount", "debit", "soll", "lastschrift", "belastung", "withdrawal", "withdrawals", "decaissement", "uscite", "addebito", "cargo", "af"]),
    ("direction", &["debit/credit", "credit/debit", "debit credit", "credit debit", "soll haben", "sollhaben", "s h", "af bij", "afbij", "d c", "dc", "cdtdbtind", "umsatzart", "sens"]),
    ("balance", &["balance", "saldo", "kontostand", "solde", "running balance", "saldo nach buchung", "saldo na boeking", "available"]),
    ("amount", &["amount", "transaction amount", "betrag", "umsatz", "montant", "importe", "importo", "bedrag", "kwota", "belopp", "belob", "maara", "valor", "sum"]),
    ("iban", &["iban", "counterparty iban", "kontonummer iban", "iban auftraggeberkonto", "account number", "tegenrekening", "kontonummer", "counterparty account", "gegenkonto"]),
    ("name", &["counterparty name", "counterparty", "payee", "payer", "beneficiary", "beguenstigter", "begunstigter", "zahlungspflichtiger", "zahlungspflichtige r", "zahlungsempfanger", "zahlungsempfanger in", "auftraggeber", "empfanger", "name zahlungsbeteiligter", "partner", "partner name", "tegenpartij", "naam", "beneficiario", "contrepartie", "name", "merchant"]),
    ("reference", &["transaction id", "bank reference", "transaction reference", "entry reference", "volgnr", "id"]),
    ("currency", &["currency", "wahrung", "waehrung", "devise", "divisa", "moneda", "munt", "muntsoort", "waluta", "valuta", "ccy"]),
    ("text", &["verwendungszweck", "purpose", "description", "details", "payment details", "reference", "payment reference", "memo", "narrative", "communication", "omschrijving", "mededelingen", "libelle", "concepto", "descrizione", "causale", "tytul", "text", "buchungstext", "remittance information", "remittance", "particulars", "message", "note"]),
];
fn plain_head(h: &str) -> String { crate::dedupe::fold(h).replace("ae", "a").replace("ue", "u").chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ") }
/// How sure a heading names something: the longer the words that fit, the better.
fn fits(head: &str, words: &[&str]) -> usize { let h = plain_head(head); words.iter().map(|w| plain_head(w)).filter(|w| !w.is_empty()).map(|w| if h == w { 100 + w.len() } else if w.len() > 2 && format!(" {h} ").contains(&format!(" {w} ")) { w.len() } else { 0 }).max().unwrap_or(0) }

fn rows(t: &str, by: u8) -> Vec<Vec<String>> { ::csv::ReaderBuilder::new().delimiter(by).has_headers(false).flexible(true).trim(::csv::Trim::All).from_reader(t.as_bytes()).records().take(MAX_LINES + 200).map_while(Result::ok).map(|r| r.iter().take(100).map(str::to_string).collect()).collect() }
fn csv(t: &str, given: Option<&Columns>) -> Result<Statement, String> {
    let head: String = t.lines().take(60).collect::<Vec<_>>().join("\n");
    // Excel writes the separator on a line of its own.
    let told = t.lines().next().and_then(|l| l.trim().strip_prefix("sep=")).and_then(|x| x.bytes().next()); let t = if told.is_some() { t.split_once('\n').map_or("", |x| x.1) } else { t };
    let by = told.unwrap_or_else(|| *b";\t,|".iter().max_by_key(|d| { let r = rows(&head, **d); let mut n: Vec<usize> = r.iter().map(Vec::len).filter(|n| *n > 1).collect(); n.sort_unstable(); let common = n.iter().map(|x| (n.iter().filter(|y| *y == x).count(), *x)).max().unwrap_or((0, 0)); (common.0 * common.1.min(4), common.1) }).unwrap_or(&b','));
    let all = rows(t, by); let given = given.cloned().unwrap_or_default();
    let score = |r: &Vec<String>| { let has = |k: &str| r.iter().any(|h| h.len() < 80 && fits(h, WORDS.iter().find(|w| w.0 == k).map_or(&[], |w| w.1)) > 0); usize::from(has("date")) * 3 + usize::from(has("amount") || has("money_in") || has("money_out")) * 3 + usize::from(has("text")) + usize::from(has("name")) };
    let header = given.header.or_else(|| all.iter().take(60).enumerate().map(|(i, r)| (score(r), std::cmp::Reverse(i))).max().filter(|b| b.0 >= 4).map(|b| b.1.0));
    let first = header.map_or(0, |h| h + 1); let width = all.iter().skip(first).take(50).map(Vec::len).max().unwrap_or(0); let body: Vec<&Vec<String>> = all.iter().skip(first).filter(|r| r.iter().any(|c| !c.is_empty())).collect();
    if body.is_empty() || width < 2 { return Err("There are no lines in this file that look like a bank statement".into()); }
    let heads: Vec<String> = (0..width).map(|i| header.and_then(|h| all.get(h)?.get(i)).filter(|h| !h.is_empty()).cloned().unwrap_or_else(|| format!("Column {}", i + 1))).collect();
    let cell = |r: &Vec<String>, i: Option<usize>| i.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
    let col = |i: usize| body.iter().take(300).filter_map(move |r| r.get(i)).filter(|c| !c.is_empty()).map(String::as_str).collect::<Vec<_>>();
    let is_date = |i: usize| { let c = col(i); !c.is_empty() && c.iter().filter(|v| day(v, Format::default()).is_some() || day(v, Format { month_first: true, decimal: None }).is_some() || short_day(v).is_some()).count() * 10 >= c.len() * 8 };
    let is_money = |i: usize| { let c = col(i); !c.is_empty() && c.iter().filter(|v| number(v, None).is_some()).count() * 10 >= c.len() * 8 && !is_date(i) };
    let mut c = given.clone(); let mut used: Vec<usize> = [c.date, c.value_date, c.amount, c.money_in, c.money_out, c.direction, c.name, c.reference, c.iban, c.currency].into_iter().flatten().chain(c.text.iter().copied()).collect();
    let mut find = |k: &str, ok: &dyn Fn(usize) -> bool| -> Option<usize> { let w = WORDS.iter().find(|w| w.0 == k)?.1; let best = (0..width).filter(|i| !used.contains(i)).map(|i| (fits(&heads[i], w), std::cmp::Reverse(i))).filter(|(s, i)| *s > 0 && ok(i.0)).max()?.1.0; used.push(best); Some(best) };
    let any = |_: usize| true; let few = |i: usize| { let c = col(i); !c.is_empty() && c.iter().all(|v| v.len() <= 12 && !v.bytes().any(|b| b.is_ascii_digit())) }; let coin = |i: usize| col(i).iter().all(|v| v.len() == 3 && v.bytes().all(|b| b.is_ascii_alphabetic()));
    if c.value_date.is_none() { c.value_date = find("value_date", &is_date); }
    if c.date.is_none() { c.date = find("date", &is_date); }
    if c.date.is_none() { c.date = c.value_date.or_else(|| (0..width).find(|i| is_date(*i))); }
    if c.direction.is_none() && c.money_in.is_none() { c.direction = find("direction", &few); } find("balance", &is_money);
    if c.amount.is_none() && c.money_in.is_none() && c.money_out.is_none() { c.amount = find("amount", &is_money); }
    if c.amount.is_none() && c.money_in.is_none() { c.money_in = find("money_in", &is_money); }
    if c.amount.is_none() && c.money_out.is_none() { c.money_out = find("money_out", &is_money); }
    if c.amount.is_none() && c.money_in.is_none() && c.money_out.is_none() && header.is_none() { c.amount = (0..width).find(|i| Some(*i) != c.date && is_money(*i)); }
    if c.currency.is_none() { c.currency = find("currency", &coin); }
    if c.iban.is_none() { c.iban = find("iban", &|i| col(i).iter().any(|v| super::iban::check(v).is_ok())); }
    if c.reference.is_none() { c.reference = find("reference", &any); }
    if c.name.is_none() { c.name = find("name", &|i| !is_date(i) && !is_money(i)); }
    if c.text.is_empty() { while let Some(i) = find("text", &any) { c.text.push(i); if c.text.len() == 4 { break; } } c.text.sort_unstable(); }
    if c.text.is_empty() && header.is_none() { c.text = (0..width).filter(|i| ![c.date, c.value_date, c.amount, c.name].contains(&Some(*i)) && !is_date(*i) && !is_money(*i)).take(4).collect(); }
    let mut unsure = vec![]; let mut missing = vec![];
    if c.date.is_none() { missing.push("date"); }
    if c.amount.is_none() && c.money_in.is_none() && c.money_out.is_none() { missing.push("amount"); }
    // Day or month first: what the values prove, else the order in which the statement covers the shorter time.
    let month_first = c.month_first.unwrap_or_else(|| {
        let v = c.date.map(&col).unwrap_or_default(); let read = |m: bool| v.iter().map(|s| day(s, Format { month_first: m, decimal: None }).map(|d| d.0)).collect::<Vec<_>>(); let (d, m) = (read(false), read(true)); let (bad_d, bad_m) = (d.iter().filter(|x| x.is_none()).count(), m.iter().filter(|x| x.is_none()).count());
        if d == m || v.iter().all(|s| s.contains('.')) { return false; }
        let proof = infer::infer("date", &v, false, &|_| false); let span = |x: &[Option<NaiveDate>]| x.iter().flatten().max().zip(x.iter().flatten().min()).map_or(0, |(a, b)| (*a - *b).num_days()); if proof.format.month_first { return true; }
        if v.iter().any(|s| s.split(['/', '-']).next().and_then(|x| x.parse::<u32>().ok()).is_some_and(|x| (13..=31).contains(&x))) { return false; }
        if bad_d != bad_m { return bad_m < bad_d; } let (sd, sm) = (span(&d), span(&m)); if sd > sm.max(3) * 2 { return true; }
        if sm <= sd.max(3) * 2 { unsure.push("date_order"); } false
    });
    let decimal = c.decimal.or_else(|| [c.amount, c.money_in, c.money_out].into_iter().flatten().flat_map(&col).find_map(|v| { let v = v.trim_end_matches(|x: char| !x.is_ascii_digit()); let at = v.rfind(['.', ','])?; (v.len() - at - 1 < 3).then(|| v[at..].chars().next()).flatten() }));
    if decimal.is_none() && [c.amount, c.money_in, c.money_out].into_iter().flatten().flat_map(&col).any(|v| v.contains(['.', ','])) { unsure.push("decimal"); }
    c.month_first = Some(month_first); c.decimal = decimal; c.header = header;
    let mut s = Statement { format: "csv", ..Default::default() }; let mut bad = 0usize; let year = short_year(&all[..first.min(all.len())]);
    if missing.is_empty() { for r in &body {
        let d = cell(r, c.date); let on = day(&d, Format { month_first, decimal: None }).map(|x| x.0).or_else(|| short_day(&d).and_then(|(d, m)| NaiveDate::from_ymd_opt(year?, m, d)));
        let amount = if let Some(i) = c.amount { number(&cell(r, Some(i)), decimal).map(|a| match crate::dedupe::fold(&cell(r, c.direction)).as_str() { "s" | "d" | "soll" | "debit" | "dbit" | "af" | "lastschrift" | "out" | "belastung" | "debet" => -a.abs(), "h" | "c" | "haben" | "credit" | "crdt" | "bij" | "gutschrift" | "in" => a.abs(), _ => a }) }
            else { let (i, o) = (number(&cell(r, c.money_in), decimal), number(&cell(r, c.money_out), decimal)); if i.is_none() && o.is_none() { None } else { Some(i.unwrap_or_default().abs() - o.unwrap_or_default().abs()) } };
        let (Some(on), Some(amount)) = (on, amount) else { bad += 1; continue };
        s.entries.push(Entry { on, value_on: day(&cell(r, c.value_date), Format { month_first, decimal: None }).map(|x| x.0), amount, currency: Some(cell(r, c.currency)).filter(|x| !x.is_empty()), name: cell(r, c.name), text: c.text.iter().map(|i| cell(r, Some(*i))).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" "), reference: cell(r, c.reference), iban: Some(cell(r, c.iban)).filter(|x| !x.is_empty()) });
    } }
    if bad > 0 { s.notes.push(format!("{bad} rows have no date or no amount and were left out")); }
    let cur: std::collections::BTreeSet<&str> = s.entries.iter().filter_map(|e| e.currency.as_deref()).collect(); if cur.len() == 1 { s.currency = cur.first().map(|c| c.to_uppercase()); }
    s.table = Some(Table { heads, sample: body.iter().take(5).map(|r| (0..width).map(|i| r.get(i).cloned().unwrap_or_default().chars().take(120).collect()).collect()).collect(), columns: c, unsure, missing }); Ok(s)
}
/// Also 20261224, which nobody but a bank writes.
fn day(s: &str, f: Format) -> Option<(NaiveDate, Option<chrono::NaiveTime>)> { let s = s.trim(); if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) { return NaiveDate::parse_from_str(s, "%Y%m%d").ok().map(|d| (d, None)); } infer::date(s, f) }
/// "24.12." as some statements write it; the year is above the table.
fn short_day(s: &str) -> Option<(u32, u32)> { let p: Vec<&str> = s.trim().split('.').collect(); match p[..] { [d, m, ""] => Some((d.parse().ok()?, m.parse().ok()?)).filter(|(d, m)| (1..=31).contains(d) && (1..=12).contains(m)), _ => None } }
fn short_year(top: &[Vec<String>]) -> Option<i32> { top.iter().flatten().flat_map(|c| c.split(|x: char| !x.is_ascii_digit())).filter(|x| x.len() == 4).filter_map(|x| x.parse().ok()).find(|y| (2000..2100).contains(y)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> Decimal { s.parse().unwrap() } fn on(s: &str) -> NaiveDate { s.parse().unwrap() }
    #[test]
    fn csv_in_many_shapes() {
        let s = read("Konto;DE89370400440532013000\nZeitraum;01.12.2026 - 31.12.2026\n\nBuchungstag;Wertstellung;Beguenstigter/Zahlungspflichtiger;Verwendungszweck;Betrag;Waehrung;Saldo\n03.12.2026;04.12.2026;Globex GmbH;INV-2026-0007;1.234,50;EUR;5.000,00\n04.12.2026;04.12.2026;Bank;\"Entgelt; Dezember\";-4,90;EUR;4.995,10\n", None).unwrap();
        assert_eq!((s.format, s.entries.len(), s.currency.as_deref()), ("csv", 2, Some("EUR"))); let e = &s.entries[0]; assert_eq!((e.on, e.value_on, e.amount, e.name.as_str(), e.text.as_str()), (on("2026-12-03"), Some(on("2026-12-04")), d("1234.50"), "Globex GmbH", "INV-2026-0007")); assert_eq!(s.entries[1].amount, d("-4.90"));
        let s = read("Date,Description,Money in,Money out,Balance\n12/03/2026,Card payment ACME,,\"1,200.00\",10\n12/28/2026,Transfer in,99.95,,109.95\n", None).unwrap();
        assert_eq!((s.entries[0].on, s.entries[0].amount, s.entries[1].amount), (on("2026-12-03"), d("-1200"), d("99.95")));
        let s = read("Datum\tNaam\tAf Bij\tBedrag\tMededelingen\n20261203\tInitech\tAf\t10,00\tHuur\n20261204\tInitech\tBij\t12,5\tTerug\n", None).unwrap(); assert_eq!((s.entries[0].amount, s.entries[1].amount), (d("-10"), d("12.5")), "{s:?}");
    }
    #[test]
    fn what_a_csv_can_not_settle_is_asked() {
        let s = read("Date,Description,Amount\n03/04/2026,A,10.00\n03/04/2026,B,11.00\n", None).unwrap(); assert_eq!(s.table.unwrap().unsure, ["date_order"]);
        let c = Columns { month_first: Some(true), ..Default::default() }; let s = read("Date,Description,Amount\n03/04/2026,A,10.00\n", Some(&c)).unwrap(); assert_eq!(s.entries[0].on, on("2026-03-04")); assert!(s.table.unwrap().unsure.is_empty());
        // Read as days of one month it covers a week, read the other way most of a year.
        let s = read("Date,Description,Amount\n12/01/2026,A,1.00\n12/05/2026,B,1.00\n12/08/2026,C,1.00\n", None).unwrap(); assert_eq!(s.entries[2].on, on("2026-12-08"));
        let s = read("Foo,Bar\nx,y\n", None).unwrap(); assert_eq!(s.table.unwrap().missing, ["date", "amount"]); assert!(s.entries.is_empty());
        let c = Columns { date: Some(0), amount: Some(1), header: Some(0), ..Default::default() }; assert_eq!(read("Foo,Bar\n2026-01-02,5\n", Some(&c)).unwrap().entries.len(), 1);
    }
    const CAMT: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><BkToCstmrStmt><Stmt><Acct><Id><IBAN>DE89370400440532013000</IBAN></Id><Ccy>EUR</Ccy></Acct><Bal><Tp><CdOrPrtry><Cd>CLBD</Cd></CdOrPrtry></Tp><Amt Ccy="EUR">100.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Dt><Dt>2026-12-04</Dt></Dt></Bal>
      <Ntry><Amt Ccy="EUR">300.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><BookgDt><Dt>2026-12-03</Dt></BookgDt><AcctSvcrRef>B1</AcctSvcrRef><NtryDtls><TxDtls><Refs><EndToEndId>NOTPROVIDED</EndToEndId></Refs><Amt Ccy="EUR">100.00</Amt><RltdPties><Dbtr><Pty><Nm>Globex &amp; Co</Nm></Pty></Dbtr></RltdPties><RmtInf><Ustrd>INV 1</Ustrd></RmtInf></TxDtls><TxDtls><Amt Ccy="EUR">200.00</Amt><RmtInf><Ustrd>INV 2</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry>
      <Ntry><Amt Ccy="EUR">50.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>BOOK</Sts><BookgDt><Dt>2026-12-04</Dt></BookgDt><NtryDtls><TxDtls><RltdPties><Cdtr><Nm>Initech</Nm></Cdtr><CdtrAcct><Id><IBAN>NL91ABNA0417164300</IBAN></Id></CdtrAcct></RltdPties></TxDtls></NtryDtls></Ntry>
      <Ntry><Amt Ccy="EUR">9.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><Sts>PDNG</Sts><BookgDt><Dt>2026-12-04</Dt></BookgDt></Ntry></Stmt></BkToCstmrStmt></Document>"#;
    #[test]
    fn camt_bundles_come_apart() {
        let s = read(CAMT, None).unwrap(); assert_eq!((s.format, s.iban.as_deref(), s.closing), ("camt", Some("DE89370400440532013000"), Some(d("100"))));
        assert_eq!(s.entries.iter().map(|e| (e.amount, e.name.as_str())).collect::<Vec<_>>(), [(d("100"), "Globex & Co"), (d("200"), ""), (d("-50"), "Initech")]); assert_eq!(s.entries[2].iban.as_deref(), Some("NL91ABNA0417164300")); assert!(s.notes[0].contains("not booked"));
    }
    #[test]
    fn hostile_xml_is_refused() {
        for x in ["<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><a>&x;</a>", "<?xml version=\"1.0\"?>\n<!-- a --><!doctype a><a/>", "<a>&x;</a>", "<a", "<a><b></a>", "<!-- never closed", "<html><body>Hello</body></html>"] { assert!(read(x, None).is_err(), "{x}"); }
        let deep = format!("{}{}", "<a>".repeat(200_000), "</a>".repeat(200_000)); assert!(read(&deep, None).unwrap_err().contains("nested"));
        assert!(read("<OFX><!DOCTYPE x [<!ENTITY a \"b\">]>", None).is_err()); assert!(read("%PDF-1.7", None).is_err()); assert!(read("  ", None).is_err());
    }
    #[test]
    fn mt940_with_fields_and_with_words() {
        let s = read(":20:START\n:25:DE89370400440532013000\n:28C:1/1\n:60F:C261201EUR1000,00\n:61:2612031203CR1234,50NTRFNONREF//B26X\n:86:166?00GUTSCHRIFT?20EREF+KS-1?21SVWZ+Rechnung INV-2026-?220007?30COBADEFF?31NL91ABNA0417164300?32GLOBEX ?33GMBH\n:61:261231D4,90NMSCNONREF\n:86:/TRTP/SEPA/IBAN/NL91ABNA0417164300/NAME/Initech/REMI/Bill 44/EREF/X1\n:62F:C261231EUR2229,60\n-\n", None).unwrap();
        let e = &s.entries[0]; assert_eq!((e.amount, e.name.as_str(), e.reference.as_str(), e.on), (d("1234.50"), "GLOBEX GMBH", "B26X", on("2026-12-03"))); assert!(e.text.contains("INV-2026-0007"), "{}", e.text);
        let e = &s.entries[1]; assert_eq!((e.amount, e.name.as_str(), e.text.as_str()), (d("-4.90"), "Initech", "Bill 44 X1")); assert_eq!(s.closing, Some(d("2229.60")));
    }
    #[test]
    fn ofx_without_closing_tags() { let s = read("OFXHEADER:100\n\n<OFX><CURDEF>USD\n<BANKTRANLIST><STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20261203120000<TRNAMT>250.00<FITID>F1<NAME>Globex &amp; Co<MEMO>INV 7</STMTTRN></BANKTRANLIST>", None).unwrap(); assert_eq!((s.entries[0].amount, s.entries[0].name.as_str(), s.entries[0].text.as_str(), s.currency.as_deref()), (d("250"), "Globex & Co", "INV 7", Some("USD"))); }
    #[test]
    fn bytes_become_text() { assert_eq!(decode(b"M\xFCller \x80"), "Müller €"); assert_eq!(decode("Müller".as_bytes()), "Müller"); assert_eq!(decode(b"\xFF\xFEa\0b\0"), "ab"); }
    #[test]
    fn junk_never_panics() { for x in [":20:\n:61:\n:86:é?20", ":20:x\n:61:261203é", ":20:é\n:25:é\n:61:2612031203CRé\n:86:166é", "a;b\n;;;\n", "\u{0};\u{0}", "Date;Amount\n99.99.9999;1\n", "sep=;\nDate;Amount\n1;1", "<OFX><STMTTRN><DTPOSTED>é<TRNAMT>1", "<é>", "é", ":20:x\n:62F:é\n:60F:éééééééé\n:61:2"] { let _ = read(x, None); } }
}
