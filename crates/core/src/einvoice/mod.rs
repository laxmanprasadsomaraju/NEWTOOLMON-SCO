//! Invoices a program can read, by the European standard (EN 16931): written as Peppol BIS Billing 3.0, read from the two formats
//! in use (UBL and CII, also inside a PDF). Nothing here sends anything.
pub mod read;
pub mod write;

/// The two letters of a country, from how people write it: "DE", "Germany" or "Deutschland".
pub fn country(s: &str) -> Option<&'static str> {
    use std::{collections::HashMap, sync::LazyLock};
    static NAMES: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
        let mut m = HashMap::new();
        for l in include_str!("countries.txt").lines() { let Some((code, names)) = l.split_once('|') else { continue }; m.insert(code.to_lowercase(), code); for n in names.split('|') { m.entry(crate::dedupe::fold(n)).or_insert(code); } }
        m
    });
    NAMES.get(&crate::dedupe::fold(s.trim())).copied()
}
/// Letters and digits only.
pub fn bare(s: &str) -> String { s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_uppercase()).collect() }
pub fn in_eu(c: &str) -> bool { ["AT", "BE", "BG", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR", "GR", "HR", "HU", "IE", "IT", "LT", "LU", "LV", "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK"].contains(&c) }
/// What a tax number of this country starts with.
fn vat_prefix(c: &str) -> &str { if c == "GR" { "EL" } else { c } }
/// A tax number with its country in front, or nothing when it belongs to another one.
pub fn vat(number: &str, country: &str) -> Option<String> {
    let n = bare(number); if n.len() < 4 { return None; } let p = vat_prefix(country);
    if n.starts_with(p) || (country == "GB" && n.starts_with("XI")) { return Some(n); }
    n.starts_with(|c: char| c.is_ascii_digit()).then(|| format!("{p}{n}"))
}
/// Lists of who is who that an electronic address may point into (the EAS list), without the ones only for governments' own use.
const SCHEMES: &[&str] = &["0002", "0007", "0009", "0060", "0088", "0096", "0097", "0106", "0130", "0135", "0142", "0151", "0158", "0183", "0184", "0188", "0190", "0191", "0192", "0195", "0196", "0198", "0199", "0200", "0201", "0204", "0208", "0209", "0210", "0211", "0216", "0218", "0221", "0225", "0230", "0235", "0240", "0242", "0244", "0245", "0246", "0248", "9910", "9913", "9914", "9915", "9918", "9919", "9920", "9922", "9923", "9924", "9925", "9926", "9927", "9928", "9929", "9930", "9931", "9932", "9933", "9934", "9935", "9936", "9937", "9938", "9939", "9940", "9941", "9942", "9943", "9944", "9945", "9946", "9947", "9948", "9949", "9950", "9951", "9952", "9953", "9957", "9959"];
/// "0208:0123456789" as its two halves.
pub fn address(s: &str) -> Result<(String, String), String> {
    let s = s.trim(); let Some((a, b)) = s.split_once(':') else { return Err("Write it as the number of the list, a colon and the number, such as 0208:0123456789".into()) };
    let (a, b) = (a.trim(), b.trim()); if !SCHEMES.contains(&a) { return Err(format!("{a} is not one of the lists of electronic addresses")); }
    if b.is_empty() || b.len() > 50 || !b.chars().all(|c| c.is_ascii_alphanumeric() || "-._~".contains(c)) { return Err("After the colon come up to 50 letters and digits".into()); }
    Ok((a.into(), b.into()))
}
/// In most of Europe the tax number is also an electronic address, so nobody has to look one up.
pub fn address_from_vat(vat: &str) -> Option<(String, String)> {
    let (c, digits) = (vat.get(..2)?, vat.get(2..)?);
    let list = match c { "BE" if digits.len() == 10 => return Some(("0208".into(), digits.into())), "IT" => "0211", "AT" => "9914", "ES" => "9920", "BE" => "9925", "BG" => "9926", "CH" => "9927", "CY" => "9928", "CZ" => "9929", "DE" => "9930", "EE" => "9931", "GB" => "9932", "EL" => "9933", "HR" => "9934", "IE" => "9935", "LI" => "9936", "LT" => "9937", "LU" => "9938", "LV" => "9939", "MT" => "9943", "NL" => "9944", "PL" => "9945", "PT" => "9946", "RO" => "9947", "SI" => "9949", "SK" => "9950", "FR" => "9957", "HU" => "9910",
        "DK" if digits.len() == 8 => return Some(("0184".into(), digits.into())), "SE" if digits.len() == 12 => return Some(("0007".into(), digits[..10].into())), "NO" => return digits.get(..9).map(|d| ("0192".into(), d.into())), _ => return None };
    Some((list.into(), vat.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn countries_as_people_write_them() { for (s, c) in [("DE", "DE"), ("de", "DE"), ("Germany", "DE"), (" deutschland ", "DE"), ("België", "BE"), ("Österreich", "AT"), ("USA", "US"), ("The Netherlands", "NL"), ("India", "IN"), ("Ελλάδα", "GR")] { assert_eq!(country(s), Some(c), "{s}"); } assert_eq!(country("Atlantis"), None); assert_eq!(country(""), None); }
    #[test]
    fn tax_numbers_and_addresses() {
        assert_eq!(vat("DE 123.456.789", "DE").as_deref(), Some("DE123456789")); assert_eq!(vat("0123.456.789", "BE").as_deref(), Some("BE0123456789")); assert_eq!(vat("FR123", "DE"), None); assert_eq!(vat("123456789", "GR").as_deref(), Some("EL123456789")); assert_eq!(vat("", "DE"), None);
        assert_eq!(address("0208: 0123456789"), Ok(("0208".into(), "0123456789".into()))); for s in ["", "abc", "1234:55", "0208:", "0208:a b"] { assert!(address(s).is_err(), "{s}"); }
        assert_eq!(address_from_vat("BE0123456789").unwrap().0, "0208"); assert_eq!(address_from_vat("SE556677889901").unwrap(), ("0007".into(), "5566778899".into())); assert_eq!(address_from_vat("US1"), None); assert_eq!(address_from_vat("é"), None);
    }
}
