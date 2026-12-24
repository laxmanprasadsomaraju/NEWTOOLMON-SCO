//! ClickUp REST API v2 (developer.clickup.com). Every list becomes a board; statuses keep their colours.
use super::{Client, id, put, reference, references};
use crate::{error::Result, migrate::{Col, Comment, Row, Stage, Table}};
use serde_json::{Map, Value, json};

async fn get(c: &Client, path: &str, q: &[(&str, String)]) -> Result<Value> { c.send(|| c.http.get(format!("{}/api/v2{path}", c.base)).header("Authorization", c.cred("token")).query(q)).await }
fn arr(v: &Value) -> Vec<Value> { v.as_array().cloned().unwrap_or_default() }
/// Milliseconds sent as a string or number.
fn ms(v: &Value) -> Option<i64> { id(v).parse().ok() }
fn date(v: &Value) -> Value { ms(v).and_then(chrono::DateTime::from_timestamp_millis).map_or(Value::Null, |d| d.format("%Y-%m-%d").to_string().into()) }
fn person(u: &Value) -> Value { json!({"name": u["username"], "email": u["email"]}) }

pub async fn pull(c: &Client, st: &mut Stage) -> Result<()> {
    let teams = arr(&get(c, "/team", &[]).await?["teams"]);
    let mut time = vec![];
    for team in &teams {
        for space in arr(&get(c, &format!("/team/{}/space", id(&team["id"])), &[("archived", "false".into())]).await?["spaces"]) {
            let sid = id(&space["id"]); let ws = json!({"id": sid, "name": space["name"]});
            let mut lists = arr(&get(c, &format!("/space/{sid}/list"), &[("archived", "false".into())]).await?["lists"]);
            for f in arr(&get(c, &format!("/space/{sid}/folder"), &[("archived", "false".into())]).await?["folders"]) { lists.extend(arr(&get(c, &format!("/folder/{}/list", id(&f["id"])), &[("archived", "false".into())]).await?["lists"])); }
            for l in lists { list(c, st, &l, &ws).await?; }
        }
        let members: Vec<String> = arr(&team["members"]).iter().map(|m| id(&m["user"]["id"])).filter(|i| !i.is_empty()).collect();
        time.extend(entries(c, &id(&team["id"]), &members).await?);
    }
    if time.is_empty() { return Ok(()); }
    let t = st.table(Table { key: "time".into(), name: "Time entries".into(), target: "time_entries".into(), global_ids: true, cols: [("id", "ID", "text", "id"), ("item", "Task", "relation", "item_id"), ("user", "Person", "people", "user_id"), ("date", "Date", "date", "date"), ("minutes", "Minutes", "number", "minutes"), ("note", "Note", "long_text", "note"), ("billable", "Billable", "checkbox", "billable")].map(|(k, n, ty, to)| Col::new(k, n, ty, to)).into(), ..Default::default() })?;
    for e in time {
        // A running timer has a negative duration; it isn't finished work.
        let Some(d) = ms(&e["duration"]).filter(|d| *d > 0) else { continue };
        let mut m = Map::new(); put(&mut m, "id", id(&e["id"]).into()); put(&mut m, "item", reference("item", &e["task"]["id"])); put(&mut m, "user", person(&e["user"])); put(&mut m, "date", date(&e["start"])); put(&mut m, "minutes", json!((d as f64 / 60000.0).round())); put(&mut m, "note", e["description"].clone()); m.insert("billable".into(), json!(e["billable"] == true));
        st.row(t, Row { cells: m, ..Default::default() }).await?;
    }
    Ok(())
}

/// Entries are served for one date range at a time; asking for all members needs their ids.
async fn entries(c: &Client, team: &str, members: &[String]) -> Result<Vec<Value>> {
    let now = chrono::Utc::now().timestamp_millis(); let year = 365 * 86_400_000i64; let mut out = vec![];
    for y in 0..5 { let mut q = vec![("start_date", (now - (y + 1) * year).to_string()), ("end_date", (now - y * year).to_string())]; if !members.is_empty() { q.push(("assignee", members.join(","))); } let page = arr(&get(c, &format!("/team/{team}/time_entries"), &q).await?["data"]); if page.is_empty() { break; } out.extend(page); }
    Ok(out)
}

async fn list(c: &Client, st: &mut Stage, l: &Value, ws: &Value) -> Result<()> {
    let lid = id(&l["id"]);
    let detail = get(c, &format!("/list/{lid}"), &[]).await?;
    let fields = arr(&get(c, &format!("/list/{lid}/field"), &[]).await?["fields"]);
    let statuses: Vec<Value> = arr(&detail["statuses"]).iter().map(|s| json!({"label": s["status"], "color": s["color"], "done": matches!(s["type"].as_str(), Some("closed" | "done"))})).collect();
    let mut cols: Vec<Col> = [("id", "ID", "text", "id"), ("name", "Name", "text", "name"), ("parent", "Parent task", "text", "parent"), ("description", "Description", "long_text", "description"), ("people", "Assignees", "people", "new"), ("priority", "Priority", "status", "new"), ("start", "Start date", "date", "new"), ("due", "Due date", "date", "new"), ("tags", "Tags", "tags", "new"), ("estimate", "Estimate (h)", "number", "new"), ("points", "Points", "number", "new"), ("deps", "Dependencies", "dependency", "new")].map(|(k, n, ty, to)| Col::new(k, n, ty, to)).into();
    cols.insert(2, Col { settings: json!({"options": statuses}), ..Col::new("status", "Status", "status", "new") });
    for f in &fields {
        let (ty, target) = match f["type"].as_str().unwrap_or_default() { "drop_down" => ("status", "new"), "labels" => ("dropdown", "new"), "number" | "currency" => ("number", "new"), "emoji" => ("rating", "new"), "manual_progress" | "automatic_progress" => ("progress", "new"), "date" => ("date", "new"), "checkbox" => ("checkbox", "new"), "email" => ("email", "new"), "phone" => ("phone", "new"), "url" => ("link", "new"), "users" => ("people", "new"), "location" => ("location", "new"), "text" => ("long_text", "new"), "short_text" => ("text", "new"), "tasks" | "list_relationship" => ("relation", "skip"), _ => ("text", "skip") };
        let cfg = &f["type_config"]; let options = || arr(&cfg["options"]).iter().map(|o| json!({"label": o["name"].as_str().or(o["label"].as_str()), "color": o["color"].as_str().filter(|c| c.len() == 7)})).collect::<Vec<_>>();
        cols.push(Col { settings: match ty { "status" => json!({"options": options()}), "dropdown" => json!({"options": options(), "multiple": true}), "number" if f["type"] == "currency" => json!({"unit": cfg["currency_type"], "unit_position": "left"}), "rating" => json!({"max": cfg["count"].as_i64().unwrap_or(5)}), _ => json!({"multiple": true}) }, ..Col::new(format!("f:{}", id(&f["id"])), f["name"].as_str().unwrap_or("Field"), ty, target) });
    }
    let t = st.table(Table { key: lid.clone(), name: l["name"].as_str().unwrap_or("List").into(), target: "board".into(), cols, workspace: ws.clone(), item_name: Some("Task".into()), global_ids: true, ..Default::default() })?;
    for page in 0.. {
        let v = get(c, &format!("/list/{lid}/task"), &[("page", page.to_string()), ("subtasks", "true".into()), ("include_closed", "true".into()), ("archived", "false".into())]).await?;
        let tasks = arr(&v["tasks"]); let n = tasks.len();
        for x in tasks { task(c, st, t, &x).await?; }
        // 100 is a full page; newer versions also say so explicitly.
        if n == 0 || v["last_page"] == true || (v["last_page"].is_null() && n < 100) { return Ok(()); }
    }
    Ok(())
}

async fn task(c: &Client, st: &mut Stage, t: usize, x: &Value) -> Result<()> {
    let tid = id(&x["id"]); let mut m = Map::new();
    put(&mut m, "id", tid.clone().into()); put(&mut m, "name", x["name"].clone()); put(&mut m, "parent", id(&x["parent"]).into());
    put(&mut m, "description", x["text_content"].as_str().or(x["description"].as_str()).unwrap_or_default().into());
    put(&mut m, "status", json!({"label": x["status"]["status"], "color": x["status"]["color"]})); put(&mut m, "people", json!(arr(&x["assignees"]).iter().map(person).collect::<Vec<_>>()));
    if x["priority"].is_object() { put(&mut m, "priority", json!({"label": x["priority"]["priority"], "color": x["priority"]["color"]})); }
    put(&mut m, "start", date(&x["start_date"])); put(&mut m, "due", date(&x["due_date"])); put(&mut m, "tags", json!(arr(&x["tags"]).iter().map(|g| json!({"label": g["name"], "color": g["tag_bg"].as_str().filter(|c| c.len() == 7)})).collect::<Vec<_>>()));
    if let Some(e) = ms(&x["time_estimate"]) { put(&mut m, "estimate", json!((e as f64 / 36000.0).round() / 100.0)); } put(&mut m, "points", x["points"].clone());
    // Each entry reads "task_id waits for depends_on"; the ones naming us as the waiter are ours.
    put(&mut m, "deps", references("item", arr(&x["dependencies"]).iter().filter(|d| id(&d["task_id"]) == tid).map(|d| id(&d["depends_on"])).filter(|i| !i.is_empty()).collect()));
    for f in arr(&x["custom_fields"]) { if !f["value"].is_null() { put(&mut m, &format!("f:{}", id(&f["id"])), custom(&f)); } }
    let mut comments = vec![];
    // Only tasks that have comments are asked for them, when the service says so; otherwise all are.
    if c.comments && x["comment_count"].as_i64() != Some(0) {
        let mut q: Vec<(&str, String)> = vec![];
        loop {
            let page = arr(&get(c, &format!("/task/{tid}/comment"), &q).await?["comments"]);
            for k in &page {
                let at = ms(&k["date"]).and_then(chrono::DateTime::from_timestamp_millis).map(|d| d.to_rfc3339());
                comments.push(Comment { id: id(&k["id"]), author: [&k["user"]["email"], &k["user"]["username"]].into_iter().find_map(Value::as_str).unwrap_or_default().into(), text: k["comment_text"].as_str().unwrap_or_default().into(), at, parent: None });
            }
            let Some(last) = page.last().filter(|_| page.len() >= 25) else { break };
            q = vec![("start", id(&last["date"])), ("start_id", id(&last["id"]))];
        }
        comments.reverse();
    }
    st.row(t, Row { cells: m, comments, ..Default::default() }).await
}

fn custom(f: &Value) -> Value {
    let v = &f["value"]; let opts = arr(&f["type_config"]["options"]);
    match f["type"].as_str().unwrap_or_default() {
        // The value is the option's position, or its id in newer workspaces.
        "drop_down" => opts.iter().find(|o| id(&o["id"]) == id(v) || id(&o["orderindex"]) == id(v)).map_or(Value::Null, |o| json!({"label": o["name"], "color": o["color"]})),
        "labels" => json!(arr(v).iter().filter_map(|i| opts.iter().find(|o| id(&o["id"]) == id(i))).map(|o| json!({"label": o["label"], "color": o["color"]})).collect::<Vec<_>>()),
        "date" => date(v), "checkbox" => json!(v == true || v == "true"), "users" => json!(arr(v).iter().map(person).collect::<Vec<_>>()),
        "location" => json!({"address": v["formatted_address"], "lat": v["location"]["lat"], "lng": v["location"]["lng"]}),
        "manual_progress" | "automatic_progress" => v["percent_completed"].as_f64().map(|p| json!(p)).or_else(|| v["percent_complete"].as_f64().map(|p| json!(p))).unwrap_or_default(),
        "number" | "currency" => id(v).parse::<f64>().map_or(Value::Null, |n| json!(n)),
        _ => v.clone(),
    }
}
