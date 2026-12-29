//! The code on an invoice that fills in a transfer in the client's banking app: EPC069-12, version 2, euro only.
use super::iban;
use rust_decimal::Decimal;

/// Countries whose accounts a euro transfer reaches.
const REACHED: &str = "AD AL AT BE BG CH CY CZ DE DK EE ES FI FR GB GI GR HR HU IE IS IT LI LT LU LV MC MD ME MK MT NL NO PL PT RO RS SE SI SK SM VA";
/// What the code says, or nothing when such a transfer can't be made.
pub fn pay(name: &str, account: &str, bic: Option<&str>, amount: Decimal, currency: &str, about: &str) -> Option<String> {
    let line = |s: &str, max: usize| s.split(|c: char| c.is_control() || c.is_whitespace()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").chars().take(max).collect::<String>().trim().to_string();
    let (name, account) = (line(name, 70), iban::check(account).ok()?); let amount = amount.round_dp(2);
    if currency != "EUR" || name.is_empty() || amount < Decimal::new(1, 2) || amount > Decimal::new(99_999_999_999, 2) || !REACHED.split(' ').any(|c| account.starts_with(c)) { return None; }
    Some(format!("BCD\n002\n1\nSCT\n{}\n{name}\n{account}\nEUR{amount:.2}\n\n\n{}", bic.and_then(|b| iban::check_bic(b).ok()).unwrap_or_default(), line(about, 140)))
}
/// Whether the payment details somebody typed name another account than this one. Then a code would contradict the paper.
pub fn contradicts(typed: &str, account: &str) -> bool {
    static LIKE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"\b[A-Z]{2}\d{2}(?:[ \u{a0}]?[A-Z0-9]){11,30}").expect("valid"));
    !iban::clean(typed).contains(&iban::clean(account)) && LIKE.is_match(&typed.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    const OURS: &str = "BE68 5390 0754 7034";
    #[test]
    fn a_transfer_in_ten_lines() {
        let d = |s: &str| s.parse::<Decimal>().unwrap();
        assert_eq!(pay("Harbour\nConsulting ", OURS, Some("BBRUBEBB"), d("1210.5"), "EUR", "INV-2026-0001").unwrap(), "BCD\n002\n1\nSCT\nBBRUBEBB\nHarbour Consulting\nBE68539007547034\nEUR1210.50\n\n\nINV-2026-0001");
        // A name can't add lines, and a long one is cut to what the format takes; the code stays within its 331 bytes.
        let long = pay(&"é\n".repeat(200), OURS, None, d("1"), "EUR", &"ü".repeat(300)).unwrap(); assert_eq!(long.lines().count(), 11); assert!(pay(&"n".repeat(90), OURS, None, d("1"), "EUR", &"x".repeat(300)).unwrap().len() <= 331);
        for (acc, amount, cur) in [(OURS, "10", "USD"), (OURS, "0", "EUR"), (OURS, "-5", "EUR"), (OURS, "1000000000", "EUR"), ("BE00 0000 0000 0000", "10", "EUR"), ("AE07 0331 2345 6789 0123 456", "10", "EUR")] { assert_eq!(pay("A", acc, None, d(amount), cur, "x"), None, "{acc} {amount} {cur}"); }
    }
    #[test]
    fn the_paper_and_the_code_say_the_same() {
        for (t, no) in [("Harbour\nIBAN be68 5390 0754 7034\nBIC BBRUBEBB", false), ("", false), ("Pay by cheque to Harbour, room 12", false), ("Account 12345678, sort code 12-34-56", false), ("IBAN DE89 3704 0044 0532 0130 00", true), ("IBAN DE89370400440532013000 or BE68539007547034", false)] { assert_eq!(contradicts(t, OURS), no, "{t}"); }
    }
}
