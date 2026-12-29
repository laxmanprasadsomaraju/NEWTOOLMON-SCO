//! One invoice or credit note as Peppol BIS Billing 3.0. What the format needs and we don't know comes back as a list of plain
//! sentences, never as a file a client's program would refuse.
use super::{address, address_from_vat, bare, country, vat};
use crate::money::{self, round2};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{collections::BTreeMap, fmt::Write as _};

#[derive(Debug, Clone, Default)] pub struct Party { pub name: String, pub vat: Option<String>, pub reg: Option<String>, /** As "0208:0123456789". Worked out from the tax number when there is none. */ pub address: Option<String>, pub street: Option<String>, pub line2: Option<String>, pub city: Option<String>, pub zip: Option<String>, pub region: Option<String>, pub country: Option<String>, pub contact: Option<String>, pub phone: Option<String>, pub email: Option<String> }
#[derive(Debug, Clone, Default)] pub struct Line { pub name: String, pub description: Option<String>, pub quantity: Decimal, pub unit: String, pub unit_price: Decimal, pub discount_pct: Decimal, pub tax_rate: Decimal }
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)] pub enum Kind { #[default] Invoice, Prepayment, Credit }
/// Why a line carries no tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum NoTax { /** The buyer owes it. */ Reverse, Exempt, Export, Zero, /** Outside the tax altogether. */ Outside }
impl NoTax {
    pub fn parse(s: &str) -> Option<NoTax> { Some(match s { "reverse_charge" => NoTax::Reverse, "exempt" => NoTax::Exempt, "export" => NoTax::Export, "zero_rate" => NoTax::Zero, "outside" => NoTax::Outside, _ => return None }) }
    fn code(self) -> &'static str { match self { NoTax::Reverse => "AE", NoTax::Exempt => "E", NoTax::Export => "G", NoTax::Zero => "Z", NoTax::Outside => "O" } }
}
#[derive(Debug, Clone, Default)] pub struct Invoice { pub kind: Kind, pub number: String, pub issued: NaiveDate, pub due: Option<NaiveDate>, pub currency: String, /** What the client asked to see on it. */ pub buyer_reference: Option<String>, pub order: Option<String>, /** The invoice a credit note is about. */ pub corrects: Option<(String, NaiveDate)>, pub seller: Party, pub buyer: Party, pub iban: Option<String>, pub bic: Option<String>, pub holder: Option<String>, pub note: Option<String>, pub terms: Option<String>, pub discount_pct: Decimal, pub no_tax: Option<NoTax>, pub no_tax_text: Option<String>, pub lines: Vec<Line> }
/// `at` says where to put it right: seller, buyer or document, then the field.
#[derive(Debug, Clone, PartialEq, Eq)] pub struct Problem { pub at: &'static str, pub text: String }

/// UN/ECE recommendation 20. What isn't in here is counted in ones.
fn unit(u: &str) -> &'static str { match crate::dedupe::fold(u.trim()).trim_end_matches('.') { "h" | "hr" | "hrs" | "hour" | "hours" | "std" | "stunde" | "stunden" | "heure" | "heures" | "uur" => "HUR", "d" | "day" | "days" | "tag" | "tage" | "jour" | "jours" | "dag" | "dagen" => "DAY", "min" | "minute" | "minutes" => "MIN", "week" | "weeks" | "wk" | "woche" | "wochen" => "WEE", "month" | "months" | "mo" | "monat" | "monate" | "mois" => "MON", "year" | "years" | "jahr" | "jahre" => "ANN", "km" => "KMT", "mi" | "mile" | "miles" => "SMI", "m" => "MTR", "m2" | "sqm" => "MTK", "m3" => "MTQ", "kg" => "KGM", "g" => "GRM", "l" => "LTR", "kwh" => "KWH", _ => "C62" } }
/// The list a company's own number stands in, where a country says which.
fn register(country: &str, n: &str) -> (Option<&'static str>, String) {
    let b = bare(n); let digits = b.chars().all(|c| c.is_ascii_digit());
    match country { "NL" if digits && b.len() == 8 => (Some("0106"), b), "NL" if digits && b.len() == 20 => (Some("0190"), b), "BE" if digits && b.len() == 10 => (Some("0208"), b), "DK" if digits && b.len() == 8 => (Some("0184"), b), "SE" if digits && b.len() == 10 => (Some("0007"), b), "NO" if digits && b.len() == 9 => (Some("0192"), b), "FR" if digits && b.len() == 9 => (Some("0002"), b), _ => (None, n.trim().into()) }
}
fn esc(s: &str) -> String { let mut o = String::with_capacity(s.len()); for c in s.trim().chars() { match c { '&' => o += "&amp;", '<' => o += "&lt;", '>' => o += "&gt;", '"' => o += "&quot;", '\n' | '\t' => o.push(c), c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {} c => o.push(c) } } o }
fn two(d: Decimal) -> String { let mut d = round2(d); d.rescale(2); if d.is_zero() { d.set_sign_positive(true); } d.to_string() }
fn some(s: &Option<String>) -> Option<&str> { s.as_deref().map(str::trim).filter(|s| !s.is_empty()) }

struct Known { country: &'static str, vat: Option<String>, address: (String, String) }
fn know(p: &Party, seller: bool, out: &mut Vec<Problem>) -> Option<Known> {
    let who = if seller { "Your company".to_string() } else if p.name.trim().is_empty() { "The client".into() } else { p.name.trim().to_string() };
    let at = |s: &'static str, b: &'static str| if seller { s } else { b }; let mut say = |a, t: String| out.push(Problem { at: a, text: t });
    if p.name.trim().is_empty() { say(at("seller.name", "document.company_id"), if seller { "Your company has no name".into() } else { "Choose the client".into() }); }
    let c = match some(&p.country) { None => { say(at("seller.address", "buyer.address"), format!("{who} has no country in its address")); None } Some(s) => { let c = country(s); if c.is_none() { say(at("seller.address", "buyer.address"), format!("“{s}” is not a country we know. Use its English name or its two letters.")); } c } }?;
    let v = match some(&p.vat) { None => None, Some(n) => match vat(n, c) { Some(v) => Some(v), None => { say(at("seller.vat_number", "buyer.vat_number"), format!("The tax number of {} doesn’t start with {}, the country in its address", if seller { "your company" } else { &who }, super::vat_prefix(c))); return None; } } };
    let a = match some(&p.address) { Some(a) => match address(a) { Ok(a) => Some(a), Err(e) => { say(at("seller.e_address", "buyer.e_address"), e); None } }, None => { let a = v.as_deref().and_then(address_from_vat); if a.is_none() { say(at("seller.e_address", "buyer.e_address"), if v.is_none() { format!("{who} needs a tax number or an electronic address") } else { format!("{who} needs an electronic address") }); } a } }?;
    Some(Known { country: c, vat: v, address: a })
}

fn party(x: &mut String, tag: &str, p: &Party, k: &Known, vat: bool, contact: bool) {
    let mut t = |s: &str| x.push_str(s); let el = |n: &str, v: Option<&str>| v.map(|v| format!("<cbc:{n}>{}</cbc:{n}>", esc(v))).unwrap_or_default();
    t(&format!("<cac:{tag}><cac:Party><cbc:EndpointID schemeID=\"{}\">{}</cbc:EndpointID><cac:PartyName><cbc:Name>{}</cbc:Name></cac:PartyName><cac:PostalAddress>{}{}{}{}{}<cac:Country><cbc:IdentificationCode>{}</cbc:IdentificationCode></cac:Country></cac:PostalAddress>", k.address.0, esc(&k.address.1), esc(&p.name), el("StreetName", some(&p.street)), el("AdditionalStreetName", some(&p.line2)), el("CityName", some(&p.city)), el("PostalZone", some(&p.zip)), el("CountrySubentity", some(&p.region)), k.country));
    if let Some(v) = k.vat.as_deref().filter(|_| vat) { t(&format!("<cac:PartyTaxScheme><cbc:CompanyID>{}</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme>", esc(v))); }
    // Where there is no number of its own, the tax number names the company, except in countries that have a list for it.
    let id = some(&p.reg).map(|r| register(k.country, r)).or_else(|| k.vat.as_deref().and_then(|v| match k.country { "BE" | "DK" => Some(register(k.country, &v[2..])), "SE" => v.get(2..12).map(|d| register("SE", d)), "NO" => v.get(2..11).map(|d| register("NO", d)), _ => None }));
    t(&format!("<cac:PartyLegalEntity><cbc:RegistrationName>{}</cbc:RegistrationName>{}</cac:PartyLegalEntity>", esc(&p.name), id.map(|(s, n)| format!("<cbc:CompanyID{}>{}</cbc:CompanyID>", s.map(|s| format!(" schemeID=\"{s}\"")).unwrap_or_default(), esc(&n))).unwrap_or_default()));
    if contact && (some(&p.contact).is_some() || some(&p.phone).is_some() || some(&p.email).is_some()) { t(&format!("<cac:Contact>{}{}{}</cac:Contact>", el("Name", some(&p.contact)), el("Telephone", some(&p.phone)), el("ElectronicMail", some(&p.email)))); }
    t(&format!("</cac:Party></cac:{tag}>"));
}

pub fn write(v: &Invoice) -> Result<String, Vec<Problem>> {
    let mut out = vec![]; let (s, b) = (know(&v.seller, true, &mut out), know(&v.buyer, false, &mut out)); let mut say = |at: &'static str, t: &str| out.push(Problem { at, text: t.into() });
    let input: Vec<money::Line> = v.lines.iter().map(|l| money::Line { quantity: l.quantity, unit_price: l.unit_price, discount_pct: l.discount_pct, tax_rate: l.tax_rate, ..Default::default() }).collect(); let t = money::totals(&input, v.discount_pct);
    if v.number.trim().is_empty() { say("document.number", "It gets its number when it is sent"); }
    if v.lines.is_empty() { say("document.lines", "There are no lines on it"); }
    if v.lines.iter().any(|l| l.name.trim().is_empty()) { say("document.lines", "A line has no name"); }
    let free = v.lines.iter().any(|l| l.tax_rate.is_zero()); let taxed = v.lines.iter().any(|l| !l.tax_rate.is_zero());
    if free { match v.no_tax {
        None => say("document.zero_tax", "Say why there is no tax on it"),
        Some(NoTax::Exempt) if some(&v.no_tax_text).is_none() => say("document.zero_tax_text", "Write the reason for the exemption, as the law of your country names it"),
        Some(NoTax::Outside) if taxed => say("document.zero_tax", "“Not subject to tax” can’t stand beside lines with tax. Make two invoices."),
        Some(NoTax::Reverse) if b.as_ref().is_some_and(|b| b.vat.is_none()) => say("buyer.vat_number", "When the client owes the tax, the client’s tax number has to be on it"),
        _ => {} } }
    if (taxed || (free && v.no_tax != Some(NoTax::Outside))) && s.as_ref().is_some_and(|s| s.vat.is_none()) { say("seller.vat_number", "Your company has no tax number"); }
    let reference = some(&v.buyer_reference); if reference.is_none() && some(&v.order).is_none() { say("document.reference", "The client’s reference is missing: an order number, or who ordered it"); }
    if let (Some(s), Some(b)) = (&s, &b) {
        let whole = |p: &Party| some(&p.street).is_some() && some(&p.city).is_some() && some(&p.zip).is_some(); let home = s.country == b.country;
        if matches!(s.country, "NL" | "DE" | "IT") && !whole(&v.seller) { say("seller.address", "Your address needs a street, a postal code and a city"); }
        if home && matches!(s.country, "NL" | "DE") && !whole(&v.buyer) { say("buyer.address", "The client’s address needs a street, a postal code and a city"); }
        if s.country == "NL" { let reg = |p: &Party| some(&p.reg).is_some_and(|r| register("NL", r).0.is_some()); if !reg(&v.seller) { say("seller.reg_number", "Your Chamber of Commerce number (8 digits) is missing"); }
        if home && !reg(&v.buyer) { say("buyer.reg_number", "The client’s Chamber of Commerce number (8 digits) is missing"); }
        if v.kind == Kind::Credit && v.corrects.is_none() { say("document.source_id", "A Dutch credit note has to name the invoice it is about"); } }
        if s.country == "DE" && home && [&v.seller.contact, &v.seller.phone, &v.seller.email].iter().any(|x| some(x).is_none()) { say("seller.contact", "German invoices name somebody to ask, with phone and email"); }
        if v.kind != Kind::Credit && some(&v.iban).is_none() && (s.country == "NL" || (s.country == "DE" && home)) { say("seller.iban", "Your bank account is missing"); }
    }
    let Some(t) = t else { out.push(Problem { at: "document.lines", text: "The amounts are too large".into() }); return Err(out) };
    if t.total.is_sign_negative() && !t.total.is_zero() { out.push(Problem { at: "document.lines", text: "The total is negative".into() }); }
    let (Some(s), Some(b), true) = (s, b, out.is_empty()) else { return Err(out) };

    let credit = v.kind == Kind::Credit; let root = if credit { "CreditNote" } else { "Invoice" }; let cur = esc(&v.currency); let el = |n: &str, t: Option<&str>| t.map(|t| format!("<cbc:{n}>{}</cbc:{n}>", esc(t))).unwrap_or_default(); let amt = |n: &str, d: Decimal| format!("<cbc:{n} currencyID=\"{cur}\">{}</cbc:{n}>", two(d));
    let outside = free && v.no_tax == Some(NoTax::Outside); let code = |r: Decimal| if r.is_zero() { v.no_tax.unwrap_or(NoTax::Zero).code() } else { "S" };
    let category = |tag: &str, r: Decimal, why: bool| {
        let c = code(r); let pct = if c == "O" { String::new() } else { format!("<cbc:Percent>{}</cbc:Percent>", r.normalize()) };
        let why = if why && !matches!(c, "S" | "Z") { let own = some(&v.no_tax_text); let (id, text) = match c { "AE" => (Some("VATEX-EU-AE"), own.unwrap_or("Reverse charge")), "G" => (Some("VATEX-EU-G"), own.unwrap_or("Export outside the EU")), "O" => (Some("VATEX-EU-O"), own.unwrap_or("Not subject to VAT")), _ => (None, own.unwrap_or("Exempt")) }; format!("{}{}", el("TaxExemptionReasonCode", id), el("TaxExemptionReason", Some(text))) } else { String::new() };
        format!("<cac:{tag}><cbc:ID>{c}</cbc:ID>{pct}{why}<cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:{tag}>")
    };
    let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{root} xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:{root}-2\" xmlns:cac=\"urn:oasis:names:specification:ubl:schema:xsd:CommonAggregateComponents-2\" xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">\n<cbc:CustomizationID>urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0</cbc:CustomizationID><cbc:ProfileID>urn:fdc:peppol.eu:2017:poacc:billing:01:1.0</cbc:ProfileID>{}<cbc:IssueDate>{}</cbc:IssueDate>", el("ID", Some(&v.number)), v.issued);
    if let Some(d) = v.due.filter(|_| !credit) { let _ = write!(x, "<cbc:DueDate>{d}</cbc:DueDate>"); }
    let _ = write!(x, "<cbc:{root}TypeCode>{}</cbc:{root}TypeCode>{}<cbc:DocumentCurrencyCode>{cur}</cbc:DocumentCurrencyCode>{}", match v.kind { Kind::Invoice => 380, Kind::Prepayment => 386, Kind::Credit => 381 }, el("Note", some(&v.note)), el("BuyerReference", reference));
    if let Some(o) = some(&v.order) { let _ = write!(x, "<cac:OrderReference>{}</cac:OrderReference>", el("ID", Some(o))); }
    if let Some((n, d)) = &v.corrects { let _ = write!(x, "<cac:BillingReference><cac:InvoiceDocumentReference>{}<cbc:IssueDate>{d}</cbc:IssueDate></cac:InvoiceDocumentReference></cac:BillingReference>", el("ID", Some(n))); }
    x.push('\n'); party(&mut x, "AccountingSupplierParty", &v.seller, &s, !outside, true); x.push('\n'); party(&mut x, "AccountingCustomerParty", &v.buyer, &b, !outside, true); x.push('\n');
    if let Some(i) = some(&v.iban).filter(|_| !credit) {
        let means = if v.currency == "EUR" && s.country != "SE" || s.country == "DK" { 58 } else { 30 };
        let _ = writeln!(x, "<cac:PaymentMeans><cbc:PaymentMeansCode>{means}</cbc:PaymentMeansCode>{}<cac:PayeeFinancialAccount>{}{}{}</cac:PayeeFinancialAccount></cac:PaymentMeans>", el("PaymentID", Some(&v.number)), el("ID", Some(&bare(i))), el("Name", some(&v.holder)), some(&v.bic).map(|b| format!("<cac:FinancialInstitutionBranch>{}</cac:FinancialInstitutionBranch>", el("ID", Some(&bare(b))))).unwrap_or_default());
    }
    // Money that goes back is settled between the two; the format needs no line about it, only Germany's rules ask for one.
    if credit && s.country == "DE" { x += "<cac:PaymentMeans><cbc:PaymentMeansCode>1</cbc:PaymentMeansCode></cac:PaymentMeans>\n"; }
    // A receiver has to learn when to pay. A credit note has no such day.
    let terms = some(&v.terms).or(if credit { Some("This is a credit") } else if v.due.is_none() { Some("Payable on receipt") } else { None }); if let Some(t) = terms { let _ = writeln!(x, "<cac:PaymentTerms>{}</cac:PaymentTerms>", el("Note", Some(&t.replace('#', " ")))); }
    let mut by: BTreeMap<Decimal, (Decimal, Decimal, Decimal)> = BTreeMap::new(); for (l, a) in input.iter().zip(&t.lines) { let e = by.entry(l.tax_rate.normalize()).or_default(); e.0 += a.net; e.1 += a.tax; e.2 += a.amount - a.net; }
    for (r, (_, _, off)) in &by { if !off.is_zero() { let _ = writeln!(x, "<cac:AllowanceCharge><cbc:ChargeIndicator>false</cbc:ChargeIndicator><cbc:AllowanceChargeReasonCode>95</cbc:AllowanceChargeReasonCode><cbc:AllowanceChargeReason>Discount</cbc:AllowanceChargeReason>{}{}</cac:AllowanceCharge>", amt("Amount", *off), category("TaxCategory", *r, false)); } }
    let _ = write!(x, "<cac:TaxTotal>{}", amt("TaxAmount", t.tax_total)); for (r, (net, tax, _)) in &by { let _ = write!(x, "<cac:TaxSubtotal>{}{}{}</cac:TaxSubtotal>", amt("TaxableAmount", *net), amt("TaxAmount", *tax), category("TaxCategory", *r, true)); } x += "</cac:TaxTotal>\n";
    let (gross, off): (Decimal, Decimal) = (t.lines.iter().map(|l| l.amount).sum(), by.values().map(|v| v.2).sum());
    let _ = writeln!(x, "<cac:LegalMonetaryTotal>{}{}{}{}{}</cac:LegalMonetaryTotal>", amt("LineExtensionAmount", gross), amt("TaxExclusiveAmount", t.subtotal), amt("TaxInclusiveAmount", t.total), if off.is_zero() { String::new() } else { amt("AllowanceTotalAmount", off) }, amt("PayableAmount", t.total));
    let (line, qty) = if credit { ("CreditNoteLine", "CreditedQuantity") } else { ("InvoiceLine", "InvoicedQuantity") };
    for (i, (l, a)) in v.lines.iter().zip(&t.lines).enumerate() {
        // A price can't be negative here, a quantity can: taking off is "minus one".
        let (q, p) = if l.unit_price.is_sign_negative() && !l.unit_price.is_zero() { (-l.quantity, -l.unit_price) } else { (l.quantity, l.unit_price) }; let less = round2(q * p) - a.amount;
        let less = if less.is_zero() { String::new() } else { format!("<cac:AllowanceCharge><cbc:ChargeIndicator>false</cbc:ChargeIndicator><cbc:AllowanceChargeReasonCode>95</cbc:AllowanceChargeReasonCode><cbc:AllowanceChargeReason>Discount</cbc:AllowanceChargeReason><cbc:MultiplierFactorNumeric>{}</cbc:MultiplierFactorNumeric>{}{}</cac:AllowanceCharge>", l.discount_pct.normalize(), amt("Amount", less), amt("BaseAmount", round2(q * p))) };
        let _ = writeln!(x, "<cac:{line}><cbc:ID>{}</cbc:ID><cbc:{qty} unitCode=\"{}\">{}</cbc:{qty}>{}{less}<cac:Item>{}{}{}</cac:Item><cac:Price><cbc:PriceAmount currencyID=\"{cur}\">{}</cbc:PriceAmount></cac:Price></cac:{line}>", i + 1, unit(&l.unit), q.normalize(), amt("LineExtensionAmount", a.amount), el("Description", some(&l.description)), el("Name", Some(&l.name)), category("ClassifiedTaxCategory", l.tax_rate, false), p.normalize());
    }
    let _ = writeln!(x, "</{root}>"); Ok(x)
}
