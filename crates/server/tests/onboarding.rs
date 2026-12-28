//! Bringing people on board: plans in versions, somebody's way through them, who sees what, and what comes out as figures.
mod common; mod kit;
#[path = "common/biz.rs"] mod biz;
#[path = "common/sign.rs"] mod sign;
use axum::http::Method;
use biz::id;
use chrono::{Days, NaiveDate};
use common::{T, boot};
use keystead_server::business::onboarding;
use serde_json::{Value, json};

/// A plan with one step of most kinds. Everything but the last phase is for the first days.
fn content(doc: Option<&str>) -> Value {
    let read = match doc { Some(d) => json!([{"kind": "doc", "of": d}]), None => json!([{"kind": "link", "url": "https://example.com/rules"}]) };
    json!({"phases": [
        {"name": "Before the first day", "day": -14, "until": -1, "steps": [{"title": "Order a laptop", "who": {"kind": "manager"}, "due": {"n": -5, "unit": "workdays"}}]},
        {"name": "First day", "day": 0, "until": 0, "ordered": true, "steps": [{"title": "Meet your buddy", "kind": "meet", "minutes": 30}, {"title": "Confirm the rules", "kind": "confirm", "text": "Read them well", "materials": read}]},
        {"name": "First week", "day": 1, "until": 6, "steps": [
            {"title": "Quiz", "kind": "questions", "pass": 100, "tries": 2, "questions": [{"text": "Two and two?", "options": [{"text": "Four", "right": true}, {"text": "Five"}]}]},
            {"title": "First work", "yes": "buddy", "due": {"n": 4, "unit": "workdays"}}, {"title": "Coffee", "required": false}]},
        {"name": "First month", "day": 7, "until": 30, "steps": [{"title": "How was it?", "kind": "questions", "survey": true, "questions": [{"text": "I feel welcome", "kind": "scale"}, {"text": "Anything else?", "kind": "text", "optional": true}]}]}]})
}
async fn plan(t: &T, name: &str, c: Value) -> Value { let p = t.post("/onboarding/plans", json!({"name": name, "content": c})).await; t.post(&format!("/onboarding/plans/{}/publish", id(&p)), json!({"note": "First"})).await }
struct Firm { t: T, new: T, buddy: T, boss: T, other: T, plan: Value }
async fn firm() -> Firm { let t = boot().await; let (new, buddy, boss, other) = (t.member("nia", "member", &[]).await, t.member("ben", "member", &[]).await, t.member("mia", "manager", &[]).await, t.member("odd", "member", &[]).await); let plan = plan(&t, "Everybody", content(None)).await; Firm { t, new, buddy, boss, other, plan } }
async fn start(f: &Firm, first: NaiveDate) -> Value { f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [f.plan["id"]], "start_date": first, "buddy_id": f.buddy.user, "manager_id": f.boss.user, "note": "Knows Ben already"})).await["data"][0].clone() }
async fn way(t: &T, j: &Value) -> Value { t.get(&format!("/onboarding/journeys/{}", id(j))).await }
fn step<'a>(v: &'a Value, title: &str) -> &'a Value { v["steps"].as_array().unwrap().iter().find(|s| s["title"] == title).unwrap_or_else(|| panic!("no {title} in {v}")) }
fn at(v: &Value, title: &str, what: &str) -> String { format!("/onboarding/steps/{}{what}", id(step(v, title))) }
fn titles(v: &Value) -> Vec<&str> { v.as_array().unwrap().iter().filter_map(|s| s["title"].as_str()).collect() }
/// Sets something in somebody's profile, which is made when it isn't there yet.
async fn profile(t: &T, u: &T, set: Value) { if kit::one(t, &format!("select id from people_profiles where user_id = '{}'", u.user)).await.is_null() { t.post("/r/people_profiles", json!({"user_id": u.user})).await; } let p = kit::one(t, &format!("select id from people_profiles where user_id = '{}'", u.user)).await; t.patch(&format!("/r/people_profiles/{}", id(&p)), set).await; }
async fn notices(t: &T) -> Vec<String> { t.get("/notifications").await["data"].as_array().unwrap().iter().filter(|n| n["kind"] == "onboarding").map(|n| n["title"].as_str().unwrap().to_string()).collect() }

#[tokio::test]
async fn a_new_person_goes_from_the_first_step_to_the_last() {
    let f = firm().await; let today = f.t.today().await; let j = start(&f, today).await; assert_eq!((j["steps_total"].as_i64(), j["status"].as_str()), (Some(6), Some("active")), "{j}");
    let v = way(&f.new, &j).await; assert_eq!(v["me"]["newcomer"], true); assert_eq!(v["buddy"]["name"], "ben"); assert!(v["buddy"]["email"].is_string()); assert_eq!(v["phases"].as_array().unwrap().len(), 4);
    assert!(!v.to_string().contains("\"right\""), "right answers aren't given away"); assert!(!v["steps"].to_string().contains("Knows Ben"));
    // Where a phase goes in order, the second step waits for the first.
    assert_eq!(step(&v, "Confirm the rules")["first"]["title"], "Meet your buddy"); f.new.fails(Method::POST, &at(&v, "Confirm the rules", "/done"), json!({"confirmed": true}), 409).await;
    let m = f.new.post(&at(&v, "Meet your buddy", "/meeting"), json!({"starts_at": format!("{}T10:00:00Z", today + Days::new(1))})).await; assert!(m["meeting"]["id"].is_string(), "{m}"); f.new.post(&at(&v, "Meet your buddy", "/done"), json!({})).await;
    // Only the person themselves confirms, and says so.
    f.t.fails(Method::POST, &at(&v, "Confirm the rules", "/done"), json!({"confirmed": true}), 403).await; f.new.fails(Method::POST, &at(&v, "Confirm the rules", "/done"), json!({}), 422).await; f.new.post(&at(&v, "Confirm the rules", "/done"), json!({"confirmed": true})).await;
    // Two tries, then only the manager can give more.
    let q = step(&v, "Quiz"); let (qid, opts) = (q["questions"][0]["id"].as_str().unwrap(), q["questions"][0]["options"].as_array().unwrap()); let pick = |t: &str| json!({"answers": {qid: opts.iter().find(|o| o["text"] == t).unwrap()["id"]}});
    let r = f.new.post(&at(&v, "Quiz", "/done"), pick("Five")).await; assert_eq!((&r["result"]["passed"], &r["result"]["tries_left"], &r["status"]), (&json!(false), &json!(1), &json!("open"))); f.new.post(&at(&v, "Quiz", "/done"), pick("Five")).await; f.new.fails(Method::POST, &at(&v, "Quiz", "/done"), pick("Four"), 409).await;
    f.new.fails(Method::PATCH, &at(&v, "Quiz", ""), json!({"tries": 0}), 403).await; f.boss.patch(&at(&v, "Quiz", ""), json!({"tries": 0})).await; let r = f.new.post(&at(&v, "Quiz", "/done"), pick("Four")).await; assert_eq!((&r["result"]["passed"], &r["status"]), (&json!(true), &json!("done")));
    // A yes from the buddy, who first sends it back.
    let r = f.new.post(&at(&v, "First work", "/done"), json!({"note": "In the folder"})).await; assert_eq!(r["status"], "check"); f.new.fails(Method::POST, &at(&v, "First work", "/approve"), json!({"yes": true}), 403).await; f.other.fails(Method::POST, &at(&v, "First work", "/approve"), json!({"yes": true}), 404).await;
    f.buddy.post(&at(&v, "First work", "/approve"), json!({"yes": false, "note": "Add the numbers"})).await; let r = f.new.get(&at(&v, "First work", "")).await; assert_eq!((&r["status"], &r["why"]), (&json!("open"), &json!("Add the numbers"))); f.new.post(&at(&v, "First work", "/done"), json!({})).await; f.buddy.post(&at(&v, "First work", "/approve"), json!({"yes": true})).await;
    // What isn't needed doesn't hold anybody up; what is can't be left out by the person.
    f.new.fails(Method::POST, &at(&v, "How was it?", "/skip"), json!({}), 403).await; f.new.post(&at(&v, "Coffee", "/skip"), json!({"why": "No coffee for me"})).await; f.boss.post(&at(&v, "Order a laptop", "/done"), json!({})).await;
    let s = step(&v, "How was it?"); let r = f.new.post(&at(&v, "How was it?", "/done"), json!({"answers": {s["questions"][0]["id"].as_str().unwrap(): 5}})).await; assert_eq!(r["journey"]["status"], "done", "{r}");
    let v = way(&f.boss, &j).await; assert_eq!((v["days"].as_i64(), v["on_time"].as_bool(), v["steps_done"].as_i64()), (Some(0), Some(true), Some(6))); assert!(notices(&f.boss).await.iter().any(|n| n.contains("finished everything")));
    let e = kit::one(&f.t, "select jsonb_agg(verb order by created_at) l from events where object_type like 'onboarding_%'").await; for w in ["started", "step_done", "waits_for_yes", "step_sent_back", "step_skipped", "finished", "published"] { assert!(e["l"].as_array().unwrap().contains(&json!(w)), "{w} in {e}"); }
    // Taking the last one back opens the whole again.
    f.boss.post(&at(&v, "First work", "/undo"), Value::Null).await; assert_eq!(way(&f.boss, &j).await["status"], "active");
}

#[tokio::test]
async fn everybody_sees_their_part_and_no_more() {
    let f = firm().await; let today = f.t.today().await; let it = f.t.member("ivy", "member", &[]).await; let role = f.t.post("/r/job_roles", json!({"name": "IT"})).await; profile(&f.t, &it, json!({"job_role_id": role["id"]})).await;
    let p = plan(&f.t, "Tools", json!({"phases": [{"name": "First day", "day": 0, "steps": [{"title": "Set up accounts", "who": {"kind": "role", "id": role["id"]}}, {"title": "Try them"}, {"title": "How is it?", "kind": "questions", "survey": true, "questions": [{"text": "Good?", "kind": "scale"}, {"text": "Words", "kind": "text"}]}]}]})).await;
    let j = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [p["id"]], "start_date": today, "buddy_id": f.buddy.user, "manager_id": f.boss.user})).await["data"][0].clone();
    // The helper: only their step, no names of others' steps, but progress.
    let v = way(&it, &j).await; assert_eq!(titles(&v["steps"]), ["Set up accounts"]); assert_eq!(v["steps_total"], 3); assert!(v["next"].is_null()); assert_eq!(it.get("/onboarding/journeys").await["total"], 0, "helping isn't following"); let m = it.get("/onboarding/mine").await; assert_eq!(titles(&m["steps"]), ["Set up accounts"]); assert_eq!(m["steps"][0]["person"], "nia");
    let all = way(&f.t, &j).await; it.fails(Method::GET, &at(&all, "Try them", ""), Value::Null, 404).await; it.fails(Method::GET, &format!("/r/onboarding_steps/{}", id(step(&all, "Try them"))), Value::Null, 403).await;
    // A stranger, and a manager who isn't theirs: nothing, on any door.
    let far = f.t.member("far", "manager", &[]).await; for x in [&f.other, &far] { x.fails(Method::GET, &format!("/onboarding/journeys/{}", id(&j)), Value::Null, 404).await; assert_eq!(x.get("/onboarding/journeys?status=all").await["total"], 0); } assert_eq!(far.get("/r/onboarding_journeys").await["total"], 0); assert_eq!(far.get("/r/onboarding_steps").await["total"], 0);
    f.other.fails(Method::POST, "/updates", json!({"object_type": "onboarding_step", "object_id": step(&all, "Try them")["id"], "body_text": "Hi"}), 404).await; far.fails(Method::GET, &format!("/activity?object_type=onboarding_journey&object_id={}", id(&j)), Value::Null, 404).await;
    // The person's own manager sees it without being named on it.
    profile(&f.t, &f.new, json!({"manager_id": far.user})).await; assert_eq!(way(&far, &j).await["me"]["manager"], true); let now = way(&f.t, &j).await; assert_eq!(now["manager"]["id"], json!(f.boss.user), "somebody was chosen for this on purpose");
    // Words in a survey: the person, the manager and who runs it. Not the buddy, not the helper.
    let s = step(&all, "How is it?"); let (a, b) = (s["questions"][0]["id"].as_str().unwrap(), s["questions"][1]["id"].as_str().unwrap()); f.new.post(&at(&all, "How is it?", "/done"), json!({"answers": {a: 2, b: "Too many meetings"}})).await;
    for (who, sees) in [(&f.new, true), (&f.boss, true), (&f.t, true), (&f.buddy, false), (&it, false)] { assert_eq!(way(who, &j).await.to_string().contains("Too many meetings"), sees); }
    assert!(!kit::one(&f.t, "select jsonb_agg(data) l from events where object_type like 'onboarding_%'").await.to_string().contains("Too many meetings")); for t in ["onboarding_journeys", "onboarding_steps", "onboarding_plans"] { let l = f.t.get(&format!("/r/{t}")).await.to_string(); assert!(!l.contains("\"content\"") && !l.contains("\"draft\""), "{t}"); }
    // Members don't open plans; a version's right answers stay with those who look after them.
    f.new.fails(Method::GET, "/onboarding/plans", Value::Null, 403).await; f.new.fails(Method::GET, &format!("/onboarding/plans/{}", id(&p)), Value::Null, 403).await; f.new.fails(Method::GET, "/onboarding/reports", Value::Null, 403).await; f.new.fails(Method::POST, "/onboarding/journeys", json!({"people": [{"user_id": f.other.user}], "plan_ids": [p["id"]]}), 403).await;
    for (m, x) in [(Method::PATCH, json!({"start_date": today + Days::new(3)})), (Method::PATCH, json!({"buddy_id": f.other.user}))] { f.new.fails(m.clone(), &format!("/onboarding/journeys/{}", id(&j)), x.clone(), 403).await; f.buddy.fails(m, &format!("/onboarding/journeys/{}", id(&j)), x, 403).await; } f.t.fails(Method::PATCH, &format!("/r/onboarding_steps/{}", id(step(&all, "Try them"))), json!({"status": "done"}), 422).await;
}

#[tokio::test]
async fn versions_stay_and_people_come_along_only_when_told() {
    let f = firm().await; let today = f.t.today().await; let j = start(&f, today).await; let p = format!("/onboarding/plans/{}", id(&f.plan)); let v = way(&f.new, &j).await; f.new.post(&at(&v, "Meet your buddy", "/done"), json!({})).await;
    let d = f.t.get(&p).await; let find = |t: &str| d["draft"]["phases"].as_array().unwrap().iter().flat_map(|p| p["steps"].as_array().unwrap()).find(|s| s["title"] == t).unwrap()["id"].clone(); let week = d["draft"]["phases"][2]["id"].clone();
    let e = f.t.post(&format!("{p}/edit"), json!({"rev": d["rev"], "changes": [{"do": "add_step", "phase": week, "at": 1, "step": {"title": "Get a badge"}}, {"do": "change_step", "id": find("First work"), "set": {"title": "First real work"}}, {"do": "remove_step", "id": find("Coffee")}, {"do": "remove_step", "id": find("Meet your buddy")}]})).await; assert_eq!(e["changed"], true);
    f.t.fails(Method::POST, &format!("{p}/edit"), json!({"rev": d["rev"], "changes": [{"do": "remove_step", "id": find("Quiz")}]}), 409).await; f.t.fails(Method::PUT, &format!("{p}/draft"), json!({"rev": d["rev"], "content": d["draft"]}), 409).await; assert_eq!(way(&f.new, &j).await["steps_total"], 6, "a draft changes nothing");
    let c = f.t.get(&format!("{p}/compare?from=1")).await; assert_eq!((c["added"].as_i64(), c["dropped"].as_i64(), c["changed"].as_i64()), (Some(1), Some(2), Some(1)), "{c}");
    f.t.post(&format!("{p}/publish"), json!({"note": "Badges"})).await; f.t.fails(Method::POST, &format!("{p}/publish"), json!({}), 409).await; let l = f.t.get(&format!("{p}/versions")).await; assert_eq!((l["data"][0]["version"].as_i64(), l["data"][1]["under_way"].as_i64(), l["data"][0]["note"].as_str()), (Some(2), Some(1), Some("Badges")));
    // First a look, then the change. What is done stays, though the plan no longer has it.
    let v = way(&f.new, &j).await; assert!(v["steps"].as_array().unwrap().iter().all(|s| s["title"] != "Get a badge")); assert_eq!(v["plans"][0]["newer"], true); let see = f.t.get(&format!("{p}/along")).await; let x = &see["people"][0]; assert_eq!((titles(&x["added"]), titles(&x["changed"]), titles(&x["dropped"])), (vec!["Get a badge"], vec!["First real work"], vec!["Coffee"]), "{see}");
    f.t.fails(Method::POST, &format!("{p}/along"), json!({"version": 1}), 409).await; f.t.post(&format!("{p}/along"), json!({"version": 2, "journey_ids": [j["id"]]})).await; let v = way(&f.new, &j).await; let t = titles(&v["steps"]); assert!(t.contains(&"Meet your buddy") && t.contains(&"Get a badge") && t.contains(&"First real work") && !t.contains(&"Coffee"), "{t:?}"); assert_eq!(step(&v, "Meet your buddy")["status"], "done"); assert_eq!(v["plans"][0]["version"], 2);
    // An old version comes back as a draft, and version 1 still says what it said.
    let r = f.t.post(&format!("{p}/versions/1/restore"), Value::Null).await; assert!(r["draft"].to_string().contains("Coffee")); assert_eq!(r["version"], 2); assert!(f.t.get(&format!("{p}/versions/1")).await["content"].to_string().contains("Meet your buddy"));
    // Moving, copying and reaching across phases by number.
    let d = f.t.get(&p).await; let quiz = find("Quiz"); let first = d["draft"]["phases"][1]["id"].clone(); let r = f.t.post(&format!("{p}/edit"), json!({"changes": [{"do": "move_step", "id": quiz, "phase": first, "to": 1}, {"do": "copy_step", "id": quiz}]})).await; assert_eq!(titles(&r["draft"]["phases"][1]["steps"])[..2], ["Quiz", "Quiz (copy)"]);
    f.t.fails(Method::POST, &format!("{p}/edit"), json!({"changes": [{"do": "add_step", "phase": first, "step": {"title": "x", "materials": [{"kind": "link", "url": "javascript:alert(1)"}]}}]}), 422).await;
}

#[tokio::test]
async fn days_follow_the_first_day_and_the_persons_calendar() {
    let f = firm().await; let today = f.t.today().await; let monday = { let mut d = today + Days::new(14); while chrono::Datelike::weekday(&d) != chrono::Weekday::Mon { d = d + Days::new(1); } d }; f.t.post("/r/holidays", json!({"name": "Fair", "date": monday + Days::new(2)})).await;
    let j = start(&f, monday).await; let v = way(&f.t, &j).await; assert_eq!(step(&v, "Order a laptop")["due_on"], json!(monday - Days::new(7))); assert_eq!(step(&v, "Meet your buddy")["due_on"], json!(monday)); assert_eq!(step(&v, "First work")["due_on"], json!(monday + Days::new(7)), "four working days later, with a holiday and a weekend between");
    // Somebody set one day by hand; everything else moves along.
    f.boss.patch(&at(&v, "Coffee", ""), json!({"due_on": monday + Days::new(3)})).await; let later = monday + Days::new(7); f.boss.patch(&format!("/onboarding/journeys/{}", id(&j)), json!({"start_date": later})).await; let v = way(&f.t, &j).await;
    assert_eq!((&step(&v, "Meet your buddy")["due_on"], &step(&v, "Coffee")["due_on"], &step(&v, "First work")["due_on"]), (&json!(later), &json!(monday + Days::new(3)), &json!(later + Days::new(4)))); f.t.fails(Method::PATCH, &format!("/onboarding/journeys/{}", id(&j)), json!({"start_date": monday + Days::new(2000)}), 422).await;
    // A new buddy takes over what waits for them; the old one is out.
    f.boss.patch(&format!("/onboarding/journeys/{}", id(&j)), json!({"buddy_id": f.other.user})).await; let v = way(&f.other, &j).await; assert_eq!(v["me"]["buddy"], true); assert_eq!(step(&v, "First work")["approver_user"]["id"], json!(f.other.user)); f.buddy.fails(Method::GET, &format!("/onboarding/journeys/{}", id(&j)), Value::Null, 404).await;
}

#[tokio::test]
async fn private_documents_stay_private_and_confirmations_keep_their_version() {
    let f = firm().await; let today = f.t.today().await; let d = f.t.post("/r/docs", json!({"title": "Secret rules", "visibility": "private", "content": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "One"}]}]}})).await; let p = plan(&f.t, "Rules", content(Some(id(&d)))).await;
    let closed: Vec<&Value> = p["problems"].as_array().unwrap().iter().filter(|x| x["what"] == "closed").collect(); assert_eq!((closed.len(), closed[0]["fix"].as_str()), (1, Some("open")), "{p}");
    let see = f.t.post("/onboarding/preview", json!({"people": [{"user_id": f.new.user}], "plan_ids": [p["id"]]})).await; assert_eq!(see["cannot_open"][0]["title"], "Secret rules"); assert!(see["nobody"].as_array().unwrap().contains(&json!("buddy")));
    let j = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [p["id"]], "start_date": today, "buddy_id": f.buddy.user, "manager_id": f.boss.user})).await["data"][0].clone(); let v = way(&f.new, &j).await; let m = &step(&v, "Confirm the rules")["materials"][0]; assert_eq!(m["open"], false); assert!(!v.to_string().contains("Secret rules"), "not even its name");
    f.new.fails(Method::GET, &format!("/r/docs/{}", id(&d)), Value::Null, 404).await; f.new.post(&at(&v, "Meet your buddy", "/done"), json!({})).await; f.new.fails(Method::POST, &at(&v, "Confirm the rules", "/done"), json!({"confirmed": true}), 409).await;
    // Somebody who can't open a document can't link it either, and can't open it to others.
    f.boss.fails(Method::POST, "/onboarding/plans", json!({"name": "Sly", "content": content(Some(id(&d)))}), 422).await; f.boss.fails(Method::POST, &format!("/onboarding/plans/{}/open", id(&p)), json!({"doc_id": d["id"]}), 403).await;
    f.t.post(&format!("/onboarding/plans/{}/open", id(&p)), json!({"doc_id": d["id"]})).await; let r = f.new.post(&at(&v, "Confirm the rules", "/done"), json!({"confirmed": true})).await; assert_eq!((r["confirmed"][0]["title"].as_str(), r["changed_since"].as_bool()), (Some("Secret rules"), Some(false)), "{r}"); let was = r["confirmed"][0]["version"].clone();
    // The document changes: the plan says so, and whoever looks after it can ask again. The old yes stays in the history.
    f.t.patch(&format!("/r/docs/{}", id(&d)), json!({"content": {"type": "doc", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "Two"}]}]}})).await; assert_eq!(f.new.get(&at(&v, "Confirm the rules", "")).await["changed_since"], true); let pl = f.t.get(&format!("/onboarding/plans/{}", id(&p))).await; let x = pl["problems"].as_array().unwrap().iter().find(|x| x["what"] == "changed").unwrap().clone();
    let r = f.t.post(&format!("/onboarding/plans/{}/ask-again", id(&p)), json!({"step_id": x["step"]})).await; assert_eq!(r["people"], 1); let s = f.new.get(&at(&v, "Confirm the rules", "")).await; assert_eq!((&s["status"], &s["asked_again"]), (&json!("open"), &json!(true))); let e = kit::one(&f.t, "select data from events where verb = 'asked_again' and object_type = 'onboarding_step'").await; assert_eq!(e["data"]["confirmed"][0]["version"], was);
}

#[tokio::test]
async fn somebody_invited_begins_when_they_join_and_nobody_starts_twice() {
    let f = firm().await; let today = f.t.today().await; let b = json!({"people": [{"email": "Zoe@Example.com", "name": "Zoe"}], "plan_ids": [f.plan["id"]], "start_date": today + Days::new(3), "buddy_id": f.buddy.user}); let j = f.t.post("/onboarding/journeys", b.clone()).await["data"][0].clone(); assert_eq!((j["status"].as_str(), j["user"].is_null()), (Some("waiting"), true)); f.t.fails(Method::POST, "/onboarding/journeys", b, 409).await;
    let zoe = kit::join(&f.t, "zoe@example.com", "member").await; let v = way(&zoe, &j).await; assert_eq!((v["status"].as_str(), v["me"]["newcomer"].as_bool()), (Some("active"), Some(true))); assert_eq!(notices(&zoe).await.len(), 1); assert!(zoe.get("/onboarding/mine").await["steps"].as_array().unwrap().iter().any(|s| s["title"] == "Quiz"));
    f.t.fails(Method::POST, "/onboarding/journeys", json!({"people": [{"user_id": zoe.user}], "plan_ids": [f.plan["id"]]}), 409).await; let odd = f.t.member("gus", "guest", &[]).await; f.t.fails(Method::POST, "/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [f.plan["id"]], "buddy_id": odd.user}), 422).await;
    // Two plans, one list: what is in both is there once.
    let c = f.t.post("/onboarding/plans", json!({"copy_of": f.plan["id"], "name": "Copy"})).await; f.t.post(&format!("/onboarding/plans/{}/publish", id(&c)), json!({})).await; let j = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [f.plan["id"], c["id"]], "start_date": today})).await["data"][0].clone(); assert_eq!(j["steps_total"], 6); assert!(j["gaps"].to_string().contains("no buddy"), "{j}");
    // Leaving ends one's own way, and shows where a buddy is missing.
    f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.other.user}], "plan_ids": [f.plan["id"]], "buddy_id": f.buddy.user, "manager_id": f.boss.user})).await; f.t.post(&format!("/org/members/{}/leave", zoe.user), json!({})).await; f.t.post(&format!("/org/members/{}/leave", f.buddy.user), json!({})).await;
    let l = f.t.get("/onboarding/journeys?status=all").await; let of = |n: &str| l["data"].as_array().unwrap().iter().find(|x| x["name"] == n).unwrap().clone(); let z = l["data"].as_array().unwrap().iter().find(|x| x["user"]["id"] == json!(zoe.user)).unwrap(); assert_eq!((z["status"].as_str(), z["why"].as_str()), (Some("ended"), Some("They left"))); assert!(of("odd")["gaps"].to_string().contains("no longer here"), "{l}");
}

#[tokio::test]
async fn questions_reach_the_buddy_and_answers_stay_for_the_next() {
    let f = firm().await; let today = f.t.today().await; let j = start(&f, today).await; let v = way(&f.new, &j).await; let s = f.new.post(&at(&v, "First work", "/ask"), json!({"text": "Which folder?"})).await; assert_eq!((s["comments"].as_i64(), s["open_questions"].as_i64()), (Some(1), Some(1))); let n = f.buddy.get("/notifications").await; assert!(n.to_string().contains("assigned you a comment"), "{n}"); f.new.fails(Method::POST, &at(&v, "First work", "/ask"), json!({"text": "?", "to": f.other.user}), 422).await;
    let l = f.buddy.get("/onboarding/questions?open=true").await; assert_eq!(l["asked"][0]["text"], "Which folder?"); assert_eq!(f.other.get("/onboarding/questions").await["asked"], json!([])); let u = &l["asked"][0];
    f.new.fails(Method::POST, "/onboarding/questions", json!({"step_id": u["step_id"], "question": "a", "answer": "b"}), 403).await; f.buddy.post("/onboarding/questions", json!({"step_id": u["step_id"], "question": "Which folder?", "answer": "The project's own", "update_id": u["id"]})).await;
    let j2 = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.other.user}], "plan_ids": [f.plan["id"]]})).await["data"][0].clone(); let v2 = way(&f.other, &j2).await; assert_eq!(step(&v2, "First work")["asked_before"][0]["answer"], "The project's own");
}

#[tokio::test]
async fn one_word_a_day_and_figures_that_name_nobody() {
    let f = firm().await; let today = f.t.today().await; let j = start(&f, today - Days::new(21)).await; let before = notices(&f.new).await.len(); let day = { let mut d = today; while matches!(chrono::Datelike::weekday(&d), chrono::Weekday::Sat | chrono::Weekday::Sun) { d = d - Days::new(1); } d }; let go = async || { let mut tx = f.t.system().await; onboarding::day(&mut tx, day).await.unwrap(); tx.commit().await.unwrap(); };
    go().await; go().await; let l = notices(&f.new).await; assert!(l.len() <= before + 1, "{l:?}"); let late = kit::one(&f.t, "select count(*) n, count(distinct object_id) d from events where verb = 'late' and object_type = 'onboarding_step'").await; assert_eq!(late["n"], late["d"], "each step is late once"); assert!(late["n"].as_i64().unwrap() >= 4); let v = way(&f.boss, &j).await; assert!(v["late"].as_i64().unwrap() >= 4);
    // Two finished people are too few for a figure; the third makes one.
    let mut l = vec![]; for (i, n) in ["one", "two", "three"].iter().enumerate() { let u = f.t.member(n, "member", &[]).await; let p = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": u.user}], "plan_ids": [f.plan["id"]], "start_date": today - Days::new(10), "buddy_id": f.buddy.user, "manager_id": f.boss.user})).await["data"][0].clone(); l.push(p.clone()); f.t.sql(&format!("update onboarding_journeys set status = 'done', finished_on = org_today(), days = {}, on_time = {} where id = '{}'", 20 + i * 10, i > 0, id(&p))).await;
        let r = f.t.get("/onboarding/reports?by=plan").await; if i < 2 { assert!(r["rows"][0]["days"].is_null() && r["rows"][0]["on_time_pct"].is_null(), "{r}"); } else { assert_eq!((&r["rows"][0]["days"]["median"], &r["rows"][0]["on_time_pct"], &r["rows"][0]["finished"]), (&json!(30.0), &json!(67), &json!(3)), "{r}"); } }
    for by in ["role", "level", "version", "buddy", "manager", "month"] { assert_eq!(f.t.get(&format!("/onboarding/reports?by={by}")).await["all"]["people"], 4); } let r = f.t.get(&format!("/onboarding/reports?by=version&plan_id={}", id(&f.plan))).await; assert!(r["rows"][0]["name"].as_str().unwrap().ends_with("version 1") && r["rows"][0]["people"] == 4, "{r}"); let far = f.t.member("far", "manager", &[]).await; assert_eq!(far.get("/onboarding/reports").await["all"]["people"], 0, "a manager counts their own people");
}

#[tokio::test]
async fn ready_plans_tables_and_files_become_plans() {
    let t = boot().await; let ready = t.get("/onboarding/ready").await; let l = ready["data"].as_array().unwrap(); assert_eq!(l.len(), 9); for r in l { let p = t.post("/onboarding/plans", json!({"ready": r["key"]})).await; assert!(p["problems"].as_array().unwrap().iter().all(|x| x["stops"] == false), "{} {}", r["key"], p["problems"]); t.post(&format!("/onboarding/plans/{}/publish", id(&p)), json!({})).await; }
    let p = t.post("/onboarding/plans", json!({"name": "Own"})).await; let r = t.post(&format!("/onboarding/plans/{}/steps-from-table", id(&p)), json!({"text": "Step\tPhase\tLink\tWho\nWatch the tour\tFirst day\thttps://youtu.be/abc\tnew hire\nLunch\tLater\t\tbuddy"})).await; assert_eq!(r["steps_added"], 2); assert_eq!(r["draft"]["phases"][1]["steps"][0]["kind"], "watch"); assert_eq!(r["draft"]["phases"].as_array().unwrap().last().unwrap()["name"], "Later");
    let x = t.get(&format!("/onboarding/plans/{}/export", id(&p))).await; let q = t.post("/onboarding/plans/import", x.clone()).await; assert_eq!((q["name"].as_str(), q["steps_count"].as_i64()), (Some("Own"), Some(2))); assert_ne!(q["draft"]["phases"][1]["steps"][0]["id"], x["content"]["phases"][1]["steps"][0]["id"]); t.fails(Method::POST, "/onboarding/plans/import", json!({"kind": "x"}), 400).await;
    let e = t.fails(Method::POST, "/onboarding/plans/write", json!({"text": "A plan for cooks"}), 409).await; assert!(!e.to_string().is_empty()); t.fails(Method::POST, &format!("/onboarding/plans/{}/publish", id(&t.post("/onboarding/plans", json!({"name": "Empty"})).await)), json!({}), 422).await;
}

#[tokio::test]
async fn rules_start_people_and_hear_of_it() {
    let f = firm().await; let role = f.t.post("/r/job_roles", json!({"name": "Lead"})).await; f.t.patch(&format!("/onboarding/plans/{}", id(&f.plan)), json!({"job_role_ids": [role["id"]]})).await;
    let a = f.t.post("/automations", json!({"name": "New role", "trigger": {"type": "record_changed", "resource": "people_profiles", "field": "job_role_id"}, "actions": [{"type": "start_onboarding"}]})).await; let b = f.t.post("/automations", json!({"name": "Say", "trigger": {"type": "onboarding_started"}, "actions": [{"type": "notify", "to": [f.t.user], "message": "{record.name} has begun"}]})).await;
    profile(&f.t, &f.new, json!({"job_role_id": role["id"]})).await; kit::run(&f.t).await; kit::run(&f.t).await;
    let l = f.t.get("/onboarding/journeys").await; assert_eq!((l["total"].as_i64(), l["data"][0]["role"].as_str()), (Some(1), Some("Lead")), "{l} {:?}", kit::runs(&f.t, &a).await); assert_eq!(kit::runs(&f.t, &b).await.len(), 1); assert!(f.t.get("/notifications").await.to_string().contains("nia has begun"));
}

#[tokio::test]
async fn plans_come_back_and_a_way_is_ended_reopened_and_added_to() {
    let f = firm().await; let today = f.t.today().await; let p = format!("/onboarding/plans/{}", id(&f.plan));
    // A whole draft is saved in one go, and a plan that was deleted comes back as it was.
    let d = f.t.get(&p).await; let mut c = d["draft"].clone(); c["phases"][0]["name"] = json!("Before you come"); let s = f.t.put(&format!("{p}/draft"), json!({"rev": d["rev"], "content": c})).await; assert_eq!(s["changed"], true, "{s}");
    f.t.del(&p).await; assert_eq!(f.t.get("/onboarding/plans").await["data"], json!([])); f.boss.fails(Method::DELETE, &p, Value::Null, 403).await; f.t.post(&format!("{p}/bring-back"), Value::Null).await; assert_eq!(f.t.get("/onboarding/plans").await["data"][0]["name"], "Everybody");
    f.new.fails(Method::PUT, &format!("{p}/draft"), json!({"rev": 1, "content": c}), 403).await; f.new.fails(Method::GET, "/onboarding/choices", Value::Null, 403).await; assert!(f.t.get("/onboarding/choices").await["roles"].is_array());
    f.t.patch(&p, json!({"everybody": true})).await; let l = f.t.get(&format!("/onboarding/suggest?user_id={}", f.new.user)).await; assert_eq!(l["plans"][0]["name"], "Everybody", "{l}");
    // One more step, for this person alone.
    let j = start(&f, today).await; let w = format!("/onboarding/journeys/{}", id(&j)); f.new.fails(Method::POST, &format!("{w}/steps"), json!({"title": "Mine"}), 403).await; f.boss.post(&format!("{w}/steps"), json!({"title": "Meet the night shift"})).await; assert_eq!(way(&f.new, &j).await["steps_total"], 7);
    // Ended: nothing can be ticked until it is reopened.
    f.new.fails(Method::POST, &format!("{w}/end"), json!({}), 403).await; f.boss.post(&format!("{w}/end"), json!({"why": "Starts next year"})).await; let v = way(&f.boss, &j).await; assert_eq!(v["status"], "ended"); f.boss.fails(Method::POST, &at(&v, "Order a laptop", "/done"), json!({}), 409).await;
    f.boss.post(&format!("{w}/reopen"), Value::Null).await; f.boss.post(&at(&v, "Order a laptop", "/done"), json!({})).await; assert_eq!(way(&f.boss, &j).await["steps_done"], 1);
    // A kept answer is corrected by whoever leads, and taken away again.
    let s = id(step(&v, "Coffee")).to_string(); f.boss.post("/onboarding/questions", json!({"step_id": s, "question": "Where?", "answer": "Downstairs"})).await; let k = f.boss.get("/onboarding/questions").await["kept"][0].clone(); let q = format!("/onboarding/questions/{}", id(&k));
    f.new.fails(Method::PATCH, &q, json!({"answer": "Nowhere"}), 403).await; f.boss.patch(&q, json!({"answer": "Upstairs"})).await; assert_eq!(f.boss.get("/onboarding/questions").await["kept"][0]["answer"], "Upstairs"); f.boss.del(&q).await; assert_eq!(f.boss.get("/onboarding/questions").await["kept"], json!([]));
}

#[tokio::test]
async fn an_agreement_is_prepared_for_the_new_person_and_never_sent_from_here() {
    let f = firm().await; let today = f.t.today().await; let l = f.t.get("/r/agreement_templates?limit=50").await; let tpl = l["data"].as_array().unwrap().iter().find(|x| x["name"].as_str().unwrap().to_lowercase().contains("confidential") || x["name"].as_str().unwrap().contains("NDA")).unwrap_or(&l["data"][0]).clone();
    let plan = plan(&f.t, "Papers", json!({"phases": [{"name": "First day", "day": 0, "until": 0, "steps": [{"title": "Sign", "kind": "sign", "materials": [{"kind": "agreement_template", "of": tpl["id"]}]}]}]})).await;
    let j = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [plan["id"]], "start_date": today, "manager_id": f.boss.user})).await["data"][0].clone(); let v = way(&f.t, &j).await;
    f.new.fails(Method::POST, &at(&v, "Sign", "/agreement"), Value::Null, 403).await; f.new.fails(Method::POST, &at(&v, "Sign", "/done"), json!({}), 409).await;
    let r = f.t.post(&at(&v, "Sign", "/agreement"), Value::Null).await; assert_eq!(r["agreement"]["status"], "draft", "{r}"); assert_eq!(r["status"], "open"); f.t.fails(Method::POST, &at(&v, "Sign", "/agreement"), Value::Null, 409).await;
}

/// The last signature finishes the step, and with it the whole way when nothing else is open.
#[tokio::test]
async fn a_step_to_sign_is_done_once_everybody_has_signed() {
    let f = firm().await; let today = f.t.today().await; let tpl = f.t.get("/r/agreement_templates?limit=1").await["data"][0].clone();
    let plan = plan(&f.t, "Papers", json!({"phases": [{"name": "First day", "day": 0, "until": 0, "steps": [{"title": "Sign", "kind": "sign", "materials": [{"kind": "agreement_template", "of": tpl["id"]}]}]}]})).await;
    let j = f.t.post("/onboarding/journeys", json!({"people": [{"user_id": f.new.user}], "plan_ids": [plan["id"]], "start_date": today, "manager_id": f.boss.user})).await["data"][0].clone(); let v = way(&f.t, &j).await;
    let a = f.t.sent(json!({"title": "Confidentiality"}), &[sign::person("Nia", 1), sign::person("Mia", 2)]).await; let mut tx = f.t.system().await;
    sqlx::query("update onboarding_steps set agreement_id = $1 where id = $2").bind(biz::uid(id(&a["agreement"]))).bind(biz::uid(id(step(&v, "Sign")))).execute(&mut *tx.c).await.unwrap(); tx.commit().await.unwrap();
    f.t.jobs().await; f.t.mailed("Nia").await.unwrap().sign().await; f.t.jobs().await; let v = way(&f.t, &j).await; assert_eq!((&step(&v, "Sign")["status"], &v["status"]), (&json!("open"), &json!("active")), "one name is still missing");
    f.t.mailed("Mia").await.unwrap().sign().await; f.t.jobs().await; let v = way(&f.t, &j).await; assert_eq!((&step(&v, "Sign")["status"], &v["status"]), (&json!("done"), &json!("done")));
}
