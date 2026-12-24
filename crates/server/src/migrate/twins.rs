//! Rows that are already here under another id, or twice in the same file. What the preview says and what the run does
//! come from the same [`Match`] of the same facts.
use super::{Row, Table, ext, run::{self, Plan}, values::{self, text}};
use crate::{crud, ctx::Tx, duplicates::{self, Facts, Hit, Rules}, error::Result};
use keystead_core::{dedupe::Level, registry::{Kind, Resource}};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// What to do with a row whose record already exists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Existing { #[default] Update, Skip, /** Don't look. */ Create, /** Leave out whatever nobody decided. */ Ask }

/// Names behind the ids a file uses for its own rows, so a contact's company is known before it is written.
pub type Names = HashMap<(String, String), String>;
pub async fn names(tx: &mut Tx, job: Uuid, plans: &[Plan]) -> Result<Names> {
    let mut out = Names::new();
    for p in plans.iter().filter(|p| p.target == "companies") {
        let key = |t: &str| p.table.cols.iter().find(|c| c.target == t).map(|c| c.key.clone()); let (Some(id), Some(name)) = (key("id"), key("name")) else { continue };
        let rows: Vec<(Option<Value>, Option<Value>)> = sqlx::query_as("select data->'cells'->$3, data->'cells'->$4 from import_rows where job_id = $1 and table_no = $2").bind(job).bind(p.no).bind(id).bind(name).fetch_all(&mut *tx.c).await?;
        for (i, n) in rows { if let (Some(i), Some(n)) = (i, n) { out.insert(("companies".into(), text(&i)), text(&n)); } }
    }
    Ok(out)
}
/// The values of a row that say who or what it is.
pub fn facts(t: &Table, r: &Resource, rules: &Rules, row: &Row, names: &Names) -> Facts {
    let mut out = Facts::new(); let mut whole = vec![];
    for c in &t.cols {
        let Some(v) = row.cells.get(&c.key).filter(|v| !values::is_blank(v)) else { continue };
        let field = if c.target == "new" { format!("custom.{}", run::custom_key(&c.name)) } else { c.target.clone() };
        if r.key == "contacts" && matches!(field.as_str(), "first_name" | "last_name") { whole.push((field == "last_name", text(v))); continue; }
        if field != "email" && !rules.fields.iter().any(|f| f.field == field) { continue; }
        let s = match r.field(&field).map(|f| &f.kind) {
            Some(Kind::Ref(to)) => { let id = v.get("$ref").map_or_else(|| text(v), |x| text(&x["id"])); match names.get(&(to.to_string(), id)) { Some(n) => n.clone(), None if v.get("$ref").is_some() => continue, None => text(v) } }
            _ => text(v),
        };
        out.insert(field, s);
    }
    whole.sort(); if !whole.is_empty() { out.entry("name".into()).or_insert(whole.into_iter().map(|w| w.1).collect::<Vec<_>>().join(" ")); }
    out
}

pub enum Verdict { New, One(Hit), Unsure(Vec<Hit>) }
/// One certain match is it. Anything less, or two of them, takes a person.
pub fn verdict(hits: Vec<Hit>) -> Verdict {
    let sure = hits.iter().filter(|h| h.found.level == Level::Certain).count(); let near: Vec<Hit> = hits.into_iter().filter(|h| h.found.level >= Level::Likely).collect();
    match (sure, near.is_empty()) { (1, _) => Verdict::One(near.into_iter().next().expect("the certain one")), (_, true) => Verdict::New, _ => Verdict::Unsure(near) }
}
/// Records like these facts that whoever imports may see.
pub async fn visible(tx: &mut Tx, r: &'static Resource, hits: Vec<Hit>) -> Result<Vec<Hit>> {
    if hits.is_empty() { return Ok(hits); }
    let ok: HashSet<Uuid> = see(tx, r, hits.iter().map(|h| h.id).collect()).await?; Ok(hits.into_iter().filter(|h| ok.contains(&h.id)).collect())
}
async fn see(tx: &mut Tx, r: &Resource, ids: Vec<Uuid>) -> Result<HashSet<Uuid>> {
    let mut q = sqlx::QueryBuilder::new(format!("select t.id from {} t where t.deleted_at is null and t.id = any(", r.key)); q.push_bind(ids).push(")"); crud::push_visible(&mut q, tx, r);
    Ok(q.build_query_scalar::<Uuid>().fetch_all(&mut *tx.c).await?.into_iter().collect())
}

const SHOWN: usize = 500;
#[derive(Default, Serialize)] struct Count { rows: usize, new: usize, matched: usize, unsure: usize, in_file: usize, skipped: usize }

/// What running this mapping would do, table by table. Reads only.
pub async fn preview(tx: &mut Tx, job: Uuid, source: &str, plans: &[Plan]) -> Result<Value> {
    let names = names(tx, job, plans).await?; let mut out = vec![];
    for p in plans {
        let t = &p.table; let (ty, r) = if p.target == "board" { let b = match p.map.board_id { Some(b) => Some(b), None => ext::get(tx, source, "board", &run::board_key(p)).await? }; (if t.global_ids { "item".to_string() } else { format!("item@{}", b.map(|b| b.to_string()).unwrap_or_default()) }, None) } else { let r = crud::resource(&p.target)?; (run::ext_type(t, r), Some(r)) };
        let look = match r { Some(r) if duplicates::covers(r.key) && p.map.existing != Some(Existing::Create) => { let r = duplicates::resource(r.key)?; let rs = duplicates::rules(tx, r).await?; (rs.enabled || p.map.existing.is_some()).then_some((r, rs)) } _ => None };
        let (mut n, mut unsure, mut matched) = (Count { rows: t.rows, ..Default::default() }, vec![], vec![]); let mode = p.map.existing.unwrap_or_default();
        let mut seen = HashMap::new(); let mut docs = HashSet::new(); let mut cache = HashMap::new();
        // Rows of this file that become records, and which keys lead to them.
        let mut made: Vec<(i32, String, keystead_core::dedupe::Print)> = vec![]; let mut at: HashMap<i64, Vec<usize>> = HashMap::new();
        let mut after = -1;
        loop {
            let rows: Vec<(i32, Value)> = sqlx::query_as("select row_no, data from import_rows where job_id = $1 and table_no = $2 and row_no > $3 order by row_no limit 500").bind(job).bind(p.no).bind(after).fetch_all(&mut *tx.c).await?;
            let Some(l) = rows.last() else { break }; after = l.0;
            let mut batch = vec![]; for (i, d) in rows { let row: Row = serde_json::from_value(d).map_err(anyhow::Error::from)?; let key = run::row_key(t, r, &row, &mut seen); if let Some(k) = key { batch.push((i, k, row)); } }
            let known = known(tx, source, &ty, r.map_or("items", |r| r.key), &batch.iter().map(|b| b.1.clone()).collect::<Vec<_>>()).await?;
            let mut fresh = vec![];
            for (i, k, row) in batch {
                // Lines of one invoice are one record.
                if r.is_some_and(|r| r.key == "documents") && !docs.insert(k.clone()) { continue; }
                if known.contains(&k) { n.matched += 1; continue; }
                if let Some(f) = &p.map.match_by && let Some(r) = r && run::matched_by(tx, t, r, f, &row).await? { n.matched += 1; continue; }
                fresh.push((i, row));
            }
            let Some((r, rs)) = &look else { n.new += fresh.len(); continue };
            let l = duplicates::lens(r, rs); let prints: Vec<_> = fresh.iter().map(|(_, row)| (None, l.print(&facts(t, r, rs, row, &names)))).collect();
            let me = duplicates::raise(tx).await?; let hits = l.find(tx, &prints, &mut cache).await; let hits = duplicates::lower(tx, me, hits).await?;
            let ok = see(tx, r, hits.iter().flatten().map(|h| h.id).collect()).await?;
            for (((i, row), (_, print)), hits) in fresh.iter().zip(prints).zip(hits) {
                let title = run::title(t, r, row); let keys = l.keys(&print);
                let mut all: Vec<(Option<i32>, Hit)> = hits.into_iter().filter(|h| ok.contains(&h.id)).map(|h| (None, h)).collect();
                let twins: HashSet<usize> = keys.iter().filter_map(|(k, cap)| at.get(k).filter(|v| v.len() <= *cap)).flatten().copied().collect();
                for x in twins { if let Some(found) = l.compare(&print, &made[x].2) { all.push((Some(made[x].0), Hit { id: Uuid::nil(), title: made[x].1.clone(), found })); } }
                all.sort_by(|a, b| b.1.found.score.cmp(&a.1.found.score).then(a.0.cmp(&b.0))); all.retain(|h| h.1.found.level >= Level::Likely); all.truncate(5);
                let sure = all.iter().filter(|h| h.1.found.level == Level::Certain).count(); let said = p.map.decisions.get(&(i + 1).to_string()).map(String::as_str);
                let candidates = || all.iter().map(|(row, h)| json!({"id": if row.is_none() { json!(h.id) } else { Value::Null }, "row": row.map(|r| r + 1), "title": h.title, "url": if row.is_none() { json!(duplicates::url(r, h.id)) } else { Value::Null }, "score": h.found.score, "level": h.found.level, "reasons": h.found.reasons})).collect::<Vec<_>>();
                let line = |c: Vec<Value>| json!({"row": i + 1, "title": title, "candidates": c, "decision": said});
                let mut new = false;
                match said {
                    Some("create") => new = true, Some("skip") => n.skipped += 1, Some(d) if d.starts_with("row:") => n.in_file += 1, Some(_) => n.matched += 1,
                    // Under “ask” even a sure match waits for a yes.
                    None if sure == 1 && mode != Existing::Ask => if all[0].0.is_some() { n.in_file += 1 } else { n.matched += 1 },
                    None => if all.is_empty() { new = true } else { n.unsure += 1; new = mode != Existing::Ask && p.map.unsure != Some(Unsure::Skip); },
                }
                if new && (said.is_some() || all.is_empty()) { n.new += 1; }
                let sure = sure == 1 && mode != Existing::Ask && said.is_none();
                if sure { if matched.len() < 100 { matched.push(line(candidates())); } } else if !all.is_empty() && unsure.len() < SHOWN { unsure.push(line(candidates())); }
                if new { let x = made.len(); made.push((*i, title, print)); for (k, _) in keys { at.entry(k).or_default().push(x); } }
            }
            if cache.len() > 100_000 { cache.clear(); }
        }
        let mut v = json!(n); v["name"] = t.name.clone().into(); v["target"] = p.target.clone().into(); v["existing"] = json!(mode); v["checked"] = look.is_some().into(); v["unsure_rows"] = json!(unsure); v["matched_rows"] = json!(matched); out.push(v);
    }
    Ok(json!({"tables": out}))
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum Unsure { Create, Skip }

/// Which of these outside ids already have a live record.
async fn known(tx: &mut Tx, source: &str, ty: &str, table: &str, ids: &[String]) -> Result<HashSet<String>> {
    Ok(sqlx::query_scalar::<_, String>(&format!("select e.external_id from external_ids e join {table} t on t.id = e.object_id and t.deleted_at is null where e.org_id = cur_org() and e.source = $1 and e.external_type = $2 and e.external_id = any($3)")).bind(source).bind(ty).bind(ids).fetch_all(&mut *tx.c).await?.into_iter().collect())
}
