//! Document arithmetic. Everything is `Decimal`; rounding is half away from zero at 2 dp, once per line.
use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};

const HUNDRED: Decimal = Decimal::ONE_HUNDRED;
/// Largest amount the database column (numeric(14,2)) can hold.
const MAX: Decimal = Decimal::from_parts(3_567_587_327, 232, 0, false, 0); // 999_999_999_999

pub fn round2(d: Decimal) -> Decimal { d.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero) }
fn guard(d: Decimal) -> Option<Decimal> { (d.abs() <= MAX).then_some(d) }

#[derive(Debug, Clone, Default)]
pub struct Line { pub quantity: Decimal, pub unit_price: Decimal, pub unit_cost: Decimal, pub discount_pct: Decimal, pub tax_rate: Decimal, pub hours: Decimal, pub optional: bool, pub selected: bool }
impl Line {
    /// Optional lines count only once the client has selected them.
    pub fn counts(&self) -> bool { !self.optional || self.selected }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LineTotal {
    /// After the line discount, before the document discount. What the line shows.
    pub amount: Decimal,
    /// After the document discount too. What is taxed and summed.
    pub net: Decimal,
    pub tax: Decimal, pub cost: Decimal, pub counts: bool,
}
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Totals { pub lines: Vec<LineTotal>, pub subtotal: Decimal, pub tax_total: Decimal, pub total: Decimal, pub cost_total: Decimal, pub hours: Decimal }

/// Takes `pct` percent off, rounding to cents.
pub fn less_pct(amount: Decimal, pct: Decimal) -> Option<Decimal> { Some(round2(amount.checked_mul(HUNDRED - pct)? / HUNDRED)) }
pub fn pct_of(amount: Decimal, pct: Decimal) -> Option<Decimal> { Some(round2(amount.checked_mul(pct)? / HUNDRED)) }

/// The document discount reduces charges only: a negative line (a deduction or credit) is already net.
pub fn net_of(amount: Decimal, document_discount_pct: Decimal) -> Option<Decimal> {
    if amount > Decimal::ZERO { less_pct(amount, document_discount_pct) } else { Some(amount) }
}

/// `None` when a figure would exceed what can be stored.
pub fn totals(lines: &[Line], document_discount_pct: Decimal) -> Option<Totals> {
    let mut t = Totals::default();
    for l in lines {
        let gross = l.quantity.checked_mul(l.unit_price)?;
        let amount = guard(round2(gross.checked_mul(HUNDRED - l.discount_pct)? / HUNDRED))?;
        let net = net_of(amount, document_discount_pct)?;
        let x = LineTotal { amount, net, tax: guard(pct_of(net, l.tax_rate)?)?, cost: guard(round2(l.quantity.checked_mul(l.unit_cost)?))?, counts: l.counts() };
        if x.counts {
            t.subtotal = guard(t.subtotal + x.net)?; t.tax_total = guard(t.tax_total + x.tax)?; t.cost_total = guard(t.cost_total + x.cost)?; t.hours = guard(t.hours + l.hours)?;
        }
        t.lines.push(x);
    }
    t.total = guard(t.subtotal + t.tax_total)?;
    Some(t)
}

/// Credit notes are stored positive but reduce revenue and receivables.
pub fn sign(kind: &str) -> Decimal { if kind == "credit_note" { Decimal::NEGATIVE_ONE } else { Decimal::ONE } }
pub fn to_base(amount: Decimal, fx_rate: Decimal) -> Option<Decimal> { guard(round2(amount.checked_mul(fx_rate)?)) }

/// The share of `amount` billed by one part-invoice.
///
/// `prior` is how many parts were billed before. When what is left differs from the exact share only by
/// rounding those parts could have caused, the part takes everything, so parts always sum to the whole.
/// `Err` holds the largest percentage still available.
pub fn part(amount: Decimal, billed: Decimal, pct: Decimal, prior: u32) -> Result<Decimal, Decimal> {
    let left = amount - billed;
    let share = pct_of(amount, pct).unwrap_or(left);
    let slack = Decimal::new(5, 3) * Decimal::from(prior + 1);
    if (left - share).abs() <= slack { return Ok(left); }
    if left.abs() < share.abs() || (left.is_sign_negative() != share.is_sign_negative() && !share.is_zero()) {
        return Err(if amount.is_zero() { Decimal::ZERO } else { (left / amount * HUNDRED).round_dp_with_strategy(2, RoundingStrategy::ToZero) });
    }
    Ok(share)
}

/// A JSON number without going through binary arithmetic.
pub fn json(d: Decimal) -> serde_json::Value {
    let d = d.normalize();
    match d.to_i64() { Some(i) if d.is_integer() => i.into(), _ => d.to_string().parse::<serde_json::Number>().map(Into::into).unwrap_or(serde_json::Value::Null) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(s: &str) -> Decimal { s.parse().unwrap() }
    fn line(q: &str, p: &str, disc: &str, tax: &str) -> Line { Line { quantity: d(q), unit_price: d(p), discount_pct: d(disc), tax_rate: d(tax), selected: true, ..Default::default() } }

    #[test]
    fn rounds_half_away_from_zero() {
        for (i, o) in [("1.005", "1.01"), ("-1.005", "-1.01"), ("2.675", "2.68"), ("0.004999", "0"), ("-0.005", "-0.01")] { assert_eq!(round2(d(i)), d(o)); }
    }
    #[test]
    fn line_then_document_discount_then_tax_per_line() {
        // 3 × 33.335 = 100.005 → −10% = 90.0045 → 90.00; −5% → 85.50; 19% → 16.245 → 16.25
        let t = totals(&[line("3", "33.335", "10", "19"), line("1", "0.05", "0", "10")], d("5")).unwrap();
        assert_eq!((t.lines[0].amount, t.lines[0].net, t.lines[0].tax), (d("90.00"), d("85.50"), d("16.25")));
        assert_eq!((t.lines[1].amount, t.lines[1].net, t.lines[1].tax), (d("0.05"), d("0.05"), d("0.01"))); // 0.0475→0.05, 0.005→0.01
        assert_eq!((t.subtotal, t.tax_total, t.total), (d("85.55"), d("16.26"), d("101.81")));
    }
    #[test]
    fn tax_is_rounded_per_line_not_on_the_sum() {
        let t = totals(&vec![line("1", "0.33", "0", "20"); 3], d("0")).unwrap(); // 0.066 → 0.07 each
        assert_eq!(t.tax_total, d("0.21"));
    }
    #[test]
    fn optional_lines_count_only_when_selected() {
        let mut a = line("1", "100", "0", "0"); a.optional = true; a.selected = false;
        let mut b = line("2", "50", "0", "0"); b.optional = true;
        let mut c = line("1", "10", "0", "0"); c.selected = false; // not optional: always counts
        c.hours = d("2");
        let t = totals(&[a, b, c], d("0")).unwrap();
        assert_eq!((t.total, t.hours, t.lines[0].amount), (d("110"), d("2"), d("100")));
    }
    #[test]
    fn document_discount_leaves_deductions_alone() {
        let t = totals(&[line("1", "1000", "0", "20"), line("1", "-300", "0", "20")], d("10")).unwrap();
        assert_eq!((t.subtotal, t.tax_total), (d("600"), d("120")));
    }
    #[test]
    fn overflow_is_reported_not_wrapped() {
        assert!(totals(&[line("9999999999", "9999999999", "0", "0")], d("0")).is_none());
        assert!(totals(&[line("79228162514264337593543950335", "79228162514264337593543950335", "0", "0")], d("0")).is_none());
    }
    #[test]
    fn parts_always_sum_to_the_whole() {
        for amount in ["100.01", "0.05", "33.33", "99999.99", "-10.01", "0.01"] {
            for split in [vec!["33", "33", "34"], vec!["50", "50"], vec!["33.33", "33.33", "33.34"], vec!["10"; 10], vec!["100"]] {
                let (amount, mut billed) = (d(amount), Decimal::ZERO);
                for (i, p) in split.iter().enumerate() { billed += part(amount, billed, d(p), i as u32).unwrap_or(Decimal::ZERO); }
                assert_eq!(billed, amount, "{amount} by {split:?}");
            }
        }
    }
    #[test]
    fn parts_cannot_exceed_the_whole() {
        assert_eq!(part(d("1000"), d("700"), d("50"), 1), Err(d("30")));
        assert_eq!(part(d("1000"), d("1000"), d("10"), 1), Err(d("0")));
    }
    #[test]
    fn json_numbers_are_exact() { assert_eq!(json(d("1234567.10")).to_string(), "1234567.1"); assert_eq!(json(d("5.00")).to_string(), "5"); assert_eq!(json(d("-0.07")).to_string(), "-0.07"); }
    #[test]
    fn max_matches_the_column() { assert_eq!(MAX, d("999999999999")); }
}
