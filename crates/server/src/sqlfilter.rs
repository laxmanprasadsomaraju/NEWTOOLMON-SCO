//! Compiles the filter AST to SQL. Identifiers come only from the resolver's whitelist; values are always bound.
use crate::error::{Error, Result, bad};
use keystead_core::filter::{Filter, Op, other};
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder};

/// How a field is reached: a SQL expression plus the type it compares as.
#[derive(Clone, Debug)]
pub struct Target { pub expr: String, pub ty: Ty }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ty { Text, Num, Date, Datetime, Bool, Uuid, /** jsonb array or text[] rendered as jsonb */ List }

/// The most SQL one question may become. Formulas stand in it wherever they are used, so many of them add up.
pub const MOST_SQL: usize = 500_000;
pub fn room(n: usize) -> Result<()> { if n > MOST_SQL { return bad("This asks for too much at once. Use fewer or shorter formulas, or fewer fields and conditions"); } Ok(()) }

pub fn push(q: &mut QueryBuilder<'_, Postgres>, f: &Filter, resolve: &dyn Fn(&str) -> Option<Target>) -> Result<()> {
    match f {
        Filter::All(_) => { q.push("true"); }
        Filter::Not { not } => { q.push("not ("); push(q, not, resolve)?; q.push(")"); }
        Filter::And { and: v } | Filter::Or { or: v } => {
            let is_and = matches!(f, Filter::And { .. });
            if v.is_empty() { q.push("true"); return Ok(()); }
            q.push("(");
            for (i, x) in v.iter().enumerate() { if i > 0 { q.push(if is_and { " and " } else { " or " }); } push(q, x, resolve)?; }
            q.push(")");
        }
        Filter::Cond { field, op, value } => {
            room(q.sql().len())?;
            let t = resolve(field).ok_or_else(|| Error::Bad(format!("Unknown filter field `{field}`")))?;
            match other(value) { Some(o) => { let o = resolve(o).ok_or_else(|| Error::Bad(format!("Unknown filter field `{o}`")))?; between_fields(q, &t, *op, &o)?; } None => cond(q, &t, *op, value)? }
        }
    }
    Ok(())
}

/// One field against another of the same record.
fn between_fields(q: &mut QueryBuilder<'_, Postgres>, a: &Target, op: Op, b: &Target) -> Result<()> {
    let day = |t: &Target| if t.ty == Ty::Datetime { format!("org_date({})", t.expr) } else { t.expr.clone() }; let words = |t: Ty| matches!(t, Ty::Text | Ty::Uuid);
    let (x, y) = match (a.ty, b.ty) { (Ty::List, _) | (_, Ty::List) => return bad("A list field can't be compared with another field"), (p, r) if p == r => (a.expr.clone(), b.expr.clone()), (Ty::Date | Ty::Datetime, Ty::Date | Ty::Datetime) => (day(a), day(b)), (p, r) if words(p) && words(r) => (format!("({})::text", a.expr), format!("({})::text", b.expr)), _ => return bad("Compare two fields of the same kind: numbers with numbers, dates with dates") };
    let sign = match op { Op::Eq => "=", Op::Ne => "=", Op::Gt => ">", Op::Gte => ">=", Op::Lt => "<", Op::Lte => "<=", Op::Contains if a.ty == Ty::Text && b.ty == Ty::Text => { q.push(format!("(position(lower({y}) in lower({x})) > 0)")); return Ok(()); } _ => return bad("Two fields can be equal, not equal, less or more") };
    q.push(if op == Op::Ne { format!("not coalesce({x} {sign} {y}, false)") } else { format!("({x} {sign} {y})") }); Ok(())
}

fn text(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), o => o.to_string() } }
fn cast(t: Ty) -> &'static str { match t { Ty::Text => "::text", Ty::Num => "::text::numeric", Ty::Date => "::text::date", Ty::Datetime => "::text::timestamptz", Ty::Bool => "::text::boolean", Ty::Uuid => "::text::uuid", Ty::List => "::text" } }
fn bind(q: &mut QueryBuilder<'_, Postgres>, t: Ty, v: &Value) { q.push_bind(text(v)); q.push(cast(t)); }

fn cond(q: &mut QueryBuilder<'_, Postgres>, t: &Target, op: Op, v: &Value) -> Result<()> {
    let e = &t.expr;
    let list = |v: &Value| match v { Value::Array(a) => a.iter().map(text).collect::<Vec<_>>(), Value::Null => vec![], o => vec![text(o)] };
    match op {
        Op::Empty | Op::NotEmpty => {
            if op == Op::NotEmpty { q.push("not "); }
            match t.ty { Ty::List => q.push(format!("(coalesce({e}, '[]'::jsonb) = '[]'::jsonb)")), Ty::Text => q.push(format!("(coalesce({e}, '') = '')")), _ => q.push(format!("({e} is null)")) };
        }
        // Negations include rows where the value is missing: "not done" should show items with no status.
        Op::Ne | Op::NotIn | Op::NotContains => {
            q.push("not coalesce(");
            cond(q, t, match op { Op::Ne => Op::Eq, Op::NotIn => Op::In, _ => Op::Contains }, v)?;
            q.push(", false)");
        }
        _ if t.ty == Ty::List => match op {
            Op::Eq | Op::In | Op::Contains => { q.push(format!("(coalesce({e}, '[]'::jsonb) ?| ")); q.push_bind(list(v)); q.push(")"); }
            _ => return bad("That comparison doesn't work on a list field"),
        },
        Op::Eq if v.is_null() => { q.push(format!("({e} is null)")); }
        Op::In => { q.push(format!("(({e})::text = any(")); q.push_bind(list(v)); q.push("))"); }
        Op::Contains | Op::StartsWith => {
            let s = text(v).replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            q.push(format!("(({e})::text ilike ")); q.push_bind(if op == Op::Contains { format!("%{s}%") } else { format!("{s}%") }); q.push(")");
        }
        Op::Between => {
            let a = v.as_array().filter(|a| a.len() == 2).ok_or_else(|| Error::Bad("`between` needs [from, to]".into()))?;
            q.push(format!("({e} between ")); bind(q, t.ty, &a[0]); q.push(" and "); bind(q, t.ty, &a[1]); q.push(")");
        }
        Op::Within => within(q, t, v)?,
        Op::Eq | Op::Gt | Op::Gte | Op::Lt | Op::Lte => {
            q.push(format!("({e} {} ", match op { Op::Eq => "=", Op::Gt => ">", Op::Gte => ">=", Op::Lt => "<", _ => "<=" }));
            bind(q, t.ty, v); q.push(")");
        }
    }
    Ok(())
}

fn within(q: &mut QueryBuilder<'_, Postgres>, t: &Target, v: &Value) -> Result<()> {
    if !matches!(t.ty, Ty::Date | Ty::Datetime) { return bad("`within` only works on dates"); }
    let e = format!("({})::date", t.expr);
    let period = |unit: &str, shift: i32| format!("({e} >= date_trunc('{unit}', current_date + interval '{shift} {unit}')::date and {e} < date_trunc('{unit}', current_date + interval '{} {unit}')::date)", shift + 1);
    let quarter = |n: i32| format!("({e} >= date_trunc('quarter', current_date)::date + interval '{} months' and {e} < date_trunc('quarter', current_date)::date + interval '{} months')", n * 3, n * 3 + 3);
    let sql = match v {
        Value::String(s) => match s.as_str() {
            "today" => format!("({e} = current_date)"), "tomorrow" => format!("({e} = current_date + 1)"), "yesterday" => format!("({e} = current_date - 1)"), "overdue" => format!("({e} < current_date)"),
            "this_week" => period("week", 0), "next_week" => period("week", 1), "last_week" => period("week", -1),
            "this_month" => period("month", 0), "next_month" => period("month", 1), "last_month" => period("month", -1),
            "this_quarter" => quarter(0), "next_quarter" => quarter(1), "last_quarter" => quarter(-1),
            "this_year" => period("year", 0), "next_year" => period("year", 1), "last_year" => period("year", -1),
            o => return bad(format!("Unknown date range `{o}`")),
        },
        Value::Object(m) => {
            let n = |k: &str| m.get(k).and_then(Value::as_i64).filter(|n| (0..=3660).contains(n));
            if let Some(n) = n("next_days") { format!("({e} between current_date and current_date + {n})") }
            else if let Some(n) = n("last_days") { format!("({e} between current_date - {n} and current_date)") }
            else { return bad("Date range needs next_days or last_days") }
        }
        _ => return bad("Unknown date range"),
    };
    q.push(sql); Ok(())
}
