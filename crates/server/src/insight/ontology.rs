//! The ontology: every kind of thing and how kinds relate, derived from the registry, boards and user definitions.
use super::fields::{VISIBLE, humanise};
use crate::{ctx::{App, Ctx, Tx}, crud, error::{Result, field}};
use axum::{Json, Router, extract::Query, http::header, response::{IntoResponse, Response}, routing::get};
use keystead_core::{caps::{Access, Module}, registry::{self, Kind, REGISTRY, SPECIAL}};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::collections::HashMap;
use uuid::Uuid;

pub fn routes() -> Router<App> { Router::new().route("/ontology", get(ontology_h)).route("/ontology/export", get(export_h)) }

/// References held by tables outside the registry: (table, column, target).
pub const SPECIAL_REFS: &[(&str, &str, &str)] = &[("boards", "workspace_id", "workspaces"), ("boards", "folder_id", "folders"), ("boards", "object_type_id", "object_types"), ("items", "board_id", "boards"), ("items", "parent_id", "items")];
pub fn singular(table: &str) -> &str { registry::get(table).map(|r| r.singular).or_else(|| SPECIAL.iter().find(|s| s.0 == table).map(|s| s.1)).unwrap_or(table) }
/// Table of a built-in object type, given its singular or plural key.
pub fn table(key: &str) -> Option<&'static str> { REGISTRY.iter().find(|r| r.singular == key || r.key == key).map(|r| r.key).or_else(|| SPECIAL.iter().find(|s| s.1 == key || s.0 == key).map(|s| s.0)) }
/// Whether the caller may see objects of this table at all. Row rules still apply on top.
pub fn readable(tx: &Tx, table: &str) -> bool { registry::get(table).map(|r| r.module).or_else(|| SPECIAL.iter().find(|s| s.0 == table).map(|s| s.3)).is_some_and(|m| tx.who.can(m, Access::Read)) }

struct UserType { id: Uuid, key: String, name: String, plural: Option<String>, description: Option<String>, icon: Option<String>, color: Option<String>, parent: Option<String>, synonyms: Vec<String>, properties: Value, certified: bool }

pub async fn build(tx: &mut Tx) -> Result<Value> {
    tx.who.need(Module::Ontology, Access::Read)?;
    let (mut objects, mut links): (Vec<Value>, Vec<Value>) = Default::default();
    let counts = counts(tx).await?;
    let custom: Vec<(String, String, String, String, Value)> = sqlx::query_as("select resource, key, name, type, settings from custom_fields where deleted_at is null order by position").fetch_all(&mut *tx.c).await?;
    let link = |key: String, name: String, inverse: String, from: &str, to: &str, card: &str, builtin: bool, via: Value| json!({"key": key, "name": name, "inverse_name": inverse, "from": from, "to": to, "cardinality": card, "builtin": builtin, "via": via});
    for r in REGISTRY.iter().filter(|r| readable(tx, r.key)) {
        let fields: Vec<_> = r.fields.iter().filter(|f| !crud::hides(&tx.who, r, f.name)).collect();
        let mut props: Vec<Value> = fields.iter().map(|f| { let mut v = json!({"key": f.name, "name": humanise(f.name), "required": f.required, "readonly": f.readonly}); if let (Some(o), Ok(Value::Object(k))) = (v.as_object_mut(), serde_json::to_value(&f.kind)) { o.extend(k); } v }).collect();
        props.extend(custom.iter().filter(|c| c.0 == r.key).map(|c| {
            let mut p = json!({"key": format!("custom.{}", c.1), "name": c.2, "type": c.3, "required": false, "readonly": c.3 == "lookup"});
            if c.3 == "lookup" { for k in ["through", "field", "agg", "filter"] { if let Some(v) = c.4.get(k) { p[k] = v.clone() } } }
            p
        }));
        objects.push(json!({"key": r.singular, "name": humanise(r.singular), "plural": r.label, "icon": r.icon, "color": null, "description": null, "synonyms": [], "certified": true, "source": r.key, "module": r.module, "properties": props, "count": counts.get(r.key)}));
        for f in fields {
            let (to, card) = match f.kind { Kind::Ref(t) => (t, "many_one"), Kind::Refs(t) => (t, "many_many"), _ => continue };
            if readable(tx, to) { links.push(link(format!("{}.{}", r.singular, f.name), humanise(f.name), r.label.into(), r.singular, singular(to), card, true, f.name.into())); }
        }
    }
    for (t, s, label, module, icon, title) in SPECIAL.iter().filter(|s| readable(tx, s.0)) {
        objects.push(json!({"key": s, "name": humanise(s), "plural": label, "icon": icon, "color": null, "description": null, "synonyms": [], "certified": true, "source": t, "module": module, "properties": [{"key": title, "name": humanise(title), "type": "text"}], "count": counts.get(*t)}));
    }
    for (t, c, to) in SPECIAL_REFS { if readable(tx, t) && readable(tx, to) { links.push(link(format!("{}.{c}", singular(t)), humanise(c), SPECIAL.iter().find(|s| s.0 == *t).map_or(*t, |s| s.2).into(), singular(t), singular(to), "many_one", true, (*c).into())); } }

    // User-defined types take the columns of the boards bound to them as properties, and relation columns as links.
    type Col = (Uuid, String, String, String, Value, Uuid);
    let cols: Vec<Col> = sqlx::query_as(&format!("select c.board_id, c.key, c.name, c.type, c.settings, c.id from columns c join boards b on b.id = c.board_id where c.deleted_at is null and c.scope = 'item' and b.deleted_at is null and b.object_type_id is not null and board_access(b.id) <> 'none' and {VISIBLE} order by c.position")).fetch_all(&mut *tx.c).await?;
    let boards: Vec<(Uuid, Uuid, String, i64)> = sqlx::query_as("select b.id, b.object_type_id, b.name, (select count(*) from items i where i.board_id = b.id and i.deleted_at is null and i.archived_at is null and i.parent_id is null) from boards b where b.deleted_at is null and b.object_type_id is not null and board_access(b.id) <> 'none' order by b.name").fetch_all(&mut *tx.c).await?;
    let types: Vec<UserType> = user_types(tx).await?;
    let of_board = |b: Uuid| boards.iter().find(|x| x.0 == b).and_then(|x| types.iter().find(|t| t.id == x.1)).map(|t| t.key.clone());
    for t in &types {
        let mine: Vec<_> = boards.iter().filter(|b| b.1 == t.id).collect();
        let mut props: Vec<Value> = t.properties.as_array().cloned().unwrap_or_default();
        for (_, key, name, ty, settings, col) in cols.iter().filter(|c| mine.iter().any(|b| b.0 == c.0)) {
            if !props.iter().any(|p| p["key"] == **key || super::props::column_key(p).as_deref() == Some(key)) { props.push(json!({"key": key, "name": name, "type": ty, "source": "column", "column_id": col})); }
            let targets: Vec<Option<String>> = match ty.as_str() { "relation" => settings["board_ids"].as_array().into_iter().flatten().filter_map(|b| b.as_str()?.parse().ok()).map(|b| Some(of_board(b).unwrap_or_else(|| "item".into()))).collect(), "record" => vec![settings["resource"].as_str().and_then(table).filter(|r| readable(tx, r)).map(|r| singular(r).to_string())], "people" => vec![Some("user".into())], _ => vec![] };
            for to in targets.into_iter().flatten() {
                let l = link(format!("{}.{key}", t.key), name.clone(), t.plural.clone().unwrap_or_else(|| t.name.clone()), &t.key, &to, "many_many", false, json!("column"));
                if !links.contains(&l) { links.push(l); }
            }
        }
        objects.push(json!({"key": t.key, "name": t.name, "plural": t.plural.clone().unwrap_or_else(|| t.name.clone()), "icon": t.icon, "color": t.color, "description": t.description, "synonyms": t.synonyms, "certified": t.certified, "parent": t.parent, "source": "custom", "id": t.id,
            "boards": mine.iter().map(|b| json!({"id": b.0, "name": b.2})).collect::<Vec<_>>(), "properties": props, "count": mine.iter().map(|b| b.3).sum::<i64>()}));
    }
    type Own = (String, String, String, String, String, String, Option<String>);
    let own: Vec<Own> = sqlx::query_as("select key, name, inverse_name, from_type, to_type, cardinality, description from link_types where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    for (key, name, inverse, from, to, card, description) in own { let mut l = link(key, name, inverse, &from, &to, &card, false, Value::Null); l["description"] = json!(description); links.push(l); }
    Ok(json!({"objects": objects, "links": links}))
}
async fn user_types(tx: &mut Tx) -> Result<Vec<UserType>> {
    use sqlx::Row;
    let rows = sqlx::query("select * from object_types where deleted_at is null order by name").fetch_all(&mut *tx.c).await?;
    rows.iter().map(|r| Ok(UserType { id: r.try_get("id")?, key: r.try_get("key")?, name: r.try_get("name")?, plural: r.try_get("plural")?, description: r.try_get("description")?, icon: r.try_get("icon")?, color: r.try_get("color")?, parent: r.try_get("parent_key")?, synonyms: r.try_get("synonyms")?, properties: r.try_get("properties")?, certified: r.try_get("certified")? })).collect()
}
/// Rows of each type the caller can see, in one round trip.
async fn counts(tx: &mut Tx) -> Result<HashMap<String, i64>> {
    let mut q = QueryBuilder::new("select 'users' as k, count(*) from memberships where org_id = cur_org() and active union all select 'boards', count(*) from boards where deleted_at is null and board_access(id) <> 'none'
        union all select 'items', count(*) from items where deleted_at is null and archived_at is null and board_id in (select id from boards where deleted_at is null and board_access(id) <> 'none')");
    for r in REGISTRY.iter().filter(|r| readable(tx, r.key)) { q.push(format!(" union all select '{0}', count(*) from {0} t where t.deleted_at is null", r.key)); crud::push_visible(&mut q, tx, r); }
    let rows: Vec<(String, i64)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().collect())
}

async fn ontology_h(ctx: Ctx) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(build(&mut tx).await?)) }

#[derive(Deserialize)] struct Q { format: Option<String> }
async fn export_h(ctx: Ctx, Query(q): Query<Q>) -> Result<Response> {
    ctx.may("exports")?;
    let mut tx = ctx.tx().await?;
    let o = build(&mut tx).await?;
    let (body, mime, name) = match q.format.as_deref().unwrap_or("json-ld") {
        "json" => (o, "application/json", "ontology.json"),
        "json-ld" => (json_ld(&o, &format!("{}/ontology#", ctx.app.cfg.public_url.trim_end_matches('/'))), "application/ld+json", "ontology.jsonld"),
        _ => return field("format", "Use json-ld or json"),
    };
    Ok(([(header::CONTENT_TYPE, mime.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))], body.to_string()).into_response())
}
/// OWL classes for object types, object properties for links and datatype properties for the rest.
fn json_ld(o: &Value, base: &str) -> Value {
    let mut graph = vec![json!({"@id": base.trim_end_matches('#'), "@type": "owl:Ontology", "rdfs:label": "Keystead"})];
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let id = |k: String| format!("ks:{k}");
    for t in o["objects"].as_array().into_iter().flatten() {
        let key = s(&t["key"]);
        let mut c = json!({"@id": id(key.clone()), "@type": "owl:Class", "rdfs:label": t["name"]});
        if t["description"].is_string() { c["rdfs:comment"] = t["description"].clone(); }
        if let Some(p) = t["parent"].as_str() { c["rdfs:subClassOf"] = json!({"@id": id(p.into())}); }
        if t["synonyms"].as_array().is_some_and(|x| !x.is_empty()) { c["skos:altLabel"] = t["synonyms"].clone(); }
        graph.push(c);
        for p in t["properties"].as_array().into_iter().flatten().filter(|p| !matches!(p["type"].as_str(), Some("ref" | "refs" | "relation" | "record" | "object"))) {
            let range = match p["type"].as_str().unwrap_or_default() { "int" => "xsd:integer", "num" | "money" | "pct" | "number" | "rating" | "progress" => "xsd:decimal", "date" => "xsd:date", "datetime" => "xsd:dateTime", "bool" | "checkbox" => "xsd:boolean", _ => "xsd:string" };
            graph.push(json!({"@id": id(format!("{key}.{}", s(&p["key"]))), "@type": "owl:DatatypeProperty", "rdfs:label": p["name"], "rdfs:domain": {"@id": id(key.clone())}, "rdfs:range": {"@id": range}}));
        }
    }
    for l in o["links"].as_array().into_iter().flatten() {
        let mut types = vec!["owl:ObjectProperty"];
        if matches!(l["cardinality"].as_str(), Some("many_one" | "one_one")) { types.push("owl:FunctionalProperty"); }
        if matches!(l["cardinality"].as_str(), Some("one_many" | "one_one")) { types.push("owl:InverseFunctionalProperty"); }
        graph.push(json!({"@id": id(s(&l["key"])), "@type": types, "rdfs:label": l["name"], "ks:inverseLabel": l["inverse_name"], "rdfs:domain": {"@id": id(s(&l["from"]))}, "rdfs:range": {"@id": id(s(&l["to"]))}}));
    }
    json!({"@context": {"ks": base, "owl": "http://www.w3.org/2002/07/owl#", "rdfs": "http://www.w3.org/2000/01/rdf-schema#", "skos": "http://www.w3.org/2004/02/skos/core#", "xsd": "http://www.w3.org/2001/XMLSchema#"}, "@graph": graph})
}
