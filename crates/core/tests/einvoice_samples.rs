//! Invoices of many kinds and countries. With EINVOICE_OUT set they are written there, for `tools/einvoice-check.sh` to hold against
//! the official rules; with EINVOICE_IN set every file in there is read.
use keystead_core::einvoice::{read, write::{self, Invoice, Kind, Line, NoTax, Party}};
use rust_decimal::Decimal;

fn d(s: &str) -> Decimal { s.parse().unwrap() }
fn party(name: &str, vat: &str, reg: &str, country: &str) -> Party { let o = |s: &str| (!s.is_empty()).then(|| s.to_string()); Party { name: name.into(), vat: o(vat), reg: o(reg), street: o("Main street 1"), city: o("Town"), zip: o("1000"), country: o(country), contact: o("Ada Moreno"), phone: o("+32 2 555 00 00"), email: o("ada@example.com"), ..Default::default() } }
fn line(name: &str, q: &str, unit: &str, price: &str, off: &str, tax: &str) -> Line { Line { name: name.into(), description: Some("Week 1 & 2 <done>".into()), quantity: d(q), unit: unit.into(), unit_price: d(price), discount_pct: d(off), tax_rate: d(tax) } }
fn base(s: Party, b: Party, tax: &str) -> Invoice { Invoice { number: "INV-2026-0007".into(), issued: "2026-12-01".parse().unwrap(), due: "2026-12-31".parse().ok(), currency: "EUR".into(), buyer_reference: Some("PO 77".into()), seller: s, buyer: b, iban: Some("BE68 5390 0754 7034".into()), bic: Some("KREDBEBB".into()), holder: Some("Holder".into()), terms: Some("Within 30 days".into()), lines: vec![line("Consulting", "7.25", "h", "133.3333", "0", tax), line("Workshop", "2", "days", "900", "12.5", tax), line("Advance paid", "1", "pc", "-250", "0", tax)], ..Default::default() } }

fn samples() -> Vec<(&'static str, Invoice)> {
    let be = || party("Zuid & Co", "BE 0123.456.749", "", "België"); let de = || party("Nord GmbH", "DE123456789", "HRB 1234", "Deutschland"); let fr = || party("Sud SAS", "FR12345678901", "732829320", "France"); let nl = || party("West BV", "NL123456789B01", "12345678", "Netherlands"); let se = || party("Norr AB", "SE556677889901", "", "Sweden"); let dk = || party("Øst ApS", "DK12345674", "", "Denmark"); let it = || party("Est Srl", "IT12345670017", "", "Italy"); let uk = || party("Isle Ltd", "GB123456789", "01234567", "UK"); let no = || party("Fjord AS", "NO974760673MVA", "974760673", "Norway"); let ch = || Party { address: Some("0183:CHE123456788".into()), ..party("Berg AG", "", "CHE-123.456.788", "Schweiz") };
    let with = |mut i: Invoice, f: &dyn Fn(&mut Invoice)| { f(&mut i); i };
    vec![
        ("be-fr", base(be(), fr(), "21")), ("de-de", base(de(), de(), "19")), ("fr-fr", base(fr(), fr(), "20")), ("nl-nl", base(nl(), nl(), "21")), ("se-se", with(base(se(), se(), "25"), &|i| i.currency = "SEK".into())), ("dk-dk", with(base(dk(), dk(), "25"), &|i| i.currency = "DKK".into())), ("it-de", base(it(), de(), "22")), ("uk-uk", with(base(uk(), uk(), "20"), &|i| i.currency = "GBP".into())), ("no-no", with(base(no(), no(), "25"), &|i| i.currency = "NOK".into())),
        ("discount-two-rates", with(base(be(), be(), "21"), &|i| { i.discount_pct = d("7.5"); i.lines.push(line("Book", "3", "pc", "19.99", "0", "6")); })),
        ("many-cents", with(base(be(), be(), "21"), &|i| i.lines = (1..=60).map(|n| line("Task", &format!("0.{n:02}"), "h", "87.77", "3", "21")).collect())),
        ("reverse", with(base(be(), de(), "0"), &|i| i.no_tax = Some(NoTax::Reverse))),
        ("exempt", with(base(de(), be(), "0"), &|i| { i.no_tax = Some(NoTax::Exempt); i.no_tax_text = Some("Kleinunternehmer".into()); })),
        ("exempt-mixed", with(base(be(), be(), "21"), &|i| { i.no_tax = Some(NoTax::Exempt); i.no_tax_text = Some("Training".into()); i.discount_pct = d("5"); i.lines.push(line("Course", "1", "pc", "400", "0", "0")); })),
        ("export", with(base(be(), ch(), "0"), &|i| i.no_tax = Some(NoTax::Export))), ("outside", with(base(be(), ch(), "0"), &|i| i.no_tax = Some(NoTax::Outside))), ("zero", with(base(uk(), uk(), "0"), &|i| i.no_tax = Some(NoTax::Zero))),
        ("prepayment", with(base(be(), be(), "21"), &|i| i.kind = Kind::Prepayment)), ("no-due-no-bank", with(base(be(), fr(), "21"), &|i| { i.due = None; i.iban = None; i.terms = None; i.buyer_reference = None; i.order = Some("4500012345".into()); })),
        ("credit", with(base(nl(), nl(), "21"), &|i| { i.kind = Kind::Credit; i.corrects = Some(("INV-2026-0001".into(), "2026-11-01".parse().unwrap())); i.terms = None; i.lines.truncate(2); })), ("credit-de", with(base(de(), de(), "19"), &|i| { i.kind = Kind::Credit; i.lines.truncate(1); })),
    ]
}
#[test]
fn every_kind_can_be_written_and_read_back() {
    let out = std::env::var("EINVOICE_OUT").ok();
    for (name, i) in samples() {
        let x = write::write(&i).unwrap_or_else(|e| panic!("{name}: {e:?}")); if let Some(o) = &out { std::fs::write(format!("{o}/{name}.xml"), &x).unwrap(); }
        let b = read::parse(&x).unwrap_or_else(|e| panic!("{name}: {e}")); assert_eq!(b.lines.iter().map(|l| l.amount).sum::<Decimal>(), b.net, "{name}"); assert_eq!(b.number, i.number); assert_eq!(b.credit, i.kind == Kind::Credit); assert_eq!(b.seller.name, i.seller.name);
    }
}
#[test]
fn files_of_others_can_be_read() {
    let Ok(dir) = std::env::var("EINVOICE_IN") else { return }; let mut n = 0;
    for f in std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()) {
        let x = String::from_utf8_lossy(&std::fs::read(&f).unwrap()).into_owned(); let name = f.file_name().unwrap().to_string_lossy().into_owned();
        match read::parse(&x) { Ok(b) => { n += 1; let sum: Decimal = b.lines.iter().map(|l| l.amount).sum(); println!("{} {name}: {} lines, {} {} {}", if sum == b.net { "ok " } else { "OFF" }, b.lines.len(), b.net, b.total, b.currency); } Err(e) => println!("ERR {name}: {e}") }
    }
    assert!(n > 0);
}
