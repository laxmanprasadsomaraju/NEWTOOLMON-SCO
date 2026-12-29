//! Electronic invoices through the routes: what is missing, what goes out, what comes in. And the code that pays one.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::{Method, StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD};
use common::{T, boot};
use serde_json::{Value, json};

async fn setup(t: &mut T) -> (String, String) {
    t.signup("e@example.com", "Ada").await; t.sql("update orgs set base_currency = 'EUR' where id = cur_org()").await;
    t.patch("/org", json!({"settings": {"branding": {"vat_number": "BE0123456749", "address": {"street": "Quay 4", "postal_code": "1000", "city": "Brussels", "country": "Belgium"}, "phone": "+32 2 555 00 00"}}})).await;
    let c = t.post("/r/companies", json!({"name": "Harbour & Sons", "vat_number": "FR12345678901", "email": "bills@example.com", "address": {"street": "Rue 1", "postal_code": "75001", "city": "Paris", "country": "France"}})).await["id"].as_str().unwrap().to_string();
    let d = t.post("/r/documents", json!({"kind": "invoice", "company_id": c, "currency": "EUR"})).await["id"].as_str().unwrap().to_string();
    t.put(&format!("/documents/{d}/lines"), json!([{"name": "Work", "quantity": 7.5, "unit": "h", "unit_price": 90, "tax_rate": 21}, {"name": "Extra <hours>", "quantity": 1, "unit_price": 50, "optional": true, "tax_rate": 21}])).await; (c, d)
}
fn texts(v: &Value) -> String { v["problems"].as_array().unwrap().iter().map(|p| p["text"].as_str().unwrap()).collect::<Vec<_>>().join("|") }

#[tokio::test]
async fn an_invoice_says_what_is_missing_and_then_goes_out() {
    let mut t = boot().await; let (c, d) = setup(&mut t).await; let p = format!("/documents/{d}/e-invoice");
    let v = t.get(&p).await; assert_eq!((v["ready"].clone(), v["numbered"].clone(), v["to"].clone()), (json!(false), json!(false), json!("9957:FR12345678901"))); assert!(texts(&v).contains("reference"), "{v}");
    t.patch(&format!("/r/companies/{c}"), json!({"buyer_reference": "PO 77", "e_invoice": true})).await; assert_eq!(t.get(&p).await["ready"], true);
    // An address in no list is refused where it is typed.
    assert_eq!(t.req(Method::PATCH, &format!("/r/companies/{c}"), json!({"e_address": "nonsense"})).await.0, StatusCode::UNPROCESSABLE_ENTITY); assert_eq!(t.patch(&format!("/r/companies/{c}"), json!({"e_address": " 0088: 7300010000001 "})).await["e_address"], "0088:7300010000001");
    assert_eq!(t.req(Method::PATCH, "/org", json!({"settings": {"branding": {"e_address": "x"}}})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // Without a number there is no file yet; sending gives it one, and the client gets both.
    assert_eq!(t.req(Method::GET, &format!("/documents/{d}/file?format=xml"), Value::Null).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    t.post(&format!("/documents/{d}/send"), json!({})).await; let files = t.get(&format!("/files?object_type=document&object_id={d}")).await; let names: Vec<_> = files["data"].as_array().unwrap_or(files.as_array().unwrap_or(&vec![])).iter().map(|f| f["mime"].as_str().unwrap().to_string()).collect(); assert!(names.contains(&"application/xml".to_string()) && names.contains(&"application/pdf".to_string()), "{names:?}");
    // The reason can still be given once it is out, and only one we know.
    assert_eq!(t.put(&p, json!({"zero_tax": "exempt", "zero_tax_text": "Training"})).await["zero_tax"], "exempt"); assert_eq!(t.req(Method::PUT, &p, json!({"zero_tax": "because"})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let q = t.post("/r/documents", json!({"kind": "quote", "company_id": c})).await["id"].as_str().unwrap().to_string(); assert_eq!(t.req(Method::GET, &format!("/documents/{q}/e-invoice"), Value::Null).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn no_tax_needs_a_reason_and_the_client_keeps_it() {
    let mut t = boot().await; let (c, d) = setup(&mut t).await; t.patch(&format!("/r/companies/{c}"), json!({"buyer_reference": "PO 77"})).await; t.put(&format!("/documents/{d}/lines"), json!([{"name": "Work", "quantity": 1, "unit_price": 90, "tax_rate": 0}])).await;
    let v = t.get(&format!("/documents/{d}/e-invoice")).await; assert_eq!((v["ready"].clone(), v["no_tax"].clone(), v["suggested"].clone()), (json!(false), json!(true), json!("reverse_charge"))); assert_eq!(t.put(&format!("/documents/{d}/e-invoice"), json!({"zero_tax": "reverse_charge"})).await["ready"], true);
    let n = t.post("/r/documents", json!({"kind": "invoice", "company_id": c, "currency": "EUR"})).await["id"].as_str().unwrap().to_string(); t.put(&format!("/documents/{n}/lines"), json!([{"name": "More", "quantity": 1, "unit_price": 90, "tax_rate": 0}])).await; assert_eq!(t.get(&format!("/documents/{n}/e-invoice")).await["zero_tax"], "reverse_charge");
}

fn file(number: &str, iban: &str, total: &str) -> String {
    let p = |tag: &str, name: &str, vat: &str, c: &str| format!("<cac:{tag}><cac:Party><cac:PostalAddress><cbc:CityName>Lyon</cbc:CityName><cac:Country><cbc:IdentificationCode>{c}</cbc:IdentificationCode></cac:Country></cac:PostalAddress><cac:PartyTaxScheme><cbc:CompanyID>{vat}</cbc:CompanyID><cac:TaxScheme><cbc:ID>VAT</cbc:ID></cac:TaxScheme></cac:PartyTaxScheme><cac:PartyLegalEntity><cbc:RegistrationName>{name}</cbc:RegistrationName></cac:PartyLegalEntity></cac:Party></cac:{tag}>");
    STANDARD.encode(format!("<Invoice xmlns=\"i\" xmlns:cac=\"a\" xmlns:cbc=\"b\"><cbc:ID>{number}</cbc:ID><cbc:IssueDate>2026-12-01</cbc:IssueDate><cbc:DueDate>2026-12-31</cbc:DueDate><cbc:InvoiceTypeCode>380</cbc:InvoiceTypeCode><cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>{}{}<cac:PaymentMeans><cac:PayeeFinancialAccount><cbc:ID>{iban}</cbc:ID></cac:PayeeFinancialAccount></cac:PaymentMeans><cac:LegalMonetaryTotal><cbc:TaxExclusiveAmount>66.66</cbc:TaxExclusiveAmount><cbc:TaxInclusiveAmount>{total}</cbc:TaxInclusiveAmount></cac:LegalMonetaryTotal>{}</Invoice>", p("AccountingSupplierParty", "Papier SARL", "FR99999999999", "FR"), p("AccountingCustomerParty", "Someone else", "BE0999999999", "BE"), (1..=2).map(|i| format!("<cac:InvoiceLine><cbc:ID>{i}</cbc:ID><cbc:InvoicedQuantity unitCode=\"HUR\">1</cbc:InvoicedQuantity><cbc:LineExtensionAmount>33.33</cbc:LineExtensionAmount><cac:Item><cbc:Name>Line {i}</cbc:Name><cac:ClassifiedTaxCategory><cbc:Percent>20</cbc:Percent></cac:ClassifiedTaxCategory></cac:Item><cac:Price><cbc:PriceAmount>33.33</cbc:PriceAmount></cac:Price></cac:InvoiceLine>")).collect::<String>()))
}
#[tokio::test]
async fn a_suppliers_file_becomes_a_draft_bill_once() {
    let mut t = boot().await; setup(&mut t).await; let up = |n: &str, i: &str, total: &str| json!({"name": "../a/bill.xml", "data": file(n, i, total)});
    // Their tax is counted once per rate, ours per line: a cent of rounding makes the bill what is owed.
    let v = t.post("/bills/from-e-invoice", up("F-1", "FR1420041010050500013M02606", "79.99")).await; let d = &v["document"]; assert_eq!((d["status"].clone(), d["reference"].clone(), d["total"].to_string().trim_matches('"').parse::<f64>().unwrap()), (json!("draft"), json!("F-1"), 79.99)); assert_eq!(v["new_supplier"], true);
    let notes = v["notes"].to_string(); for n in ["new here", "another tax number", "no account on file"] { assert!(notes.contains(n), "{n}: {notes}"); }
    let same = t.req(Method::POST, "/bills/from-e-invoice", up(" f-1 ", "FR1420041010050500013M02606", "79.99")).await; assert_eq!(same.0, StatusCode::CONFLICT, "{}", same.1);
    // The second time the supplier is known, and another account than the one on file is said loudly.
    let c = d["company_id"].as_str().unwrap(); t.put(&format!("/bank-details/companies/{c}"), json!({"iban": "FR1420041010050500013M02606"})).await;
    let v = t.post("/bills/from-e-invoice", up("F-2", "BE68539007547034", "90")).await; assert_eq!((v["new_supplier"].clone(), v["document"]["company_id"].as_str().unwrap()), (json!(false), c)); let notes = v["notes"].to_string(); assert!(notes.contains("Careful") && notes.contains("The lines come to"), "{notes}"); assert!(!notes.contains("BE68539007547034"));
    // Another supplier may use the same number; the same supplier's typed in by hand is the same bill.
    let other = t.post("/r/companies", json!({"name": "Other", "kind": "supplier"})).await["id"].as_str().unwrap().to_string(); t.post("/r/documents", json!({"kind": "bill", "company_id": other, "number": "F-1"})).await;
    let twice = t.req(Method::POST, "/r/documents", json!({"kind": "bill", "company_id": c, "number": " f-1"})).await; assert_eq!((twice.0, twice.1["error"]["field"].clone()), (StatusCode::UNPROCESSABLE_ENTITY, json!("number")));
    for (data, why) in [("aGVsbG8=", "text"), ("JVBERi0xLjc=", "a PDF without one"), ("%%%", "not base64"), ("", "nothing")] { let r = t.req(Method::POST, "/bills/from-e-invoice", json!({"data": data})).await; assert!(r.0.is_client_error(), "{why}: {}", r.1); }
}

#[tokio::test]
async fn an_invoice_can_be_paid_by_scanning_it() {
    let mut t = boot().await; let (c, d) = setup(&mut t).await; let link = async |t: &T, d: &str| { let l = t.post("/share-links", json!({"object_type": "document", "object_id": d})).await; let token = l["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string(); t.post(&format!("/public/share/{token}"), json!({})).await["object"]["pay"].clone() };
    t.post("/r/bank_accounts", json!({"name": "Old", "iban": "DE89370400440532013000", "currency": "EUR", "active": true})).await; t.post("/r/bank_accounts", json!({"name": "Main", "iban": "BE68539007547034", "currency": "EUR", "is_default": true, "active": true, "holder": "Harbour Consulting"})).await;
    t.post(&format!("/documents/{d}/send"), json!({"silent": true})).await; let p = link(&t, &d).await; let doc = t.get(&format!("/r/documents/{d}")).await;
    assert_eq!((p["iban"].clone(), p["to"].clone(), p["about"].clone(), p["amount"].clone()), (json!("BE68 5390 0754 7034"), json!("Harbour Consulting"), doc["number"].clone(), doc["balance"].clone())); assert!(STANDARD.decode(p["code"].as_str().unwrap()).unwrap().starts_with(b"\x89PNG"));
    // Someone who only reaches their own clients sends the same invoice, and still can't look at the bank.
    let low = kit::join(&t, "low@example.com", "custom").await; let b = t.post("/org/bundles", json!({"name": "Own clients", "reach": "assigned", "grants": ["finance:write"]})).await; t.put(&format!("/org/members/{}/bundles", low.user), json!({"bundle_ids": [b["id"]]})).await; t.patch(&format!("/r/companies/{c}"), json!({"owner_id": low.user})).await;
    let n = low.post("/r/documents", json!({"kind": "invoice", "company_id": c, "currency": "EUR"})).await["id"].as_str().unwrap().to_string(); low.put(&format!("/documents/{n}/lines"), json!([{"name": "More", "quantity": 1, "unit_price": 90}])).await; low.post(&format!("/documents/{n}/send"), json!({"silent": true})).await; assert_eq!(link(&low, &n).await["iban"], "BE68 5390 0754 7034"); assert_eq!(low.get("/r/bank_accounts").await["data"], json!([]));
    // Payment details that name another account win: no code that says something else.
    t.patch("/org", json!({"settings": {"branding": {"bank_details": "IBAN DE89 3704 0044 0532 0130 00"}}})).await; assert_eq!(link(&t, &d).await, Value::Null); t.patch("/org", json!({"settings": {"branding": {"bank_details": "IBAN BE68 5390 0754 7034"}}})).await; assert!(link(&t, &d).await["code"].is_string());
    // Nothing left to pay, nothing to scan; another currency has no account here.
    t.post(&format!("/documents/{d}/payments"), json!({"amount": doc["balance"], "method": "bank"})).await; assert_eq!(link(&t, &d).await, Value::Null);
    let q = t.post("/r/documents", json!({"kind": "quote", "company_id": c})).await["id"].as_str().unwrap().to_string(); t.put(&format!("/documents/{q}/lines"), json!([{"name": "Work", "quantity": 1, "unit_price": 90}])).await; t.post(&format!("/documents/{q}/send"), json!({"silent": true})).await; assert_eq!(link(&t, &q).await, Value::Null);
}
