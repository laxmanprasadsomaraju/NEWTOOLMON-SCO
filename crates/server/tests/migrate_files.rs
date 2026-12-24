//! File imports through the real router: parse → suggest → run → re-run → rollback.
mod common; mod kit;
use axum::{body::Body, http::{Request, StatusCode}};
use common::{T, boot, enc};
use serde_json::{Value, json};
use tower::ServiceExt;

pub async fn upload(t: &T, name: &str, bytes: &[u8], source: Option<&str>) -> (StatusCode, Value) {
    let mut b = Vec::new();
    if let Some(s) = source { b.extend_from_slice(format!("--X\r\nContent-Disposition: form-data; name=\"source\"\r\n\r\n{s}\r\n").as_bytes()); }
    b.extend_from_slice(format!("--X\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes()); b.extend_from_slice(bytes); b.extend_from_slice(b"\r\n--X--\r\n");
    let req = Request::post("/api/v1/import/analyze").header("cookie", &t.cookie).header("x-keystead", "1").header("content-type", "multipart/form-data; boundary=X").body(Body::from(b)).unwrap();
    let res = t.router.clone().oneshot(req).await.unwrap(); let s = res.status();
    (s, serde_json::from_slice(&axum::body::to_bytes(res.into_body(), 1 << 26).await.unwrap()).unwrap_or(Value::Null))
}
async fn analyze(t: &T, name: &str, bytes: &[u8], source: Option<&str>) -> Value { let (s, v) = upload(t, name, bytes, source).await; assert_eq!(s, 200, "{v}"); assert_eq!(v["status"], "draft", "{v}"); v }
async fn run(t: &T, job: &Value, mapping: Value) -> Value {
    let id = job["job_id"].as_str().unwrap(); t.post(&format!("/import/{id}/run"), json!({"mapping": mapping})).await;
    for _ in 0..1200 { let j = t.get(&format!("/import/{id}")).await; if j["status"] != "running" { assert_eq!(j["status"], "done", "{j}"); return j; } tokio::time::sleep(std::time::Duration::from_millis(50)).await; }
    panic!("import never finished")
}
async fn sql(t: &T, q: &str) -> Value {
    let mut tx = keystead_server::ctx::Tx::begin(&t.app.pool, keystead_server::ctx::Who::system(t.org.parse().unwrap(), "system")).await.unwrap();
    sqlx::query_scalar(&format!("select coalesce(jsonb_agg(x), '[]') from ({q}) x")).fetch_one(&mut *tx.c).await.unwrap()
}
fn col<'a>(v: &'a Value, table: usize, name: &str) -> &'a Value { v["tables"][table]["columns"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no column {name} in {v}")) }

const TASKS: &str = "Task,Status,Owner,Due date,Budget,Tags,Done,Section\n\
    Write brief,In progress,owner@example.com,31/01/2026,\"€1,200.50\",\"a, b\",no,Plan\n\
    Ship it,Done,nobody@example.com,2026-02-28,€300.00,b,yes,Build\n\
    ,,,,,,,\n\
    Review,In progress,,15/03/2026,oops,,no,Build\n\
    Plan,Done,,01/04/2026,€5.00,a,no,Plan\n";

#[tokio::test]
async fn csv_becomes_a_typed_board_reruns_cleanly_and_rolls_back() {
    let t = boot().await;
    let j = analyze(&t, "Launch.csv", TASKS.as_bytes(), None).await;
    assert_eq!(j["tables"][0]["name"], "Launch"); assert_eq!(j["tables"][0]["rows"], 4); assert_eq!(j["tables"][0]["suggested_target"], "board");
    for (c, ty, to) in [("Task", "text", "name"), ("Status", "status", "new"), ("Owner", "people", "new"), ("Due date", "date", "new"), ("Done", "checkbox", "new"), ("Section", "", "group")] { let c = col(&j, 0, c); if !ty.is_empty() { assert_eq!(c["suggested_type"], ty, "{c}"); } assert_eq!(c["suggested_target"], to, "{c}"); }
    let m = json!({"tables": {"Launch": {"target": "board", "columns": {"Budget": {"target": "new", "type": "number"}, "Tags": {"target": "new", "type": "tags"}}}}});
    let d = run(&t, &j, m.clone()).await;
    assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(4), &json!(0)), "{d}");
    let warned: Vec<&str> = d["errors"].as_array().unwrap().iter().filter_map(|e| e["column"].as_str()).collect(); assert!(warned.contains(&"Budget") && warned.contains(&"Owner"), "{d}");
    let items = sql(&t, "select i.name, i.cells, g.name as grp from items i join groups g on g.id = i.group_id where i.deleted_at is null order by i.seq").await;
    assert_eq!(items[0]["cells"]["due_date"], json!({"date": "2026-01-31"})); assert_eq!(items[0]["cells"]["budget"], 1200.5); assert_eq!(items[0]["cells"]["owner"], json!([{"id": t.user, "kind": "user"}])); assert_eq!(items[0]["cells"]["tags"].as_array().unwrap().len(), 2);
    assert_eq!(items[1]["grp"], "Build"); assert_eq!(items[1]["cells"]["done"], true); assert!(items[2]["cells"]["budget"].is_null());
    let status = sql(&t, "select settings from columns where key = 'status'").await; let opts = status[0]["settings"]["options"].as_array().unwrap(); assert_eq!(opts.len(), 2); assert!(opts.iter().any(|o| o["label"] == "Done" && o["done"] == true));

    // The same file again changes nothing; an edited one updates in place.
    let again = run(&t, &analyze(&t, "Launch.csv", TASKS.as_bytes(), None).await, m.clone()).await; assert_eq!((&again["stats"]["created"], &again["stats"]["updated"], &again["stats"]["skipped"]), (&json!(0), &json!(0), &json!(4)), "{again}");
    let edited = run(&t, &analyze(&t, "Launch.csv", TASKS.replace("31/01/2026", "02/02/2026").as_bytes(), None).await, m).await; assert_eq!((&edited["stats"]["updated"], &edited["stats"]["created"]), (&json!(1), &json!(0)), "{edited}");
    assert_eq!(sql(&t, "select id from boards").await.as_array().unwrap().len(), 1);

    let id = d["id"].as_str().unwrap(); let r = t.post(&format!("/import/{id}/rollback"), json!({})).await;
    assert_eq!((&r["deleted"]["item"], &r["deleted"]["board"], &r["kept"]), (&json!(4), &json!(1), &json!(0)), "{r}");
    assert_eq!(sql(&t, "select id from items where deleted_at is null").await, json!([])); assert_eq!(sql(&t, "select 1 from external_ids").await, json!([]));
    let (s, _) = t.req(axum::http::Method::POST, &format!("/import/{id}/rollback"), json!({})).await; assert_eq!(s, 409);
}

#[tokio::test]
async fn rollback_keeps_what_others_added() {
    let t = boot().await;
    let d = run(&t, &analyze(&t, "x.csv", b"Name,Note\nOne,hello there\nTwo,bye now\n", None).await, json!({})).await;
    let mut tx = keystead_server::ctx::Tx::begin(&t.app.pool, keystead_server::ctx::Who { org: t.org.parse().unwrap(), user: Some(t.user.parse().unwrap()), role: "owner".into(), grants: vec![], source: "user", depth: 0, system: false, reach: Default::default(), agent: None }).await.unwrap();
    sqlx::query("insert into items (board_id, name, parent_id) select board_id, 'Mine', id from items where name = 'One'").execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap();
    let r = t.post(&format!("/import/{}/rollback", d["id"].as_str().unwrap()), json!({})).await;
    assert_eq!(r["deleted"]["item"], 1, "{r}"); assert!(r["deleted"]["board"].is_null());
    assert_eq!(sql(&t, "select name from items where deleted_at is null order by name").await, json!([{"name": "Mine"}, {"name": "One"}]));
}

#[tokio::test]
async fn records_link_to_each_other_and_fill_custom_fields() {
    let t = boot().await;
    let people = "First name;Last name;Email;Company;Shoe size\nAda;Lovelace;ada@x.io;Analytical;38\nAlan;Turing;alan@x.io;Bletchley;43\nGrace;Hopper;;Analytical;40\n";
    let j = analyze(&t, "people.csv", people.as_bytes(), None).await; assert_eq!(j["tables"][0]["suggested_target"], "contacts"); assert_eq!(col(&j, 0, "Company")["suggested_target"], "company_id");
    let d = run(&t, &j, json!({})).await; assert_eq!(d["stats"]["created"], 3, "{d}");
    let rows = t.get("/r/contacts?sort=first_name").await; assert_eq!(rows["data"][0]["_labels"]["company_id"], "Analytical"); assert_eq!(rows["data"][0]["custom"]["shoe_size"], 38);
    assert_eq!(t.get("/r/companies").await["total"], 2);
    // The full list later fills in the companies the contacts created rather than adding twins.
    let d = run(&t, &analyze(&t, "companies.csv", b"Company name,Website,VAT number,Industry\nAnalytical,https://a.io,GB1,Computing\nNew Co,https://n.io,GB2,Retail\n", None).await, json!({})).await;
    assert_eq!((&d["stats"]["created"], &d["stats"]["updated"]), (&json!(1), &json!(1)), "{d}"); assert_eq!(t.get("/r/companies").await["total"], 3);

    // Hand-made records are only touched when asked.
    t.post("/r/companies", json!({"name": "Old Friend"})).await;
    let j = analyze(&t, "c2.csv", b"Company name,Website\nold friend,https://o.io\n", None).await;
    let d = run(&t, &j, json!({"tables": {"c2": {"target": "companies", "match_by": "name"}}})).await; assert_eq!(d["stats"]["updated"], 1, "{d}");
    t.post(&format!("/import/{}/rollback", d["id"].as_str().unwrap()), json!({})).await; assert_eq!(t.get("/r/companies").await["total"], 4);
}

#[tokio::test]
async fn invoices_with_lines_and_time_in_hours() {
    let t = boot().await;
    let inv = "Invoice number,Client,Invoice date,Item,Quantity,Unit price,VAT rate\nINV-1,Acme,2026-01-05,Design,2,\"1,000.00\",20%\n,,,Build,1,500,20%\nINV-2,Beta,2026-01-06,Audit,1,99.5,0\n";
    let j = analyze(&t, "Invoices.csv", inv.as_bytes(), None).await; assert_eq!(j["tables"][0]["suggested_target"], "documents", "{j}"); assert_eq!(col(&j, 0, "Quantity")["suggested_target"], "line:quantity");
    let d = run(&t, &j, json!({})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(2), &json!(0)), "{d}");
    let docs = t.get("/r/documents?sort=number").await; assert_eq!(docs["data"][0]["kind"], "invoice"); let id = docs["data"][0]["id"].as_str().unwrap();
    let lines = t.get(&format!("/r/document_lines?sort=position&filter={}", enc(json!({"field": "document_id", "op": "eq", "value": id})))).await; assert_eq!(lines["total"], 2); assert_eq!(lines["data"][0]["unit_price"], 1000.0); assert_eq!(lines["data"][0]["tax_rate"], 20.0);
    run(&t, &analyze(&t, "Invoices.csv", inv.as_bytes(), None).await, json!({})).await; assert_eq!(t.get("/r/document_lines").await["total"], 3);

    let time = "User,Date,Hours,Description,Billable\nowner@example.com,2026-01-05,1.5,Work,yes\nowner@example.com,2026-01-06,0:45,Call,no\nghost@example.com,2026-01-06,2,Haunting,no\n";
    let j = analyze(&t, "time.csv", time.as_bytes(), None).await; assert_eq!(j["tables"][0]["suggested_target"], "time_entries", "{j}");
    // Someone else's hours must never be credited to whoever runs the import.
    let d = run(&t, &j, json!({})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(2), &json!(1)), "{d}"); assert_eq!(d["errors"][0]["row"], 3);
    let mins = sql(&t, "select minutes from time_entries order by date").await; assert_eq!(mins, json!([{"minutes": 90}, {"minutes": 45}]));
    let d = run(&t, &d, json!({"people": {"ghost@example.com": t.user}})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["skipped"]), (&json!(1), &json!(2)), "{d}");
}

fn workbook(f: impl FnOnce(&mut rust_xlsxwriter::Workbook)) -> Vec<u8> { let mut w = rust_xlsxwriter::Workbook::new(); f(&mut w); w.save_to_buffer().unwrap() }

#[tokio::test]
async fn board_export_workbook_keeps_groups_and_subitems() {
    let t = boot().await;
    let b = workbook(|w| {
        let s = w.add_worksheet(); let date = rust_xlsxwriter::Format::new().set_num_format("yyyy-mm-dd");
        let rows: &[(u32, &[&str])] = &[(0, &["Website"]), (2, &["To-Do"]), (3, &["Name", "Subitems", "Person", "Status", "Date", "Numbers"]), (4, &["Home page", "Hero, Footer", "owner@example.com", "Working on it"]), (5, &["Subitems", "Name", "Owner", "Status"]), (6, &["", "Hero", "", "Done"]), (7, &["", "Footer", "", "Stuck"]), (8, &["About", "", "", "Done"]), (9, &["", "", "", "", "", "12"]), (11, &["Completed"]), (12, &["Name", "Subitems", "Person", "Status", "Date", "Numbers"]), (13, &["Domain", "", "", "Done"])];
        for (r, cells) in rows { for (c, v) in cells.iter().enumerate() { if !v.is_empty() { s.write(*r, c as u16, *v).unwrap(); } } }
        s.write_with_format(4, 4, rust_xlsxwriter::ExcelDateTime::from_ymd(2026, 3, 9).unwrap(), &date).unwrap(); s.write(4, 5, 12.5).unwrap();
    });
    let j = analyze(&t, "Website_1700000.xlsx", &b, Some("monday_excel")).await; assert_eq!((&j["tables"][0]["name"], &j["tables"][0]["rows"], &j["source"]), (&json!("Website"), &json!(5), &json!("monday")), "{j}");
    let d = run(&t, &j, json!({})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["warnings"]), (&json!(5), &json!(0)), "{d}");
    let v = sql(&t, "select i.name, p.name as parent, g.name as grp, i.cells from items i left join items p on p.id = i.parent_id left join groups g on g.id = i.group_id order by i.seq").await;
    assert_eq!(v[0]["cells"]["date"]["date"], "2026-03-09"); assert_eq!(v[0]["cells"]["numbers"], 12.5); assert_eq!(v[1]["parent"], "Home page"); assert_eq!(v[3]["grp"], "To-Do"); assert_eq!(v[4]["grp"], "Completed"); assert!(v[2]["cells"]["status"].is_string());
    let again = run(&t, &analyze(&t, "Website_1800000.xlsx", &b, None).await, json!({})).await; assert_eq!((&again["stats"]["created"], &again["stats"]["skipped"]), (&json!(0), &json!(5)), "{again}");
}

#[tokio::test]
async fn issue_tracker_and_task_list_exports() {
    let t = boot().await;
    let jira = "Summary,Issue key,Issue id,Parent id,Issue Type,Status,Assignee,Labels,Labels,Due date,Comment,Comment\n\
        Child,P-2,102,101,Sub-task,To Do,,x,y,,,\nEpic,P-1,101,,Epic,In Progress,Owner,x,,12/Feb/26 10:30 AM,05/Jan/26 9:00 AM;5b10a;First; with semicolon,06/Jan/26 9:00 AM;5b10a;Second\n";
    let j = analyze(&t, "jira.csv", jira.as_bytes(), None).await; assert_eq!(j["source"], "jira");
    let d = run(&t, &j, json!({})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(2), &json!(0)), "{d}");
    // The child came first in the file and still finds its parent.
    let v = sql(&t, "select i.name, p.name as parent, i.cells from items i left join items p on p.id = i.parent_id order by i.name").await; assert_eq!(v[0]["parent"], "Epic"); assert_eq!(v[0]["cells"]["labels"].as_array().unwrap().len(), 2); assert_eq!(v[1]["cells"]["due_date"]["date"], "2026-02-12", "{v}");
    let c = sql(&t, "select body_text, created_at::date as day from updates order by created_at").await; assert_eq!(c.as_array().unwrap().len(), 2); assert!(c[0]["body_text"].as_str().unwrap().ends_with("First; with semicolon")); assert_eq!(c[0]["day"], "2026-01-05");

    let asana = "Task ID,Created At,Completed At,Name,Section/Column,Assignee,Assignee Email,Start Date,Due Date,Tags,Notes,Projects,Parent task\n1,2026-01-01,,Plan,Todo,Owner,owner@example.com,,2026-02-01,red,\"Line one\nLine two\",P,\n2,2026-01-01,,Sub,,,,,,,,,Plan\n";
    let j = analyze(&t, "asana.csv", asana.as_bytes(), Some("asana_file")).await; let d = run(&t, &j, json!({})).await; assert_eq!(d["stats"]["created"], 2, "{d}");
    let v = sql(&t, "select i.name, i.description, p.name as parent from items i left join items p on p.id = i.parent_id where i.name in ('Plan','Sub') order by i.name").await; assert_eq!(v[1]["parent"], "Plan"); assert_eq!(v[0]["description"]["content"].as_array().unwrap().len(), 2);

    let notion = "\u{feff}Name,Status,Related\nPage,Open,Other (https://www.notion.so/other-1) \nNext,Closed,\n";
    let d = run(&t, &analyze(&t, "n.csv", notion.as_bytes(), Some("notion")).await, json!({"tables": {"n": {"columns": {"Related": {"target": "new", "type": "text"}}}}})).await; assert_eq!(d["stats"]["created"], 2, "{d}");
    assert_eq!(sql(&t, "select cells->>'related' as r from items where name = 'Page'").await[0]["r"], "Other");
}

#[tokio::test]
async fn card_board_json() {
    let t = boot().await;
    let b = json!({"id": "b1", "name": "Roadmap", "lists": [{"id": "l2", "name": "Doing", "pos": 2, "closed": false}, {"id": "l1", "name": "Ideas", "pos": 1, "closed": false}], "labels": [{"id": "x", "name": "Bug", "color": "red_dark"}], "members": [{"id": "m1", "fullName": "Owner"}],
        "customFields": [{"id": "f1", "name": "Effort", "type": "number"}, {"id": "f2", "name": "Size", "type": "list", "options": [{"id": "o1", "value": {"text": "Large"}}]}],
        "cards": [{"id": "c1", "name": "Login", "desc": "Do it", "idList": "l1", "pos": 1, "closed": false, "idMembers": ["m1"], "labels": [{"name": "Bug", "color": "red_dark"}], "due": "2026-05-01T12:00:00.000Z", "dueComplete": true, "shortUrl": "https://trello.com/c/x", "customFieldItems": [{"idCustomField": "f1", "value": {"number": "3"}}, {"idCustomField": "f2", "idValue": "o1", "value": null}]}, {"id": "c2", "name": "Gone", "idList": "l1", "closed": true}],
        "checklists": [{"id": "k", "idCard": "c1", "checkItems": [{"id": "i1", "name": "Form", "state": "complete"}]}],
        "actions": [{"id": "a1", "type": "commentCard", "date": "2026-01-02T03:04:05.000Z", "data": {"text": "Nice", "card": {"id": "c1"}}, "memberCreator": {"fullName": "Former Colleague"}}]});
    let j = analyze(&t, "board.json", b.to_string().as_bytes(), None).await; assert_eq!((&j["source"], &j["tables"][0]["rows"]), (&json!("trello"), &json!(2)), "{j}");
    let d = run(&t, &j, json!({})).await; assert_eq!((&d["stats"]["created"], &d["stats"]["failed"]), (&json!(2), &json!(0)), "{d}");
    let v = sql(&t, "select i.name, i.cells, g.name as grp from items i left join groups g on g.id = i.group_id order by i.seq").await; assert_eq!(v[0]["grp"], "Ideas"); assert_eq!(v[0]["cells"]["effort"], 3); assert_eq!(v[0]["cells"]["done"], true); assert_eq!(v[1]["cells"]["done"], true, "{v}");
    assert_eq!(sql(&t, "select name from groups order by position").await, json!([{"name": "Ideas"}, {"name": "Doing"}]));
    assert_eq!(sql(&t, "select body_text from updates").await[0]["body_text"], "Former Colleague wrote:\nNice");
}

#[tokio::test]
async fn existing_board_adds_options_and_resolves_relations_by_name() {
    let t = boot().await;
    run(&t, &analyze(&t, "clients.csv", b"Name,Region\nAcme,North\nBeta,South\n", None).await, json!({})).await;
    run(&t, &analyze(&t, "work.csv", b"Name,Status\nFirst,Open\nSecond,Open\n", None).await, json!({"tables": {"work": {"columns": {"Status": {"target": "new", "type": "status"}}}}})).await;
    let id = |v: Value| v[0]["id"].as_str().unwrap().to_string(); let clients = id(sql(&t, "select id from boards where name = 'clients'").await); let work = id(sql(&t, "select id from boards where name = 'work'").await);
    sql(&t, "select 1 as x").await; let mut tx = keystead_server::ctx::Tx::begin(&t.app.pool, keystead_server::ctx::Who::system(t.org.parse().unwrap(), "system")).await.unwrap();
    sqlx::query("insert into columns (board_id, key, name, type, settings) values ($1::uuid, 'client', 'Client', 'relation', jsonb_build_object('board_ids', jsonb_build_array($2)))").bind(&work).bind(&clients).execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap();
    let j = analyze(&t, "more.csv", b"Task,State,Client\nThird,Closed,\"Beta, Missing\"\n", None).await;
    let s = t.post(&format!("/import/{}/suggest", j["job_id"].as_str().unwrap()), json!({"table": "more", "target": "board", "board_id": work})).await; assert_eq!(s["columns"]["Client"]["target"], "client", "{s}");
    let d = run(&t, &j, json!({"tables": {"more": {"target": "board", "board_id": work, "columns": {"State": "status"}}}})).await; assert_eq!(d["stats"]["created"], 1, "{d}");
    assert!(d["errors"].to_string().contains("Missing"), "{d}");
    let v = sql(&t, "select cells from items where name = 'Third'").await; assert_eq!(v[0]["cells"]["client"].as_array().unwrap().len(), 1);
    assert_eq!(sql(&t, "select jsonb_array_length(settings->'options') as n from columns where key = 'status'").await[0]["n"], 2);
}

#[tokio::test]
async fn hostile_and_broken_files_are_refused_politely() {
    let t = boot().await;
    for (name, bytes, says) in [("a.csv", &b""[..], "empty"), ("a.xls", &[0xD0, 0xCF, 0x11, 0xE0, 1, 2][..], ".xlsx"), ("a.xlsx", b"PK\x03\x04nonsense", "readable"), ("a.json", b"{\"a\":", "JSON"), ("a.json", b"[1,2]", "records"), ("h.csv", b"Name,Status\n", "rows"), ("b.json", br#"{"source":"x","records":[{"type":"company"}]}"#, "bundle")] {
        let (s, v) = upload(&t, name, bytes, None).await; assert!(s.is_client_error(), "{name} {s} {v}"); assert!(v["error"]["message"].as_str().unwrap().contains(says), "{name}: {v}");
    }
    // 400 MB of zeros in a 400 kB file.
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![])); z.start_file("xl/workbook.xml", zip::write::SimpleFileOptions::default()).unwrap(); let zeros = vec![0u8; 1 << 20]; for _ in 0..400 { std::io::Write::write_all(&mut z, &zeros).unwrap(); }
    let (s, v) = upload(&t, "bomb.xlsx", &z.finish().unwrap().into_inner(), None).await; assert_eq!(s, 400); assert!(v["error"]["message"].as_str().unwrap().contains("too large"), "{v}");
    let wide = vec!["x"; 600].join(","); assert_eq!(upload(&t, "w.csv", format!("{wide}\n{wide}\n").as_bytes(), None).await.0, 400);
    // Windows-1252 and UTF-16 are read, NUL doesn't break storage.
    let d = run(&t, &analyze(&t, "l.csv", b"Name;Ort\nCaf\xe9;K\xf6ln\nB\0ar;Ulm\n", None).await, json!({})).await; assert_eq!(d["stats"]["created"], 2, "{d}"); assert_eq!(sql(&t, "select name from items order by seq").await[0]["name"], "Café");
    let u: Vec<u8> = [0xFF, 0xFE].into_iter().chain("Name\tNr\nÅse\t1\n".encode_utf16().flat_map(u16::to_le_bytes)).collect(); assert_eq!(analyze(&t, "u.txt", &u, None).await["tables"][0]["columns"][0]["sample"][0], "Åse");
}

#[tokio::test]
async fn bad_mappings_and_other_peoples_jobs() {
    let mut t = boot().await; let j = analyze(&t, "x.csv", b"Name,Email\nA,a@x.io\n", None).await; let id = j["job_id"].as_str().unwrap().to_string();
    for m in [json!({"tables": {"nope": {}}}), json!({"tables": {"x": {"columns": {"Zip": "new"}}}}), json!({"tables": {"x": {"columns": {"Name": "skip"}}}}), json!({"tables": {"x": {"columns": {"Email": {"target": "new", "type": "formula"}}}}}), json!({"tables": {"x": {"target": "contacts", "columns": {"Name": "nope"}}}}), json!({"tables": {"x": {"target": "deals", "columns": {"Name": "name", "Email": "name"}}}}), json!({"tables": {"x": {"board_id": uuid::Uuid::new_v4()}}})] {
        let (s, v) = t.req(axum::http::Method::POST, &format!("/import/{id}/run"), json!({"mapping": m})).await; assert_eq!(s, 422, "{m} {v}"); assert!(v["error"]["field"].is_string());
    }
    let (s, _) = t.req(axum::http::Method::POST, &format!("/import/{id}/run"), json!({"mapping": {"tables": {"x": {"target": "skip"}}}})).await; assert_eq!(s, 400);
    t.signup("other@example.com", "Rival").await;
    for (m, p) in [("GET", format!("/import/{id}")), ("POST", format!("/import/{id}/run")), ("POST", format!("/import/{id}/rollback"))] { let (s, _) = t.req(m.parse().unwrap(), &p, if m == "POST" { json!({}) } else { Value::Null }).await; assert_eq!(s, 404); }
    assert_eq!(t.get("/import").await["total"], 0);
}

#[tokio::test]
async fn bundle_links_in_any_order_and_repeats_without_duplicates() {
    let t = boot().await;
    let r = |ty: &str, id: &str, data: Value, refs: Value| json!({"type": ty, "external_id": id, "data": data, "refs": refs});
    let on = |ty: &str, id: &str| json!({"type": ty, "external_id": id});
    let b = json!({"source": "legacy", "records": [
        r("comment", "k1", json!({"text": "Looks good", "author": "owner@example.com", "created_at": "2026-01-02T03:04:05Z"}), json!({"on": on("item", "i1")})),
        r("item", "i2", json!({"name": "Child"}), json!({"board_id": on("board", "b"), "parent_id": on("item", "i1")})),
        r("item", "i1", json!({"name": "Parent", "description": "Two\nlines", "cells": {"Stage": "Open", "Who": ["owner@example.com"], "when": "2026-03-01"}}), json!({"board_id": on("board", "b"), "group_id": on("group", "g"), "cells.client": on("company", "c")})),
        r("column", "col1", json!({"name": "Stage", "type": "status", "settings": {"options": ["Open", "Closed"]}}), json!({"board_id": on("board", "b")})), r("column", "col2", json!({"name": "Who", "type": "people"}), json!({"board_id": on("board", "b")})), r("column", "col3", json!({"name": "When", "type": "date"}), json!({"board_id": on("board", "b")})), r("column", "col4", json!({"name": "Client", "type": "record", "settings": {"resource": "companies"}}), json!({"board_id": on("board", "b")})),
        r("group", "g", json!({"name": "Backlog"}), json!({"board_id": on("board", "b")})), r("board", "b", json!({"name": "Legacy"}), json!({"workspace_id": on("workspace", "w")})), r("workspace", "w", json!({"name": "Old system"}), json!({})),
        r("contact", "p", json!({"first_name": "Ada", "owner_id": "owner@example.com"}), json!({"company_id": on("company", "c")})),
        // A pair that refer to each other.
        r("company", "c", json!({"name": "Acme"}), json!({"parent_id": on("company", "h")})), r("company", "h", json!({"name": "Holding"}), json!({"parent_id": on("company", "c")})),
        r("deal", "bad", json!({"name": "X", "value": "lots"}), json!({})), r("deal", "lost", json!({"name": "Y"}), json!({"company_id": on("company", "nowhere")}))
    ]});
    let mut dry = b.clone(); dry["dry_run"] = true.into(); let v = t.post("/import/bundle", dry).await; assert_eq!(v["created"], 14, "{v}"); assert_eq!(t.get("/r/companies").await["total"], 0);
    let v = t.post("/import/bundle", b.clone()).await; assert_eq!((&v["created"], &v["failed"]), (&json!(14), &json!(1)), "{v}");
    let e = v["errors"].as_array().unwrap(); assert_eq!((&e[0]["external_id"], &e[0]["field"]), (&json!("bad"), &json!("value"))); assert_eq!((&e[1]["severity"], &e[1]["external_id"]), (&json!("warning"), &json!("lost")));
    let cs = t.get("/r/companies?sort=name").await; assert_eq!(cs["data"][0]["_labels"]["parent_id"], "Holding"); assert_eq!(cs["data"][1]["_labels"]["parent_id"], "Acme");
    let i = sql(&t, "select i.name, i.cells, p.name as parent from items i left join items p on p.id = i.parent_id order by i.name").await; assert_eq!(i[0]["parent"], "Parent"); assert_eq!(i[1]["cells"]["when"], json!({"date": "2026-03-01"})); assert_eq!(i[1]["cells"]["client"][0], cs["data"][0]["id"]); assert_eq!(sql(&t, "select created_at from updates").await[0]["created_at"], "2026-01-02T03:04:05+00:00");
    let v = t.post("/import/bundle", b).await; assert_eq!((&v["created"], &v["updated"], &v["unchanged"]), (&json!(0), &json!(0), &json!(14)), "{v}");
}

/// The example people copy from the documentation has to work as printed.
#[tokio::test]
async fn documented_bundle_works() {
    let t = boot().await; let doc = include_str!("../../../docs/MIGRATING.md"); let b: Value = serde_json::from_str(doc.split("```json").nth(1).unwrap().split("```").next().unwrap()).unwrap();
    let v = t.post("/import/bundle", b).await; assert_eq!((&v["created"], &v["errors"]), (&json!(10), &json!([])), "{v}");
}

#[tokio::test]
async fn only_admins_import_comments_in_a_colleagues_name() {
    let t = boot().await; let ws = t.get("/r/workspaces").await["data"][0]["id"].clone();
    let ann = kit::join(&t, "ann@example.com", "member").await;
    for (n, who, own) in [(1, &ann, false), (2, &t, true)] {
        let jira = format!("Summary,Issue key,Issue id,Issue Type,Status,Comment\nTask,A-{n},{n},Task,To Do,01/Jan/26 9:00 AM;owner@example.com;I resign\n");
        let j = analyze(who, "jira.csv", jira.as_bytes(), Some("jira")).await; let mut m = j["mapping"].clone(); if m["workspace_id"].is_null() { m["workspace_id"] = ws.clone(); } run(who, &j, m).await;
        let c = sql(&t, "select created_by, body_text from updates order by updates.created_at, updates.id").await; let mine: Vec<&Value> = c.as_array().unwrap().iter().filter(|c| c["body_text"].as_str().unwrap().contains("I resign")).collect(); assert!(!mine.is_empty(), "{c}");
        if own { assert!(mine.iter().any(|c| c["created_by"] == json!(t.user) && c["body_text"] == "I resign"), "{c}"); } else { assert!(mine.iter().all(|c| c["created_by"] == json!(ann.user) && c["body_text"].as_str().unwrap().contains("wrote:")), "{c}"); }
    }
}
