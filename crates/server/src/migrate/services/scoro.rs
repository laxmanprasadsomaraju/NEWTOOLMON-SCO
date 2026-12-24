//! Scoro API v2 (api.scoro.com/api/v2). Everything is a POST with the key in the body; errors arrive with HTTP 200.
use super::{Client, id, put, reference};
use crate::{error::{Error, Result, bad}, migrate::{Col, Row, Stage, Table, values::text}};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, time::Duration};

/// Detailed lists carry nested data (lines, phases, addresses) and are capped at 25 rows a page.
async fn all(c: &Client, module: &str, request: Value) -> Result<Vec<Value>> {
    let mut out = vec![];
    for page in 1.. {
        let mut tries = 0;
        let v = loop {
            let body = json!({"apiKey": c.cred("api_key"), "company_account_id": c.cred("company_account_id"), "lang": "eng", "per_page": 25, "page": page, "detailed_response": true, "request": request});
            let v = c.send(|| c.http.post(format!("{}/api/v2/{module}/list", c.base)).json(&body)).await?;
            if v["status"] == "OK" { break v; }
            match id(&v["statusCode"]).as_str() {
                "429" | "503" | "500" | "408" if tries < 6 => { tries += 1; tokio::time::sleep(Duration::from_secs(2)).await; }
                "401" | "403" => return Err(Error::Field { field: "credentials".into(), message: format!("Scoro refused access to {module}. Check the API key and the company account ID.") }),
                _ => return bad(format!("Scoro couldn't list {module}{}", c.reason(&v))),
            }
        };
        // Lists are arrays, or objects keyed by id in some modules.
        let rows: Vec<Value> = match &v["data"] { Value::Array(a) => a.clone(), Value::Object(m) => m.values().cloned().collect(), _ => vec![] };
        let n = rows.len(); out.extend(rows);
        if n < 25 { break; }
    }
    Ok(out)
}
fn on(v: &Value) -> bool { v == true || matches!(id(v).as_str(), "1" | "true") }
/// `HH:ii:ss` to minutes.
fn minutes(v: &Value) -> Option<i64> { let s = v.as_str()?; let mut p = s.split(':').map(|x| x.parse::<i64>().ok()); Some(p.next()?? * 60 + p.next()?? + i64::from(p.next().flatten().unwrap_or(0) >= 30)) }
/// "0000-00-00" and "0" are this API's empty dates.
fn date(v: &Value) -> Value { v.as_str().filter(|s| s.len() >= 10 && !s.starts_with("0000")).map_or(Value::Null, |s| s[..s.floor_char_boundary(10)].into()) }
fn first(v: &Value) -> Value { let v = if let Value::Array(a) = v { a.first().cloned().unwrap_or_default() } else { v.clone() }; if v["value"].is_string() { v["value"].clone() } else { v } }
/// Text fields hold editor HTML.
fn plain(v: &Value) -> Value {
    let s = v.as_str().unwrap_or_default(); if !s.contains('<') && !s.contains('&') { return s.into(); }
    let mut out = String::new(); let mut rest = s;
    while let Some(i) = rest.find('<') { out.push_str(&rest[..i]); let Some(j) = rest[i..].find('>') else { out.push_str(&rest[i..]); rest = ""; break }; let tag = rest[i + 1..i + j].to_lowercase(); if tag.starts_with("br") || tag.starts_with("/p") || tag.starts_with("/li") || tag.starts_with("/div") { out.push('\n'); } rest = &rest[i + j + 1..]; }
    out.push_str(rest);
    for (a, b) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")] { out = out.replace(a, b); }
    out.trim().into()
}
fn table(key: &str, name: &str, target: &str, cols: &[(&str, &str, &str, &str)]) -> Table { Table { key: key.into(), name: name.into(), target: target.into(), global_ids: true, cols: cols.iter().map(|(k, n, ty, to)| Col::new(*k, *n, ty, to)).collect(), ..Default::default() } }
/// Their custom fields become ours, named by key because lists don't include display names.
fn custom(st: &mut Stage, t: usize, x: &Value, m: &mut Map<String, Value>) {
    for (k, v) in x["custom_fields"].as_object().into_iter().flatten() {
        let v = if v.is_object() { text(v).into() } else { v.clone() }; if text(&v).is_empty() { continue; }
        let key = format!("cf:{k}"); let cols = &mut st.tables[t].cols;
        if !cols.iter().any(|c| c.key == key) { cols.push(Col::new(key.clone(), k.trim_start_matches("c_").replace('_', " "), "text", "new")); }
        put(m, &key, v);
    }
}

pub async fn pull(c: &Client, st: &mut Stage) -> Result<()> {
    let users: HashMap<String, Value> = all(c, "users", json!({})).await?.into_iter().map(|u| (id(&u["id"]), json!({"email": u["email"], "name": u["full_name"].as_str().map(String::from).unwrap_or_else(|| format!("{} {}", text(&u["firstname"]), text(&u["lastname"])))}))).collect();
    let user = |v: &Value| users.get(&id(v)).cloned().unwrap_or_default();

    let contacts = all(c, "contacts", json!({})).await?;
    let persons: std::collections::HashSet<String> = contacts.iter().filter(|x| x["contact_type"] == "person").map(|x| id(&x["contact_id"])).collect();
    let tc = st.table(table("companies", "Companies", "companies", &[("id", "ID", "text", "id"), ("name", "Name", "text", "name"), ("kind", "Type", "status", "kind"), ("email", "Email", "email", "email"), ("phone", "Phone", "phone", "phone"), ("website", "Website", "link", "website"), ("vat", "VAT number", "text", "vat_number"), ("reg", "Registration code", "text", "reg_number"), ("address", "Address", "text", "address"), ("owner", "Manager", "people", "owner_id"), ("tags", "Tags", "tags", "tags"), ("notes", "Comments", "long_text", "notes")]))?;
    let tp = st.table(table("contacts", "Contacts", "contacts", &[("id", "ID", "text", "id"), ("first", "First name", "text", "first_name"), ("last", "Last name", "text", "last_name"), ("company", "Company", "relation", "company_id"), ("email", "Email", "email", "email"), ("phone", "Phone", "phone", "phone"), ("position", "Position", "text", "position"), ("birthday", "Birthday", "date", "birthday"), ("owner", "Manager", "people", "owner_id"), ("tags", "Tags", "tags", "tags"), ("notes", "Comments", "long_text", "notes")]))?;
    for x in &contacts {
        let person = x["contact_type"] == "person"; let t = if person { tp } else { tc }; let mut m = Map::new(); let reach = &x["means_of_contact"];
        put(&mut m, "id", id(&x["contact_id"]).into()); put(&mut m, "email", first(&reach["email"])); put(&mut m, "phone", [first(&reach["mobile"]), first(&reach["phone"])].into_iter().find(|v| !text(v).is_empty()).unwrap_or_default());
        put(&mut m, "owner", user(&x["manager_id"])); put(&mut m, "tags", x["tags"].clone()); put(&mut m, "notes", plain(&x["comments"]));
        if person {
            put(&mut m, "first", if text(&x["name"]).is_empty() { x["lastname"].clone() } else { x["name"].clone() }); if !text(&x["name"]).is_empty() { put(&mut m, "last", x["lastname"].clone()); }
            put(&mut m, "company", reference("company", &x["related_companies"][0]["related_company_id"])); put(&mut m, "position", x["position"].clone()); put(&mut m, "birthday", date(&x["birthday"]));
        } else {
            put(&mut m, "name", x["name"].clone()); put(&mut m, "kind", if on(&x["is_supplier"]) && !on(&x["is_client"]) { "supplier" } else { "client" }.into()); put(&mut m, "website", first(&reach["website"])); put(&mut m, "vat", x["vatno"].clone()); put(&mut m, "reg", x["id_code"].clone());
            let a = &x["addresses"][0]; if a.is_object() { put(&mut m, "address", json!({"street": a["street"], "city": a["city"], "region": a["county"], "postal_code": a["zipcode"], "country": a["country"]}).as_object().map(|o| o.iter().filter(|(_, v)| !text(v).is_empty()).map(|(k, v)| (k.clone(), v.clone())).collect::<Map<_, _>>()).map(Value::Object).unwrap_or_default()); }
        }
        custom(st, t, x, &mut m); st.row(t, Row { cells: m, ..Default::default() }).await?;
    }

    let t = st.table(table("products", "Products", "products", &[("id", "ID", "text", "id"), ("name", "Name", "text", "name"), ("code", "Code", "text", "code"), ("price", "Price", "number", "price"), ("cost", "Buying price", "number", "cost"), ("unit", "Unit", "text", "unit"), ("description", "Description", "long_text", "description"), ("category", "Tag", "text", "category")]))?;
    for x in all(c, "products", json!({})).await? {
        let mut m = Map::new(); for (k, v) in [("id", id(&x["product_id"]).into()), ("name", x["name"].clone()), ("code", x["code"].clone()), ("price", x["price"].clone()), ("cost", x["buying_price"].clone()), ("unit", x["unit"].clone()), ("description", plain(&x["description"])), ("category", x["tag"].clone())] { put(&mut m, k, v); }
        custom(st, t, &x, &mut m); st.row(t, Row { cells: m, ..Default::default() }).await?;
    }

    let t = st.table(table("projects", "Projects", "projects", &[("id", "ID", "text", "id"), ("name", "Name", "text", "name"), ("company", "Company", "relation", "company_id"), ("manager", "Manager", "people", "manager_id"), ("status", "Status", "status", "status"), ("billing", "Billing", "status", "billing"), ("start", "Start date", "date", "start_date"), ("due", "Deadline", "date", "due_date"), ("hours", "Planned hours", "number", "budget_hours"), ("color", "Colour", "text", "color"), ("tags", "Tags", "tags", "tags"), ("description", "Description", "long_text", "description")]))?;
    let mut phases = vec![];
    for x in all(c, "projects", json!({})).await? {
        let pid = id(&x["project_id"]); let mut m = Map::new();
        let status = match x["status"].as_str() { Some("cancelled") => "cancelled", Some("completed") => "completed", Some("pending" | "future") => "planned", _ => "active" };
        let billing = match (x["project_type"].as_str(), x["revenue_calc_model"].as_str()) { (Some("retainer"), _) => "retainer", (Some("internal"), _) => "non_billable", (_, Some("tm_capped" | "tm_not_capped")) => "time_materials", _ => "fixed" };
        for (k, v) in [("id", pid.clone().into()), ("name", x["project_name"].clone()), ("company", reference("company", &x["company_id"])), ("manager", user(&x["manager_id"])), ("status", status.into()), ("billing", billing.into()), ("start", date(&x["date"])), ("due", date(&x["deadline"])), ("hours", minutes(&x["duration"]).filter(|n| *n > 0).map_or(Value::Null, |n| json!(n as f64 / 60.0))), ("color", x["color"].clone()), ("tags", x["tags"].clone()), ("description", plain(&x["description"]))] { put(&mut m, k, v); }
        custom(st, t, &x, &mut m); st.row(t, Row { cells: m, ..Default::default() }).await?;
        phases.extend(x["phases"].as_array().into_iter().flatten().map(|p| (pid.clone(), p.clone())));
    }
    if !phases.is_empty() {
        let t = st.table(table("phases", "Project phases", "project_phases", &[("id", "ID", "text", "id"), ("project", "Project", "relation", "project_id"), ("name", "Name", "text", "name"), ("start", "Start date", "date", "start_date"), ("due", "End date", "date", "due_date"), ("milestone", "Milestone", "checkbox", "is_milestone")]))?;
        for (pid, p) in phases { let mut m = Map::new(); for (k, v) in [("id", id(&p["id"]).into()), ("project", reference("project", &pid.into())), ("name", p["title"].clone()), ("start", date(&p["start_date"])), ("due", date(&p["end_date"])), ("milestone", json!(p["type"] == "milestone"))] { put(&mut m, k, v); } st.row(t, Row { cells: m, ..Default::default() }).await?; }
    }

    let mut tt = table("tasks", "Tasks", "board", &[("id", "ID", "text", "id"), ("name", "Name", "text", "name"), ("parent", "Parent task", "text", "parent"), ("description", "Description", "long_text", "description"), ("people", "Assignees", "people", "new"), ("status", "Status", "status", "new"), ("priority", "Priority", "status", "new"), ("start", "Start date", "date", "new"), ("due", "Due date", "date", "new"), ("planned", "Planned (h)", "number", "new"), ("project", "Project", "record", "new"), ("company", "Company", "record", "new")]);
    tt.item_name = Some("Task".into());
    for col in &mut tt.cols { match col.key.as_str() { "project" => col.settings = json!({"resource": "projects"}), "company" => col.settings = json!({"resource": "companies"}), "people" => col.settings = json!({"multiple": true}), _ => {} } }
    let t = st.table(tt)?;
    for x in all(c, "tasks", json!({"include_subtasks": 1})).await? {
        let mut m = Map::new(); let done = on(&x["is_completed"]);
        let status = if done { json!({"label": "Done", "color": "#30a46c", "done": true}) } else { x["status_name"].as_str().filter(|s| !s.is_empty()).unwrap_or("To do").into() };
        let ids = x["related_users"].as_array().cloned().unwrap_or_default();
        for (k, v) in [("id", id(&x["event_id"]).into()), ("name", x["event_name"].clone()), ("parent", { let p = id(&x["parent_id"]); if p == "0" { Value::Null } else { p.into() } }), ("description", plain(&x["description"])), ("people", json!(ids.iter().map(&user).filter(|u| !u.is_null()).collect::<Vec<_>>())), ("status", status),
            ("priority", match id(&x["priority_id"]).as_str() { "1" => json!({"label": "High", "color": "#e5484d"}), "2" => json!({"label": "Normal", "color": "#0091ff"}), "3" => json!({"label": "Low", "color": "#8b8d98"}), _ => Value::Null }), ("start", date(&x["start_datetime"])), ("due", date(&x["datetime_due"])), ("planned", minutes(&x["duration_planned"]).filter(|n| *n > 0).map_or(Value::Null, |n| json!(n as f64 / 60.0))), ("project", reference("project", &x["project_id"])), ("company", reference("company", &x["company_id"]))] { put(&mut m, k, v); }
        custom(st, t, &x, &mut m); st.row(t, Row { cells: m, ..Default::default() }).await?;
    }

    for (module, name, kind) in [("quotes", "Quotes", "quote"), ("invoices", "Invoices", "invoice")] {
        let t = st.table(table(module, name, "documents", &[("id", "ID", "text", "id"), ("kind", "Type", "status", "kind"), ("number", "Number", "text", "number"), ("title", "Title", "text", "title"), ("status", "Status", "status", "status"), ("company", "Company", "relation", "company_id"), ("contact", "Contact", "relation", "contact_id"), ("project", "Project", "relation", "project_id"), ("date", "Date", "date", "issue_date"), ("due", "Deadline", "date", "due_date"), ("currency", "Currency", "text", "currency"), ("rate", "Exchange rate", "number", "fx_rate"), ("discount", "Discount %", "number", "discount_pct"), ("owner", "Owner", "people", "owner_id"), ("reference", "Reference", "text", "reference"), ("intro", "Description", "long_text", "intro"), ("lines", "Lines", "text", "lines"), ("paid", "Paid", "number", "paid")]))?;
        for x in all(c, module, json!({})).await? {
            let mut m = Map::new();
            let status = match (kind, x["status"].as_str().unwrap_or_default()) { ("quote", "approved" | "completed") => "accepted", ("quote", "declined") => "declined", ("quote", "pending" | "ready") => "sent", ("invoice", "paid") => "paid", ("invoice", _) if on(&x["is_sent"]) => "sent", _ => "draft" };
            let person = id(&x["person_id"]);
            let lines: Vec<Value> = x["lines"].as_array().into_iter().flatten().map(|l| {
                let (name, note) = (text(&l["product_name"]), text(&plain(&l["comment"]))); let title = if name.is_empty() { note.lines().next().unwrap_or("Item").to_string() } else { name };
                let mut o = json!({"name": title, "quantity": l["amount"], "unit_price": l["price"], "unit": l["unit"], "discount_pct": l["discount"], "tax_rate": if l["vat"].is_null() { x["vat"].clone() } else { l["vat"].clone() }, "unit_cost": l["cost"], "product_id": reference("product", &l["product_id"])});
                if !note.is_empty() && note != title { o["description"] = note.into(); } o
            }).collect();
            for (k, v) in [("id", id(&x["id"]).into()), ("kind", kind.into()), ("number", id(&x["no"]).into()), ("title", x["quote_name"].clone()), ("status", status.into()), ("company", reference("company", &x["company_id"])), ("contact", if persons.contains(&person) { reference("contact", &x["person_id"]) } else { Value::Null }), ("project", if id(&x["project_id"]).starts_with('-') { Value::Null } else { reference("project", &x["project_id"]) }), ("date", date(&x["date"])), ("due", date(&x["deadline"])), ("currency", x["currency"].clone()), ("rate", x["currency_rate"].clone()), ("discount", x["discount"].clone()), ("owner", user(&x["owner_id"])), ("reference", x["reference_no"].clone()), ("intro", plain(&x["description"])), ("lines", json!(lines)), ("paid", x["paid_sum"].clone())] { put(&mut m, k, v); }
            custom(st, t, &x, &mut m); st.row(t, Row { cells: m, ..Default::default() }).await?;
        }
    }

    let t = st.table(table("time", "Time entries", "time_entries", &[("id", "ID", "text", "id"), ("item", "Task", "relation", "item_id"), ("user", "Person", "people", "user_id"), ("date", "Date", "date", "date"), ("minutes", "Minutes", "number", "minutes"), ("note", "Description", "long_text", "note"), ("billable", "Billable", "checkbox", "billable")]))?;
    for x in all(c, "timeEntries", json!({})).await? {
        let mut m = Map::new(); let task = x["event_type"] == "task";
        for (k, v) in [("id", id(&x["time_entry_id"]).into()), ("item", if task { reference("item", &x["event_id"]) } else { Value::Null }), ("user", user(&x["user_id"])), ("date", if date(&x["time_entry_date"]).is_null() { date(&x["start_datetime"]) } else { date(&x["time_entry_date"]) }), ("minutes", minutes(&x["duration"]).map_or(Value::Null, |n| json!(n))), ("note", { let d = plain(&x["description"]); if text(&d).is_empty() { x["title"].clone() } else { d } }), ("billable", json!(x["billable_time_type"] != "non_billable"))] { put(&mut m, k, v); }
        st.row(t, Row { cells: m, ..Default::default() }).await?;
    }
    Ok(())
}
