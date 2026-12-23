//! What an organisation holds about one person, as a copy for that person: their data, nobody else's.
use super::{map::{K, MAP, Table}, person::{Catalog, Person, about, linked, mentions_in, name_pattern, title}};
use crate::{ctx::Tx, error::Result, platform::mail::escape};
use serde_json::{Map, Value, json};
use uuid::Uuid;

/// Rows of one kind in one export. Beyond this the count is given instead of leaving the reader to guess.
const LIMIT: i64 = 5000;

pub async fn export(tx: &mut Tx, p: &Person) -> Result<Value> {
    let (cat, keys) = (Catalog::load(tx).await?, p.keys());
    let mut sections = vec![];
    for t in MAP.iter() {
        // Their own account is theirs even though the table is shared with other organisations.
        let scope = if t.name == "users" { "t.id = any($2)" } else { cat.scope(t.name) };
        if scope == "false" { continue; }
        let sql = format!("select {} from {} t where {scope} and ({} or {} or {}) order by 1 limit {LIMIT}", row_sql(&cat, t), t.name, about(t), linked(&cat, t), super::person::mentioned(&cat, t));
        let rows: Vec<Value> = keys.on_scalar(sqlx::query_scalar(&sql)).fetch_all(&mut *tx.c).await?;
        if !rows.is_empty() { sections.push(json!({"about": t.label, "limited": rows.len() as i64 == LIMIT, "rows": rows})); }
    }
    sections.extend(super::mirror::section(tx, p).await?);
    let sections = without_others(tx, p, Value::Array(sections)).await?;
    let org: String = sqlx::query_scalar("select name from orgs where id = cur_org()").fetch_one(&mut *tx.c).await?;
    Ok(json!({"organisation": org, "email": p.emails.first(), "created_at": chrono::Utc::now(), "sections": sections,
        "notes": ["Names and addresses of other people were removed.", "Attached files are listed by name. Ask for copies if you need them."]}))
}

/// A row about the person in full; from any other row only how it relates to them and the text that names them.
fn row_sql(cat: &Catalog, t: &Table) -> String {
    let cols = cat.cols(t);
    let drop: Vec<String> = cols.iter().filter(|c| matches!(c.1, K::Secret | K::User | K::Trace | K::Users | K::Who | K::About | K::Contact)).map(|c| format!("'{}'", c.0)).chain(["'org_id'".into(), "'deleted_at'".into(), "'storage_key'".into(), "'position'".into()]).collect();
    let own = format!("jsonb_strip_nulls(to_jsonb(t) - array[{}]::text[])", drop.join(","));
    let mut part: Vec<String> = vec![];
    if cat.has(t.name, "id") { part.push("'id', t.id".into()); }
    if let Some(n) = title(cat, t.name).filter(|_| t.name != "events") { part.push(format!("'{n}', t.{n}")); }
    if cat.has(t.name, "created_at") { part.push("'created_at', t.created_at".into()); }
    if t.name == "events" { part.push("'verb', t.verb, 'object_type', t.object_type".into()); }
    let mut roles = vec![];
    for (c, k) in &cols {
        match k {
            K::User | K::Trace => roles.push(format!("case when t.{c} = any($2) then '{}' end", c.trim_end_matches("_id").replace('_', " "))),
            K::Users => roles.push(format!("case when t.{c} && $2 then '{}' end", c.replace('_', " "))),
            K::Contact => roles.push(format!("case when t.{c} = any($3) then 'contact' end")),
            K::Addr => roles.push(format!("case when lower(t.{c}) = any($1) then '{}' end", c.replace('_', " "))),
            // The title is there already.
            _ if part.iter().any(|x| x.starts_with(&format!("'{c}',"))) => {}
            _ => if let Some(m) = mentions_in(cat, t.name, c, *k) { part.push(format!("'{c}', case when {m} then to_jsonb(t.{c}) end")); },
        }
    }
    if !roles.is_empty() { part.push(format!("'you_are', nullif(array_to_string(array_remove(array[{}]::text[], null), ', '), '')", roles.join(","))); }
    format!("case when {} then {own} else jsonb_strip_nulls(jsonb_build_object({})) end", about(t), part.join(", "))
}

/// Takes out what identifies anyone else: any other address, and full names of other contacts and members.
async fn without_others(tx: &mut Tx, p: &Person, doc: Value) -> Result<Value> {
    const WORD: &str = "[someone else]";
    let mine = p.emails.iter().map(|e| format!("(?!{}(?![[:alnum:].-]))", e.chars().map(|c| if c.is_ascii_alphanumeric() || !c.is_ascii() { c.to_string() } else { format!("\\{c}") }).collect::<String>())).collect::<String>();
    let mut patterns = vec![format!("(?<![[:alnum:]._%+-]){mine}[[:alnum:]._%+-]+@[[:alnum:].-]+\\.[[:alpha:]]{{2,}}")];
    let names: Vec<String> = sqlx::query_scalar("select distinct n from (select trim(name) n, id from contacts where id <> all($1) union all select trim(u.name), u.id from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id <> all($2)) x where n like '% %' and lower(n) <> all($3) and n <> 'Removed person'")
        .bind(&p.contacts).bind(&p.users).bind(p.names.iter().map(|n| n.to_lowercase()).collect::<Vec<_>>()).fetch_all(&mut *tx.c).await?;
    let text = doc.to_string().to_lowercase();
    // Only names that occur: a pattern of every contact would be slow and long.
    let present: Vec<String> = names.into_iter().filter(|n| text.contains(&n.to_lowercase())).collect();
    patterns.extend(present.chunks(200).map(|c| c.iter().map(|n| name_pattern(n)).collect::<Vec<_>>().join("|")));
    let others: Vec<String> = sqlx::query_scalar::<_, Uuid>("select user_id from memberships where org_id = cur_org() and user_id <> all($1) union select id from contacts where id <> all($2)").bind(&p.users).bind(&p.contacts).fetch_all(&mut *tx.c).await?.into_iter().map(|u| u.to_string()).filter(|u| text.contains(u.as_str())).collect();
    let mut doc = doc;
    for pattern in patterns { doc = sqlx::query_scalar("select scrub_json($1, $2, $3, $4)").bind(doc).bind(pattern).bind(&others).bind(WORD).fetch_one(&mut *tx.c).await?; }
    if !others.is_empty() { doc = sqlx::query_scalar("select swap_ids($1, $2, $3)").bind(doc).bind(&others).bind(WORD).fetch_one(&mut *tx.c).await?; }
    Ok(doc)
}

/// The same content for reading and printing, in one file without scripts or outside requests.
pub fn html(v: &Value) -> String {
    let text = |v: &Value| v.as_str().map(str::to_string).unwrap_or_default();
    let mut out = format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>Your data at {0}</title><style>body{{font:15px/1.55 system-ui,sans-serif;max-width:52rem;margin:2rem auto;padding:0 1rem;color:#1c2024}}h2{{margin-top:2.5rem;font-size:1.1rem}}dl{{display:grid;grid-template-columns:minmax(7rem,12rem) 1fr;gap:.25rem 1rem;border-top:1px solid #ddd;padding:.75rem 0;margin:0}}dt{{color:#60646c}}dd{{margin:0;overflow-wrap:anywhere;white-space:pre-wrap}}</style></head><body><h1>Your data at {0}</h1><p>For {1}, made on {2}.</p>", escape(&text(&v["organisation"])), escape(&text(&v["email"])), escape(text(&v["created_at"]).get(..10).unwrap_or("")));
    for n in v["notes"].as_array().into_iter().flatten() { out.push_str(&format!("<p>{}</p>", escape(&text(n)))); }
    for s in v["sections"].as_array().into_iter().flatten() {
        out.push_str(&format!("<h2>{}</h2>", escape(&text(&s["about"]))));
        for r in s["rows"].as_array().into_iter().flatten() {
            out.push_str("<dl>");
            for (k, v) in r.as_object().unwrap_or(&Map::new()) {
                if k == "id" || matches!(v, Value::Array(a) if a.is_empty()) || matches!(v, Value::Object(o) if o.is_empty()) { continue; }
                out.push_str(&format!("<dt>{}</dt><dd>{}</dd>", escape(&k.replace('_', " ")), escape(&match v { Value::String(s) => s.clone(), v => serde_json::to_string_pretty(v).unwrap_or_default() })));
            }
            out.push_str("</dl>");
        }
    }
    out + "</body></html>"
}
