//! Relation, dependency and record cells are also rows in `links`, so the ontology sees one graph.
//! Two-way relations keep both boards' cells in step here.
use super::{items::{self, Changes}, model::*};
use crate::{ctx::Tx, error::{Error, Result}};
use keystead_core::{columns::ColumnType as T, registry};
use serde_json::{Value, json};
use uuid::Uuid;

pub fn linked(ty: T) -> bool { matches!(ty, T::Relation | T::Dependency | T::Record) }
/// (link type key, singular name of what it points to)
fn kind(c: &Column) -> (&'static str, String) {
    match c.ty { T::Dependency => ("dependency", "item".into()), T::Relation => ("relation", "item".into()), _ => { let r = c.settings["resource"].as_str().unwrap_or(""); ("record", registry::get(r).map(|r| r.singular).or_else(|| registry::SPECIAL.iter().find(|s| s.0 == r).map(|s| s.1)).unwrap_or(r).into()) } }
}
/// Makes the link rows of one cell match its value.
pub async fn write(tx: &mut Tx, c: &Column, item: Uuid, v: &Value) -> Result<()> {
    let to = ids(v); let (key, to_type) = kind(c);
    sqlx::query("delete from links where column_id = $1 and from_id = $2 and not (to_id = any($3))").bind(c.id).bind(item).bind(&to).execute(&mut *tx.c).await?;
    if to.is_empty() { return Ok(()); }
    let data: Vec<Value> = v.as_array().into_iter().flatten().map(|x| if x.is_object() { json!({"type": x["type"], "lag": x["lag"]}) } else { json!({}) }).collect();
    sqlx::query("insert into links (type_key, from_type, from_id, to_type, to_id, column_id, data) select $1, 'item', $2, $3, x.id, $4, x.d from unnest($5::uuid[], $6::jsonb[]) x(id, d)
        on conflict (org_id, type_key, from_id, to_id, coalesce(column_id, '00000000-0000-0000-0000-000000000000')) where deleted_at is null do update set data = excluded.data").bind(key).bind(item).bind(to_type).bind(c.id).bind(&to).bind(&data).execute(&mut *tx.c).await?;
    Ok(())
}
/// Rebuilds a board's links from its cells, after a bulk copy.
pub async fn rebuild(tx: &mut Tx, b: &Board) -> Result<()> {
    for c in b.cols.iter().filter(|c| linked(c.ty)) {
        let (key, to_type) = kind(c);
        sqlx::query("delete from links where column_id = $1").bind(c.id).execute(&mut *tx.c).await?;
        sqlx::query("insert into links (type_key, from_type, from_id, to_type, to_id, column_id, data)
            select distinct on (t.id, x.to_id) $1, 'item', t.id, $2, x.to_id, $3, x.d from items t cross join lateral (
              select case jsonb_typeof(e) when 'object' then (e->>'id')::uuid else (e#>>'{}')::uuid end as to_id, case jsonb_typeof(e) when 'object' then e - 'id' else '{}'::jsonb end as d
              from jsonb_array_elements(case jsonb_typeof(t.cells->$4) when 'array' then t.cells->$4 else '[]'::jsonb end) e) x
            where t.board_id = $5 and t.deleted_at is null and (t.parent_id is not null) = $6").bind(key).bind(to_type).bind(c.id).bind(&c.key).bind(b.id).bind(c.sub).execute(&mut *tx.c).await?;
    }
    Ok(())
}

/// After `item`'s relation cell went from `old` to `new`, updates the cells pointing back at it.
pub async fn mirror(tx: &mut Tx, b: &Board, c: &Column, item: Uuid, old: &Value, new: &Value) -> Result<()> {
    let Some(tid) = uid(&c.settings["two_way_column_id"]).filter(|_| c.ty == T::Relation) else { return Ok(()) };
    let home: Option<Uuid> = sqlx::query_scalar("select board_id from columns where id = $1 and deleted_at is null and type = 'relation'").bind(tid).fetch_optional(&mut *tx.c).await?;
    let Some(home) = home else { return Ok(()) };
    let (was, now) = (ids(old), ids(new));
    // The other board may be one this person can't edit; the reflection of their link still belongs there.
    let far = { let me = std::mem::replace(&mut tx.who.system, true); let r = Board::load_many(tx, &[home]).await; tx.who.system = me; r?.remove(&home) };
    let Some(far) = far else { return Ok(()) };
    let Some(tc) = far.cols.iter().find(|x| x.id == tid) else { return Ok(()) };
    let single = tc.settings["multiple"] == false;
    for id in was.iter().filter(|i| !now.contains(i)) { edit(tx, &far, tc, *id, |l| l.retain(|x| *x != item)).await?; }
    for id in now.iter().filter(|i| !was.contains(i)) {
        let mut displaced = vec![];
        edit(tx, &far, tc, *id, |l| if !l.contains(&item) { if single { displaced = std::mem::take(l); } l.push(item); }).await?;
        for d in displaced { edit(tx, b, c, d, |l| l.retain(|x| x != id)).await?; }
    }
    Ok(())
}
async fn edit(tx: &mut Tx, b: &Board, c: &Column, id: Uuid, f: impl FnOnce(&mut Vec<Uuid>)) -> Result<()> {
    let row: Option<Row> = sqlx::query_as(&format!("select {ROW} from items t where t.id = $1 and t.board_id = $2 and t.deleted_at is null and (t.parent_id is not null) = $3 for update of t")).bind(id).bind(b.id).bind(c.sub).fetch_optional(&mut *tx.c).await?;
    let Some(row) = row else { return Ok(()) };
    let mut l = ids(row.cell(&c.key)); let before = l.clone(); f(&mut l);
    if l == before { return Ok(()); }
    set_cells(tx, b, &row, vec![(c.key.clone(), if l.is_empty() { Value::Null } else { json!(l) })]).await
}
/// Writes already-checked cells, their links and one event. No permission checks: callers own those.
pub async fn set_cells(tx: &mut Tx, b: &Board, row: &Row, cells: Vec<(String, Value)>) -> Result<()> {
    let sub = row.parent_id.is_some(); let mut after = row.clone(); let mut ch = Changes::default();
    for (k, v) in cells {
        let old = row.cell(&k); if *old == v { continue; }
        ch.cell(b, sub, &k, old, &v);
        if let Some(c) = b.col(sub, &k).filter(|c| linked(c.ty)) { write(tx, c, row.id, &v).await?; }
        if v.is_null() { after.cells.shift_remove(&k); } else { after.cells.insert(k, v); }
    }
    if ch.is_empty() { return Ok(()); }
    after.version = sqlx::query_scalar("update items set cells = $2, version = version + 1 where id = $1 returning version").bind(row.id).bind(&after.cells).fetch_one(&mut *tx.c).await?;
    items::emit(tx, b, "updated", &after, ch.json()).await
}
/// Before records go to the trash: links to them stay, are cleared, or stop it, as each link column says.
pub async fn leaving(tx: &mut Tx, gone: &[Uuid]) -> Result<()> {
    let held: Vec<(Uuid, Uuid, String, Uuid, String)> = sqlx::query_as("select c.id, c.board_id, c.settings->>'on_delete', l.from_id, c.name from links l join columns c on c.id = l.column_id and c.deleted_at is null and c.settings->>'on_delete' in ('clear', 'refuse') join items i on i.id = l.from_id and i.deleted_at is null join boards b on b.id = i.board_id and b.deleted_at is null
        where l.to_id = any($1) and l.deleted_at is null and not l.from_id = any($1)").bind(gone).fetch_all(&mut *tx.c).await?;
    if held.is_empty() { return Ok(()); }
    let stop: Vec<&(Uuid, Uuid, String, Uuid, String)> = held.iter().filter(|h| h.2 == "refuse").collect();
    if let Some(h) = stop.first() {
        let n = stop.iter().map(|h| h.3).collect::<std::collections::HashSet<_>>().len(); let board = Board::load_many(tx, &[h.1]).await?.remove(&h.1).filter(|b| b.cols.iter().any(|c| c.id == h.0 && c.visible));
        return Err(Error::Conflict(match board { Some(b) => format!("{n} {} in {} still link here through {}. Change those first.", if n == 1 { "record" } else { "records" }, b.name, h.4), None => format!("{n} other {} still link here. Change those first.", if n == 1 { "record" } else { "records" }) }));
    }
    let boards: Vec<Uuid> = held.iter().map(|h| h.1).collect(); let was = std::mem::replace(&mut tx.who.system, true); let boards = Board::load_many(tx, &boards).await; tx.who.system = was; let boards = boards?;
    let mut seen = std::collections::HashSet::new();
    for (c, b, _, item, _) in held { if !seen.insert((c, item)) { continue; } let Some(b) = boards.get(&b) else { continue }; let Some(c) = b.cols.iter().find(|x| x.id == c) else { continue }; edit(tx, b, c, item, |l| l.retain(|x| !gone.contains(x))).await?; }
    Ok(())
}
