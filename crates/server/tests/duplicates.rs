//! Finding records that are the same thing, merging them, and taking it back.
mod common; mod kit;
use axum::http::{Method, StatusCode};
use common::{T, boot};
use keystead_server::{duplicates::{refs, scan}, privacy};
use kit::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

async fn add(t: &T, res: &str, v: Value) -> String { t.post(&format!("/r/{res}"), v).await["id"].as_str().unwrap().to_string() }
async fn scanned(t: &T) { scan::run(&t.app, t.org.parse().unwrap()).await.unwrap(); }
async fn pairs(t: &T, q: &str) -> Vec<Value> { t.get(&format!("/duplicates{q}")).await["data"].as_array().unwrap().clone() }
fn ids<const N: usize>(v: [&str; N]) -> Vec<String> { let mut v: Vec<String> = v.iter().map(|s| s.to_string()).collect(); v.sort(); v }
fn both(p: &Value) -> Vec<String> { ids([p["a"]["id"].as_str().unwrap(), p["b"]["id"].as_str().unwrap()]) }
/// Every tenant row as text, by table, without what changes by itself.
async fn dump(t: &T) -> BTreeMap<String, Vec<String>> {
    let mut x = tx(t).await; let mut out = BTreeMap::new();
    let tables: Vec<String> = sqlx::query_scalar("select c.relname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'org_id' where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' and c.relname not like 'duplicate%' and c.relname not in ('events', 'merges', 'sessions') order by 1").fetch_all(&mut *x.c).await.unwrap();
    for n in tables { let rows: Vec<String> = sqlx::query_scalar(&format!("select (to_jsonb(t) - 'updated_at' - 'updated_by')::text from {n} t order by 1")).fetch_all(&mut *x.c).await.unwrap(); out.insert(n, rows); }
    out
}
fn differs(a: &BTreeMap<String, Vec<String>>, b: &BTreeMap<String, Vec<String>>) -> Vec<String> { a.iter().filter(|(k, v)| b[*k] != **v).map(|(k, v)| format!("{k}:\n  was {:#?}\n  is  {:#?}", v.iter().filter(|x| !b[k].contains(x)).collect::<Vec<_>>(), b[k].iter().filter(|x| !v.contains(x)).collect::<Vec<_>>())).collect() }

/// A new table with an id in it must be thought about: this fails until its columns are in one of the lists.
#[tokio::test]
async fn every_id_column_is_accounted_for() {
    let t = boot().await; let mut x = tx(&t).await;
    // The catalogue views are read once each: joined freely, the planner sometimes takes minutes for it.
    let loose: Vec<(String, String)> = sqlx::query_as("with c as materialized (select * from information_schema.columns where table_schema = 'core'), b as materialized (select * from information_schema.tables where table_schema = 'core'),
        f as materialized (select k.table_name, k.column_name from information_schema.key_column_usage k join information_schema.referential_constraints r using (constraint_schema, constraint_name) where k.table_schema = 'core')
        select c.table_name::text, c.column_name::text from c join b using (table_name) where b.table_type = 'BASE TABLE' and c.udt_name in ('uuid', '_uuid', 'jsonb', 'json')
        and exists (select 1 from c o where o.table_name = c.table_name and o.column_name = 'org_id')
        and not exists (select 1 from f where f.table_name = c.table_name and f.column_name = c.column_name)").fetch_all(&mut *x.c).await.unwrap();
    let mut wrong = vec![];
    for (table, col) in &loose {
        if refs::standard(col) { continue; }
        let (moves, stays) = (refs::MOVES.contains(&format!("{table}.{col}").as_str()), refs::stays(table, col));
        if moves == stays { wrong.push(format!("{table}.{col} is in {} list", if moves { "both" } else { "neither" })); }
    }
    for m in refs::MOVES { if !loose.iter().any(|(t, c)| format!("{t}.{c}") == *m) { wrong.push(format!("{m} doesn't exist or has a foreign key")); } }
    // Foreign keys speak for themselves: each one to a mergeable table is found, unless it is history.
    let keys: Vec<(String, String, String)> = sqlx::query_as("select k.conrelid::regclass::text, a.attname::text, k.confrelid::regclass::text from pg_constraint k join pg_attribute a on a.attrelid = k.conrelid and a.attnum = any(k.conkey) where k.contype = 'f' and k.confrelid in ('core.companies'::regclass, 'core.contacts'::regclass, 'core.products'::regclass, 'core.deals'::regclass, 'core.projects'::regclass)").fetch_all(&mut *x.c).await.unwrap();
    assert!(keys.len() > 25);
    for (table, col, to) in keys { let found = refs::places(&mut x, &to).await.unwrap(); if !found.iter().any(|p| p.table == table && p.col == col) { wrong.push(format!("{table}.{col} points at {to} and wouldn't follow a merge")); } }
    assert!(wrong.is_empty(), "Say in crates/server/src/duplicates/refs.rs whether these follow a merged record:\n{}", wrong.join("\n"));
}

#[tokio::test]
async fn warns_and_blocks_on_the_way_in() {
    let t = boot().await;
    let h = add(&t, "companies", json!({"name": "Harbour Coffee Ltd", "website": "https://www.harbour.coffee", "email": "hello@harbour.coffee"})).await;
    let v = t.post("/duplicates/check", json!({"resource": "companies", "data": {"name": "Harbor Coffee", "website": "harbour.coffee"}})).await;
    assert_eq!((v["matches"][0]["id"].as_str(), v["matches"][0]["level"].as_str(), v["on_create"].as_str(), &v["blocked"]), (Some(h.as_str()), Some("certain"), Some("warn"), &json!(false)));
    assert!(v["matches"][0]["reasons"].as_array().unwrap().iter().any(|r| r["text"] == "Same website"), "{v}");
    assert_eq!(t.post("/duplicates/check", json!({"resource": "companies", "data": {"name": "Something else"}})).await["matches"], json!([]));
    // Itself is not its own twin.
    assert_eq!(t.post("/duplicates/check", json!({"resource": "companies", "id": h, "data": {"name": "Harbour Coffee"}})).await["matches"], json!([]));
    assert_eq!(t.req(Method::POST, "/duplicates/check", json!({"resource": "documents", "data": {}})).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    // Only a warning so far.
    let twin = json!({"name": "Harbour Coffee", "website": "harbour.coffee"}); add(&t, "companies", twin.clone()).await;
    t.put("/duplicates/rules/companies", json!({"on_create": "block"})).await;
    let (s, e) = t.req(Method::POST, "/r/companies", twin.clone()).await; assert_eq!(s, StatusCode::CONFLICT); assert!(e["error"]["message"].as_str().unwrap().contains("same website"), "{e}");
    // A name alone never blocks, and changing a record isn't creating one.
    add(&t, "companies", json!({"name": "Harbour Coffee"})).await; t.patch(&format!("/r/companies/{h}"), json!({"notes": "x"})).await;
    // Two at the same moment: one gets in.
    let c = json!({"name": "Globex", "vat_number": "DE 123456789"}); let (a, b) = tokio::join!(t.req(Method::POST, "/r/companies", c.clone()), t.req(Method::POST, "/r/companies", c.clone()));
    assert_eq!([a.0, b.0].iter().filter(|s| s.is_success()).count(), 1, "{a:?} {b:?}");
    t.put("/duplicates/rules/companies", json!({"on_create": "off"})).await; assert_eq!(t.post("/duplicates/check", json!({"resource": "companies", "data": twin})).await["matches"], json!([]));
    // Another organisation has nothing to do with any of it.
    let mut o = t.fork(); o.signup("other@example.com", "Other").await; assert_eq!(o.post("/duplicates/check", json!({"resource": "companies", "data": {"name": "Harbour Coffee"}})).await["matches"], json!([]));
}

#[tokio::test]
async fn rules_are_configurable() {
    let t = boot().await;
    add(&t, "custom_fields", json!({"resource": "companies", "key": "debtor", "name": "Debtor no.", "type": "text"})).await;
    let v = t.get("/duplicates/rules").await; let c = v["data"].as_array().unwrap().iter().find(|r| r["resource"] == "companies").unwrap(); assert_eq!(c["custom_fields"][0]["field"], "custom.debtor");
    let a = add(&t, "companies", json!({"name": "Alpha Logistics", "email": "a@alpha.example", "custom": {"debtor": "D-77"}})).await; let b = add(&t, "companies", json!({"name": "Alpha Logistic", "custom": {"debtor": "d 77"}})).await;
    scanned(&t).await; assert_eq!(pairs(&t, "").await[0]["level"], "possible");
    let mut f = c["fields"].as_array().unwrap().clone(); f.push(json!({"field": "custom.debtor", "how": "code", "strong": true}));
    t.put("/duplicates/rules/companies", json!({"fields": f})).await; scanned(&t).await;
    let p = pairs(&t, "?resource=companies").await; assert_eq!((both(&p[0]), p[0]["level"].as_str()), (ids([&a, &b]), Some("certain"))); assert!(p[0]["reasons"].as_array().unwrap().iter().any(|r| r["text"] == "Same debtor"));
    for bad in [json!({"fields": [{"field": "nope", "how": "text"}]}), json!({"fields": [{"field": "custom.nope", "how": "text"}]}), json!({"fields": [{"field": "name", "how": "name", "strong": true}]}), json!({"on_create": "maybe"}), json!({"fields": []}), json!({"fields": [{"field": "credit_limit", "how": "code"}]})] { assert_eq!(t.req(Method::PUT, "/duplicates/rules/companies", bad.clone()).await.0, StatusCode::UNPROCESSABLE_ENTITY, "{bad}"); }
    t.put("/duplicates/rules/companies", json!({"enabled": false})).await; scanned(&t).await; assert!(pairs(&t, "").await.is_empty());
    t.put("/duplicates/rules/companies", json!({"reset": true})).await; scanned(&t).await; assert_eq!(pairs(&t, "").await[0]["level"], "possible");
    let m = join(&t, "m@example.com", "manager").await; assert_eq!(m.req(Method::PUT, "/duplicates/rules/companies", json!({"enabled": false})).await.0, StatusCode::FORBIDDEN); m.get("/duplicates/rules").await;
}

#[tokio::test]
async fn scan_follows_changes_and_remembers_decisions() {
    let t = boot().await;
    let a = add(&t, "contacts", json!({"first_name": "Ann", "last_name": "Lee", "email": "Ann.Lee@x.example"})).await; let b = add(&t, "contacts", json!({"first_name": "A.", "last_name": "Lee", "email": "ann.lee@x.example "})).await; add(&t, "contacts", json!({"first_name": "Bo", "last_name": "Diaz"})).await;
    // Trailing blanks are the kind of thing old data has.
    scanned(&t).await; let p = pairs(&t, "?resource=contacts").await; assert_eq!((p.len(), both(&p[0]), p[0]["level"].as_str()), (1, ids([&a, &b]), Some("certain")));
    let id = p[0]["id"].as_str().unwrap(); let s = t.get("/duplicates/summary").await; assert_eq!((&s["open"], &s["data"][1]["certain"], &s["data"][1]["waiting"]), (&json!(1), &json!(1), &json!(0)));
    // Dismissed for good, also when one of them changes, until someone reopens it.
    t.post(&format!("/duplicates/{id}/dismiss"), json!({})).await; t.patch(&format!("/r/contacts/{a}"), json!({"position": "CEO"})).await; scanned(&t).await;
    assert!(pairs(&t, "").await.is_empty()); let d = pairs(&t, "?status=dismissed").await; assert_eq!((d.len(), d[0]["dismissed_by"].as_str()), (1, Some("Owner")));
    t.post(&format!("/duplicates/{id}/reopen"), json!({})).await; assert_eq!(pairs(&t, "").await.len(), 1);
    // A pair that is no longer one goes by itself, and so does one whose record was deleted.
    t.patch(&format!("/r/contacts/{a}"), json!({"email": "someone@else.example", "first_name": "Zoe"})).await; scanned(&t).await; assert!(pairs(&t, "").await.is_empty());
    t.patch(&format!("/r/contacts/{a}"), json!({"email": "ann.lee@x.example", "first_name": "Ann"})).await; assert_eq!(t.post("/duplicates/scan", json!({})).await["done"], true); assert_eq!(pairs(&t, "").await.len(), 1);
    t.del(&format!("/r/contacts/{b}")).await; assert!(pairs(&t, "").await.is_empty()); t.post(&format!("/r/contacts/{b}/restore"), json!({})).await; scanned(&t).await; assert_eq!(pairs(&t, "").await.len(), 1);
    // Who can't read contacts sees nothing, who can't change them can't decide.
    let v = join(&t, "v@example.com", "viewer").await; let id = pairs(&v, "").await[0]["id"].as_str().unwrap().to_string(); assert_eq!(v.req(Method::POST, &format!("/duplicates/{id}/dismiss"), json!({})).await.0, StatusCode::FORBIDDEN);
    let g = join(&t, "g@example.com", "guest").await; assert!(pairs(&g, "").await.is_empty()); let mut o = t.fork(); o.signup("other@example.com", "Other").await; assert!(pairs(&o, "").await.is_empty());
}

/// Fills everything that can point at a record. `$A` stays, `$B` goes.
async fn fill(t: &T, a: &str, b: &str) -> Board {
    let bo = board(t, "main").await; let other = join(t, "client@example.com", "member").await; let (u, c, brd) = (&t.user, &other.user, bo.id);
    let q = |s: &str| s.replace("$A", a).replace("$B", b).replace("$U", u).replace("$C", c).replace("$D", &brd.to_string());
    for s in ["insert into contacts (company_id, first_name) values ('$B', 'Kim')", "insert into deals (name, company_id) values ('Fit-out', '$B')", "insert into projects (name, company_id, portal) values ('Site', '$B', '{}'), ('Shop', '$A', null)", "insert into activities (kind, subject, company_id) values ('call', 'Hi', '$B')",
        "insert into documents (kind, currency, status, company_id, number) values ('invoice', 'EUR', 'sent', '$B', 'T-1'), ('invoice', 'EUR', 'draft', '$B', null)", "insert into document_lines (document_id, name, supplier_id) select id, 'x', '$B' from documents limit 1", "insert into expenses (name, amount, supplier_id) values ('Taxi', 5, '$B')",
        "insert into retainers (name, company_id, start_date) values ('Care', '$B', current_date)", "insert into rate_cards (name, company_id) values ('B rates', '$B')", "insert into time_entries (user_id, date, minutes, company_id) values ('$U', current_date, 60, '$B')", "insert into rooms (name, company_id) values ('Room', '$B')",
        "insert into agreements (title, company_id, kickoff) values ('Deal', '$B', '{\"company\": \"$B\"}')", "insert into companies (name, parent_id) values ('Branch', '$B')",
        "insert into favorites (user_id, object_type, object_id) values ('$U', 'company', '$A'), ('$U', 'company', '$B'), ('$C', 'company', '$B')", "insert into subscriptions (user_id, object_type, object_id) values ('$U', 'company', '$A'), ('$U', 'company', '$B')",
        "insert into links (type_key, from_type, from_id, to_type, to_id) values ('relates', 'company', '$A', 'company', '$B'), ('relates', 'company', '$B', 'item', '$U'), ('relates', 'company', '$A', 'item', '$U')", "insert into files (name, mime, size, storage_key, sha256, object_type, object_id) values ('a.txt', 'text/plain', 1, 'k1', 'x', 'company', '$B')",
        "insert into updates (object_type, object_id, body, body_text) values ('company', '$B', '{\"m\": [{\"id\": \"$B\"}]}', 'hey')", "insert into notifications (user_id, kind, title, object_type, object_id) values ('$U', 'x', 'y', 'company', '$B')", "insert into share_links (object_type, object_id, token) values ('company', '$B', 'tok')",
        "insert into approvals (object_type, object_id, approver_id) values ('company', '$B', '$U')", "insert into external_ids (source, external_type, external_id, object_type, object_id) values ('old_crm', 'company', '7', 'company', '$B'), ('old_crm', 'company', '6', 'company', '$A')",
        "insert into portal_people (user_id, company_id, finance) values ('$C', '$A', false), ('$C', '$B', true), ('$U', '$B', true)", "insert into access_bundles (name, color, company_ids) values ('B team', 'gray', '{$B}')", "insert into invites (org_id, email, role, token_hash, portal) values (cur_org(), 'n@x.example', 'guest', 'h', '{\"company_id\": \"$B\"}')",
        "insert into views (board_id, name, type, settings) values ('$D', 'V', 'table', '{\"filter\": {\"field\": \"client\", \"op\": \"in\", \"value\": [\"$A\", \"$B\"]}}')", "insert into automations (board_id, name, trigger, conditions) values ('$D', 'R', '{\"type\": \"x\"}', '{\"field\": \"client\", \"op\": \"eq\", \"value\": \"$B\"}')",
        "insert into columns (board_id, key, name, type, settings, position) values ('$D', 'client', 'Client', 'record', '{\"resource\": \"companies\"}', 90)", "insert into saved_reports (name, type, settings) values ('S', 'pnl', '{\"company_id\": \"$B\"}')", "insert into recurring_rules (kind, name, template, rrule, next_run) values ('document', 'M', '{\"company_id\": \"$B\"}', '{}', current_date)",
        "insert into items (board_id, group_id, name, cells) select '$D', id, 'Job', '{\"client\": [\"$A\", \"$B\"]}' from groups where board_id = '$D' limit 1", "insert into items (board_id, group_id, name, cells) select '$D', id, 'Job 2', '{\"client\": [\"$B\"]}' from groups where board_id = '$D' limit 1", "update companies set custom = '{\"twin\": \"$B\"}' where name = 'Branch'",
        "insert into access_bundles (name, color, company_ids, reach) values ('Both', 'gray', '{$A,$B}', 'assigned')", "insert into bundle_holders (bundle_id, user_id) select id, '$C' from access_bundles where name = 'Both'"] { sql(t, &q(s)).await; }
    bo
}

#[tokio::test]
async fn merging_moves_every_reference_and_undo_restores_the_database() {
    let t = boot().await;
    let a = add(&t, "companies", json!({"name": "Harbour Coffee", "website": "harbour.coffee", "tags": ["vip"], "notes": "Pays late", "address": {"city": "Leeds"}})).await;
    let b = add(&t, "companies", json!({"name": "Harbour Coffee Ltd", "website": "www.harbour.coffee", "phone": "+44 113 496 0000", "tags": ["vip", "north"], "notes": "Ask for Kim", "parent_id": a, "address": {"city": "York"}})).await;
    fill(&t, &a, &b).await; scanned(&t).await; let was = dump(&t).await;

    let ask = json!({"resource": "companies", "keep": a, "remove": b});
    let p = t.post("/duplicates/merge-preview", ask.clone()).await; assert_eq!(p["blockers"], json!([]), "{p}"); assert!(p["moved"].as_array().unwrap().iter().any(|m| m["table"] == "documents" && m["count"] == 2), "{p}");
    assert!(p["warnings"].to_string().contains("issued document keeps the client details"), "{p}"); assert_eq!(p["fields"].as_array().unwrap().iter().find(|f| f["field"] == "phone").unwrap()["result"], "+44 113 496 0000");
    assert_eq!(differs(&was, &dump(&t).await), Vec::<String>::new(), "a preview changes nothing");

    let m = t.post("/duplicates/merge", ask).await; let r = &m["record"];
    assert_eq!((r["name"].as_str(), &r["phone"], &r["tags"], r["notes"].as_str(), &r["address"]["city"]), (Some("Harbour Coffee"), &json!("+44 113 496 0000"), &json!(["vip", "north"]), Some("Pays late\n\nAsk for Kim"), &json!("Leeds")));
    // Nothing but history still names the merged one.
    let now = dump(&t).await; let mut left = vec![];
    for (table, rows) in &now { for row in rows.iter().filter(|r| r.contains(&b)) { let v: Value = serde_json::from_str(row).unwrap(); for (c, x) in v.as_object().unwrap() { if x.to_string().contains(&b) && !refs::stays(table, c) && !(table == "companies" && c == "id") { left.push(format!("{table}.{c}: {x}")); } } } }
    assert_eq!(left, Vec::<String>::new());
    let one = async |q: &str| kit::one(&t, &q.replace("$A", &a).replace("$C", "")).await;
    assert_eq!(one("select count(*) n from favorites where object_id = '$A'").await["n"], 2); assert_eq!(one("select count(*) n from links").await["n"], 1, "a link to itself and a repeated one go"); assert_eq!(one("select cells from items where name = 'Job'").await["cells"]["client"], json!([a]));
    assert_eq!(one("select cardinality(reach_companies) n from memberships where cardinality(reach_companies) > 0").await["n"], 1);
    let login = one("select finance, project_ids from portal_people p join users u on u.id = p.user_id where u.email = 'client@example.com'").await; assert_eq!(login["finance"], true); assert_eq!(one("select count(*) n from portal_people").await["n"], 2);
    // An invoice that is out keeps what it said; the draft follows.
    let doc = one("select id from documents where status = 'sent'").await["id"].as_str().unwrap().to_string(); assert_eq!(t.get(&format!("/documents/{doc}/full")).await["company"]["name"], "Harbour Coffee Ltd"); let draft = one("select id from documents where status = 'draft'").await["id"].as_str().unwrap().to_string(); assert_eq!(t.get(&format!("/documents/{draft}/full")).await["company"]["name"], "Harbour Coffee");

    // The old id leads to the kept record, in every way it can be used.
    assert_eq!(t.get(&format!("/r/companies/{b}")).await["id"], json!(a)); assert_eq!(t.patch(&format!("/r/companies/{b}"), json!({"industry": "Food"})).await["id"], json!(a)); t.patch(&format!("/r/companies/{a}"), json!({"industry": null})).await;
    let k = add(&t, "contacts", json!({"first_name": "Late", "company_id": b})).await; assert_eq!(t.get(&format!("/r/contacts/{k}")).await["company_id"], json!(a)); sql(&t, &format!("delete from contacts where id = '{k}'")).await;
    for (m, p) in [(Method::DELETE, format!("/r/companies/{b}")), (Method::POST, format!("/r/companies/{b}/restore"))] { assert_eq!(t.req(m, &p, Value::Null).await.0, StatusCode::CONFLICT); }
    let ev = t.get(&format!("/events?object_type=company&object_id={a}")).await; let ev = ev["data"].as_array().unwrap(); let e = ev.iter().find(|e| e["verb"] == "merged").unwrap(); assert_eq!((&e["data"]["from"]["title"], &e["data"]["before"]["phone"]), (&json!("Harbour Coffee Ltd"), &json!("+44 113 496 0000"))); assert_eq!(ev.iter().filter(|e| e["verb"] == "created").count(), 2, "history of both");
    let l = t.get("/duplicates/merges").await; assert_eq!((&l["data"][0]["into"]["id"], &l["data"][0]["can_undo"]), (&json!(a), &json!(true)));

    let u = t.post(&format!("/duplicates/merges/{}/undo", m["merge_id"].as_str().unwrap()), json!({})).await; assert_eq!(u["left"], 0, "{u}");
    assert_eq!(differs(&was, &dump(&t).await), Vec::<String>::new()); assert_eq!(t.get(&format!("/r/companies/{b}")).await["id"], json!(b));
    assert_eq!(t.req(Method::POST, &format!("/duplicates/merges/{}/undo", m["merge_id"].as_str().unwrap()), json!({})).await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn contacts_deals_projects_and_products_merge_and_come_back() {
    let t = boot().await; let u = &t.user; let bo = board(&t, "main").await;
    let c = add(&t, "companies", json!({"name": "Acme"})).await; let mut had = vec![];
    for (r, a, b) in [("contacts", json!({"first_name": "Ann", "last_name": "Lee"}), json!({"first_name": "Ann", "last_name": "Leigh", "email": "a@x.example"})), ("products", json!({"name": "Chair", "price": 10}), json!({"name": "Chair oak", "code": "C1", "price": 12})),
        ("deals", json!({"name": "Fit-out", "company_id": c}), json!({"name": "Fit out", "company_id": c, "value": 500})), ("projects", json!({"name": "Site", "company_id": c}), json!({"name": "Site", "company_id": c, "board_id": bo.id}))] { had.push((r, add(&t, r, a).await, add(&t, r, b).await)); }
    let id = |r: &str| had.iter().find(|h| h.0 == r).unwrap(); let (k, d, p, pr) = (&id("contacts").2, &id("deals").2, &id("projects").2, &id("products").2); let pa = &id("projects").1;
    for s in [format!("insert into documents (kind, currency, status, company_id, contact_id, deal_id, project_id, number) values ('invoice', 'EUR', 'sent', '{c}', '{k}', '{d}', '{p}', 'T-1')"), format!("insert into document_lines (document_id, name, product_id) select id, 'x', '{pr}' from documents"),
        format!("insert into project_members (project_id, user_id) values ('{p}', '{u}'), ('{pa}', '{u}')"), format!("insert into project_phases (project_id, name) values ('{p}', 'One')"), format!("insert into time_entries (user_id, date, minutes, project_id) values ('{u}', current_date, 60, '{p}')"), format!("insert into risks (title, project_id) values ('R', '{p}')"), format!("insert into bookings (project_id, start_date, end_date) values ('{p}', current_date, current_date)"),
        format!("insert into portal_messages (project_id, body) values ('{p}', 'hi')"), format!("insert into agreements (title, contact_id, deal_id, project_id) values ('A', '{k}', '{d}', '{p}')"), format!("insert into agreement_recipients (agreement_id, contact_id, name, email) select id, '{k}', 'Ann', 'a@x.example' from agreements"), format!("insert into activities (kind, subject, contact_id, deal_id) values ('call', 'x', '{k}', '{d}')"), format!("update products set components = '[{{\"product_id\": \"{pr}\"}}]' where id = '{pr}'")] { sql(&t, &s).await; }
    let was = dump(&t).await; let mut done = vec![];
    for (r, a, b) in &had { let m = t.post("/duplicates/merge", json!({"resource": r, "keep": a, "remove": b})).await; done.push(m["merge_id"].as_str().unwrap().to_string()); assert_eq!(t.get(&format!("/r/{r}/{b}")).await["id"], json!(a)); }
    let one = async |q: &str| kit::one(&t, q).await; assert_eq!(one("select count(*) n from project_members").await["n"], 1); assert_eq!(t.get(&format!("/r/projects/{pa}")).await["board_id"], json!(bo.id));
    let doc = one("select id from documents").await["id"].as_str().unwrap().to_string(); assert_eq!(t.get(&format!("/documents/{doc}/full")).await["contact"]["name"], "Ann Leigh");
    for m in done.iter().rev() { assert_eq!(t.post(&format!("/duplicates/merges/{m}/undo"), json!({})).await["left"], 0); }
    assert_eq!(differs(&was, &dump(&t).await), Vec::<String>::new());
}

#[tokio::test]
async fn refuses_what_would_break_something() {
    let t = boot().await; let mk = async |v: Value| add(&t, "companies", v).await; let merge = async |r: &str, a: &str, b: &str| t.req(Method::POST, "/duplicates/merge", json!({"resource": r, "keep": a, "remove": b})).await;
    let says = |r: (StatusCode, Value), s: StatusCode, w: &str| { assert_eq!(r.0, s, "{}", r.1); assert!(r.1["error"]["message"].as_str().unwrap_or_default().contains(w), "{}", r.1); };
    // Two tax numbers with invoices out are two clients, also when both look the same.
    let (a, b) = (mk(json!({"name": "Acme", "vat_number": "DE123456789"})).await, mk(json!({"name": "Acme", "vat_number": "DE999999999"})).await);
    for c in [&a, &b] { sql(&t, &format!("insert into documents (kind, currency, status, company_id, number) values ('invoice', 'EUR', 'sent', '{c}', '{c}')")).await; }
    says(merge("companies", &a, &b).await, StatusCode::CONFLICT, "different tax numbers"); let p = t.post("/duplicates/merge-preview", json!({"resource": "companies", "keep": a, "remove": b})).await; assert_eq!(p["blockers"].as_array().unwrap().len(), 1);
    says(merge("companies", &a, &a).await, StatusCode::UNPROCESSABLE_ENTITY, "two different"); assert_eq!(merge("companies", &a, &Uuid::new_v4().to_string()).await.0, StatusCode::NOT_FOUND);
    // A project with invoices can't change clients.
    let (x, y) = (add(&t, "projects", json!({"name": "S", "company_id": a})).await, add(&t, "projects", json!({"name": "S", "company_id": b})).await); sql(&t, &format!("update documents set project_id = '{y}' where company_id = '{b}'")).await; says(merge("projects", &x, &y).await, StatusCode::CONFLICT, "different clients");
    // Legal hold and restriction, on either side.
    let (c, d) = (mk(json!({"name": "Held"})).await, mk(json!({"name": "Held too"})).await); let h = add(&t, "legal_holds", json!({"name": "Case", "object_type": "companies", "object_id": d})).await; says(merge("companies", &c, &d).await, StatusCode::CONFLICT, "legal hold"); says(merge("companies", &d, &c).await, StatusCode::CONFLICT, "legal hold"); t.del(&format!("/r/legal_holds/{h}")).await;
    let (k, l) = (add(&t, "contacts", json!({"first_name": "Ann", "email": "ann@x.example"})).await, add(&t, "contacts", json!({"first_name": "Ann"})).await); t.post("/privacy/restrictions", json!({"email": "ann@x.example"})).await; says(merge("contacts", &l, &k).await, StatusCode::CONFLICT, "left as it is");
    // Rights: a member may edit clients but not projects or invoices; a viewer nothing.
    let m = join(&t, "m@example.com", "member").await; sql(&t, &format!("insert into projects (name, company_id) values ('P', '{d}')")).await; let ask = json!({"resource": "companies", "keep": c, "remove": d});
    says(m.req(Method::POST, "/duplicates/merge", ask.clone()).await, StatusCode::FORBIDDEN, "projects"); let v = join(&t, "v@example.com", "viewer").await; assert_eq!(v.req(Method::POST, "/duplicates/merge", ask.clone()).await.0, StatusCode::FORBIDDEN);
    // Someone limited to their own clients doesn't learn about others, and can't merge what reaches further than they see.
    let (e, f) = (mk(json!({"name": "Mine"})).await, mk(json!({"name": "Mine", "website": "mine.example"})).await); let hidden = mk(json!({"name": "Mine", "website": "mine.example"})).await; scanned(&t).await;
    let bu = t.post("/org/bundles", json!({"name": "Two clients", "reach": "assigned", "company_ids": [e, f]})).await; t.put(&format!("/org/members/{}/bundles", m.user), json!({"bundle_ids": [bu["id"]]})).await;
    let seen = pairs(&m, "?resource=companies").await; assert!(!seen.is_empty() && !seen.iter().any(|p| both(p).contains(&hidden)), "{seen:?}"); assert!(!m.post("/duplicates/check", json!({"resource": "companies", "data": {"name": "Mine", "website": "mine.example"}})).await.to_string().contains(&hidden));
    sql(&t, &format!("insert into expenses (name, amount, supplier_id, user_id) values ('Taxi', 5, '{f}', '{}')", t.user)).await; says(m.req(Method::POST, "/duplicates/merge", json!({"resource": "companies", "keep": e, "remove": f})).await, StatusCode::FORBIDDEN, "can't see");
    // A document that is not a mere draft can't be sold a different client by hand-picked values either.
    says(t.req(Method::POST, "/duplicates/merge", json!({"resource": "companies", "keep": c, "remove": d, "values": {"nope": 1}})).await, StatusCode::UNPROCESSABLE_ENTITY, "Unknown field");
    let r = t.post("/duplicates/merge", json!({"resource": "companies", "keep": c, "remove": d, "values": {"name": "Held Group", "custom": {}}})).await; assert_eq!(r["record"]["name"], "Held Group");
}

#[tokio::test]
async fn undo_keeps_what_happened_since() {
    let t = boot().await; let (a, b, c) = (add(&t, "companies", json!({"name": "One"})).await, add(&t, "companies", json!({"name": "Two", "phone": "0113 496 0000"})).await, add(&t, "companies", json!({"name": "Three"})).await);
    sql(&t, &format!("insert into documents (kind, currency, status, company_id) values ('invoice', 'EUR', 'draft', '{b}')")).await; let k = add(&t, "contacts", json!({"first_name": "Kim", "company_id": b})).await;
    let merge = async |a: &str, b: &str| t.post("/duplicates/merge", json!({"resource": "companies", "keep": a, "remove": b})).await["merge_id"].as_str().unwrap().to_string();
    let m = merge(&a, &b).await; let n = merge(&c, &a).await; assert_eq!(t.get(&format!("/r/companies/{b}")).await["id"], json!(c), "through both");
    assert_eq!(t.req(Method::POST, &format!("/duplicates/merges/{m}/undo"), json!({})).await.0, StatusCode::CONFLICT, "the later one first"); t.post(&format!("/duplicates/merges/{n}/undo"), json!({})).await;
    // Sent to the kept client since, so it stays theirs. A changed value stays too.
    sql(&t, "update documents set status = 'sent', number = 'I-1'").await; t.patch(&format!("/r/companies/{a}"), json!({"phone": "0113 496 1111"})).await;
    let u = t.post(&format!("/duplicates/merges/{m}/undo"), json!({})).await; assert_eq!((&u["left"], u["note"].as_str().unwrap().contains("stays with the kept record")), (&json!(1), true));
    assert_eq!(one(&t, "select company_id from documents").await["company_id"], json!(a)); assert_eq!((t.get(&format!("/r/companies/{a}")).await["phone"].as_str(), t.get(&format!("/r/contacts/{k}")).await["company_id"].as_str()), (Some("0113 496 1111"), Some(b.as_str())));
    // After a month the way back is gone, and so is the copy it needed.
    let m = merge(&a, &b).await; sql(&t, "update merges set created_at = now() - interval '31 days'").await; let (s, e) = t.req(Method::POST, &format!("/duplicates/merges/{m}/undo"), json!({})).await; assert_eq!(s, StatusCode::CONFLICT); assert!(e.to_string().contains("days old")); scan::run_due(&t.app).await.unwrap(); assert_eq!(one(&t, &format!("select moves, before from merges where id = '{m}'")).await, json!({"moves": [], "before": {}})); assert_eq!(t.get(&format!("/r/companies/{b}")).await["id"], json!(a));
}

#[tokio::test]
async fn certain_ones_merge_together() {
    let t = boot().await; for i in 0..3 { add(&t, "companies", json!({"name": "Harbour Coffee", "website": "harbour.coffee", "phone": if i == 1 { json!("0113 496 0000") } else { json!(null) }})).await; }
    // Alike by name only, and alike but with another tax number: both need a person.
    add(&t, "companies", json!({"name": "Bright Dental"})).await; add(&t, "companies", json!({"name": "Bright Dental"})).await; add(&t, "companies", json!({"name": "Harbour Coffee", "website": "harbour.coffee", "vat_number": "GB123456789"})).await; add(&t, "companies", json!({"name": "Harbour Coffee", "website": "harbour.coffee", "vat_number": "GB999999999"})).await;
    scanned(&t).await; let v = t.post("/duplicates/merge-certain", json!({"resource": "companies"})).await; assert_eq!(v["left"], 0);
    let left = t.get("/r/companies?sort=name").await; let names: Vec<&str> = left["data"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect(); assert_eq!(names, ["Bright Dental", "Bright Dental", "Harbour Coffee", "Harbour Coffee"], "{v}");
    assert!(left["data"].as_array().unwrap().iter().any(|c| c["phone"] == "0113 496 0000"));
}

#[tokio::test]
async fn erasing_a_person_reaches_what_was_merged() {
    let t = boot().await; let (a, b) = (add(&t, "contacts", json!({"first_name": "Ann", "last_name": "Leighton", "email": "ann@x.example"})).await, add(&t, "contacts", json!({"first_name": "Ann", "last_name": "Leighton", "email": "ann@old.example"})).await);
    t.post("/duplicates/merge", json!({"resource": "contacts", "keep": a, "remove": b})).await; let mut x = tx(&t).await; let p = privacy::person::Person::by_email(&mut x, "ann@x.example").await.unwrap(); assert_eq!((p.contacts.len(), p.emails.len()), (2, 2)); drop(x);
    t.post("/privacy/erase", json!({"email": "ann@x.example", "confirm": true})).await; for (n, rows) in dump(&t).await { assert!(!rows.iter().any(|r| r.contains("ann@old.example") || r.contains("Leighton")), "{n}: {rows:?}"); } assert_eq!(one(&t, "select count(*) n from merges where title is not null or moves::text ~ 'old.example'").await["n"], 0);
}

#[tokio::test]
async fn a_waiting_workflow_goes_on_with_the_kept_record() {
    let t = boot().await; let bob = join(&t, "bob@example.com", "manager").await; let co = add(&t, "companies", json!({"name": "Acme"})).await;
    let keep = add(&t, "deals", json!({"name": "Fit-out", "company_id": co})).await;
    let a = t.post("/automations", json!({"name": "Follow up", "kind": "workflow", "draft": {"triggers": [{"type": "record_created", "resource": "deals"}], "flow": [
        {"id": "w", "type": "wait", "mode": "time", "amount": 3, "unit": "days"},
        {"id": "n", "type": "notify", "to": [{"kind": "user", "id": bob.user}], "message": "Call about {record.name}"}]}})).await;
    run(&t).await; let id = a["id"].as_str().unwrap(); t.post(&format!("/automations/{id}/publish"), json!({})).await;
    let gone = add(&t, "deals", json!({"name": "Fit out", "company_id": co})).await; run(&t).await;
    let about = async || kit::one(&t, "select object_id, status from automation_runs where status = 'waiting'").await;
    assert_eq!(about().await["object_id"], json!(gone)); let was = dump(&t).await;
    let merge = async || t.post("/duplicates/merge", json!({"resource": "deals", "keep": keep, "remove": gone})).await;
    let m = merge().await; assert_eq!(about().await["object_id"], json!(keep));
    // Runs are numbered, not named by a uuid: undoing has to find them all the same.
    assert_eq!(t.post(&format!("/duplicates/merges/{}/undo", m["merge_id"].as_str().unwrap()), json!({})).await["left"], 0); assert_eq!(differs(&was, &dump(&t).await), Vec::<String>::new());
    merge().await; sql(&t, "update automation_run_steps set detail = detail || '{\"until\": \"2020-01-01T00:00:00Z\"}' where status = 'waiting'").await; sql(&t, "update automation_runs set wake_at = now() - interval '1 second' where status = 'waiting'").await; run(&t).await;
    let n = bob.get("/notifications").await; assert!(n["data"].as_array().unwrap().iter().any(|n| n["title"] == "Call about Fit-out" && n["object_id"] == json!(keep)), "{n}");
}
