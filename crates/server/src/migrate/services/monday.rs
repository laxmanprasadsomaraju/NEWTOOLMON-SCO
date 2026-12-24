//! monday.com GraphQL API (developer.monday.com, version 2026-10).
use super::{Client, id, put, references, too_heavy};
use crate::{error::{Result, bad}, migrate::{Attachment, Col, Comment, Row, Stage, Table}};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

// Connected, dependency and mirrored values are null in `text`/`value`, so they need their own fragments.
const VALUES: &str = "column_values { id type text value ... on StatusValue { label is_done label_style { color } } ... on BoardRelationValue { linked_item_ids } ... on DependencyValue { linked_item_ids } ... on MirrorValue { display_value } ... on FormulaValue { display_value } ... on FileValue { files { __typename ... on FileAssetValue { asset_id name } ... on FileLinkValue { name url } ... on FileDocValue { url } } } }";
const UPDATES: &str = "query ($ids: [ID!], $limit: Int!, $each: Int!, $page: Int!) { items(ids: $ids, limit: $limit) { id updates(limit: $each, page: $page) { id text_body created_at creator { name email } assets { id name } replies { id text_body created_at creator { name email } assets { id name } } } } }";

/// None when the service finds the request too big.
async fn ask(c: &Client, q: &str, vars: Value) -> Result<Option<Value>> {
    let v = c.send(|| c.http.post(format!("{}/v2", c.base)).header("Authorization", c.cred("token")).header("API-Version", "2026-10").json(&json!({"query": q, "variables": vars}))).await?;
    if too_heavy(&v) { return Ok(None); }
    // Partial data with errors would silently lose rows.
    if v["errors"].as_array().is_some_and(|e| !e.is_empty()) || v["data"].is_null() { return bad(format!("monday.com couldn't answer{}", c.reason(&v))); }
    Ok(Some(v["data"].clone()))
}
async fn query(c: &Client, q: &str, vars: Value) -> Result<Value> { match ask(c, q, vars).await? { Some(d) => Ok(d), None => bad(HEAVY) } }
const HEAVY: &str = "monday.com finds even the smallest request for this account too big. Try again later, or use an export file.";

pub async fn pull(c: &Client, st: &mut Stage) -> Result<()> {
    let mut users: HashMap<String, Value> = HashMap::new();
    for page in 1.. {
        let d = query(c, "query ($page: Int!) { users(limit: 200, page: $page) { id name email } }", json!({"page": page})).await?;
        let list = d["users"].as_array().cloned().unwrap_or_default();
        for u in &list { users.insert(id(&u["id"]), json!({"name": u["name"], "email": u["email"]})); }
        if list.len() < 200 { break; }
    }
    let mut boards = vec![];
    for page in 1.. {
        let d = query(c, "query ($page: Int!) { boards(limit: 50, page: $page, state: active, order_by: created_at) { id name type item_terminology workspace { id name } groups { id title color position } columns { id title type settings } } }", json!({"page": page})).await?;
        let list = d["boards"].as_array().cloned().unwrap_or_default(); let n = list.len();
        // Subitems live on hidden boards of their own and arrive with their parents below.
        boards.extend(list.into_iter().filter(|b| b["type"].as_str().is_none_or(|t| t == "board")));
        if n < 50 { break; }
    }
    for b in &boards { board(c, st, b, &users).await?; }
    Ok(())
}

async fn board(c: &Client, st: &mut Stage, b: &Value, users: &HashMap<String, Value>) -> Result<()> {
    let mut cols = vec![Col::new("~id", "Item ID", "text", "id"), Col::new("~group", "Group", "text", "group"), Col::new("~parent", "Parent item", "text", "parent"), Col::new("~name", "Name", "text", "name")];
    let mut types: HashMap<String, String> = HashMap::new();
    for x in b["columns"].as_array().into_iter().flatten() {
        let (key, mty) = (id(&x["id"]), x["type"].as_str().unwrap_or_default());
        if mty == "name" { continue; }
        let settings = match &x["settings"] { Value::String(s) => serde_json::from_str(s).unwrap_or_default(), o => o.clone() };
        cols.push(made(c, column(&key, x["title"].as_str().unwrap_or("Column"), mty, &settings))); types.insert(key, mty.into());
    }
    let mut groups = b["groups"].as_array().cloned().unwrap_or_default();
    groups.sort_by(|a, b| { let p = |v: &Value| id(&v["position"]).parse::<f64>().unwrap_or(0.0); p(a).total_cmp(&p(b)) });
    let ws = if b["workspace"].is_object() { json!({"id": id(&b["workspace"]["id"]), "name": b["workspace"]["name"]}) } else { Value::Null };
    let t = st.table(Table { key: id(&b["id"]), name: b["name"].as_str().unwrap_or("Board").into(), target: "board".into(), cols, workspace: ws, global_ids: true, item_name: b["item_terminology"].as_str().map(Into::into),
        groups: groups.iter().map(|g| json!({"id": g["id"], "name": g["title"], "color": g["color"]})).collect(), ..Default::default() })?;
    let item = format!("id name group {{ id title }} {VALUES} subitems {{ id name {} }}", VALUES.replacen("id type", "id column { title } type", 1));
    // How big a request may be depends on the plan and on the board, so begin large and ask for less when refused.
    let (mut cursor, mut size, mut talk): (Option<String>, usize, usize) = (None, 100, 100);
    loop {
        let got = match &cursor {
            None => ask(c, &format!("query ($ids: [ID!], $limit: Int!) {{ boards(ids: $ids) {{ items_page(limit: $limit) {{ cursor items {{ {item} }} }} }} }}"), json!({"ids": [b["id"]], "limit": size})).await?.map(|d| d["boards"][0]["items_page"].clone()),
            Some(x) => ask(c, &format!("query ($cursor: String!, $limit: Int!) {{ next_items_page(limit: $limit, cursor: $cursor) {{ cursor items {{ {item} }} }} }}"), json!({"cursor": x, "limit": size})).await?.map(|d| d["next_items_page"].clone()),
        };
        let Some(page) = got else { if size == 1 { return bad(HEAVY); } size = size.div_ceil(3); continue };
        let items = page["items"].as_array().cloned().unwrap_or_default();
        let ids: Vec<Value> = items.iter().flat_map(|i| std::iter::once(&i["id"]).chain(i["subitems"].as_array().into_iter().flatten().map(|s| &s["id"]))).cloned().collect();
        let mut said = if c.comments { comments(c, &ids, &mut talk).await? } else { HashMap::new() };
        for i in &items {
            let mut m = Map::new();
            put(&mut m, "~group", json!({"id": i["group"]["id"], "name": i["group"]["title"]}));
            let mut files = vec![];
            for v in i["column_values"].as_array().into_iter().flatten() {
                let k = id(&v["id"]);
                if c.files && v["type"] == "file" { let title = st.tables[t].cols.iter().find(|x| x.key == k).map_or("Files".into(), |x| x.name.clone()); attached(&mut st.tables[t], v, &k, &title, false, &mut m, &mut files); } else { put(&mut m, &k, value(v, users)); }
            }
            row(c, st, t, i, m, files, &mut said).await?;
            for s in i["subitems"].as_array().into_iter().flatten() {
                let (mut m, mut files) = (Map::new(), vec![]); put(&mut m, "~parent", id(&i["id"]).into());
                for v in s["column_values"].as_array().into_iter().flatten() {
                    let (k, title) = (format!("~sub:{}", id(&v["id"])), v["column"]["title"].as_str().unwrap_or("Column"));
                    let cell = value(v, users);
                    if !st.tables[t].cols.iter().any(|x| x.key == k) { st.tables[t].cols.push(Col { sub: true, ..made(c, column(&k, title, v["type"].as_str().unwrap_or_default(), &Value::Null)) }); }
                    if c.files && v["type"] == "file" { attached(&mut st.tables[t], v, &k, title, true, &mut m, &mut files); } else { put(&mut m, &k, cell); }
                }
                row(c, st, t, s, m, files, &mut said).await?;
            }
        }
        match page["cursor"].as_str() { Some(x) => cursor = Some(x.into()), None => return Ok(()) }
    }
}

/// What was said on these items, newest first as the service sends it. Asked for apart from the items: together they are nested too deep and weigh too much.
async fn comments(c: &Client, ids: &[Value], size: &mut usize) -> Result<HashMap<String, Vec<Value>>> {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new(); let (mut at, mut each) = (0, 100);
    while at < ids.len() {
        let some = &ids[at..ids.len().min(at + *size)];
        let Some(d) = ask(c, UPDATES, json!({"ids": some, "limit": some.len(), "each": each, "page": 1})).await? else {
            if *size > 1 { *size = size.div_ceil(3); } else if each > 10 { each = 10; } else { return bad(HEAVY); } continue
        };
        at += some.len();
        for i in d["items"].as_array().into_iter().flatten() {
            let mut all = i["updates"].as_array().cloned().unwrap_or_default();
            // A full first page means there may be more.
            if all.len() == each { for page in 2.. {
                let more = query(c, UPDATES, json!({"ids": [i["id"]], "limit": 1, "each": each, "page": page})).await?["items"][0]["updates"].as_array().cloned().unwrap_or_default();
                let n = more.len(); all.extend(more); if n < each { break; }
            } }
            if !all.is_empty() { out.insert(id(&i["id"]), all); }
        }
    }
    Ok(out)
}

/// Without its files, a file column keeps the addresses as text.
fn made(c: &Client, mut col: Col) -> Col { if col.ty == "file" && !c.files { col.ty = "long_text".into(); } col }

/// Uploaded files are copied later. Links to a file elsewhere go into a text column beside, made when the first one turns up.
fn attached(t: &mut Table, v: &Value, key: &str, title: &str, sub: bool, m: &mut Map<String, Value>, files: &mut Vec<Attachment>) {
    let (mut names, mut links) = (vec![], vec![]);
    for f in v["files"].as_array().into_iter().flatten() {
        if f["asset_id"].is_null() { if let Some(u) = f["url"].as_str().filter(|u| !u.is_empty()) { links.push(match f["name"].as_str() { Some(n) if !n.is_empty() && n != u => format!("{n}: {u}"), _ => u.into() }); } continue; }
        let name = f["name"].as_str().unwrap_or("file"); names.push(name.to_string()); files.push(Attachment { id: id(&f["asset_id"]), name: name.into(), col: Some(key.into()), comment: None });
    }
    put(m, key, names.join(", ").into());
    if links.is_empty() { return; }
    let k = format!("~links:{key}"); if !t.cols.iter().any(|c| c.key == k) { t.cols.push(Col { sub, ..Col::new(&k, format!("{title} links"), "long_text", "new") }); }
    put(m, &k, links.join("\n").into());
}
pub async fn file_links(c: &Client, ids: &[&str]) -> Result<HashMap<String, String>> {
    let d = query(c, "query ($ids: [ID!]!) { assets(ids: $ids) { id public_url } }", json!({"ids": ids})).await?;
    Ok(d["assets"].as_array().into_iter().flatten().filter_map(|a| Some((id(&a["id"]), a["public_url"].as_str().filter(|u| !u.is_empty())?.to_string()))).collect())
}

async fn row(c: &Client, st: &mut Stage, t: usize, i: &Value, mut m: Map<String, Value>, mut files: Vec<Attachment>, said: &mut HashMap<String, Vec<Value>>) -> Result<()> {
    put(&mut m, "~id", id(&i["id"]).into()); put(&mut m, "~name", i["name"].clone());
    let mut comments = vec![];
    // Newest first in the API; we want the order they were written in.
    for u in said.remove(&id(&i["id"])).unwrap_or_default().iter().rev() {
        let one = |x: &Value, parent: Option<String>| Comment { id: id(&x["id"]), author: [&x["creator"]["email"], &x["creator"]["name"]].into_iter().find_map(Value::as_str).unwrap_or_default().into(), text: x["text_body"].as_str().unwrap_or_default().into(), at: x["created_at"].as_str().map(Into::into), parent };
        if c.files { for x in std::iter::once(u).chain(u["replies"].as_array().into_iter().flatten()) { for a in x["assets"].as_array().into_iter().flatten().filter(|a| !a["id"].is_null()) { files.push(Attachment { id: id(&a["id"]), name: a["name"].as_str().unwrap_or("file").into(), col: None, comment: Some(id(&x["id"])) }); } } }
        comments.push(one(u, None)); for r in u["replies"].as_array().into_iter().flatten() { comments.push(one(r, Some(id(&u["id"])))); }
    }
    st.row(t, Row { cells: m, comments, files }).await
}

fn column(key: &str, title: &str, ty: &str, s: &Value) -> Col {
    let (to, target) = match ty {
        "status" => ("status", "new"), "dropdown" => ("dropdown", "new"), "people" => ("people", "new"), "date" => ("date", "new"), "timeline" => ("timeline", "new"), "numbers" => ("number", "new"), "text" => ("text", "new"), "long_text" => ("long_text", "new"),
        "checkbox" => ("checkbox", "new"), "email" => ("email", "new"), "phone" => ("phone", "new"), "link" => ("link", "new"), "rating" => ("rating", "new"), "tags" => ("tags", "new"), "hour" => ("hour", "new"), "week" => ("week", "new"), "country" => ("country", "new"),
        "location" => ("location", "new"), "color_picker" => ("color", "new"), "world_clock" => ("timezone", "new"), "vote" => ("people", "new"), "board_relation" => ("relation", "new"), "dependency" => ("dependency", "new"), "time_tracking" => ("number", "new"), "file" => ("file", "new"),
        // Calculated there; importing a frozen copy is possible but rarely wanted.
        _ => ("text", "skip"),
    };
    let mut col = Col::new(key, title, to, target);
    col.settings = match to {
        "status" | "dropdown" => {
            // Current shape: labels:[{id,label,color:<number>,hex,index,is_done}], where index is the order people see. Older boards: labels:{"1":"Done"} with labels_colors beside it.
            let opts: Vec<Value> = match &s["labels"] {
                Value::Array(a) => { let mut a: Vec<&Value> = a.iter().filter(|l| l["is_deactivated"] != true).collect(); a.sort_by_key(|l| l["index"].as_i64()); a.into_iter().map(|l| json!({"label": l["label"].as_str().or(l["name"].as_str()), "color": hex(&l["hex"]), "done": l["is_done"]})).collect() }
                Value::Object(m) => m.iter().map(|(k, l)| json!({"label": l, "color": hex(&s["labels_colors"][k]["color"]), "done": s["done_colors"].as_array().is_some_and(|d| d.iter().any(|x| id(x) == *k))})).collect(), _ => vec![] };
            json!({"options": opts.into_iter().filter(|o| o["label"].as_str().is_some_and(|l| !l.is_empty())).collect::<Vec<_>>(), "multiple": to == "dropdown" && s["limit_select"] != true})
        }
        "people" => json!({"multiple": true}),
        "relation" => json!({"$boards": s["boardIds"].as_array().or(s["board_ids"].as_array()).into_iter().flatten().map(id).collect::<Vec<_>>(), "multiple": s["allowMultipleItems"] != false}),
        "number" if ty == "time_tracking" => json!({"unit": "h", "unit_position": "right", "decimals": 2}),
        "number" => json!({"unit": s["unit"]["symbol"].as_str().or(s["unit"].as_str()).unwrap_or_default(), "unit_position": s["unit"]["direction"].as_str().unwrap_or("left")}),
        _ => json!({}),
    };
    col
}
fn hex(v: &Value) -> Value { v.as_str().filter(|s| s.starts_with('#') && s.len() == 7).map_or(Value::Null, Into::into) }

fn value(v: &Value, users: &HashMap<String, Value>) -> Value {
    let raw: Value = match &v["value"] { Value::String(s) => serde_json::from_str(s).unwrap_or_default(), o => o.clone() };
    let text = v["text"].as_str().unwrap_or_default();
    let linked = || references("item", v["linked_item_ids"].as_array().into_iter().flatten().map(id).collect());
    match v["type"].as_str().unwrap_or_default() {
        "status" => match v["label"].as_str().filter(|l| !l.is_empty()) { Some(l) => json!({"label": l, "color": hex(&v["label_style"]["color"]), "done": v["is_done"]}), None => text.into() },
        // Labels may contain commas, so ids would be exact, but `text` is what every version returns.
        "dropdown" | "tags" => json!(keystead_core::infer::list(text)),
        "people" => json!(raw["personsAndTeams"].as_array().into_iter().flatten().filter(|p| p["kind"] != "team").map(|p| users.get(&id(&p["id"])).cloned().unwrap_or_else(|| json!({"name": format!("user {}", id(&p["id"]))}))).collect::<Vec<_>>()),
        "vote" => json!(raw["votersIds"].as_array().into_iter().flatten().filter_map(|p| users.get(&id(p)).cloned()).collect::<Vec<_>>()),
        "date" => { let (d, t) = (raw["date"].as_str().unwrap_or_default(), raw["time"].as_str().unwrap_or_default()); format!("{d} {t}").trim().into() }
        "timeline" => match (raw["from"].as_str(), raw["to"].as_str()) { (Some(a), Some(b)) => json!({"start": a, "end": b}), _ => Value::Null },
        "week" => { let w = if raw["week"].is_object() { &raw["week"] } else { &raw }; match (w["startDate"].as_str(), w["endDate"].as_str()) { (Some(a), Some(b)) => json!({"start": a, "end": b}), _ => Value::Null } }
        "checkbox" => if raw.is_null() { Value::Null } else { json!(raw["checked"] == true || raw["checked"] == "true") },
        "email" => if raw["email"].is_string() { json!({"email": raw["email"], "text": raw["text"]}) } else { Value::Null },
        "phone" => raw["phone"].as_str().map(|p| if p.starts_with('+') || raw["countryShortName"].is_null() { p.to_string() } else { p.trim().to_string() }).unwrap_or_default().into(),
        "link" => if raw["url"].is_string() { json!({"url": raw["url"], "text": raw["text"]}) } else { Value::Null },
        "rating" => raw["rating"].clone(),
        "hour" => match (raw["hour"].as_i64(), raw["minute"].as_i64()) { (Some(h), m) => format!("{h:02}:{:02}", m.unwrap_or(0)).into(), _ => Value::Null },
        "country" => raw["countryCode"].clone(),
        "location" => if raw["lat"].is_null() { text.into() } else { let n = |v: &Value| id(v).parse::<f64>().ok(); json!({"address": raw["address"], "lat": n(&raw["lat"]), "lng": n(&raw["lng"])}) },
        "color_picker" => raw["color"]["hex"].clone(), "world_clock" => raw["timezone"].clone(),
        "time_tracking" => raw["duration"].as_f64().map_or(Value::Null, |s| json!((s / 36.0).round() / 100.0)),
        "board_relation" | "dependency" => linked(),
        "mirror" | "formula" => v["display_value"].clone(),
        _ => text.into(),
    }
}
