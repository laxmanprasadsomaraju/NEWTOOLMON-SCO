//! What a supplier's electronic invoice says. The file comes from outside: nothing in it is believed beyond being shown to a person.
use crate::money::round2;
use chrono::NaiveDate;
use roxmltree::Node;
use rust_decimal::Decimal;

#[derive(Debug, Clone, Default, PartialEq)] pub struct Who { pub name: String, pub vat: Option<String>, pub reg: Option<String>, pub e_address: Option<String>, pub email: Option<String>, pub phone: Option<String>, pub street: Option<String>, pub line2: Option<String>, pub city: Option<String>, pub zip: Option<String>, pub region: Option<String>, pub country: Option<String> }
#[derive(Debug, Clone, Default, PartialEq)] pub struct Line { pub name: String, pub description: Option<String>, pub quantity: Decimal, pub unit: String, pub unit_price: Decimal, pub amount: Decimal, pub tax_rate: Decimal }
#[derive(Debug, Clone, Default, PartialEq)] pub struct Bill { pub credit: bool, pub number: String, pub issued: Option<NaiveDate>, pub due: Option<NaiveDate>, pub currency: String, pub order: Option<String>, pub seller: Who, pub buyer: Who, pub iban: Option<String>, pub note: Option<String>, pub lines: Vec<Line>, pub net: Decimal, pub tax: Decimal, pub total: Decimal, pub paid: Decimal }

const NODES: u32 = 400_000; const LINES: usize = 1000;
type N<'a, 'b> = Node<'a, 'b>;
fn kid<'a, 'b>(n: N<'a, 'b>, name: &str) -> Option<N<'a, 'b>> { n.children().find(|c| c.is_element() && c.tag_name().name() == name) }
fn kids<'a, 'b: 'a>(n: N<'a, 'b>, name: &'static str) -> impl Iterator<Item = N<'a, 'b>> { n.children().filter(move |c| c.is_element() && c.tag_name().name() == name) }
fn at<'a, 'b>(n: N<'a, 'b>, path: &str) -> Option<N<'a, 'b>> { path.split('/').try_fold(n, |n, p| kid(n, p)) }
fn text(n: N, path: &str) -> Option<String> { at(n, path).and_then(own) }
fn own(n: N) -> Option<String> { n.text().map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).map(|t| t.chars().take(2000).collect()) }
fn num(n: N, path: &str) -> Option<Decimal> { text(n, path).and_then(|t| t.parse::<Decimal>().ok()).filter(|d| d.abs() < Decimal::from(1_000_000_000_000_i64)) }
fn day(s: &str) -> Option<NaiveDate> { let s = s.get(..10).unwrap_or(s); NaiveDate::parse_from_str(s, "%Y-%m-%d").or_else(|_| NaiveDate::parse_from_str(s, "%Y%m%d")).ok() }
fn unit(c: Option<&str>) -> String { match c.unwrap_or("C62") { "HUR" => "h", "DAY" => "day", "MIN" => "min", "WEE" => "week", "MON" => "month", "ANN" => "year", "KMT" => "km", "MTR" => "m", "MTK" => "m2", "KGM" => "kg", "LTR" => "l", "KWH" => "kWh", _ => "pc" }.into() }
fn ident(n: N) -> Option<String> { Some(format!("{}:{}", n.attribute("schemeID")?, own(n)?)) }

/// A line's quantity times its price has to give its amount, or the bill would not add up. Where a discount or a price for several
/// pieces gets in the way, it becomes one piece at that amount and says how it came about.
fn line(name: String, description: Option<String>, quantity: Decimal, unit: String, price: Decimal, amount: Decimal, tax_rate: Decimal) -> Line {
    let price = price.normalize(); if price.scale() <= 4 && quantity.scale() <= 4 && quantity.checked_mul(price).is_some_and(|g| round2(g) == amount) { return Line { name, description, quantity, unit, unit_price: price, amount, tax_rate }; }
    let how = format!("{} {unit} × {}", quantity.normalize(), price.round_dp(4).normalize()); Line { name, description: Some([description, Some(how)].into_iter().flatten().collect::<Vec<_>>().join("\n")), quantity: Decimal::ONE, unit: "pc".into(), unit_price: amount, amount, tax_rate }
}
fn extra(charge: bool, why: Option<String>, amount: Decimal, tax_rate: Decimal) -> Line { let a = if charge { amount } else { -amount }; Line { name: why.unwrap_or_else(|| if charge { "Surcharge" } else { "Discount" }.into()), quantity: Decimal::ONE, unit: "pc".into(), unit_price: a, amount: a, tax_rate, ..Default::default() } }

pub fn parse(xml: &str) -> Result<Bill, String> {
    let doc = roxmltree::Document::parse_with_options(xml.trim_start_matches('\u{feff}'), roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: NODES, ..Default::default() }).map_err(|e| format!("This file can’t be read: {e}"))?; let r = doc.root_element();
    let b = match r.tag_name().name() { "Invoice" => ubl(r, false), "CreditNote" => ubl(r, true), "CrossIndustryInvoice" => cii(r), _ => return Err("This is not an electronic invoice".into()) };
    if b.number.is_empty() || b.seller.name.is_empty() { return Err("This invoice names no number or no supplier".into()); }
    if b.lines.is_empty() { return Err("There are no lines on this invoice".into()); }
    if b.lines.len() > LINES { return Err(format!("Up to {LINES} lines fit on a bill")); }
    if b.currency.len() != 3 || !b.currency.bytes().all(|c| c.is_ascii_uppercase()) { return Err("This invoice names no currency".into()); }
    Ok(b)
}
fn ubl(r: N, credit: bool) -> Bill {
    let who = |tag: &str| { let Some(p) = at(r, &format!("{tag}/Party")) else { return Who::default() }; Who {
        name: text(p, "PartyLegalEntity/RegistrationName").or_else(|| text(p, "PartyName/Name")).unwrap_or_default(), vat: kids(p, "PartyTaxScheme").find(|t| text(*t, "TaxScheme/ID").is_none_or(|i| i == "VAT")).and_then(|t| text(t, "CompanyID")), reg: text(p, "PartyLegalEntity/CompanyID"), e_address: kid(p, "EndpointID").and_then(ident), email: text(p, "Contact/ElectronicMail"), phone: text(p, "Contact/Telephone"),
        street: text(p, "PostalAddress/StreetName"), line2: text(p, "PostalAddress/AdditionalStreetName"), city: text(p, "PostalAddress/CityName"), zip: text(p, "PostalAddress/PostalZone"), region: text(p, "PostalAddress/CountrySubentity"), country: text(p, "PostalAddress/Country/IdentificationCode") } };
    let (tag, qty) = if credit { ("CreditNoteLine", "CreditedQuantity") } else { ("InvoiceLine", "InvoicedQuantity") };
    let mut lines: Vec<Line> = kids(r, tag).map(|l| {
        let q = num(l, qty).unwrap_or(Decimal::ONE); let base = num(l, "Price/BaseQuantity").filter(|b| !b.is_zero()).unwrap_or(Decimal::ONE); let amount = round2(num(l, "LineExtensionAmount").unwrap_or_default()); let price = num(l, "Price/PriceAmount").and_then(|p| p.checked_div(base)).unwrap_or(amount);
        line(text(l, "Item/Name").unwrap_or_else(|| "Item".into()), text(l, "Item/Description"), q, unit(kid(l, qty).and_then(|n| n.attribute("unitCode"))), price, amount, num(l, "Item/ClassifiedTaxCategory/Percent").unwrap_or_default())
    }).collect();
    lines.extend(kids(r, "AllowanceCharge").filter_map(|a| Some(extra(text(a, "ChargeIndicator")? == "true", text(a, "AllowanceChargeReason"), round2(num(a, "Amount")?), num(a, "TaxCategory/Percent").unwrap_or_default()))));
    let total = |k: &str| round2(num(r, &format!("LegalMonetaryTotal/{k}")).unwrap_or_default()); let currency = text(r, "DocumentCurrencyCode").unwrap_or_default();
    Bill { credit: credit || matches!(text(r, "InvoiceTypeCode").as_deref(), Some("381" | "396")), number: text(r, "ID").unwrap_or_default(), issued: text(r, "IssueDate").and_then(|d| day(&d)), due: text(r, "DueDate").or_else(|| text(r, "PaymentMeans/PaymentDueDate")).and_then(|d| day(&d)), order: text(r, "OrderReference/ID"), seller: who("AccountingSupplierParty"), buyer: who("AccountingCustomerParty"),
        iban: kids(r, "PaymentMeans").find_map(|p| text(p, "PayeeFinancialAccount/ID")), note: text(r, "Note"), lines, net: total("TaxExclusiveAmount"), total: total("TaxInclusiveAmount"), tax: total("TaxInclusiveAmount") - total("TaxExclusiveAmount"), paid: total("PrepaidAmount"), currency }
}
fn cii(r: N) -> Bill {
    let Some(t) = kid(r, "SupplyChainTradeTransaction") else { return Bill::default() }; let (a, s) = ("ApplicableHeaderTradeAgreement", "ApplicableHeaderTradeSettlement"); let when = |n: N, p: &str| text(n, &format!("{p}/DateTimeString")).and_then(|d| day(&d));
    let who = |tag: &str| { let Some(p) = at(t, &format!("{a}/{tag}")) else { return Who::default() }; Who {
        name: text(p, "Name").unwrap_or_default(), vat: kids(p, "SpecifiedTaxRegistration").filter_map(|x| kid(x, "ID")).find(|i| i.attribute("schemeID") == Some("VA")).and_then(own), reg: text(p, "SpecifiedLegalOrganization/ID"), e_address: at(p, "URIUniversalCommunication/URIID").and_then(ident), email: text(p, "DefinedTradeContact/EmailURIUniversalCommunication/URIID"), phone: text(p, "DefinedTradeContact/TelephoneUniversalCommunication/CompleteNumber"),
        street: text(p, "PostalTradeAddress/LineOne"), line2: text(p, "PostalTradeAddress/LineTwo"), city: text(p, "PostalTradeAddress/CityName"), zip: text(p, "PostalTradeAddress/PostcodeCode"), region: text(p, "PostalTradeAddress/CountrySubDivisionName"), country: text(p, "PostalTradeAddress/CountryID") } };
    let mut lines: Vec<Line> = kids(t, "IncludedSupplyChainTradeLineItem").filter_map(|l| {
        // Lines that only group others carry a status; counting them would count the money twice.
        if matches!(text(l, "AssociatedDocumentLineDocument/LineStatusReasonCode").as_deref(), Some("GROUP" | "INFORMATION")) { return None; }
        let p = "SpecifiedLineTradeAgreement/NetPriceProductTradePrice"; let q = num(l, "SpecifiedLineTradeDelivery/BilledQuantity").unwrap_or(Decimal::ONE); let base = num(l, &format!("{p}/BasisQuantity")).filter(|b| !b.is_zero()).unwrap_or(Decimal::ONE);
        let amount = round2(num(l, "SpecifiedLineTradeSettlement/SpecifiedTradeSettlementLineMonetarySummation/LineTotalAmount").unwrap_or_default()); let price = num(l, &format!("{p}/ChargeAmount")).and_then(|x| x.checked_div(base)).unwrap_or(amount);
        Some(line(text(l, "SpecifiedTradeProduct/Name").unwrap_or_else(|| "Item".into()), text(l, "SpecifiedTradeProduct/Description"), q, unit(at(l, "SpecifiedLineTradeDelivery/BilledQuantity").and_then(|n| n.attribute("unitCode"))), price, amount, num(l, "SpecifiedLineTradeSettlement/ApplicableTradeTax/RateApplicablePercent").unwrap_or_default()))
    }).collect();
    let Some(st) = kid(t, s) else { return Bill::default() }; let sum = |k: &str| round2(num(st, &format!("SpecifiedTradeSettlementHeaderMonetarySummation/{k}")).unwrap_or_default());
    lines.extend(kids(st, "SpecifiedTradeAllowanceCharge").filter_map(|x| Some(extra(text(x, "ChargeIndicator/Indicator")? == "true", text(x, "Reason"), round2(num(x, "ActualAmount")?), num(x, "CategoryTradeTax/RateApplicablePercent").unwrap_or_default()))));
    Bill { credit: matches!(text(r, "ExchangedDocument/TypeCode").as_deref(), Some("381" | "396")), number: text(r, "ExchangedDocument/ID").unwrap_or_default(), issued: kid(r, "ExchangedDocument").and_then(|d| when(d, "IssueDateTime")), due: kids(st, "SpecifiedTradePaymentTerms").find_map(|p| when(p, "DueDateDateTime")), order: text(t, &format!("{a}/BuyerOrderReferencedDocument/IssuerAssignedID")), seller: who("SellerTradeParty"), buyer: who("BuyerTradeParty"),
        iban: kids(st, "SpecifiedTradeSettlementPaymentMeans").find_map(|p| text(p, "PayeePartyCreditorFinancialAccount/IBANID")), note: text(r, "ExchangedDocument/IncludedNote/Content"), lines, net: sum("TaxBasisTotalAmount"), total: sum("GrandTotalAmount"), tax: sum("GrandTotalAmount") - sum("TaxBasisTotalAmount"), paid: sum("TotalPrepaidAmount"), currency: text(st, "InvoiceCurrencyCode").unwrap_or_default() }
}

/// The invoice inside a PDF (Factur-X, ZUGFeRD), if there is one. It looks through the packed parts of the file and never unpacks
/// more than a bill can hold.
pub fn in_pdf(pdf: &[u8]) -> Option<String> {
    use std::io::Read; const MAX: u64 = 8 << 20; const PARTS: usize = 5000; let find = |from: usize, what: &[u8]| pdf.get(from..)?.windows(what.len()).position(|w| w == what).map(|i| from + i);
    let is = |b: &[u8]| { let head = &b[..b.len().min(4096)]; head.windows(20).any(|w| w == b"CrossIndustryInvoice") }; let mut at = 0;
    for _ in 0..PARTS {
        let s = find(at, b"stream")?; let mut from = s + 6; if pdf.get(from) == Some(&b'\r') { from += 1; }
        if pdf.get(from) == Some(&b'\n') { from += 1; }
        let end = find(from, b"endstream")?; at = end + 9; let raw = &pdf[from..end]; if is(raw) { return String::from_utf8(raw.to_vec()).ok().map(|s| s.trim().to_string()); }
        if raw.first().is_none_or(|b| b & 0x0f != 8) { continue; }
        let mut head = Vec::new(); let _ = flate2::read::ZlibDecoder::new(raw).take(4096).read_to_end(&mut head); if !is(&head) { continue; }
        let mut all = Vec::new(); let _ = flate2::read::ZlibDecoder::new(raw).take(MAX).read_to_end(&mut all); return String::from_utf8(all).ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::einvoice::write::{self, Invoice, Party};
    #[test]
    fn what_we_write_we_read() {
        let p = |n: &str, v: &str, c: &str| Party { name: n.into(), vat: Some(v.into()), country: Some(c.into()), city: Some("Town".into()), ..Default::default() }; let l = |n: &str, q: &str, p: &str, d: &str| write::Line { name: n.into(), quantity: q.parse().unwrap(), unit: "h".into(), unit_price: p.parse().unwrap(), discount_pct: d.parse().unwrap(), tax_rate: "21".parse().unwrap(), ..Default::default() };
        let v = Invoice { number: "INV-1".into(), issued: "2026-12-29".parse().unwrap(), currency: "EUR".into(), order: Some("PO & 7".into()), seller: p("A <b>", "BE0123456749", "Belgium"), buyer: p("B", "FR12345678901", "FR"), iban: Some("BE68 5390 0754 7034".into()), discount_pct: "10".parse().unwrap(), lines: vec![l("Work", "7.5", "90", "0"), l("Less", "3", "33.33", "5"), l("Advance", "1", "-100", "0")], ..Default::default() };
        let b = parse(&write::write(&v).unwrap()).unwrap(); let t = |s: &str| s.parse::<Decimal>().unwrap();
        assert_eq!((b.seller.name.as_str(), b.order.as_deref(), b.iban.as_deref(), b.seller.vat.as_deref(), b.credit), ("A <b>", Some("PO & 7"), Some("BE68539007547034"), Some("BE0123456749"), false));
        assert_eq!(b.lines[0].quantity, t("7.5")); assert_eq!(b.lines[1].quantity, Decimal::ONE); assert!(b.lines[1].description.as_deref().unwrap().contains("3 h × 33.33")); assert_eq!(b.lines[2].amount, t("-100")); assert_eq!(b.lines.iter().map(|l| l.amount).sum::<Decimal>(), b.net); assert_eq!(b.net + b.tax, b.total);
    }
    #[test]
    fn a_strange_file_is_refused() { for s in ["", "<a/>", "hello", "<Invoice/>", "<!DOCTYPE a [<!ENTITY x \"y\">]><Invoice>&x;</Invoice>", "<CrossIndustryInvoice/>"] { assert!(parse(s).is_err(), "{s}"); } assert_eq!(in_pdf(b"%PDF-1.7 stream\nabc endstream stream"), None); assert_eq!(in_pdf(b""), None); }
    #[test]
    fn what_is_missing_is_said_in_words() {
        let e = write::write(&Invoice { lines: vec![write::Line { name: "x".into(), quantity: Decimal::ONE, unit_price: Decimal::ONE, ..Default::default() }], ..Default::default() }).unwrap_err(); let at: Vec<_> = e.iter().map(|p| p.at).collect();
        for k in ["seller.name", "seller.address", "document.company_id", "document.number", "document.zero_tax", "document.reference"] { assert!(at.contains(&k), "{k} in {at:?}"); }
    }
}
