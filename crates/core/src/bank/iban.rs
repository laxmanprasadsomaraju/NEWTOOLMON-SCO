//! Account numbers: whether one can be right, and how much of it to show.

/// Length per country, from the public registry.
const LENGTHS: &str = "AD24 AE23 AL28 AT20 AZ28 BA20 BE16 BG22 BH22 BR29 BY28 CH21 CR22 CY28 CZ24 DE22 DK18 DO28 EE20 EG29 ES24 FI18 FO18 FR27 GB22 GE22 GI23 GL18 GR27 GT28 HR21 HU28 IE22 IL23 IQ23 IS26 IT27 JO30 KW30 KZ20 LB28 LC32 LI21 LT20 LU20 LV21 LY25 MC27 MD24 ME22 MK19 MR27 MT31 MU30 NL18 NO15 PK24 PL28 PS29 PT25 QA29 RO24 RS22 SA24 SC31 SD18 SE24 SI19 SK24 SM27 ST25 SV28 TL23 TN24 TR26 UA29 VA22 VG24 XK20";

pub fn clean(s: &str) -> String { s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '.' | '\u{200b}')).collect::<String>().to_uppercase() }

/// The number without spaces, or what is wrong with it.
pub fn check(s: &str) -> Result<String, String> {
    let n = clean(s); let n = n.strip_prefix("IBAN").map(|x| x.trim_start_matches(':').to_string()).unwrap_or(n);
    if n.len() < 5 || !n.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) || !n[..2].bytes().all(|b| b.is_ascii_uppercase()) || !n[2..4].bytes().all(|b| b.is_ascii_digit()) { return Err("An IBAN starts with two letters and two digits, such as DE02".into()); }
    match LENGTHS.split(' ').find(|l| l.starts_with(&n[..2])).and_then(|l| l[2..].parse::<usize>().ok()) {
        None => return Err(format!("{} is not a country that uses IBANs", &n[..2])),
        Some(l) if l != n.len() => return Err(format!("An IBAN from {} has {l} characters, this one has {}", &n[..2], n.len())),
        _ => {}
    }
    if remainder(&n) != 1 { return Err("The check digits don’t fit. Compare it with the invoice, a digit is wrong".into()); }
    Ok(n)
}
fn remainder(n: &str) -> u32 { n[4..].bytes().chain(n[..4].bytes()).fold(0, |r, b| if b.is_ascii_digit() { (r * 10 + u32::from(b - b'0')) % 97 } else { (r * 100 + u32::from(b - b'A') + 10) % 97 }) }

/// Country and the last four characters: enough to tell two accounts apart, too little to pay to.
pub fn mask(n: &str) -> String { let n = clean(n); if n.len() < 9 || !n.is_ascii() { return "••••".into(); } format!("{} •••• {}", &n[..2], &n[n.len() - 4..]) }
pub fn grouped(n: &str) -> String { clean(n).chars().collect::<Vec<_>>().chunks(4).map(|c| c.iter().collect::<String>()).collect::<Vec<_>>().join(" ") }

pub fn check_bic(s: &str) -> Result<String, String> {
    let b = clean(s);
    if matches!(b.len(), 8 | 11) && b.is_ascii() && b[..6].bytes().all(|x| x.is_ascii_uppercase()) && b[6..].bytes().all(|x| x.is_ascii_alphanumeric()) { Ok(b) } else { Err("A BIC has 8 or 11 letters and digits, such as ABCDDEFFXXX".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_digits_are_verified() {
        for ok in ["DE89 3704 0044 0532 0130 00", "gb82west12345698765432", "NL91 ABNA 0417 1643 00", "NO9386011117947", "IBAN: FR14 2004 1010 0505 0001 3M02 606"] { assert!(check(ok).is_ok(), "{ok}: {:?}", check(ok)); }
        for bad in ["DE89370400440532013001", "DE8937040044053201300", "DE98370400440532013000", "", "X", "ZZ89370400440532013000", "ééééééééé", "DE8937040044053201300O", "IBAN"] { assert!(check(bad).is_err(), "{bad}"); }
    }
    #[test]
    fn a_masked_number_can_not_be_paid_to() { assert_eq!(mask("DE89370400440532013000"), "DE •••• 3000"); assert_eq!(mask("12"), "••••"); assert_eq!(grouped("DE8937"), "DE89 37"); }
    #[test]
    fn a_bic_has_a_shape() { assert_eq!(check_bic("abcd de ff").unwrap(), "ABCDDEFF"); for bad in ["ABCD", "1BCDDEFF", "ABCDDEFFXXXX", "ABCDDEFéX"] { assert!(check_bic(bad).is_err(), "{bad}"); } }
}
