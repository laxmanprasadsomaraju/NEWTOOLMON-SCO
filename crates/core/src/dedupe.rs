//! Tells whether two records describe the same thing. Pure: the server finds candidates by [`keys`] and asks [`compare`].
//!
//! Exact values that name one thing (an email address, a tax number) weigh far more than names, and two records are
//! only called certain when such a value agrees *and* their names don't disagree.
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

/// How a field is compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How { Email, Phone, Domain, Tax, Code, Name, Text, /** The two must be in the same place, such as the same company. */ Same }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// A field of the record type, or `custom.<key>`.
    pub field: String,
    pub how: How,
    /// One equal value is enough to call two records the same if their names allow it.
    #[serde(default)] pub strong: bool,
    #[serde(default = "yes")] pub on: bool,
}
fn yes() -> bool { true }

/// What kind of thing is compared: people share names far more often than companies, and a deal belongs to one client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Organisation, Person, Thing, /** Only ever the same within one company. */ Within }

type Standard = &'static [(&'static str, How, bool)];
/// Record types that can be compared, with the rules an organisation starts with.
pub const TYPES: &[(&str, Kind, Standard)] = &[
    ("companies", Kind::Organisation, &[("vat_number", How::Tax, true), ("reg_number", How::Code, true), ("email", How::Email, true), ("website", How::Domain, true), ("phone", How::Phone, true), ("name", How::Name, false)]),
    // A phone number is often the whole office's.
    ("contacts", Kind::Person, &[("email", How::Email, true), ("phone", How::Phone, false), ("name", How::Name, false), ("company_id", How::Same, false)]),
    ("products", Kind::Thing, &[("code", How::Code, true), ("name", How::Name, false)]),
    ("deals", Kind::Within, &[("name", How::Name, false), ("company_id", How::Same, false)]),
    ("projects", Kind::Within, &[("name", How::Name, false), ("company_id", How::Same, false)]),
];
pub fn kind(resource: &str) -> Option<Kind> { TYPES.iter().find(|t| t.0 == resource).map(|t| t.1) }
pub fn defaults(resource: &str) -> Vec<Rule> { TYPES.iter().find(|t| t.0 == resource).map(|t| t.2.iter().map(|(f, how, strong)| Rule { field: (*f).into(), how: *how, strong: *strong, on: true }).collect()).unwrap_or_default() }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level { Possible, Likely, Certain }
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reason { pub field: String, pub text: String, /** Speaks against a match. */ #[serde(skip_serializing_if = "std::ops::Not::not")] pub against: bool }
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Match { pub score: u8, pub level: Level, /** Fields that name one thing and are equal. */ pub exact: Vec<String>, pub reasons: Vec<Reason> }

/// A record boiled down to what is compared, one entry per rule.
#[derive(Debug, Clone, PartialEq)]
pub struct Print(Vec<Option<Part>>);
#[derive(Debug, Clone, PartialEq)]
enum Part { Key(String, /** As strong as the rule says. */ bool), Name(Name) }
#[derive(Debug, Clone, PartialEq)]
struct Name { tokens: Vec<String>, joined: String }

/// Mail services anyone can use, whose domain says nothing about the company.
const FREE_MAIL: &[&str] = &["gmail.com", "googlemail.com", "outlook.com", "hotmail.com", "hotmail.co.uk", "hotmail.fr", "hotmail.de", "live.com", "msn.com", "yahoo.com", "yahoo.co.uk", "yahoo.co.in", "yahoo.fr", "yahoo.de", "ymail.com", "icloud.com", "me.com", "mac.com", "aol.com", "gmx.de", "gmx.net", "gmx.com", "gmx.at", "gmx.ch", "web.de", "t-online.de", "freenet.de", "proton.me", "protonmail.com", "pm.me", "tutanota.com", "zoho.com", "mail.com", "mail.ru", "yandex.ru", "yandex.com", "orange.fr", "wanadoo.fr", "free.fr", "laposte.net", "sfr.fr", "libero.it", "virgilio.it", "wp.pl", "o2.pl", "onet.pl", "interia.pl", "rediffmail.com", "qq.com", "163.com", "126.com", "naver.com", "daum.net", "bigpond.com", "btinternet.com", "sky.com", "comcast.net", "verizon.net", "att.net", "fastmail.com", "hey.com", "bluewin.ch", "ziggo.nl", "kpnmail.nl", "planet.nl", "telenet.be", "skynet.be", "seznam.cz", "uol.com.br", "bol.com.br", "terra.com.br"];
/// Places where many businesses have a page: only the whole address says which.
const SHARED: &[&str] = &["facebook.com", "fb.com", "instagram.com", "linkedin.com", "twitter.com", "x.com", "youtube.com", "tiktok.com", "pinterest.com", "sites.google.com", "google.com", "goo.gl", "g.page", "maps.app.goo.gl", "linktr.ee", "etsy.com", "ebay.com", "amazon.com", "yelp.com", "tripadvisor.com", "github.com", "medium.com", "behance.net", "dribbble.com", "wa.me", "t.me", "bit.ly", "notion.so", "about.me", "wixsite.com", "wordpress.com", "blogspot.com", "weebly.com", "squarespace.com", "myshopify.com", "webflow.io", "netlify.app", "vercel.app", "github.io", "godaddysites.com", "business.site"];
/// Mailboxes a whole team reads.
const TEAM_BOX: &[&str] = &["info", "office", "contact", "hello", "hi", "mail", "email", "sales", "support", "help", "helpdesk", "admin", "administration", "accounts", "accounting", "billing", "invoice", "invoices", "finance", "hr", "jobs", "team", "service", "marketing", "press", "kontakt", "buero", "rechnung", "noreply", "no-reply", "reception", "enquiries", "inquiries", "orders", "bookings", "webmaster", "postmaster"];
/// Words for a legal form. They are dropped from the end of a name, never from the middle.
const LEGAL: &[&str] = &["ltd", "limited", "inc", "incorporated", "llc", "llp", "lp", "plc", "corp", "corporation", "co", "company", "cic", "gmbh", "mbh", "ggmbh", "ug", "haftungsbeschrankt", "ag", "kg", "kgaa", "ohg", "gbr", "ek", "ev", "eg", "se", "sa", "sas", "sasu", "sarl", "eurl", "sci", "sprl", "srl", "spa", "snc", "sl", "slu", "slne", "bv", "nv", "vof", "cv", "ab", "as", "asa", "aps", "oy", "oyj", "ehf", "hf", "sp", "zoo", "spzoo", "sro", "doo", "dooel", "ad", "ood", "eood", "kft", "zrt", "nyrt", "bt", "ooo", "oao", "zao", "pao", "pvt", "private", "pte", "pty", "proprietary", "sdn", "bhd", "tbk", "pt", "cvba", "ltda", "eireli", "me", "epp", "lda", "sapi", "sac", "saa", "kk", "gk", "and", "public", "group", "holding", "holdings"];
const BLANK: &[&str] = &["na", "none", "null", "nil", "unknown", "tbd", "tba", "test", "xxx", "keine", "leer", "notavailable", "notapplicable", "pending"];

/// Lower case, without accents.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfkd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)) {
        match c { 'ß' | 'ẞ' => out.push_str("ss"), 'æ' | 'Æ' => out.push_str("ae"), 'œ' | 'Œ' => out.push_str("oe"), 'ø' | 'Ø' => out.push('o'), 'ł' | 'Ł' => out.push('l'), 'đ' | 'Đ' | 'ð' | 'Ð' => out.push('d'), 'þ' | 'Þ' => out.push_str("th"), 'ı' => out.push('i'), c => out.extend(c.to_lowercase()) }
    }
    out
}
pub fn email(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("mailto:").trim_matches(['<', '>', ' ']).to_lowercase();
    let (local, host) = s.split_once('@')?;
    if local.is_empty() || !host.contains('.') || host.contains('@') || s.contains(char::is_whitespace) { return None; }
    // This service ignores dots and everything after a plus.
    if matches!(host, "gmail.com" | "googlemail.com") { let l = local.split('+').next().unwrap_or(local).replace('.', ""); return (!l.is_empty()).then(|| format!("{l}@gmail.com")); }
    Some(format!("{local}@{host}"))
}
pub fn domain(s: &str) -> Option<String> {
    let s = s.trim().to_lowercase(); let s = s.split_once("://").map_or(s.as_str(), |x| x.1);
    let (host, path) = s.split_once(['/', '?', '#']).unwrap_or((s, ""));
    let host = host.rsplit('@').next().unwrap_or(host).split(':').next().unwrap_or(host).trim_matches('.');
    let host = host.strip_prefix("www.").or_else(|| host.strip_prefix("www2.")).or_else(|| host.strip_prefix("m.")).unwrap_or(host);
    if !host.contains('.') || host.contains(char::is_whitespace) || host.parse::<std::net::IpAddr>().is_ok() || FREE_MAIL.contains(&host) { return None; }
    if !SHARED.contains(&host) && !SHARED.iter().any(|h| matches!(*h, "facebook.com" | "linkedin.com") && host.strip_suffix(h).is_some_and(|x| x.ends_with('.'))) { return Some(host.into()); }
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_matches('/'); (!path.is_empty()).then(|| format!("{host}/{path}"))
}
/// The last nine digits: enough to be one number, short enough to ignore how the country code was written.
pub fn phone(s: &str) -> Option<String> {
    let s = s.to_lowercase(); let s = s.split("ext").next().unwrap_or(&s).split('x').next().unwrap_or(&s);
    let d: String = s.nfkd().filter(char::is_ascii_digit).collect(); let d = d.trim_start_matches('0');
    if d.len() < 7 || d.bytes().all(|b| Some(b) == d.bytes().next()) || "1234567890".starts_with(d) { return None; }
    Some(d[d.len().saturating_sub(9)..].into())
}
pub fn code(s: &str) -> Option<String> { let c: String = fold(s).chars().filter(|c| c.is_alphanumeric()).collect(); (!c.is_empty() && !BLANK.contains(&c.as_str()) && c.chars().any(|c| c != '0')).then_some(c) }
/// A tax number with or without the country in front.
pub fn tax(s: &str) -> Option<String> {
    let c = code(s)?; if c.chars().count() < 5 { return None; }
    let rest = c.trim_start_matches(|c: char| c.is_ascii_alphabetic()); Some(if c.len() - rest.len() == 2 && rest.len() >= 7 { rest.into() } else { c })
}
fn name(s: &str, person: bool) -> Option<Name> {
    let s = fold(s).replace('&', " and ").replace(['.', '\'', '’', '`'], "");
    let mut tokens: Vec<String> = s.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).map(String::from).collect();
    if !person {
        while tokens.len() > 1 && tokens.last().is_some_and(|t| LEGAL.contains(&t.as_str())) { tokens.pop(); }
        if tokens.len() > 1 && tokens[0] == "the" { tokens.remove(0); }
        tokens.retain(|t| t != "and");
    }
    let joined = tokens.concat(); if joined.is_empty() || BLANK.contains(&joined.as_str()) { return None; }
    Some(Name { tokens, joined })
}

/// The words of a company's name without its legal form.
pub fn name_words(s: &str) -> Vec<String> { name(s, false).map(|n| n.tokens).unwrap_or_default() }

/// `get` returns a field's value as text; the company of a contact, deal or project as its name.
pub fn print(kind: Kind, rules: &[Rule], get: impl Fn(&str) -> Option<String>) -> Print {
    let value = |f: &str| get(f).filter(|v| !v.trim().is_empty());
    Print(rules.iter().map(|r| {
        if !r.on { return None; }
        let v = value(&r.field);
        let key = |k: Option<String>| k.map(|k| Part::Key(k, r.strong));
        match r.how {
            How::Email => { let e = email(&v?)?; let team = kind == Kind::Person && TEAM_BOX.contains(&e.split('@').next().unwrap_or_default()); Some(Part::Key(e, r.strong && !team)) }
            // Without a website, the address people write to tells the same.
            How::Domain => key(v.as_deref().and_then(domain).or_else(|| value("email").as_deref().and_then(email).and_then(|e| domain(e.split_once('@')?.1).filter(|d| !d.contains('/'))))),
            How::Phone => key(phone(&v?)), How::Tax => key(tax(&v?)), How::Code => key(code(&v?)),
            How::Text => key(Some(fold(&v?).split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !BLANK.contains(&t.as_str()))),
            How::Same => key(name(&v?, false).map(|n| n.joined)),
            How::Name => name(&v?, kind == Kind::Person).map(Part::Name),
        }
    }).collect())
}

/// Records that could be the same share at least one of these. Names give several, so that a typo or a missing word
/// still leaves one in common; whoever looks them up should skip keys that very many records share.
pub fn keys(rules: &[Rule], p: &Print) -> Vec<String> {
    let mut out = vec![];
    for (i, (r, part)) in rules.iter().zip(&p.0).enumerate() {
        match part {
            Some(Part::Key(..)) if r.how == How::Same || (r.how == How::Text && !r.strong) => {}
            Some(Part::Key(k, _)) => out.push(format!("{i}:{k}")),
            Some(Part::Name(n)) => {
                let mut bones: Vec<String> = n.tokens.iter().map(|t| skeleton(t)).collect(); bones.sort(); bones.dedup();
                out.push(format!("w:{}", bones.concat())); out.push(format!("p:{}", n.joined.chars().take(4).collect::<String>()));
                out.extend(n.tokens.iter().zip(n.tokens.iter().map(|t| skeleton(t))).filter(|(t, _)| t.chars().count() > 2 && t.chars().any(char::is_alphabetic)).map(|(_, b)| format!("t:{b}")));
            }
            None => {}
        }
    }
    out.sort(); out.dedup(); out
}
/// First letter and the consonants after it, each once in a row: Harbour, Harbor and Hrabour are all `hrbr`.
fn skeleton(t: &str) -> String {
    if !t.is_ascii() || t.bytes().any(|b| b.is_ascii_digit()) { return t.into(); }
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() { if (i == 0 || !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h')) && !out.ends_with(c) { out.push(c); } }
    out
}

pub fn compare(kind: Kind, rules: &[Rule], a: &Print, b: &Print) -> Option<Match> {
    let (mut exact, mut helps, mut against, mut hard, mut place, mut names) = (vec![], 0u32, 0i32, false, None, None);
    let mut reasons = vec![];
    let mut say = |r: &Rule, text: String, against: bool| reasons.push(Reason { field: r.field.clone(), text, against });
    for (r, (x, y)) in rules.iter().zip(a.0.iter().zip(&b.0)) {
        match (x, y) {
            (Some(Part::Name(x)), Some(Part::Name(y))) => { let s = similar(x, y, kind == Kind::Person); names = Some(names.unwrap_or(0f64).max(s)); if s >= 0.75 { say(r, if s >= 0.999 { "Same name" } else { "Similar name" }.into(), false); } else { say(r, "Different name".into(), true); } }
            (Some(Part::Key(x, s1)), Some(Part::Key(y, s2))) => {
                let what = noun(r); let same = x == y;
                if r.how == How::Same { place = Some(same && place.unwrap_or(true)); say(r, format!("{} {what}", if same { "Same" } else { "Different" }), !same); continue; }
                if same { if *s1 && *s2 { exact.push(r.field.clone()); } else { helps += 1; } say(r, format!("Same {what}"), false); continue; }
                match r.how { How::Tax | How::Code if r.strong => { hard = true; say(r, format!("Different {what}"), true); } How::Email => { against += 6; } How::Domain => { against += 10; say(r, format!("Different {what}"), true); } _ => {} }
            }
            _ => {}
        }
    }
    let score = if !exact.is_empty() {
        let base = match names { None => 94, Some(s) if s >= 0.75 => 96, Some(s) if s >= 0.5 => 86, Some(_) => 72 };
        base + 2 * (exact.len() as i32 - 1).min(2) - if hard { 25 } else { 0 }
    } else {
        // Without a value that names one thing, two different numbers or clients settle it.
        if place == Some(false) && kind == Kind::Within { return None; }
        let s = names?; if s < 0.8 { return None; }
        let base = if s >= 0.999 { 74.0 } else { 50.0 + (s - 0.8) / 0.2 * 22.0 } as i32;
        let person = if kind == Kind::Person { match place { Some(true) => 2, Some(false) => -27, None => -12 } } else if place == Some(true) { 14 } else { 0 };
        (base + person + 16 * helps.min(1) as i32 - against - if hard { 30 } else { 0 }).min(89)
    };
    let level = match score { 90.. => Level::Certain, 70.. => Level::Likely, 50.. => Level::Possible, _ => return None };
    // What speaks for it first.
    reasons.sort_by_key(|r| r.against);
    Some(Match { score: score.clamp(0, 100) as u8, level, exact, reasons })
}
fn noun(r: &Rule) -> String {
    match r.field.as_str() { "vat_number" => "tax number".into(), "reg_number" => "registration number".into(), "code" => "product code".into(), "company_id" => "company".into(), f if !f.starts_with("custom.") => match r.how { How::Email => "email address".into(), How::Phone => "phone number".into(), How::Domain => "website".into(), _ => f.trim_end_matches("_id").replace('_', " ") }, f => f[7..].replace('_', " ") }
}

/// 0 to 1. Words are matched one to one, whatever their order; every word that has no partner counts against.
fn similar(a: &Name, b: &Name, person: bool) -> f64 {
    if a.joined == b.joined { return 1.0; }
    let digits = |n: &Name| { let mut d: Vec<&String> = n.tokens.iter().filter(|t| t.chars().any(|c| c.is_ascii_digit())).collect(); d.sort(); d.into_iter().cloned().collect::<Vec<_>>() };
    // "Phase 1" and "Phase 2" are as different as names get.
    if digits(a) != digits(b) { return 0.4; }
    let mut free: Vec<&String> = b.tokens.iter().collect(); let mut sum = 0.0;
    for t in &a.tokens {
        let best = free.iter().enumerate().map(|(i, u)| (i, word(t, u, person))).max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, s)) = best && s > 0.0 { sum += s; free.remove(i); }
    }
    let words = 2.0 * sum / (a.tokens.len() + b.tokens.len()) as f64;
    // Compares "HarbourCoffee" with "Harbour Coffee"; needs length, as two short names are close by accident.
    let (la, lb) = (a.joined.chars().count(), b.joined.chars().count());
    let whole = if la.min(lb) >= 8 && a.tokens.len() != b.tokens.len() { let r = ratio(&a.joined, &b.joined); if r >= 0.9 { r } else { 0.0 } } else { 0.0 };
    words.max(whole).min(0.99)
}
fn word(a: &str, b: &str, person: bool) -> f64 {
    if a == b { return 1.0; }
    let (la, lb) = (a.chars().count(), b.chars().count());
    if person && la.min(lb) == 1 { return if a.chars().next() == b.chars().next() { 0.75 } else { 0.0 }; }
    // One letter off in a short word is another word.
    if la.min(lb) < 4 { return 0.0; }
    let r = ratio(a, b); if r >= 0.8 { r } else { 0.0 }
}
/// 1 minus the share of letters to insert, remove, change or swap.
fn ratio(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect()); let n = a.len().max(b.len()); if n == 0 { return 1.0; }
    if a.len().abs_diff(b.len()) * 5 > n * 2 { return 0.0; }
    let (mut two, mut one, mut row) = (vec![0; b.len() + 1], (0..=b.len()).collect::<Vec<usize>>(), vec![0; b.len() + 1]);
    for i in 1..=a.len() {
        row[0] = i;
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]); row[j] = (one[j] + 1).min(row[j - 1] + 1).min(one[j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] { row[j] = row[j].min(two[j - 2] + 1); }
        }
        std::mem::swap(&mut two, &mut one); std::mem::swap(&mut one, &mut row);
    }
    1.0 - one[b.len()] as f64 / n as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cmp(res: &str, a: &[(&str, &str)], b: &[(&str, &str)]) -> Option<Match> {
        let (k, rules) = (kind(res).unwrap(), defaults(res)); let p = |v: &[(&str, &str)]| print(k, &rules, |f| v.iter().find(|x| x.0 == f).map(|x| x.1.to_string()));
        let (a, b) = (p(a), p(b)); let m = compare(k, &rules, &a, &b); assert_eq!(m, compare(k, &rules, &b, &a), "compares the same both ways");
        // Whatever matches must also be found by its keys.
        if m.is_some() { let (x, y) = (keys(&rules, &a), keys(&rules, &b)); assert!(x.iter().any(|k| y.contains(k)), "{x:?} {y:?}"); }
        m
    }
    fn level(res: &str, a: &[(&str, &str)], b: &[(&str, &str)]) -> Option<Level> { cmp(res, a, b).map(|m| m.level) }
    use Level::*;

    #[test]
    fn values_are_read_however_they_are_written() {
        assert_eq!(email(" Ann@X.com "), Some("ann@x.com".into())); assert_eq!(email("a.n.n+news@googlemail.com"), email("ann@gmail.com")); assert_ne!(email("a.b@x.com"), email("ab@x.com")); assert_eq!(email("ann"), None);
        assert_eq!(domain("https://www.Harbour.coffee/menu?x=1"), Some("harbour.coffee".into())); assert_eq!(domain("harbour.coffee"), domain("http://harbour.coffee:80/")); assert_eq!(domain("gmail.com"), None);
        assert_eq!(domain("facebook.com"), None); assert_eq!(domain("https://www.facebook.com/harbour/"), Some("facebook.com/harbour".into())); assert_eq!(domain("harbour.wordpress.com"), Some("harbour.wordpress.com".into()));
        assert_eq!(phone("+44 (0)20 7946 0123"), phone("020 7946 0123")); assert_eq!(phone("0044 20 7946 0123 ext. 12"), phone("+442079460123")); assert_eq!(phone("12"), None); assert_eq!(phone("000000000"), None);
        assert_eq!(tax("DE 123.456.789"), tax("123456789")); assert_eq!(code("ab-12"), code("AB 12")); assert_eq!(code("N/A"), None); assert_eq!(code("0"), None);
    }
    #[test]
    fn company_names_ignore_what_does_not_matter() {
        for (a, b) in [("Harbour Coffee", "HARBOUR COFFEE Ltd."), ("Müller & Söhne GmbH & Co. KG", "Muller and Sohne"), ("Acme Pvt. Ltd.", "Acme"), ("Café Olé S.r.l.", "Cafe Ole"), ("The Harbour Coffee Company", "Harbour Coffee, Inc."), ("Harbour Coffee", "HarbourCoffee"), ("Harbour Coffee", "Harbor Coffee"), ("Harbour Coffee", "Hrabour Cofee"), ("Globex Corporation", "Globexx Corp")] {
            assert!(level("companies", &[("name", a)], &[("name", b)]).is_some(), "{a} / {b}");
        }
        assert_eq!(level("companies", &[("name", "Harbour Coffee")], &[("name", "Harbour Coffee Ltd")]), Some(Likely));
        for (a, b) in [("Globex North", "Globex South"), ("Acme", "Acme Bank"), ("Phase 1", "Phase 2"), ("IBM", "IBN"), ("Blue Ocean Travel", "Red Ocean Travel"), ("Harbour Coffee", "Harbour Hotel")] { assert_eq!(level("companies", &[("name", a)], &[("name", b)]), None, "{a} / {b}"); }
    }
    #[test]
    fn certain_needs_an_exact_value_and_names_that_fit() {
        let site = ("website", "https://harbour.coffee");
        assert_eq!(level("companies", &[("name", "Harbour Coffee"), site], &[("name", "Harbor Coffee Ltd"), ("website", "www.harbour.coffee/en")]), Some(Certain));
        assert_eq!(level("companies", &[("name", "Harbour Coffee"), site], &[("name", "Harbour Coffee"), ("email", "ann@harbour.coffee")]), Some(Certain), "the mail domain stands in for the website");
        assert_eq!(level("companies", &[("name", "Harbour Coffee"), site], &[("name", "Bright Dental"), site]), Some(Likely));
        assert_eq!(level("companies", &[("name", "Ann's Shop"), ("email", "ann@gmail.com")], &[("name", "Bob's Garage"), ("email", "bob@gmail.com")]), None);
        assert_ne!(level("companies", &[("name", "Acme"), site, ("vat_number", "DE123456789")], &[("name", "Acme"), site, ("vat_number", "DE999999999")]), Some(Certain), "two tax numbers are two companies");
        let m = cmp("companies", &[("name", "Acme"), ("vat_number", "DE123456789")], &[("name", "ACME Inc"), ("vat_number", "de 123 456 789")]).unwrap(); assert_eq!((m.exact, m.reasons[0].text.as_str()), (vec!["vat_number".to_string()], "Same tax number"));
    }
    #[test]
    fn people_need_more_than_a_name() {
        let c = |n, co| [("name", n), ("company_id", co)];
        assert_eq!(level("contacts", &[("name", "Ann Lee"), ("email", "ann@x.com")], &[("name", "A. Lee"), ("email", "ANN@x.com")]), Some(Certain));
        assert_eq!(level("contacts", &[("name", "John Smith")], &[("name", "John Smith")]), Some(Possible)); assert_eq!(level("contacts", &c("John Smith", "Acme"), &c("Smith, John", "ACME Ltd")), Some(Likely)); assert_eq!(level("contacts", &c("John Smith", "Acme"), &c("John Smith", "Globex")), None);
        assert_eq!(level("contacts", &[("name", "Ann Lee"), ("email", "info@x.com")], &[("name", "Bob Stone"), ("email", "info@x.com")]), None, "a team's mailbox");
        assert_eq!(level("contacts", &[("name", "Ann Lee"), ("phone", "+44 20 7946 0123")], &[("name", "Bob Stone"), ("phone", "02079460123")]), None, "an office phone"); assert_eq!(level("contacts", &[("name", "Ann Lee"), ("phone", "+44 20 7946 0123")], &[("name", "Ann Lee"), ("phone", "02079460123")]), Some(Likely));
    }
    #[test]
    fn deals_projects_and_products() {
        let d = |n, c| [("name", n), ("company_id", c)];
        assert_eq!(level("deals", &d("Website relaunch", "Acme"), &d("Website Relaunch", "Acme")), Some(Likely)); assert_eq!(level("deals", &d("Website relaunch", "Acme"), &d("Website relaunch", "Globex")), None); assert_eq!(level("projects", &d("Audit 2025", "Acme"), &d("Audit 2026", "Acme")), None);
        assert_eq!(level("products", &[("name", "Chair, oak"), ("code", "CH-1")], &[("name", "Oak chair"), ("code", "ch1")]), Some(Certain)); assert_eq!(level("products", &[("name", "T-shirt"), ("code", "TS-S")], &[("name", "T-shirt"), ("code", "TS-M")]), None);
    }
    #[test]
    fn rules_can_be_switched_off_and_added() {
        let mut rules = defaults("companies"); for r in &mut rules { r.on = r.field == "name"; } rules.push(Rule { field: "custom.debtor".into(), how: How::Code, strong: true, on: true });
        let p = |n: &str, d: &str| print(Kind::Organisation, &rules, |f| match f { "name" => Some(n.into()), "email" => Some("a@b.co".into()), "custom.debtor" => Some(d.into()), _ => None });
        assert_eq!(compare(Kind::Organisation, &rules, &p("Alpha", "1"), &p("Beta", "2")), None); let m = compare(Kind::Organisation, &rules, &p("Alpha", "D-77"), &p("Alpha", "d77")).unwrap(); assert_eq!((m.level, m.reasons[0].text.as_str()), (Certain, "Same name"));
    }
}
