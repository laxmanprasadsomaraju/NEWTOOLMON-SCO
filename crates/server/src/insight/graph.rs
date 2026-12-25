//! Walking the ontology outward from one object. A node appears only if the caller may open it, and edges only between nodes that appear.
use super::{fields::{VISIBLE, humanise}, ontology::{SPECIAL_REFS, readable, singular, table}};
use crate::{ctx::Tx, crud, error::Result};
use keystead_core::registry::{self, REGISTRY};
use sqlx::QueryBuilder;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// What an object type key stands for: a table, or items on boards bound to a user-defined type.
#[derive(Debug, Clone)] pub enum Kind { Table(&'static str), Custom(Uuid) }
impl Kind { pub fn table(&self) -> &'static str { match self { Kind::Table(t) => t, Kind::Custom(_) => "items" } } }

pub async fn resolve(tx: &mut Tx, key: &str) -> Result<Option<Kind>> {
    if let Some(t) = table(key) { return Ok(Some(Kind::Table(t))); }
    let id: Option<Uuid> = sqlx::query_scalar("select id from object_types where key = $1 and deleted_at is null").bind(key).fetch_optional(&mut *tx.c).await?;
    Ok(id.map(Kind::Custom))
}

pub struct Node { pub id: Uuid, pub kind: String, pub title: String }
/// Those of `ids` that exist and that the caller may see.
pub async fn visible(tx: &mut Tx, kind: &Kind, ids: &[Uuid]) -> Result<Vec<Node>> {
    let t = kind.table();
    let mut q = QueryBuilder::new("");
    match t {
        "users" => { q.push("select t.id, 'user', t.name from users t join memberships m on m.user_id = t.id and m.org_id = cur_org() where t.id = any("); }
        "boards" => { q.push("select t.id, 'board', t.name from boards t where t.deleted_at is null and board_access(t.id) <> 'none' and t.id = any("); }
        "items" => {
            q.push("select t.id, coalesce(o.key, 'item'), t.name from items t join boards b on b.id = t.board_id and b.deleted_at is null left join object_types o on o.id = b.object_type_id and o.deleted_at is null where t.deleted_at is null and board_access(t.board_id) <> 'none' and ");
            if let Kind::Custom(o) = kind { q.push("b.object_type_id in (with recursive down(id, key, n) as (select id, key, 0 from object_types where id = ").push_bind(*o).push(" union all select c.id, c.key, n + 1 from down join object_types c on c.parent_key = down.key and c.deleted_at is null where n < 50) select id from down) and "); }
            q.push("t.id = any(");
        }
        "files" => return files(tx, ids).await,
        _ => {
            let Some(r) = registry::get(t).filter(|_| readable(tx, t)) else { return Ok(vec![]) };
            q.push(format!("select t.id, '{}', coalesce(nullif(t.{}::text, ''), '{}') from {t} t where t.deleted_at is null", r.singular, r.title, humanise(r.singular)));
            crud::push_visible(&mut q, tx, r); q.push(" and t.id = any(");
        }
    }
    q.push_bind(ids.to_vec()).push(")");
    let rows: Vec<(Uuid, String, String)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().map(|(id, kind, title)| Node { id, kind, title }).collect())
}

/// A file is as visible as what it hangs on, and as the column it is in. Loose ones belong to whoever uploaded them.
async fn files(tx: &mut Tx, ids: &[Uuid]) -> Result<Vec<Node>> {
    type F = (Uuid, String, Option<String>, Option<Uuid>, Option<Uuid>);
    let rows: Vec<F> = sqlx::query_as(&format!("select t.id, t.name, t.object_type, t.object_id, t.created_by from files t where t.deleted_at is null and t.id = any($1){}", super::explore::file_seen(tx))).bind(ids).fetch_all(&mut *tx.c).await?;
    let mut on: HashMap<&'static str, HashSet<Uuid>> = HashMap::new(); for (_, _, t, o, _) in &rows { if let (Some(t), Some(o)) = (t.as_deref().and_then(table).filter(|t| *t != "files"), o) { on.entry(t).or_default().insert(*o); } }
    let mut open: HashSet<Uuid> = HashSet::new(); for (t, o) in on { let o: Vec<Uuid> = o.into_iter().collect(); open.extend(Box::pin(visible(tx, &Kind::Table(t), &o)).await?.into_iter().map(|n| n.id)); }
    let me = tx.who.user;
    Ok(rows.into_iter().filter(|(_, _, t, o, by)| match (t, o) { (Some(_), Some(o)) => open.contains(o), _ => by.is_some() && *by == me }).map(|(id, name, ..)| Node { id, kind: "file".into(), title: name }).collect())
}

/// The reference columns of a table that the caller may see: (column, target).
fn refs(tx: &Tx, t: &str) -> Vec<(&'static str, &'static str)> {
    if let Some(r) = registry::get(t) { return r.fields.iter().filter(|f| !crud::hides(&tx.who, r, f.name)).filter_map(|f| match f.kind { registry::Kind::Ref(to) => Some((f.name, to)), _ => None }).collect(); }
    SPECIAL_REFS.iter().filter(|s| s.0 == t).map(|s| (s.1, s.2)).collect()
}

pub struct Edge { pub from: (&'static str, Uuid), pub to: (&'static str, Uuid), pub key: String, pub name: String }
const FAN: i64 = 60;

/// Everything one step from `ids` in table `t`, whether or not the caller may see the far end yet.
pub async fn step(tx: &mut Tx, t: &'static str, ids: &[Uuid], root: bool) -> Result<Vec<Edge>> {
    let mut out = vec![];
    let values = |fs: &[(&str, &str)]| fs.iter().map(|f| format!("('{0}', t.{0})", f.0)).collect::<Vec<_>>().join(", ");
    let own = refs(tx, t);
    if !own.is_empty() {
        let rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(&format!("select t.id, f.k, f.v from {t} t cross join lateral (values {}) f(k, v) where t.id = any($1) and f.v is not null", values(&own))).bind(ids).fetch_all(&mut *tx.c).await?;
        for (id, k, v) in rows { if let Some((c, to)) = own.iter().find(|f| f.0 == k) { out.push(Edge { from: (t, id), to: (to, v), key: format!("{}.{c}", singular(t)), name: humanise(c) }); } }
    }
    // People and workspaces touch almost everything, so they are only opened up when asked about directly.
    if root || !matches!(t, "users" | "workspaces") {
        for other in REGISTRY.iter().map(|r| r.key).filter(|k| !matches!(*k, "favorites" | "links" | "custom_fields")).chain(["boards", "items"]) {
            if !readable(tx, other) && !matches!(other, "boards" | "items") { continue; }
            let fs: Vec<_> = refs(tx, other).into_iter().filter(|f| f.1 == t).collect();
            if fs.is_empty() { continue; }
            let mut q = QueryBuilder::new(format!("select t.id, f.k, f.v from {other} t cross join lateral (values {}) f(k, v) where t.deleted_at is null and (", values(&fs)));
            for (i, f) in fs.iter().enumerate() { if i > 0 { q.push(" or "); } q.push(format!("t.{} = any(", f.0)).push_bind(ids.to_vec()).push(")"); }
            q.push(") and f.v = any(").push_bind(ids.to_vec()).push(")");
            if let Some(r) = registry::get(other) { crud::push_visible(&mut q, tx, r); }
            q.push(" order by t.created_at desc, t.id limit ").push_bind(FAN);
            let rows: Vec<(Uuid, String, Uuid)> = q.build_query_as().fetch_all(&mut *tx.c).await?;
            for (id, k, v) in rows { out.push(Edge { from: (other, id), to: (t, v), name: humanise(&k), key: format!("{}.{k}", singular(other)) }); }
        }
    }
    type L = (String, String, Uuid, String, Uuid, Option<String>);
    let rows: Vec<L> = sqlx::query_as(&format!("select l.type_key, l.from_type, l.from_id, l.to_type, l.to_id, coalesce((select name from columns c where c.id = l.column_id), (select name from link_types x where x.key = l.type_key and x.deleted_at is null)) from links l
        where l.deleted_at is null and (l.from_id = any($1) or l.to_id = any($1)) and (l.column_id is null or exists (select 1 from columns c where c.id = l.column_id and c.deleted_at is null and {VISIBLE})) order by l.created_at desc limit $2")).bind(ids).bind(FAN * 4).fetch_all(&mut *tx.c).await?;
    for (key, ft, f, tt, to, name) in rows {
        // Anything that isn't a built-in type is a user type, and those live on boards.
        out.push(Edge { from: (table(&ft).unwrap_or("items"), f), to: (table(&tt).unwrap_or("items"), to), name: name.unwrap_or_else(|| humanise(&key)), key });
    }
    Ok(out)
}
