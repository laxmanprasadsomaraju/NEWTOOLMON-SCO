//! Meetings: what they are about, series, guests, private ones, rooms that can't be used twice.
mod common;
#[path = "common/biz.rs"] mod biz;
use axum::http::Method;
use biz::id;
use common::{T, boot};
use serde_json::{Value, json};

async fn mails(t: &T, to: &str) -> Vec<(String, String)> { let mut tx = t.system().await; sqlx::query_as("select subject, body_text from email_outbox where to_email = $1 order by created_at, subject").bind(to).fetch_all(&mut *tx.c).await.unwrap() }
fn data(v: &Value) -> &Vec<Value> { v["data"].as_array().unwrap() }

#[tokio::test]
async fn a_meeting_knows_what_it_is_about_and_so_does_the_time_logged_for_it() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let c = t.post("/r/companies", json!({"name": "Harbour"})).await; let p = t.post("/r/projects", json!({"name": "Site", "company_id": c["id"]})).await; let other = t.post("/r/projects", json!({"name": "Shop"})).await;
    let ph = t.post("/r/project_phases", json!({"project_id": other["id"], "name": "Build"})).await; let w = t.post("/r/work_types", json!({"name": "Advice"})).await; let day = t.today().await - chrono::Days::new(1);
    let a = t.post("/r/activities", json!({"kind": "meeting", "subject": "Review", "starts_at": format!("{day}T00:10:00Z"), "ends_at": format!("{day}T00:40:00Z"), "owner_id": m.user, "project_id": p["id"], "work_type_id": w["id"], "billable": false, "place": "Room 2", "video_url": "https://meet.example.com/a"})).await;
    assert_eq!(a["company_id"], c["id"]);
    let s = m.get(&format!("/time/suggestions?from={day}&to={day}")).await; let all = s.to_string(); assert!(all.contains("Review") && all.contains("Set on the meeting"), "{s}");
    fn hunt(v: &Value) -> Option<&Value> { if v["title"] == "Review" { return Some(v); } match v { Value::Array(l) => l.iter().find_map(hunt), Value::Object(o) => o.values().find_map(hunt), _ => None } }
    let f = hunt(&s).unwrap(); assert_eq!((&f["project_id"], &f["work_type_id"], &f["billable"]), (&p["id"], &w["id"], &json!(false)));
    for bad in [json!({"video_url": "javascript:alert(1)"}), json!({"video_url": "ftp://x.example"}), json!({"phase_id": ph["id"], "project_id": p["id"]}), json!({"guests": ["nobody"]}), json!({"reminders": [-1]}), json!({"repeats": {"freq": "hourly"}}), json!({"repeats": {"freq": "daily", "count": 9999}}), json!({"shows_as": "away"})] {
        let mut b = json!({"kind": "meeting", "subject": "x", "starts_at": "2031-03-03T09:00:00Z"}); b.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone()); let (s, v) = t.req(Method::POST, "/r/activities", b).await; assert!(s.is_client_error(), "{bad} {v}");
    }
}

#[tokio::test]
async fn a_series_is_changed_one_by_one_or_from_here_on() {
    let t = boot().await; let list = async || { let v = t.get("/r/activities?sort=starts_at&limit=100").await; data(&v).clone() };
    let a = t.post("/r/activities", json!({"kind": "meeting", "subject": "Weekly", "starts_at": "2031-03-03T09:00:00Z", "ends_at": "2031-03-03T10:00:00Z", "repeats": {"freq": "weekly", "count": 5}, "guests": [{"email": "Ann@Client.example", "name": "Ann"}]})).await;
    let l = list().await; assert_eq!(l.len(), 5); assert!(l.iter().all(|x| x["series_id"] == a["id"]), "{l:?}"); assert!(l[4]["starts_at"].as_str().unwrap().starts_with("2031-03-31"));
    // One invitation for the lot.
    let sent = mails(&t, "ann@client.example").await; assert_eq!(sent.len(), 1, "{sent:?}"); assert!(sent[0].0.contains("Invitation") && sent[0].1.contains("Every week, 5 times"), "{sent:?}");
    t.patch(&format!("/calendar/meetings/{}", id(&l[1])), json!({"subject": "Only this"})).await; let v = t.patch(&format!("/calendar/meetings/{}?scope=following", id(&l[2])), json!({"starts_at": "2031-03-18T11:00:00Z", "subject": "Later"})).await; num!(v["changed"], 3);
    let l = list().await; assert_eq!(l.iter().map(|x| x["subject"].as_str().unwrap()).collect::<Vec<_>>(), ["Weekly", "Only this", "Later", "Later", "Later"]); assert_eq!(l.iter().map(|x| &x["starts_at"].as_str().unwrap()[5..13]).collect::<Vec<_>>(), ["03-03T09", "03-10T09", "03-18T11", "03-25T11", "04-01T11"]); assert!(l[4]["ends_at"].as_str().unwrap().contains("T12:00"));
    // Another rhythm from the fourth on, then the end of it.
    t.patch(&format!("/calendar/meetings/{}?scope=following", id(&l[3])), json!({"repeats": {"freq": "daily", "count": 3}})).await; let l = list().await; assert_eq!(l.iter().map(|x| &x["starts_at"].as_str().unwrap()[5..10]).collect::<Vec<_>>(), ["03-03", "03-10", "03-18", "03-25", "03-26", "03-27"]);
    let v = t.req(Method::DELETE, &format!("/calendar/meetings/{}?scope=following", id(&l[3])), Value::Null).await.1; num!(v["cancelled"], 3); assert_eq!(list().await.len(), 3);
    let last = mails(&t, "ann@client.example").await; assert!(last.last().unwrap().0.starts_with("Cancelled"), "{last:?}");
}

#[tokio::test]
async fn guests_hear_only_what_was_written_for_them() {
    let t = boot().await; let p = t.post("/r/projects", json!({"name": "Secret merger"})).await;
    let a = t.post("/r/activities", json!({"kind": "meeting", "subject": "Hello", "body": "Bring the plan", "starts_at": "2031-03-03T09:00:00Z", "ends_at": "2031-03-03T10:00:00Z", "project_id": p["id"], "guests": ["ann@client.example", "bo@client.example"], "video_url": "https://meet.example.com/a"})).await;
    let (_, body) = mails(&t, "ann@client.example").await.remove(0); assert!(body.contains("Bring the plan") && body.contains("https://meet.example.com/a")); assert!(!body.contains("Secret merger") && !body.contains("bo@client.example"), "{body}");
    // What is only for colleagues is no news to them; a guest taken off is told, the other isn't.
    let path = format!("/r/activities/{}", id(&a)); t.patch(&path, json!({"billable": true, "project_id": null})).await; assert_eq!(mails(&t, "ann@client.example").await.len(), 1);
    t.patch(&path, json!({"guests": ["ann@client.example"]})).await; assert_eq!(mails(&t, "ann@client.example").await.len(), 1); assert!(mails(&t, "bo@client.example").await[1].0.starts_with("Cancelled"));
}

#[tokio::test]
async fn a_private_meeting_is_a_taken_time_to_everybody_else() {
    let t = boot().await; let (m, k) = (t.member("mia", "member", &[]).await, t.member("kai", "member", &[]).await); let day = "2031-03-03";
    let a = m.post("/r/activities", json!({"kind": "meeting", "subject": "Doctor", "private": true, "starts_at": format!("{day}T09:00:00Z"), "ends_at": format!("{day}T10:00:00Z"), "owner_id": m.user})).await; let path = format!("/r/activities/{}", id(&a));
    let look = format!("/calendar?from={day}&to={day}&user_ids={}", m.user); assert!(m.get(&look).await.to_string().contains("Doctor"));
    // The owner of the company too.
    for x in [&t, &k] { let v = x.get(&look).await.to_string(); assert!(!v.contains("Doctor"), "{v}"); x.fails(Method::GET, &path, Value::Null, 404).await; x.fails(Method::PATCH, &path, json!({"subject": "x"}), 404).await; assert!(!x.get("/r/activities").await.to_string().contains("Doctor")); }
    assert!(t.get(&look).await.to_string().contains("\"Busy\""), "{}", t.get(&look).await); assert!(!t.get("/search?q=Doctor").await.to_string().contains(id(&a)));
    m.patch(&path, json!({"attendee_ids": [k.user]})).await; assert_eq!(k.get(&path).await["subject"], "Doctor");
}

#[tokio::test]
async fn a_room_is_never_used_twice() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; m.fails(Method::POST, "/r/bookable_resources", json!({"name": "Mine"}), 403).await;
    let r = t.post("/r/bookable_resources", json!({"name": "Big room", "kind": "room", "seats": 12})).await; let meet = |s: &str, e: &str| json!({"kind": "meeting", "subject": "M", "resource_ids": [r["id"]], "starts_at": format!("2031-03-03T{s}:00Z"), "ends_at": format!("2031-03-03T{e}:00Z")});
    let a = t.post("/r/activities", meet("09:00", "10:00")).await; let (s, v) = m.req(Method::POST, "/r/activities", meet("09:30", "10:30")).await; assert_eq!(s, 409); assert!(v.to_string().contains("Big room"), "{v}");
    let b = m.post("/r/activities", meet("10:00", "11:00")).await; m.fails(Method::PATCH, &format!("/r/activities/{}", id(&b)), json!({"starts_at": "2031-03-03T09:59:00Z"}), 409).await;
    let free = async |s: &str, e: &str| m.get(&format!("/calendar/resources?start=2031-03-03T{s}:00Z&end=2031-03-03T{e}:00Z")).await[0]["free"].clone(); assert_eq!(free("10:30", "12:00").await, false); assert_eq!(free("11:00", "12:00").await, true);
    // Many at once: exactly one gets it.
    let got = futures::future::join_all((0..8).map(|_| t.req(Method::POST, "/r/activities", meet("14:00", "15:00")))).await; assert_eq!(got.iter().filter(|g| g.0.is_success()).count(), 1, "{got:?}"); assert!(got.iter().all(|g| g.0.is_success() || g.0 == 409), "{got:?}");
    // Called off, it is free again; brought back while somebody else has it, not.
    t.del(&format!("/r/activities/{}", id(&a))).await; assert_eq!(free("09:00", "10:00").await, true); m.post("/r/activities", meet("09:00", "10:00")).await; let (s, _) = t.req(Method::POST, &format!("/r/activities/{}/restore", id(&a)), Value::Null).await; assert_eq!(s, 409);
    // A series moved by a day less than it is apart keeps its room.
    let mut x = meet("16:00", "17:00"); x["repeats"] = json!({"freq": "daily", "count": 3}); let x = t.post("/r/activities", x).await; let v = t.patch(&format!("/calendar/meetings/{}?scope=following", id(&x)), json!({"starts_at": "2031-03-04T16:00:00Z"})).await; num!(v["changed"], 3);
    // People and agents can ask about it.
    let g = t.member("gil", "guest", &[]).await; let find = "/context/find?q=meeting%20rooms"; assert!(t.get(find).await.to_string().contains("bookable_resources")); let (_, v) = g.req(Method::GET, find, Value::Null).await; assert!(!v.to_string().contains("bookable_resources"), "{v}");
    assert!(g.req(Method::GET, "/calendar/resources?start=2031-03-03T09:00:00Z&end=2031-03-03T10:00:00Z", Value::Null).await.0.is_client_error());
}

#[tokio::test]
async fn everybody_in_it_is_reminded_once() {
    let t = boot().await; let m = t.member("mia", "member", &[]).await; let soon = chrono::Utc::now() + chrono::TimeDelta::minutes(10);
    let a = t.post("/r/activities", json!({"kind": "meeting", "subject": "Stand-up", "starts_at": soon, "ends_at": soon + chrono::TimeDelta::minutes(15), "attendee_ids": [m.user], "reminders": [15, 5]})).await;
    for _ in 0..2 { keystead_server::business::meetings::remind_due(&t.app).await.unwrap(); }
    let count = async || m.get("/notifications").await.to_string().matches("Soon: Stand-up").count(); assert_eq!(count().await, 1);
    t.patch(&format!("/r/activities/{}", id(&a)), json!({"starts_at": soon + chrono::TimeDelta::minutes(2)})).await; keystead_server::business::meetings::remind_due(&t.app).await.unwrap(); assert_eq!(count().await, 2);
}

#[tokio::test]
async fn the_company_context_knows_all_of_it_and_only_for_those_with_the_right() {
    let t = boot().await; let (boss, g) = (t.member("bo", "manager", &[]).await, t.member("gil", "guest", &[]).await);
    let all = [("utilisation target", "utilisation_targets"), ("booked hours of a person", "bookings"), ("meetings with a client", "activities"), ("meeting rooms", "bookable_resources")];
    let whole = boss.get("/context").await.to_string(); let (_, less) = g.req(Method::GET, "/context", Value::Null).await; let less = less.to_string();
    for (q, table) in all {
        assert!(whole.contains(&format!("\"{table}\"")), "{table} isn't in the context"); assert!(!less.contains(&format!("\"{table}\"")), "a guest is told of {table}");
        let find = format!("/context/find?q={}", q.replace(' ', "%20")); let v = boss.get(&find).await; assert!(v.to_string().contains(table), "{q}: {v}"); let (_, v) = g.req(Method::GET, &find, Value::Null).await; assert!(!v.to_string().contains(table), "a guest finds {table}: {v}");
    }
}
