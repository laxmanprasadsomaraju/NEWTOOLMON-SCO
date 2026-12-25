//! Reports about deals.
use super::{Params, Report, chart, heading};
use crate::{ctx::Tx, error::Result};

/// Deals as `g` with the grouping resolved to id and name.
fn deals(p: &Params, date: &str) -> String {
    let named = |id: &str, table: &str, none: &str| (format!("{id}::text"), format!("coalesce((select name from {table} where id = {id}), '{none}')"));
    let month = format!("coalesce(to_char({date}, 'YYYY-MM'), 'No date')");
    let (key, label) = match p.group { "stage" => ("s.id::text".into(), "coalesce(s.name, 'No stage')".into()), "owner" => named("d.owner_id", "users", "No owner"), "company" => named("d.company_id", "companies", "No client"), "source" => ("nullif(d.source, '')".into(), "coalesce(nullif(d.source, ''), 'Unknown')".into()), _ => (month.clone(), month) };
    format!("with g as (select {key} as id, {label} as name, coalesce(s.kind, 'open') kind, s.position, d.value_base v, coalesce(d.probability, s.probability, 0) p, d.expected_close, d.closed_at, d.created_at
        from deals d left join deal_stages s on s.id = d.stage_id where d.deleted_at is null and ($3::uuid is null or d.company_id = $3) and ($4::uuid is null or d.owner_id = $4))")
}
pub async fn pipeline(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = sqlx::query_scalar(&format!("{} select jsonb_build_object('id', id, 'name', name, 'deals', count(*), 'value', sum(v), 'weighted', sum(round(v * p / 100, 2)), 'average', round(avg(v), 2)) from g
        where kind = 'open' and ($1::date is null or expected_close >= $1) and ($2::date is null or expected_close <= $2) group by id, name order by {}, name", deals(p, "d.expected_close"), if p.group == "stage" { "min(position)" } else if p.group == "month" { "name" } else { "sum(v) desc" }))
        .bind(p.from).bind(p.to).bind(p.company).bind(p.user).fetch_all(&mut *tx.c).await?;
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("deals", "Deals", "number"), ("value", "Value", "money"), ("weighted", "Weighted value", "money"), ("average", "Average deal", "money")], rows, sum: &["deals", "value", "weighted"], ratio: &[], chart: chart(if p.group == "stage" { "funnel" } else { "bar" }, "name", &[("value", "Value"), ("weighted", "Weighted value")]), ..Default::default() })
}
pub async fn performance(tx: &mut Tx, p: &Params) -> Result<Report> {
    let rows = sqlx::query_scalar(&format!("{} select jsonb_build_object('id', id, 'name', name,
            'won', count(*) filter (where kind = 'won'), 'won_value', coalesce(sum(v) filter (where kind = 'won'), 0), 'lost', count(*) filter (where kind = 'lost'), 'lost_value', coalesce(sum(v) filter (where kind = 'lost'), 0), 'closed', count(*),
            'win_rate', round(100.0 * count(*) filter (where kind = 'won') / count(*), 2), 'average', round(avg(v) filter (where kind = 'won'), 2), 'days_to_win', round((avg(extract(epoch from closed_at - created_at) / 86400) filter (where kind = 'won'))::numeric, 1))
        from g where kind <> 'open' and org_date(closed_at) between $1 and $2 group by id, name order by {}, name", deals(p, "org_date(d.closed_at)"), if p.group == "month" { "name" } else { "coalesce(sum(v) filter (where kind = 'won'), 0) desc" }))
        .bind(p.from).bind(p.to).bind(p.company).bind(p.user).fetch_all(&mut *tx.c).await?;
    Ok(Report { cols: vec![("name", heading(p.group), "text"), ("won", "Won", "number"), ("won_value", "Won value", "money"), ("lost", "Lost", "number"), ("lost_value", "Lost value", "money"), ("win_rate", "Win rate", "percent"), ("average", "Average won deal", "money"), ("days_to_win", "Days to win", "number")], rows,
        sum: &["won", "won_value", "lost", "lost_value"], ratio: &[("win_rate", "won", "closed")], chart: chart("bar", "name", &[("won_value", "Won"), ("lost_value", "Lost")]), ..Default::default() })
}
