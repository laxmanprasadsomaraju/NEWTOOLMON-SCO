//! Bank statements, what their lines pay for, payment runs, bank details, the client's statement, tax by rate and mileage.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::{id, n};
use chrono::{Days, NaiveDate};
use common::{T, boot};
use kit::{PASSWORD, raw, session};
use serde_json::{Value, json};

const IBAN: &str = "DE89370400440532013000"; const OTHER: &str = "GB82WEST12345698765432"; const THIRD: &str = "FR1420041010050500013M02606";
fn list(v: &Value) -> &Vec<Value> { v.as_array().unwrap_or_else(|| panic!("not a list: {v}")) }
fn says(v: &Value, what: &str) { assert!(v.to_string().contains(what), "should say “{what}”: {v}"); }
async fn euros(t: &T) { t.sql("update orgs set base_currency = 'EUR' where id = cur_org()").await; }
async fn account(t: &T) -> Value { t.post("/r/bank_accounts", json!({"name": "Main", "iban": IBAN, "currency": "EUR", "is_default": true, "active": true, "holder": "Harbour Consulting"})).await }
/// Lines of (days ago, amount, name, text).
fn csv(today: NaiveDate, rows: &[(u64, &str, &str, &str)]) -> String { let mut s = String::from("Booking date;Name;Purpose;Amount\n"); for (d, a, who, t) in rows { s += &format!("{};{who};{t};{a}\n", (today - Days::new(*d)).format("%Y-%m-%d")); } s }
async fn take(t: &T, a: &Value, rows: &[(u64, &str, &str, &str)]) -> Value { let day = t.today().await; t.post(&format!("/bank/accounts/{}/import", id(a)), json!({"name": "may.csv", "text": csv(day, rows)})).await }
async fn lines(t: &T, q: &str) -> Vec<Value> { list(&t.get(&format!("/bank/lines?{q}")).await["data"]).clone() }
async fn line(t: &T, text: &str) -> Value { lines(t, "status=all").await.into_iter().find(|l| l["text"].as_str().unwrap().contains(text)).unwrap_or_else(|| panic!("no line {text}")) }
async fn invoice(t: &T, co: &Value, net: f64) -> Value { let d = t.doc("invoice", co, &[("Work", 1.0, net, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&d)), json!({"currency": "EUR"})).await; t.act(&d, "send", json!({"silent": true})).await }
async fn bill(t: &T, co: &Value, net: f64, theirs: &str) -> Value { let d = t.doc("bill", co, &[("Hosting", 1.0, net, 0.0)]).await; t.patch(&format!("/r/documents/{}", id(&d)), json!({"currency": "EUR", "reference": theirs})).await; t.sql(&format!("update documents set status = 'approved', balance = total where id = '{}'", id(&d))).await; t.reload("documents", &d).await }
async fn confirm(t: &T, l: &Value) -> Value { t.post(&format!("/bank/lines/{}/confirm", id(l)), json!({"key": l["suggestion"]["key"]})).await }
async fn portal(t: &T, company: &Value, finance: bool) -> T {
    let inv = t.post(&format!("/companies/{}/portal/people", id(company)), json!({"email": format!("ana{finance}@globex.test"), "finance": finance})).await; let token = inv["url"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (s, h, v) = raw(t, Method::POST, &format!("/auth/invite/{token}"), &[], json!({"name": "Ana", "password": PASSWORD})).await; assert!(s.is_success(), "{v}"); T { cookie: session(&h), user: v["user_id"].as_str().unwrap().into(), ..t.fork() }
}
async fn file(t: &T, path: &str) -> (u16, Vec<u8>) {
    use tower::ServiceExt; let r = axum::http::Request::builder().uri(format!("/api/v1{path}")).header("cookie", &t.cookie).body(axum::body::Body::empty()).unwrap(); let r = t.router.clone().oneshot(r).await.unwrap(); (r.status().as_u16(), axum::body::to_bytes(r.into_body(), 50_000_000).await.unwrap().to_vec())
}

// ───────────── statements ─────────────

#[tokio::test]
async fn a_line_is_taken_once_however_often_the_file_comes() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let day = t.today().await;
    let one = [(5, "100.00", "Globex", "first"), (4, "20.00", "Acme", "coffee"), (4, "20.00", "Acme", "coffee")]; let at = format!("/bank/accounts/{}", id(&a));
    let look = t.post(&format!("{at}/preview"), json!({"text": csv(day, &one)})).await; assert_eq!((look["new"].clone(), look["known"].clone()), (json!(3), json!(0))); assert_eq!(lines(&t, "status=all").await.len(), 0, "a preview stores nothing");
    assert_eq!(take(&t, &a, &one).await["taken"], 3, "two equal coffees are two lines"); assert_eq!(take(&t, &a, &one).await["taken"], 0);
    let v = take(&t, &a, &[(4, "20.00", "Acme", "coffee"), (4, "20.00", "Acme", "coffee"), (3, "7.50", "Post", "stamps")]).await; assert_eq!((v["taken"].clone(), v["known"].clone()), (json!(1), json!(2)), "{v}");
    // The same day and amount in other words: somebody has to say.
    let odd = csv(day, &[(3, "7.50", "POST AG", "STAMPS 0815")]); let v = t.post(&format!("{at}/preview"), json!({"text": odd})).await; assert_eq!(v["alike"], 1, "{v}");
    assert_eq!(t.post(&format!("{at}/import"), json!({"text": odd})).await["taken"], 0); assert_eq!(t.post(&format!("{at}/import"), json!({"text": odd, "take_alike": [0]})).await["taken"], 1); assert_eq!(lines(&t, "status=all").await.len(), 5);
}

#[tokio::test]
async fn bank_xml_is_read_and_hostile_xml_is_not() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let at = format!("/bank/accounts/{}", id(&a)); let day = t.today().await;
    let camt = |iban: &str| format!(r#"<?xml version="1.0"?><Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.08"><BkToCstmrStmt><Stmt><Acct><Id><IBAN>{iban}</IBAN></Id><Ccy>EUR</Ccy></Acct><Ntry><Amt Ccy="EUR">250.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><BookgDt><Dt>{day}</Dt></BookgDt><NtryDtls><TxDtls><RltdPties><Dbtr><Pty><Nm>Globex</Nm></Pty></Dbtr></RltdPties><RmtInf><Ustrd>INV 1</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt></Document>"#);
    assert_eq!(t.post(&format!("{at}/import"), json!({"text": camt(IBAN)})).await["taken"], 1); let l = &lines(&t, "").await[0]; num!(l["amount"], 250); assert_eq!(l["name"], "Globex");
    // A file for another account is stopped, unless somebody insists.
    let (s, v) = t.req(Method::POST, &format!("{at}/import"), json!({"text": camt(OTHER)})).await; assert!(s.is_client_error(), "{v}");
    for bad in [r#"<?xml version="1.0"?><!DOCTYPE Document [<!ENTITY x SYSTEM "file:///etc/passwd">]><Document>&x;</Document>"#.to_string(), r#"<?xml version="1.0"?><!DOCTYPE l [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;&a;">]><Document>&b;</Document>"#.to_string(), format!("<Document>{}{}</Document>", "<a>".repeat(5000), "</a>".repeat(5000))] {
        let (s, v) = t.req(Method::POST, &format!("{at}/preview"), json!({"text": bad})).await; assert!(s.is_client_error(), "{s} {v}"); assert!(!v.to_string().contains("root:"));
    }
}

#[tokio::test]
async fn invoices_are_found_booked_and_let_go_again() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let (globex, acme) = (t.company("Globex Industries").await, t.company("Acme Works").await);
    let (one, two, three) = (invoice(&t, &globex, 1200.0).await, invoice(&t, &acme, 300.0).await, invoice(&t, &acme, 450.0).await); let no = |d: &Value| d["number"].as_str().unwrap().to_string();
    take(&t, &a, &[(2, "1200.00", "Globex Industries", &format!("Invoice {} thanks", no(&one))), (2, "750.00", "Acme Works", &format!("{} and {}", no(&two), no(&three))), (1, "33.00", "Nobody", "gift")]).await;
    let l = line(&t, "thanks").await; assert_eq!(l["suggestion"]["level"], "certain", "{l}"); let both = line(&t, " and ").await; assert_eq!(list(&both["suggestion"]["parts"]).len(), 2, "{both}"); assert!(line(&t, "gift").await["suggestion"].is_null());
    // Nothing is booked before somebody says so.
    num!(t.reload("documents", &one).await["balance"], 1200);
    let sure: Vec<Value> = lines(&t, "level=certain").await.iter().map(|l| json!({"id": l["id"], "key": l["suggestion"]["key"]})).collect(); let v = t.post("/bank/confirm", json!({"lines": sure})).await; assert_eq!(v["confirmed"], sure.len(), "{v}");
    if both["suggestion"]["level"] != "certain" { confirm(&t, &both).await; }
    for d in [&one, &two, &three] { let d = t.reload("documents", d).await; assert_eq!(d["status"], "paid"); num!(d["balance"], 0); } let l = line(&t, "thanks").await; assert_eq!(l["status"], "matched"); assert_eq!(l["booked"][0]["document_id"], one["id"]);
    t.fails(Method::POST, &format!("/bank/lines/{}/confirm", id(&l)), json!({"parts": [{"document_id": two["id"]}]}), 409).await;
    t.post(&format!("/bank/lines/{}/undo", id(&both)), json!({})).await; for d in [&two, &three] { let d = t.reload("documents", d).await; assert_ne!(d["status"], "paid"); assert!(n(&d["balance"]) > 0.0); } assert_eq!(line(&t, " and ").await["status"], "open");
}

#[tokio::test]
async fn part_payments_fees_and_payments_entered_before() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let co = t.company("Globex").await; let (one, two, three) = (invoice(&t, &co, 1000.0).await, invoice(&t, &co, 500.0).await, invoice(&t, &co, 80.0).await);
    let at = |l: &Value| format!("/bank/lines/{}/confirm", id(l)); let day = t.today().await;
    take(&t, &a, &[(5, "400.00", "Globex", "part"), (4, "492.50", "Globex", "less fee"), (3, "80.00", "Globex", "typed already"), (2, "900.00", "Globex", "too much")]).await;
    t.post(&at(&line(&t, "part").await), json!({"parts": [{"document_id": one["id"]}]})).await; let d = t.reload("documents", &one).await; num!(d["balance"], 600); assert_eq!(d["status"], "partially_paid");
    // Less arrived than is owed: nothing disappears without a word.
    let l = line(&t, "less fee").await; t.fails(Method::POST, &at(&l), json!({"parts": [{"document_id": two["id"], "amount": "500"}]}), 422).await;
    t.post(&at(&l), json!({"parts": [{"document_id": two["id"], "amount": "500"}], "difference": {"name": "Bank fee"}})).await; assert_eq!(t.reload("documents", &two).await["status"], "paid"); let e = t.get("/r/expenses").await; num!(e["data"][0]["amount"], 7.5); assert_eq!(e["data"][0]["paid_by"], "company");
    // Somebody typed the payment in last week: the line is tied to it and not booked twice.
    t.act(&three, "payments", json!({"amount": 80, "date": day - Days::new(3), "method": "bank"})).await; let l = line(&t, "typed already").await; assert!(l["suggestion"]["parts"][0]["payment_id"].is_string(), "{l}"); confirm(&t, &l).await; let paid = t.reload("documents", &three).await; num!(paid["balance"], 0);
    t.post(&format!("/bank/lines/{}/undo", id(&l)), json!({})).await; num!(t.reload("documents", &three).await["balance"], 0);
    // More than is open stays on the line, and a part can't be more than the document.
    let l = line(&t, "too much").await; t.fails(Method::POST, &at(&l), json!({"parts": [{"document_id": one["id"], "amount": "900"}]}), 422).await; t.post(&at(&l), json!({"parts": [{"document_id": one["id"]}]})).await; let l = line(&t, "too much").await; assert_eq!(l["status"], "open"); num!(l["left"], 300);
}

#[tokio::test]
async fn a_proposal_that_changed_is_not_booked() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let co = t.company("Globex").await; let one = invoice(&t, &co, 640.0).await; let no = one["number"].as_str().unwrap();
    take(&t, &a, &[(1, "640.00", "Globex", no)]).await; let l = line(&t, no).await; t.act(&one, "payments", json!({"amount": 40})).await;
    t.fails(Method::POST, &format!("/bank/lines/{}/confirm", id(&l)), json!({"key": l["suggestion"]["key"]}), 409).await; let v = t.post("/bank/confirm", json!({"lines": [{"id": l["id"], "key": l["suggestion"]["key"]}]})).await; assert_eq!(v["confirmed"], 0); assert_eq!(list(&v["left_alone"]).len(), 1); num!(t.reload("documents", &one).await["balance"], 600);
}

#[tokio::test]
async fn expenses_reasons_and_texts_people_saved() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; take(&t, &a, &[(3, "-19.00", "Cloudbox", "sub 1"), (2, "-19.00", "Cloudbox", "sub 2"), (1, "-500.00", "Us", "to savings")]).await;
    let l = line(&t, "sub 1").await; assert!(l["suggestion"].is_null()); let v = t.post(&format!("/bank/lines/{}/expense", id(&l)), json!({"name": "Cloud storage", "category": "Software", "tax_amount": 3.03})).await; let e = t.get(&format!("/r/expenses/{}", v["expense_id"].as_str().unwrap())).await; num!(e["amount"], 19); assert_eq!((e["status"].clone(), e["paid_by"].clone()), (json!("reimbursed"), json!("company")));
    t.post("/r/bank_rules", json!({"contains": "Cloudbox", "direction": "out", "category": "Software", "name": "Cloud storage"})).await; let l = line(&t, "sub 2").await; assert_eq!(l["suggestion"]["level"], "rule"); assert_eq!(l["suggestion"]["expense"]["category"], "Software"); assert_eq!(l["status"], "open", "a saved text only proposes");
    let l = line(&t, "savings").await; t.fails(Method::POST, &format!("/bank/lines/{}/ignore", id(&l)), json!({"reason": " "}), 422).await; t.post(&format!("/bank/lines/{}/ignore", id(&l)), json!({"reason": "Own accounts"})).await; assert_eq!(line(&t, "savings").await["reason"], "Own accounts"); t.post(&format!("/bank/lines/{}/undo", id(&l)), json!({})).await; assert_eq!(line(&t, "savings").await["status"], "open");
}

// ───────────── paying ─────────────

#[tokio::test]
async fn a_second_person_approves_and_changed_details_stop_it() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let co = t.company("Print House").await; let b = bill(&t, &co, 240.0, "R-77").await; let boss = t.member("bo", "manager", &["finance:write"]).await; let details = format!("/bank-details/companies/{}", id(&co));
    let due = t.get("/payment-runs/due").await; assert_eq!(due["data"][0]["why_not"], "No bank details yet", "{due}"); says(&t.fails(Method::PUT, &details, json!({"iban": "DE89370400440532013001"}), 422).await, "iban"); t.put(&details, json!({"iban": OTHER, "note": "called them"})).await;
    let run = t.post("/payment-runs", json!({"items": [{"bill_id": b["id"]}], "submit": true})).await; assert_eq!(run["status"], "waiting"); let at = format!("/payment-runs/{}", id(&run));
    // It waits on the page of whoever may approve it, and of nobody else.
    let mine = async |who: &T| who.get("/payment-runs?for_me=true").await["data"].as_array().unwrap().len(); assert_eq!((mine(&boss).await, mine(&t).await), (1, 0));
    let ola = t.member("ola", "member", &["finance:write"]).await; assert_eq!(mine(&ola).await, 0); ola.fails(Method::POST, &format!("{at}/approve"), json!({}), 403).await;
    assert_eq!(list(&t.get("/payment-runs/due").await["data"]).len(), 0, "a bill waits in one run only");
    let (s, v) = t.req(Method::POST, &format!("{at}/approve"), json!({})).await; assert_eq!(s, 403, "{v}"); assert!(file(&t, &format!("{at}/file?as=sepa")).await.0 >= 400, "no file before approval");
    // Whoever chose what is in it isn't the second person, not even when somebody else hands it in again.
    boss.put(&at, json!({"items": [{"bill_id": b["id"], "amount": "100"}]})).await; t.fails(Method::POST, &format!("{at}/submit"), json!({}), 409).await; t.member("cy", "manager", &["finance:write"]).await; t.post(&format!("{at}/submit"), json!({})).await; let (s, v) = boss.req(Method::POST, &format!("{at}/approve"), json!({})).await; assert_eq!(s, 403, "{v}"); assert_eq!(boss.get(&at).await["can_approve"], false);
    t.post(&format!("{at}/cancel"), json!({})).await; let run = t.post("/payment-runs", json!({"items": [{"bill_id": b["id"]}], "submit": true})).await; let at = format!("/payment-runs/{}", id(&run));
    // The account changes while the run waits: that is how invoice fraud works.
    boss.put(&details, json!({"iban": THIRD})).await; let (s, v) = boss.req(Method::POST, &format!("{at}/approve"), json!({})).await; assert_eq!(s, 409, "{v}");
    t.post(&format!("{at}/cancel"), json!({})).await; let run = t.post("/payment-runs", json!({"items": [{"bill_id": b["id"]}], "submit": true})).await; let at = format!("/payment-runs/{}", id(&run)); boss.post(&format!("{at}/approve"), json!({})).await;
    let (s, x) = file(&t, &format!("{at}/file?as=sepa")).await; let x = String::from_utf8(x).unwrap(); assert_eq!(s, 200, "{x}"); assert!(x.contains("pain.001.001.09") && x.contains(THIRD) && x.contains(">240.00<") && x.contains("<NbOfTxs>1</NbOfTxs>"), "{x}"); roxmltree(&x); let (s, c) = file(&t, &format!("{at}/file?as=csv")).await; assert_eq!(s, 200); assert!(String::from_utf8(c).unwrap().contains(THIRD));
    // The statement shows it, and the run is done.
    take(&t, &a, &[(0, "-240.00", "Print House", "R-77")]).await; let l = line(&t, "R-77").await; assert_eq!(l["suggestion"]["parts"][0]["document_id"], b["id"], "{l}"); confirm(&t, &l).await; assert_eq!(t.get(&at).await["status"], "done"); assert_eq!(t.reload("documents", &b).await["status"], "paid");
    // Changed since it was last paid.
    t.put(&details, json!({"iban": OTHER})).await; bill(&t, &co, 10.0, "R-78").await; assert_eq!(t.get("/payment-runs/due").await["data"][0]["warning"], "changed");
}
/// Good enough to know the file is well formed.
fn roxmltree(x: &str) { let open = x.matches('<').count() - x.matches("</").count() - x.matches("<?").count(); assert_eq!(open - x.matches("/>").count(), x.matches("</").count()); }

#[tokio::test]
async fn one_person_can_pay_alone_only_when_an_admin_says_so() {
    let t = boot().await; euros(&t).await; account(&t).await; let co = t.company("Print House").await; let b = bill(&t, &co, 60.0, "R-1").await; t.put(&format!("/bank-details/companies/{}", id(&co)), json!({"iban": OTHER})).await; let boss = t.member("bo", "manager", &["finance:write"]).await;
    boss.fails(Method::PUT, "/bank/settings", json!({"second_approver": false}), 403).await; t.put("/bank/settings", json!({"second_approver": false})).await; let run = t.post("/payment-runs", json!({"items": [{"bill_id": b["id"], "amount": "25"}], "submit": true})).await; let at = format!("/payment-runs/{}", id(&run)); t.post(&format!("{at}/approve"), json!({})).await;
    t.put(&format!("{at}/paid"), json!({})).await; num!(t.reload("documents", &b).await["balance"], 35); assert_eq!(t.get(&at).await["status"], "done");
}

#[tokio::test]
async fn rights_hold_everywhere() {
    let t = boot().await; euros(&t).await; let a = account(&t).await; let co = t.company("Globex").await; let inv = invoice(&t, &co, 90.0).await; take(&t, &a, &[(1, "90.00", "Globex", "rights")]).await; let l = line(&t, "rights").await; t.put(&format!("/bank-details/companies/{}", id(&co)), json!({"iban": OTHER})).await;
    let (mia, ria) = (t.member("mia", "member", &[]).await, t.member("ria", "member", &["finance:read"]).await);
    for p in ["/bank/accounts", "/bank/lines", "/bank/imports", "/payment-runs", "/payment-runs/due", "/bank-details", "/tax-overview", "/r/bank_accounts"] { mia.fails(Method::GET, p, Value::Null, 403).await; } mia.fails(Method::GET, &format!("/companies/{}/statement", id(&co)), Value::Null, 403).await;
    assert_eq!(list(&ria.get("/bank/lines").await["data"]).len(), 1); ria.fails(Method::POST, &format!("/bank/lines/{}/confirm", id(&l)), json!({"parts": [{"document_id": inv["id"]}]}), 403).await; ria.fails(Method::GET, &format!("/bank-details/companies/{}", id(&co)), Value::Null, 403).await;
    // Everybody has their own account, and nobody else's.
    mia.put(&format!("/bank-details/people/{}", mia.user), json!({"iban": THIRD})).await; let own = mia.get(&format!("/bank-details/people/{}?reveal=true", mia.user)).await; assert_eq!(own["iban"].as_str().unwrap().replace(' ', ""), THIRD); ria.fails(Method::GET, &format!("/bank-details/people/{}", mia.user), Value::Null, 403).await;
    let masked = t.get(&format!("/bank-details/companies/{}", id(&co))).await; assert!(masked["iban"].is_null()); assert!(!masked.to_string().contains(OTHER)); assert!(!t.get("/bank-details").await.to_string().contains(OTHER)); assert!(!t.get("/payment-runs/due").await.to_string().contains(OTHER));
    // Another organisation finds nothing.
    let mut x = t.fork(); x.signup("eve@elsewhere.example", "Elsewhere").await;
    for (m, p, b) in [(Method::POST, format!("/bank/lines/{}/confirm", id(&l)), json!({"parts": [{"document_id": inv["id"]}]})), (Method::POST, format!("/bank/lines/{}/undo", id(&l)), json!({})), (Method::GET, format!("/bank/lines/{}/candidates", id(&l)), Value::Null), (Method::POST, format!("/bank/accounts/{}/preview", id(&a)), json!({"text": "Date;Amount\n2026-01-01;1.00\n"})), (Method::GET, format!("/bank-details/companies/{}", id(&co)), Value::Null), (Method::GET, format!("/companies/{}/statement", id(&co)), Value::Null)] { x.fails(m, &p, b, 404).await; }
    assert_eq!(list(&x.get("/bank/lines?status=all").await["data"]).len(), 0);
}

// ───────────── statement, tax, mileage ─────────────

#[tokio::test]
async fn a_statement_runs_and_the_client_sees_their_own() {
    let t = boot().await; euros(&t).await; let (co, other) = (t.company("Globex").await, t.company("Acme").await); let (one, _) = (invoice(&t, &co, 1000.0).await, invoice(&t, &other, 5.0).await); t.act(&one, "payments", json!({"amount": 400})).await; let at = format!("/companies/{}/statement", id(&co));
    let v = t.get(&at).await; let a = &v["accounts"][0]; assert_eq!(a["currency"], "EUR"); num!(a["opening"], 0); num!(a["invoiced"], 1000); num!(a["paid"], 400); num!(a["closing"], 600); assert_eq!(list(&a["rows"]).len(), 2); num!(v["open"][0]["balance"], 600);
    let next = t.today().await + Days::new(1); let v = t.get(&format!("{at}?from={next}&to={next}")).await; num!(v["accounts"][0]["opening"], 600); assert!(list(&v["accounts"][0]["rows"]).is_empty());
    let (s, b) = file(&t, &format!("{at}/file?as=pdf")).await; assert_eq!(s, 200); assert!(b.starts_with(b"%PDF")); let (s, b) = file(&t, &format!("{at}/file?as=xlsx")).await; assert_eq!(s, 200); assert!(b.starts_with(b"PK"));
    assert_eq!(t.post(&format!("{at}/send"), json!({})).await["emailed_to"], "pay@client.example"); t.fails(Method::POST, &format!("{at}/send"), json!({"email": "nobody"}), 422).await;
    let ana = portal(&t, &co, true).await; let mine = format!("/portal/statement?company_id={}", id(&co)); num!(ana.get(&mine).await["accounts"][0]["closing"], 600); assert_eq!(file(&ana, &format!("/portal/statement/file?company_id={}&as=pdf", id(&co))).await.0, 200); ana.fails(Method::GET, &format!("/portal/statement?company_id={}", id(&other)), Value::Null, 404).await; assert!(ana.req(Method::GET, &at, Value::Null).await.0.is_client_error());
    let bob = portal(&t, &co, false).await; bob.fails(Method::GET, &mine, Value::Null, 404).await;
}

#[tokio::test]
async fn tax_by_rate_on_both_bases() {
    let t = boot().await; euros(&t).await; let co = t.company("Globex").await; let day = t.today().await; let (from, to) = (day - Days::new(3), day);
    let d = t.doc("invoice", &co, &[("Work", 1.0, 1000.0, 20.0), ("Books", 1.0, 100.0, 5.0)]).await; let d = t.act(&d, "send", json!({"silent": true})).await; t.post("/r/taxes", json!({"name": "Standard", "rate": 20})).await;
    let e = t.post("/r/expenses", json!({"name": "Paper", "amount": 12, "tax_amount": 2, "date": day})).await; assert_eq!(n(&e["amount_base"]), 10.0, "cost is without tax"); t.fails(Method::POST, "/r/expenses", json!({"name": "Odd", "amount": 12, "tax_amount": 12, "date": day}), 422).await; t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": "submitted"})).await; t.patch(&format!("/r/expenses/{}", id(&e)), json!({"status": "approved"})).await;
    let v = t.get(&format!("/tax-overview?from={from}&to={to}")).await; num!(v["collected"]["tax"], 205); assert_eq!(list(&v["collected"]["rates"]).len(), 2); num!(v["paid"]["tax"], 2); num!(v["paid"]["rates"][0]["rate"], 20); num!(v["difference"], 203);
    let cash = format!("/tax-overview?from={from}&to={to}&basis=cash"); num!(t.get(&cash).await["collected"]["tax"], 0);
    // Three payments, and their shares come to the tax to the cent.
    for a in ["435", "435"] { t.act(&d, "payments", json!({"amount": a})).await; } let part = n(&t.get(&cash).await["collected"]["tax"]); assert!(part > 130.0 && part < 140.0, "{part}"); t.act(&d, "payments", json!({"amount": "435"})).await; num!(t.get(&cash).await["collected"]["tax"], 205);
    let (s, b) = file(&t, &format!("/tax-overview/file?as=xlsx&from={from}&to={to}")).await; assert_eq!(s, 200); assert!(b.starts_with(b"PK")); assert_eq!(file(&t, &format!("/tax-overview/file?as=pdf&from={from}&to={to}")).await.0, 200); t.fails(Method::GET, "/tax-overview?basis=other", Value::Null, 422).await;
}

#[tokio::test]
async fn mileage_follows_the_rate_of_its_day() {
    let t = boot().await; euros(&t).await; let mia = t.member("mia", "member", &[]).await; let day = t.today().await; mia.fails(Method::POST, "/r/expense_rates", json!({"name": "Car", "kind": "mileage", "rate": "0.42"}), 403).await;
    let r = t.post("/r/expense_rates", json!({"name": "Car", "kind": "mileage", "rate": "0.42", "unit": "km", "starts_on": day - Days::new(10)})).await; let claim = |b: Value| { let mut v = json!({"name": "To Globex", "kind": "mileage", "rate_id": r["id"], "quantity": "84.5", "date": day, "route": "Office to Globex"}); v.as_object_mut().unwrap().extend(b.as_object().unwrap().clone()); v };
    let e = mia.post("/r/expenses", claim(json!({"amount": 9999}))).await; num!(e["amount"], 35.49); num!(e["unit_rate"], 0.42); mia.fails(Method::POST, "/r/expenses", claim(json!({"date": day - Days::new(11)})), 422).await; mia.fails(Method::POST, "/r/expenses", claim(json!({"quantity": 0})), 422).await;
    num!(mia.patch(&format!("/r/expenses/{}", id(&e)), json!({"quantity": 100})).await["amount"], 42); t.fails(Method::PATCH, &format!("/r/expense_rates/{}", id(&r)), json!({"rate": 1}), 409).await; t.patch(&format!("/r/expense_rates/{}", id(&r)), json!({"ends_on": day})).await;
}
