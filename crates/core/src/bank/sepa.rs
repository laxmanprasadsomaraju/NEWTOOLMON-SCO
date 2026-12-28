//! The payment file a person uploads at their bank: ISO 20022 pain.001 for euro transfers.
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use std::fmt::Write;

#[derive(Debug, Clone)] pub struct Party { pub name: String, pub iban: String, pub bic: Option<String> }
#[derive(Debug, Clone)] pub struct Transfer { pub to: Party, pub amount: Decimal, /** Comes back on the statement. */ pub end_to_end: String, pub text: String }
/// The two versions banks take: 9 since autumn 2023, 3 for older ones.
#[derive(Debug, Clone, Copy, PartialEq)] pub enum Version { V3, V9 }
#[derive(Debug, Clone)] pub struct Order { pub id: String, pub made: DateTime<Utc>, pub on: NaiveDate, pub from: Party, pub transfers: Vec<Transfer> }

/// The letters every bank in the area must take. Umlauts are written out, anything else becomes a space.
pub fn letters(s: &str, max: usize) -> String {
    use unicode_normalization::UnicodeNormalization; let mut o = String::new();
    for c in s.chars() { match c { 'ä' => o += "ae", 'ö' => o += "oe", 'ü' => o += "ue", 'Ä' => o += "Ae", 'Ö' => o += "Oe", 'Ü' => o += "Ue", 'ß' => o += "ss", 'æ' => o += "ae", 'Æ' => o += "Ae", 'ø' => o += "o", 'Ø' => o += "O", 'ł' => o += "l", 'Ł' => o += "L", 'đ' => o += "d", 'œ' => o += "oe", '&' => o += "+", '–' | '—' | '_' => o.push('-'), '’' | '‘' => o.push('\''),
        c => for x in std::iter::once(c).nfkd().filter(|x| !unicode_normalization::char::is_combining_mark(*x)) { o.push(if x.is_ascii_alphanumeric() || "/-?:().,'+ ".contains(x) { x } else { ' ' }); } } }
    // A reference must not begin or end with a slash or hold two in a row.
    let mut t = o.split_whitespace().collect::<Vec<_>>().join(" "); while t.contains("//") { t = t.replace("//", "/"); } t.trim_matches('/').chars().take(max).collect::<String>().trim().trim_end_matches('/').to_string()
}
fn cents(d: Decimal) -> String { let mut d = crate::money::round2(d); d.rescale(2); d.to_string() }

pub fn pain001(o: &Order, v: Version) -> String {
    let (ns, bic) = match v { Version::V3 => ("pain.001.001.03", "BIC"), Version::V9 => ("pain.001.001.09", "BICFI") }; let total = cents(o.transfers.iter().map(|t| t.amount).sum()); let n = o.transfers.len();
    let agent = |p: &Party| match &p.bic { Some(b) => format!("<FinInstnId><{bic}>{b}</{bic}></FinInstnId>"), None => "<FinInstnId><Othr><Id>NOTPROVIDED</Id></Othr></FinInstnId>".into() };
    let (id, me) = (letters(&o.id, 35), letters(&o.from.name, 70)); let on = if v == Version::V9 { format!("<Dt>{}</Dt>", o.on) } else { o.on.to_string() };
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:{ns}\">\n<CstmrCdtTrfInitn>\n<GrpHdr><MsgId>{id}</MsgId><CreDtTm>{}</CreDtTm><NbOfTxs>{n}</NbOfTxs><CtrlSum>{total}</CtrlSum><InitgPty><Nm>{me}</Nm></InitgPty></GrpHdr>\n<PmtInf><PmtInfId>{id}</PmtInfId><PmtMtd>TRF</PmtMtd><BtchBookg>false</BtchBookg><NbOfTxs>{n}</NbOfTxs><CtrlSum>{total}</CtrlSum><PmtTpInf><SvcLvl><Cd>SEPA</Cd></SvcLvl></PmtTpInf><ReqdExctnDt>{on}</ReqdExctnDt><Dbtr><Nm>{me}</Nm></Dbtr><DbtrAcct><Id><IBAN>{}</IBAN></Id></DbtrAcct><DbtrAgt>{}</DbtrAgt><ChrgBr>SLEV</ChrgBr>\n", o.made.format("%Y-%m-%dT%H:%M:%SZ"), o.from.iban, agent(&o.from));
    for t in &o.transfers {
        let to = t.to.bic.as_ref().map(|_| format!("<CdtrAgt>{}</CdtrAgt>", agent(&t.to))).unwrap_or_default();
        let _ = writeln!(x, "<CdtTrfTxInf><PmtId><EndToEndId>{}</EndToEndId></PmtId><Amt><InstdAmt Ccy=\"EUR\">{}</InstdAmt></Amt>{to}<Cdtr><Nm>{}</Nm></Cdtr><CdtrAcct><Id><IBAN>{}</IBAN></Id></CdtrAcct><RmtInf><Ustrd>{}</Ustrd></RmtInf></CdtTrfTxInf>", letters(&t.end_to_end, 35), cents(t.amount), letters(&t.to.name, 70), t.to.iban, letters(&t.text, 140));
    }
    x += "</PmtInf>\n</CstmrCdtTrfInitn>\n</Document>\n"; x.replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn order() -> Order { let p = |n: &str, i: &str, b: Option<&str>| Party { name: n.into(), iban: i.into(), bic: b.map(Into::into) }; Order { id: "PAY-2026-0001".into(), made: DateTime::from_timestamp(1_796_000_000, 0).unwrap(), on: "2026-12-30".parse().unwrap(), from: p("Müller & Söhne <Beratung>", "DE89370400440532013000", Some("ABCDDEFF")),
        transfers: vec![Transfer { to: p("O'Neil", "NL91ABNA0417164300", None), amount: "10.1".parse().unwrap(), end_to_end: "PAY-2026-0001-1".into(), text: "Bill 44 \"x\"".into() }, Transfer { to: p("B", "FR1420041010050500013M02606", Some("ABCDFRPP")), amount: "0.2".parse().unwrap(), end_to_end: "PAY-2026-0001-2".into(), text: "//Bill//".into() }] } }
    #[test]
    fn a_file_adds_up_and_is_well_formed() {
        for v in [Version::V3, Version::V9] {
            let x = pain001(&order(), v); let d = roxmltree::Document::parse(&x).unwrap(); let get = |n: &str| d.descendants().filter(|e| e.tag_name().name() == n).filter_map(|e| e.text().map(str::to_string)).collect::<Vec<_>>();
            assert_eq!(get("CtrlSum"), ["10.30", "10.30"]); assert_eq!(get("NbOfTxs"), ["2", "2"]); assert_eq!(get("InstdAmt"), ["10.10", "0.20"]); assert_eq!(get("Nm")[0], "Mueller + Soehne Beratung"); assert_eq!(get("Ustrd"), ["Bill 44 x", "Bill"]); assert_eq!(get("EndToEndId")[1], "PAY-2026-0001-2"); assert_eq!(get(if v == Version::V3 { "BIC" } else { "BICFI" }).len(), 2);
        }
    }
    #[test]
    fn only_letters_a_bank_takes() { assert_eq!(letters("Žižka & Łódź – é_ü✓", 70), "Zizka + Lodz - e-ue"); assert_eq!(letters("abcdef", 3), "abc"); }
}
