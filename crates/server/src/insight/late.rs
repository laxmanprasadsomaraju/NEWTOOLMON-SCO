//! Computed columns in SQL. Formulas, lookups and roll-ups exist only once they are worked out, so they are worked out
//! first, with the reader's rights, and handed to the query as one typed object keyed by row. Grouping, filtering and
//! totals then go through the same SQL as stored columns.
use super::fields::{Field, Label};
use crate::{boards::lookup, ctx::Tx, error::Result, sqlfilter::{Target, Ty}};
use keystead_core::{registry, value::Val};
use serde_json::{Map, Value};
use std::collections::HashMap;
use uuid::Uuid;

/// What the values are, taken from the values: a formula has no other type. `None` when there are none at all.
fn kind(vals: &[(Uuid, Val)]) -> Option<Ty> {
    let mut ty = None;
    for v in vals.iter().map(|x| &x.1) {
        let t = match v { Val::Null => continue, Val::Str(s) if s.is_empty() => continue, Val::Num(_) => Ty::Num, Val::Bool(_) => Ty::Bool, Val::Date(_) | Val::Time(_) => Ty::Date, Val::List(_) => return Some(Ty::List), Val::Str(_) => Ty::Text };
        match ty { None => ty = Some(t), Some(x) if x != t => ty = Some(Ty::Text), _ => {} }
    }
    ty
}
/// Hands the values to this transaction and says how to reach the one of row `t`.
async fn publish(tx: &mut Tx, name: &str, vals: Vec<(Uuid, Val)>, empty: Ty) -> Result<Target> {
    let ty = kind(&vals).unwrap_or(empty);
    let m: Map<String, Value> = vals.into_iter().filter(|x| !x.1.is_empty()).map(|(i, v)| (i.to_string(), match (ty, v) { (Ty::List, Val::List(l)) => l.into(), (Ty::List, v) => vec![v.text()].into(), (Ty::Date, v) => v.as_date().map(|d| d.to_string()).into(), (Ty::Num | Ty::Bool, v) => v.json(), (_, v) => v.text().into() })).collect();
    let slot = format!("late.{name}"); sqlx::query("select set_config($1, $2, true)").bind(&slot).bind(Value::Object(m).to_string()).execute(&mut *tx.c).await?;
    // The subselect stands on its own, so Postgres reads the object once, not once per row.
    let v = format!("((select current_setting('{slot}')::jsonb)->t.id::text)");
    Ok(Target { expr: match ty { Ty::List => v, Ty::Num => format!("({v}#>>'{{}}')::numeric"), Ty::Bool => format!("coalesce({v} = 'true'::jsonb, false)"), Ty::Date => format!("({v}#>>'{{}}')::date"), _ => format!("({v}#>>'{{}}')") }, ty })
}
fn field(name: &str, target: Target) -> Field { let (label, format) = match target.ty { Ty::Num => (Label::None, Some("number")), Ty::Date => (Label::None, Some("date")), Ty::Bool => (Label::YesNo, None), _ => (Label::None, None) }; Field { name: name.into(), target, label, format } }
/// GUC names take letters, digits and underscores, and must not start with a digit.
fn slot(place: Uuid, k: &str) -> String { format!("f{}_{k}", place.simple()) }

/// Computed columns of a board: key → (name, percent sign, whether it says anything yet).
pub async fn board_fields(tx: &mut Tx, board: Uuid, cols: &[(String, String, Value)], numeric: Option<&str>) -> Result<HashMap<String, Field>> {
    let keys: Vec<String> = cols.iter().map(|c| c.0.clone()).collect(); let mut got = lookup::whole_board(tx, board, &keys).await?; let mut out = HashMap::new();
    for (k, name, set) in cols {
        // Nothing to go by on an empty board: a total of it is still 0, unless the formula was never written.
        let blank = ["expression", "relation_column", "source_column"].iter().all(|k| set[*k].as_str().unwrap_or("").trim().is_empty()); let empty = if numeric == Some(k) && !blank { Ty::Num } else { Ty::Text };
        let t = publish(tx, &slot(board, k), got.remove(k).unwrap_or_default(), empty).await?; let mut f = field(name, t);
        if f.target.ty == Ty::Num { match set["format"].as_str() { Some("money" | "currency") => f.format = Some("money"), Some("percent") => f.format = Some("percent"), _ if set["agg"] == "percent_done" => f.format = Some("percent"), _ => {} } }
        out.insert(k.clone(), f);
    }
    Ok(out)
}
/// Lookup fields among `keys` of a kind of record, by their full name `custom.<key>`.
pub async fn record_fields(tx: &mut Tx, resource: &str, keys: &[&str]) -> Result<HashMap<String, Target>> {
    let mut out = HashMap::new(); let Some(r) = registry::get(resource) else { return Ok(out) };
    let mine: Vec<String> = lookup::on_records(tx, r.key).await?.into_iter().map(|s| s.key).filter(|k| keys.contains(&k.as_str())).collect(); if mine.is_empty() { return Ok(out); }
    for (k, v) in lookup::whole_table(tx, r, &mine).await? { let t = publish(tx, &format!("r{}_{k}", r.key), v, Ty::Text).await?; out.insert(format!("custom.{k}"), t); }
    Ok(out)
}
pub fn record_field(name: &str, t: Target) -> Field { field(name, t) }
