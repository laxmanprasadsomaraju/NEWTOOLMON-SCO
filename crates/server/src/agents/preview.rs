//! What a call would do, in words somebody can say yes or no to.
use crate::{crud, ctx::{App, Tx}, error::{Error, Result}, platform};
use keystead_core::{registry::{Kind, Resource}, tools::TOOLS};
use serde_json::{Map, Value, json};
use uuid::Uuid;

const FIRST: usize = 10;
fn words(k: &str) -> String { let s = k.trim_end_matches("_id").replace(['_', '-', '.'], " "); let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }
fn short(s: &str) -> String { let mut c = s.chars(); let e: String = c.by_ref().take(300).collect(); if c.next().is_some() { e + "…" } else { e } }
fn plain(v: &Value) -> String { match v { Value::Null => "nothing".into(), Value::String(s) => short(s), Value::Bool(b) => if *b { "yes" } else { "no" }.into(), Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => short(&a.iter().map(plain).collect::<Vec<_>>().join(", ")), Value::Array(a) => format!("{} entries", a.len()), o => short(&o.to_string()) } }
/// Never written down in a preview that other people read.
fn secret(k: &str) -> bool { ["password", "secret", "token"].iter().any(|s| k.contains(s)) }

/// The kind of thing a path segment names, and what to call it.
fn kind(seg: &str) -> Option<String> { Some(match seg { "items" => "item".into(), "boards" => "board".into(), "files" => "file".into(), s => platform::resource_for(s)?.singular.to_string() }) }
async fn name(tx: &mut Tx, kind: &str, id: Uuid) -> Result<Option<String>> {
    // What the agent can't open stays a mystery here, too.
    if !platform::visible(tx, kind, id).await? { return Ok(None); }
    Ok(Some(platform::title_of(tx, kind, id).await?).filter(|s| !s.is_empty()))
}
async fn names(tx: &mut Tx, kind: &str, ids: &[Uuid]) -> Result<String> {
    let mut out = vec![]; for id in ids.iter().take(FIRST) { out.push(name(tx, kind, *id).await?.unwrap_or_else(|| "something it can't open".into())); }
    if ids.len() > FIRST { out.push(format!("and {} more", ids.len() - FIRST)); } Ok(out.join(", "))
}
async fn shown(tx: &mut Tx, r: Option<&Resource>, k: &str, v: &Value) -> Result<String> {
    if let Some(Kind::Ref(to)) = r.and_then(|r| r.field(k)).map(|f| &f.kind) && let Some(id) = v.as_str().and_then(|s| s.parse::<Uuid>().ok()) {
        if *to == "users" { return Ok(sqlx::query_scalar::<_, String>("select u.name from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id = $1").bind(id).fetch_optional(&mut *tx.c).await?.unwrap_or_else(|| "someone".into())); }
        if let Some(s) = platform::resource_for(to) && let Some(n) = name(tx, s.singular, id).await? { return Ok(n); }
    }
    Ok(plain(v))
}
async fn fields(tx: &mut Tx, r: Option<&Resource>, body: &Map<String, Value>, old: Option<&Value>) -> Result<Vec<Value>> {
    let mut out = vec![];
    for (k, v) in body.iter().filter(|(k, _)| k.as_str() != "confirm").take(30) {
        if secret(k) { out.push(json!({"label": words(k), "value": "hidden"})); continue; }
        let mut row = json!({"label": words(k), "value": shown(tx, r, k, v).await?});
        if let Some(o) = old.and_then(|o| o.get(k)) { if o == v { continue; } row["from"] = shown(tx, r, k, o).await?.into(); }
        out.push(row);
    }
    if body.len() > 30 { out.push(json!({"label": "More", "value": format!("{} further fields", body.len() - 30)})); }
    Ok(out)
}
fn uuids(v: &Value) -> Vec<Uuid> { v.as_array().into_iter().flatten().filter_map(|x| x.as_str().or_else(|| x["id"].as_str()).and_then(|s| s.parse().ok())).collect() }
fn count(n: usize, one: &str, many: &str) -> String { if n == 1 { format!("1 {one}") } else { format!("{n} {}", many.to_lowercase()) } }

/// (one sentence, rows of label, value and what it was before). The same call gives the same answer until something changes.
pub async fn describe(app: &App, tx: &mut Tx, method: &str, path: &str, body: &Value) -> Result<(String, Value)> {
    let path = path.split('?').next().unwrap_or(path); let seg: Vec<&str> = path.trim_matches('/').split('/').collect(); let empty = Map::new(); let map = body.as_object().unwrap_or(&empty);
    let mut rows: Vec<Value> = vec![];
    if let ["r", key, rest @ ..] = &seg[..] && let Some(r) = platform::resource_for(key) {
        let id = rest.first().and_then(|s| s.parse::<Uuid>().ok());
        let title = match (method, id, rest) {
            ("POST", _, ["bulk" | "values"]) => {
                let (c, u, d) = (body["create"].as_array().map_or(0, Vec::len), uuids(&body["update"]), uuids(&body["delete"])); let both = body["upsert"].as_array().map_or(0, Vec::len);
                if both > 0 { let l: Vec<String> = body["upsert"].as_array().into_iter().flatten().take(FIRST).map(|x| plain(&x[r.title])).collect(); rows.push(json!({"label": "Add, or change if it is there", "value": format!("{}: {}{}", count(both, r.singular, r.label), l.join(", "), if both > FIRST { ", …" } else { "" })})); }
                if c > 0 { let l: Vec<String> = body["create"].as_array().into_iter().flatten().take(FIRST).map(|x| plain(&x[r.title])).collect(); rows.push(json!({"label": "Add", "value": format!("{}: {}{}", count(c, r.singular, r.label), l.join(", "), if c > FIRST { ", …" } else { "" })})); }
                if !u.is_empty() { rows.push(json!({"label": "Change", "value": format!("{}: {}", count(u.len(), r.singular, r.label), names(tx, r.singular, &u).await?)}));
                    let mut keys: Vec<&String> = body["update"].as_array().into_iter().flatten().filter_map(Value::as_object).flat_map(|m| m.keys()).filter(|k| *k != "id").collect(); keys.sort(); keys.dedup(); rows.push(json!({"label": "Fields", "value": keys.iter().map(|k| words(k)).collect::<Vec<_>>().join(", ")})); }
                if !d.is_empty() { rows.push(json!({"label": "Delete", "value": format!("{}: {}", count(d.len(), r.singular, r.label), names(tx, r.singular, &d).await?)})); }
                let parts: Vec<String> = [("add or change", both), ("add", c), ("change", u.len()), ("delete", d.len())].iter().filter(|p| p.1 > 0).map(|p| format!("{} {}", p.0, p.1)).collect(); let s = format!("{} {}", parts.join(", "), r.label.to_lowercase()); words(&s)
            }
            ("DELETE", Some(id), _) => format!("Delete {} “{}”", r.singular.replace('_', " "), name(tx, r.singular, id).await?.unwrap_or_default()),
            ("PATCH", Some(id), _) => { let old = crud::fetch(tx, r, id).await?; rows = fields(tx, Some(r), map, Some(&old)).await?; format!("Change {} “{}”", r.singular.replace('_', " "), plain(&old[r.title])) }
            ("POST", None, []) => { rows = fields(tx, Some(r), map, None).await?; format!("Add {} “{}”", r.singular.replace('_', " "), plain(&body[r.title])) }
            _ => format!("{method} {path}"),
        };
        return Ok((title, rows.into()));
    }
    if seg == ["items", "batch"] {
        let ids = uuids(&body["ids"]); let act = body["action"].as_str().unwrap_or("change");
        rows.push(json!({"label": "Items", "value": names(tx, "item", &ids).await?})); if let Some(p) = body["patch"].as_object() { rows.extend(fields(tx, None, p, None).await?); }
        return Ok((format!("{} {}", words(act), count(ids.len(), "item", "items")), rows.into()));
    }
    if let ["boards", b, "items", "bulk" | "values"] = seg[..] && let Ok(b) = b.parse::<Uuid>() {
        let n = |k: &str| body[k].as_array().map_or(0, Vec::len); let parts: Vec<String> = [("add", n("create")), ("change", n("update")), ("add or change", n("upsert")), ("delete", n("delete"))].iter().filter(|p| p.1 > 0).map(|p| format!("{} {}", p.0, p.1)).collect();
        for (k, l) in [("create", "Add"), ("upsert", "Add, or change if it is there")] { if n(k) > 0 { rows.push(json!({"label": l, "value": short(&body[k].as_array().into_iter().flatten().take(FIRST).map(|x| plain(&x["name"])).collect::<Vec<_>>().join(", "))})); } }
        for (k, l) in [("update", "Change"), ("delete", "Delete")] { let ids = uuids(&body[k]); if !ids.is_empty() { rows.push(json!({"label": l, "value": names(tx, "item", &ids).await?})); } }
        let on = name(tx, "board", b).await?.ok_or_else(|| Error::NotFound("Board".into()))?; return Ok((format!("{} items on {on}", words(&parts.join(", "))), rows.into()));
    }
    // What is said yes to is this file. Nothing can be added to it while the question is open.
    if let ["bulk", "jobs", id, does @ ("run" | "undo")] = seg[..] && let Ok(id) = id.parse::<Uuid>() {
        let (name, target, board, operation, bytes, created): (Option<String>, String, Option<Uuid>, String, i64, i32) = sqlx::query_as("select name, target, board_id, operation, bytes, created from bulk_jobs where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::NotFound("job".into()))?;
        let into = match board { Some(b) => self::name(tx, "board", b).await?.unwrap_or_default(), None => platform::resource_for(&target).map_or(target.clone(), |r| r.label.to_string()) };
        rows.push(json!({"label": "Into", "value": into})); if does == "undo" { rows.push(json!({"label": "Removes", "value": count(created as usize, "record", "records")})); return Ok((format!("Take back the import “{}”", name.unwrap_or(target)), rows.into())); }
        rows.push(json!({"label": "Does", "value": match operation.as_str() { "create" => "Adds every row", "update" => "Changes what is there", _ => "Adds rows, or changes what is there" }})); rows.push(json!({"label": "Size", "value": format!("{} KB", (bytes + 1023) / 1024)}));
        if let Ok(f) = tokio::fs::File::open(crate::bulk::path(app, id)).await { use tokio::io::AsyncReadExt; let mut b = vec![]; f.take(1200).read_to_end(&mut b).await.map_err(anyhow::Error::from)?; let head = String::from_utf8_lossy(&b).lines().take(4).map(short).collect::<Vec<_>>().join("\n"); if !b.contains(&0) && !b.starts_with(b"PK") { rows.push(json!({"label": "Begins with", "value": head})); } }
        return Ok((format!("Load “{}” into {into}", name.unwrap_or_else(|| "a file".into())), rows.into()));
    }
    if seg == ["context", "many"] {
        let c = crate::context::catalogue::Catalogue::load(tx).await?; let l: Vec<&Value> = body["changes"].as_array().into_iter().flatten().take(200).collect();
        for x in &l {
            let (about, was) = match x["id"].as_str().and_then(|s| s.parse::<Uuid>().ok()) { Some(id) => sqlx::query_as::<_, (String, Option<String>, Option<String>)>("select about, title, body from context_notes where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.map_or((String::new(), String::new()), |n| (n.0, n.1.or(n.2).unwrap_or_default())), None => (x["ref"].as_str().unwrap_or_default().to_string(), String::new()) };
            let on = c.name(&about); let label = match &on { Some(n) if was.is_empty() => n.clone(), Some(n) => format!("{n}: {}", short(&was)), None => "Something it can't open".into() };
            let says: Vec<String> = [("title", "word"), ("body", "text"), ("synonyms", "other names"), ("owner_id", "looked after by")].iter().filter(|k| x.get(k.0).is_some()).map(|k| (k.0, k.1)).fold(vec![], |mut v, (k, w)| { v.push(if k == "body" { plain(&x[k]) } else { format!("{w}: {}", if k == "owner_id" && !x[k].is_null() { "someone else".into() } else { plain(&x[k]) }) }); v });
            rows.push(json!({"label": label, "value": if x["remove"] == true { "Remove".into() } else if x["certified"] == false { "No longer confirmed".to_string() } else { says.join("; ") }}));
        }
        return Ok((format!("Change {}", count(l.len(), "description or note", "descriptions and notes")), rows.into()));
    }
    if let ["history", kind, id, n, "restore"] = seg[..] && let (Ok(id), Ok(n)) = (id.parse::<Uuid>(), n.parse::<i32>()) {
        let does = crate::insight::versions::would(tx, kind, id, n).await?; let on = name(tx, &platform::updates::canonical(kind), id).await?.unwrap_or_default();
        for w in does { rows.push(json!({"label": "Does", "value": w})); } return Ok((format!("Go back to version {n} of “{on}”"), rows.into()));
    }
    if let ["dashboards", id, "schedules"] | ["dashboard-schedules", id] = seg[..] && matches!(method, "POST" | "PUT") && let Ok(id) = id.parse::<Uuid>() {
        let dash = if method == "POST" { id } else { sqlx::query_scalar("select dashboard_id from dashboard_schedules where id = $1 and deleted_at is null").bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| Error::NotFound("Schedule".into()))? };
        let on = name(tx, "dashboard", dash).await?.ok_or_else(|| Error::NotFound("Dashboard".into()))?; let out: Vec<&str> = body["outside"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        // Every address, never a shortened list: this is who will read the figures.
        if !out.is_empty() { rows.push(json!({"label": "To people outside", "value": out.join(", ")})); rows.push(json!({"label": "They see", "value": "What you may see of this dashboard, within the limits of the agent"})); }
        let people: Vec<String> = sqlx::query_scalar("select name from users where id = any($1) order by name").bind(uuids(&body["recipients"])).fetch_all(&mut *tx.c).await?; if !people.is_empty() { rows.push(json!({"label": "To your team", "value": people.join(", ")})); }
        rows.push(json!({"label": "Every", "value": body["every"]})); rows.push(json!({"label": "As", "value": if body["format"] == "xlsx" { "Excel file" } else { "PDF" }})); for (k, l) in [("hour", "Hour"), ("weekday", "Weekday, 0 is Sunday"), ("month_day", "Day of the month"), ("note", "Note"), ("filters", "Narrowed to"), ("enabled", "On")] { if !body[k].is_null() { rows.push(json!({"label": l, "value": plain(&body[k])})); } }
        return Ok((format!("Email “{on}” every {}", body["every"].as_str().unwrap_or("time")), rows.into()));
    }
    let tool = TOOLS.iter().find(|t| { let p: Vec<&str> = t.path.split('/').skip(1).collect(); t.method == method && p.len() == seg.len() && p.iter().zip(&seg).all(|(a, b)| a.starts_with('{') || a == b) });
    let on = seg.windows(2).find_map(|w| Some((kind(w[0])?, w[1].parse::<Uuid>().ok()?)));
    let does = match (method, &seg[..]) {
        ("DELETE", [.., k, _]) => format!("Delete {}", words(k.trim_end_matches('s')).to_lowercase()), (_, ["boards", _, "forms"]) => "Publish a form".into(), (_, ["share-links"]) => if body["embed"].as_array().is_some_and(|l| !l.is_empty()) { "Make a public link that other websites can show" } else { "Make a public link" }.into(), ("GET", ["boards", _, "export"]) => "Download a board as a file".into(), ("GET", ["reports", n]) => format!("Download the report “{}”", words(n)),
        (_, [k]) if tool.is_none() => format!("{} {}", match method { "POST" => "Add to", "PATCH" | "PUT" => "Change", _ => "Open" }, words(k).to_lowercase()),
        _ => match tool { Some(t) => t.title.to_string(), None => { let last = seg.iter().rev().find(|s| s.parse::<Uuid>().is_err()).copied().unwrap_or(""); if method == "PATCH" { format!("Change {}", words(last.trim_end_matches('s')).to_lowercase()) } else if method == "POST" && seg.len() == 2 { format!("Add to {}", words(last).to_lowercase()) } else { words(last) } } },
    };
    let title = match &on {
        Some((k, id)) => { let n = name(tx, k, *id).await?; if n.is_none() { return Err(Error::NotFound(words(k))); }
            // Who will hear from this, which is what the yes is mostly about.
            if k == "document" { let who: Option<(Option<String>, Option<String>, String, String)> = sqlx::query_as("select nullif(concat_ws(' ', c.first_name, c.last_name), ''), c.email, coalesce(d.total::text, '0'), d.currency from documents d left join contacts c on c.id = d.contact_id where d.id = $1").bind(id).fetch_optional(&mut *tx.c).await?;
                if let Some((n, e, total, cur)) = who { if seg.last() == Some(&"send") || seg.last() == Some(&"remind") { rows.push(json!({"label": "To", "value": body["to"].as_str().map(short).unwrap_or_else(|| [n, e].into_iter().flatten().collect::<Vec<_>>().join(", "))})); }
                    if tx.who.money() { rows.push(json!({"label": "Total", "value": format!("{total} {cur}")})); } } }
            if k == "agreement" { let to: Vec<String> = sqlx::query_scalar("select concat_ws(', ', name, email) from agreement_recipients where agreement_id = $1 order by created_at").bind(id).fetch_all(&mut *tx.c).await?; rows.push(json!({"label": "Recipients", "value": short(&to.join("; "))})); }
            format!("{does}: {}", n.unwrap_or_default()) }
        None => match body["name"].as_str().or_else(|| body["title"].as_str()).or_else(|| body["email"].as_str()) { Some(n) => format!("{does}: {}", short(n)), None => does },
    };
    if let (Some(k), Some(id)) = (body["object_type"].as_str(), body["object_id"].as_str().and_then(|s| s.parse().ok())) { rows.push(json!({"label": words(k), "value": name(tx, &platform::updates::canonical(k), id).await?.unwrap_or_default()})); }
    let rest: Map<String, Value> = map.iter().filter(|(k, _)| !matches!(k.as_str(), "object_type" | "object_id")).map(|(k, v)| (k.clone(), v.clone())).collect();
    rows.extend(fields(tx, None, &rest, None).await?);
    Ok((title, rows.into()))
}
