mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use common::boot;
use serde_json::{Value, json};

#[tokio::test]
async fn tasks_are_counted_across_boards_the_reader_can_open() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let opts = |d: &str| json!({"options": [{"id": "a", "label": "To do"}, {"id": "b", "label": d, "done": true}]});
    let one = t.board("Work", &[("state", "status", opts("It's done")), ("who", "people", json!({})), ("due", "date", json!({}))], &[("Late", json!({"state": "a", "who": [{"type": "user", "id": m.user}], "due": {"date": "2020-01-02"}})), ("Finished", json!({"state": "b", "due": {"date": "2020-01-02"}}))]).await;
    t.board("More", &[("st", "status", opts("Live")), ("people", "people", json!({}))], &[("Open", json!({"st": "a", "people": [{"type": "user", "id": m.user}]}))]).await;
    let q = async |c: &common::T, g: &str, f: Value| c.post("/query", json!({"source": "tasks", "measure": {"agg": "count"}, "group_by": [g], "filter": f})).await["rows"].clone();
    let v = q(&t, "assignee", json!({"field": "done", "op": "eq", "value": false})).await; assert_eq!((v.as_array().unwrap().len(), &v[0]["assignee"], &v[0]["value"]), (1, &json!(m.user), &json!(2)));
    assert_eq!(q(&t, "status", json!({"field": "done", "op": "eq", "value": true})).await, json!([{"status": "It's done", "value": 1}]));
    let late = q(&t, "board_id", json!({"field": "overdue", "op": "eq", "value": true})).await; assert_eq!((&late[0]["board_id_label"], &late[0]["value"]), (&json!("Work"), &json!(1)));
    t.sql(&format!("update boards set visibility = 'private' where id = '{one}'")).await; assert_eq!(q(&m, "done", json!({})).await, json!([{"done": false, "done_label": "No", "value": 1}]));
}

#[tokio::test]
async fn reports_are_kept_shared_and_mailed_with_the_readers_rights() {
    let t = boot().await; let m = t.member("mia", "member", &["crm:read"]).await; t.post("/r/companies", json!({"name": "Acme <b>", "kind": "client"})).await;
    let s = json!({"query": {"source": "companies", "measure": {"agg": "count"}, "group_by": [{"field": "name"}]}}); let r = t.post("/r/saved_reports", json!({"name": "Clients", "type": "bar", "settings": s})).await; let id = r["id"].as_str().unwrap(); let at = format!("/r/saved_reports/{id}");
    assert_eq!(r["visibility"], "private"); m.fails(Method::GET, &at, Value::Null, 404).await; m.fails(Method::GET, &format!("/saved_reports/{id}/run"), Value::Null, 404).await;
    assert_eq!(t.get(&format!("/saved_reports/{id}/run")).await["rows"][0]["value"], 1);
    t.fails(Method::PATCH, &at, json!({"every": "week"}), 422).await; t.fails(Method::PATCH, &at, json!({"recipients": ["0b7c1f3e-6a51-4a55-9a53-0d3f7b2f1c11"]}), 422).await; t.fails(Method::PATCH, &at, json!({"settings": {"query": {"source": 5}}}), 400).await;
    // A private report reaches only its maker, whoever is on the list.
    t.patch(&at, json!({"every": "week", "recipients": [t.user, m.user]})).await; let late = "update saved_reports set next_send = current_date - 1"; t.sql(late).await;
    let due = async || keystead_server::insight::saved::run_due(&t.app).await.unwrap(); assert_eq!((due().await, due().await), (1, 0), "once, not every minute");
    t.patch(&at, json!({"visibility": "main"})).await; t.sql(late).await; assert_eq!(due().await, 2);
    t.sql("do $$ begin if (select count(*) from email_outbox where body_html like '%Acme &lt;b&gt;%' and body_text like '%/reports/saved/%') <> 3 then raise exception 'mail'; end if; end $$").await;
    // Someone without access to money doesn't get figures about money.
    t.patch(&at, json!({"every": "never"})).await; let f = t.post("/r/saved_reports", json!({"name": "Cash", "type": "report", "visibility": "main", "settings": {"report": {"name": "cash-flow"}}, "every": "day", "recipients": [m.user]})).await; t.sql("update saved_reports set next_send = current_date - 1 where every <> 'never'").await; assert_eq!(due().await, 0);
    let run = format!("/saved_reports/{}/run", f["id"].as_str().unwrap()); m.fails(Method::GET, &run, Value::Null, 403).await; assert!(t.get(&run).await["columns"].is_array());
}
