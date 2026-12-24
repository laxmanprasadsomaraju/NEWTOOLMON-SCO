//! Asana REST API 1.0 (developers.asana.com). Also reads its JSON file export, which has the same shapes.
use super::{Client, id, put, references};
use crate::{error::Result, migrate::{Col, Comment, Row, Stage, Table}};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

const FIELDS: &str = "gid,name,notes,completed,due_on,due_at,start_on,assignee.name,assignee.email,memberships.project.gid,memberships.section.gid,memberships.section.name,parent.gid,num_subtasks,tags.name,dependencies.gid,custom_fields.gid,custom_fields.name,custom_fields.resource_subtype,custom_fields.enum_value.name,custom_fields.enum_value.color,custom_fields.multi_enum_values.name,custom_fields.multi_enum_values.color,custom_fields.number_value,custom_fields.text_value,custom_fields.date_value,custom_fields.people_value.name,custom_fields.people_value.email,custom_fields.display_value";

/// Follows `next_page.offset` until the collection ends.
async fn all(c: &Client, path: &str, q: &[(&str, &str)]) -> Result<Vec<Value>> {
    let (mut out, mut offset) = (vec![], None::<String>);
    loop {
        let v = c.send(|| { let r = c.http.get(format!("{}/api/1.0{path}", c.base)).bearer_auth(c.cred("token")).query(q).query(&[("limit", "100")]); match &offset { Some(o) => r.query(&[("offset", o)]), None => r } }).await?;
        out.extend(v["data"].as_array().cloned().unwrap_or_default());
        match v["next_page"]["offset"].as_str() { Some(o) => offset = Some(o.into()), None => return Ok(out) }
    }
}

pub async fn pull(c: &Client, st: &mut Stage) -> Result<()> {
    for w in all(c, "/workspaces", &[("opt_fields", "name")]).await? {
        let wid = id(&w["gid"]);
        let users: HashMap<String, Value> = all(c, "/users", &[("workspace", &wid), ("opt_fields", "name,email")]).await?.into_iter().map(|u| (id(&u["gid"]), u)).collect();
        for p in all(c, "/projects", &[("workspace", &wid), ("archived", "false"), ("opt_fields", "name")]).await? {
            let pid = id(&p["gid"]); let mut t = table(&pid, p["name"].as_str().unwrap_or("Project"));
            t.workspace = json!({"id": wid, "name": w["name"]});
            t.groups = all(c, &format!("/projects/{pid}/sections"), &[("opt_fields", "name")]).await?.iter().map(|s| json!({"id": s["gid"], "name": s["name"]})).collect();
            for s in all(c, &format!("/projects/{pid}/custom_field_settings"), &[("opt_fields", "custom_field.gid,custom_field.name,custom_field.resource_subtype,custom_field.enum_options.name,custom_field.enum_options.color,custom_field.enum_options.enabled")]).await? { t.cols.push(field_col(&s["custom_field"])); }
            let t = st.table(t)?;
            // Subtasks are fetched per parent; a stack keeps parents ahead of their children at any depth.
            let mut stack: Vec<(Value, Option<String>)> = all(c, "/tasks", &[("project", &pid), ("opt_fields", FIELDS)]).await?.into_iter().rev().map(|x| (x, None)).collect();
            while let Some((x, parent)) = stack.pop() {
                let gid = id(&x["gid"]);
                let mut r = task(&x, &mut st.tables[t], Some(&users));
                if parent.is_some() { r.cells.shift_remove("group"); }
                if let Some(p) = parent { r.cells.insert("parent".into(), p.into()); }
                if x["num_subtasks"].as_i64().unwrap_or(0) > 0 { stack.extend(all(c, &format!("/tasks/{gid}/subtasks"), &[("opt_fields", FIELDS)]).await?.into_iter().rev().map(|s| (s, Some(gid.clone())))); }
                if c.comments {
                    r.comments = all(c, &format!("/tasks/{gid}/stories"), &[("opt_fields", "resource_subtype,text,created_at,created_by.name,created_by.gid")]).await?.iter().filter(|s| s["resource_subtype"] == "comment_added")
                        .map(|s| Comment { id: id(&s["gid"]), author: users.get(&id(&s["created_by"]["gid"])).and_then(|u| u["email"].as_str()).or(s["created_by"]["name"].as_str()).unwrap_or_default().into(), text: s["text"].as_str().unwrap_or_default().into(), at: s["created_at"].as_str().map(Into::into), parent: None }).collect();
                }
                st.row(t, r).await?;
            }
        }
    }
    Ok(())
}

pub fn table(key: &str, name: &str) -> Table {
    Table { key: key.into(), name: name.into(), target: "board".into(), item_name: Some("Task".into()), global_ids: true,
        cols: [("id", "ID", "text", "id"), ("name", "Name", "text", "name"), ("group", "Section", "text", "group"), ("parent", "Parent task", "text", "parent"), ("notes", "Description", "long_text", "description"), ("done", "Completed", "checkbox", "new"), ("assignee", "Assignee", "people", "new"), ("start", "Start date", "date", "new"), ("due", "Due date", "date", "new"), ("tags", "Tags", "tags", "new"), ("deps", "Dependencies", "dependency", "new")].map(|(k, n, ty, to)| Col::new(k, n, ty, to)).into(), ..Default::default() }
}

/// Named palette colours such as "blue-green", nearest of ours.
fn color(v: &Value) -> Value { match v.as_str().unwrap_or_default() { "green" | "yellow-green" | "blue-green" => "#30a46c", "red" => "#e5484d", "orange" | "yellow-orange" => "#f76b15", "yellow" => "#ffc53d", "blue" | "aqua" => "#0091ff", "purple" | "indigo" => "#8e4ec6", "magenta" | "hot-pink" | "pink" => "#e93d82", _ => return Value::Null }.into() }
fn field_col(f: &Value) -> Col {
    let ty = match f["resource_subtype"].as_str().unwrap_or_default() { "enum" => "status", "multi_enum" => "dropdown", "number" => "number", "date" => "date", "people" => "people", _ => "text" };
    let options: Vec<Value> = f["enum_options"].as_array().into_iter().flatten().filter(|o| o["enabled"] != false).map(|o| json!({"label": o["name"], "color": color(&o["color"])})).collect();
    Col { settings: match ty { "status" => json!({"options": options}), "dropdown" => json!({"options": options, "multiple": true}), "people" => json!({"multiple": true}), _ => json!({}) }, ..Col::new(format!("f:{}", id(&f["gid"])), f["name"].as_str().unwrap_or("Field"), ty, "new") }
}

/// One task as a row. Custom fields the project didn't declare (or a file mentions) add their column.
pub fn task(x: &Value, t: &mut Table, users: Option<&HashMap<String, Value>>) -> Row {
    let mut m = Map::new();
    let person = |u: &Value| { let known = users.and_then(|us| us.get(&id(&u["gid"]))); json!({"name": u["name"], "email": known.map_or(&u["email"], |k| &k["email"])}) };
    put(&mut m, "id", id(&x["gid"]).into()); put(&mut m, "name", x["name"].clone()); put(&mut m, "parent", id(&x["parent"]["gid"]).into()); put(&mut m, "notes", x["notes"].clone());
    // A task can sit in several projects; take its section in this one.
    let memberships = x["memberships"].as_array().cloned().unwrap_or_default();
    if let Some(s) = memberships.iter().find(|p| id(&p["project"]["gid"]) == t.key).or(memberships.first()).map(|p| &p["section"]).filter(|s| s["name"].is_string()) { put(&mut m, "group", json!({"id": s["gid"], "name": s["name"]})); }
    m.insert("done".into(), json!(x["completed"] == true)); if x["assignee"].is_object() { put(&mut m, "assignee", person(&x["assignee"])); }
    put(&mut m, "start", x["start_on"].clone()); put(&mut m, "due", if x["due_at"].is_string() { x["due_at"].clone() } else { x["due_on"].clone() });
    put(&mut m, "tags", json!(x["tags"].as_array().into_iter().flatten().map(|g| g["name"].clone()).collect::<Vec<_>>()));
    put(&mut m, "deps", references("item", x["dependencies"].as_array().into_iter().flatten().map(|d| id(&d["gid"])).collect()));
    for f in x["custom_fields"].as_array().into_iter().flatten() {
        let key = format!("f:{}", id(&f["gid"]));
        if !t.cols.iter().any(|c| c.key == key) { t.cols.push(field_col(f)); }
        let opt = |o: &Value| json!({"label": o["name"], "color": color(&o["color"])});
        put(&mut m, &key, match f["resource_subtype"].as_str().unwrap_or_default() {
            "enum" => if f["enum_value"].is_object() { opt(&f["enum_value"]) } else { Value::Null }, "multi_enum" => json!(f["multi_enum_values"].as_array().into_iter().flatten().map(opt).collect::<Vec<_>>()),
            "number" => f["number_value"].clone(), "date" => if f["date_value"]["date_time"].is_string() { f["date_value"]["date_time"].clone() } else { f["date_value"]["date"].clone() },
            "people" => json!(f["people_value"].as_array().into_iter().flatten().map(person).collect::<Vec<_>>()), "text" => f["text_value"].clone(), _ => f["display_value"].clone(),
        });
    }
    Row { cells: m, ..Default::default() }
}
