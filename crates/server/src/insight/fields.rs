//! What can be asked about a resource or a board: each field's SQL, type and how its values are labelled.
use super::late;
use crate::{boards, business::util::text, ctx::Tx, crud, error::{Error, Result, not_found}, sqlfilter::{Target, Ty}};
use keystead_core::{caps::Access, filter::{Filter, Op}, registry::{Kind, Resource}};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone)] pub enum Label { None, /** Row of this table. */ Row(String), People, Group, Options(Value), Words, YesNo }
#[derive(Clone)] pub struct Field { pub name: String, pub target: Target, pub label: Label, pub format: Option<&'static str> }

pub enum Source { Resource(&'static Resource, HashMap<String, Field>), Board(Uuid, HashMap<String, Field>), /** Items of every open board, with what each board calls its status, people and date. */ Tasks(String) }

pub fn humanise(s: &str) -> String { let s = s.trim_end_matches("_id").replace('_', " "); let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }

impl Source {
    /// With every computed column worked out: for choosing among the fields, not for asking one question.
    pub async fn whole(tx: &mut Tx, source: &str) -> Result<Source> {
        let all: Vec<String> = match source.strip_prefix("board:").and_then(|b| b.parse::<Uuid>().ok()) {
            Some(b) => sqlx::query_scalar("select key from columns where board_id = $1 and deleted_at is null and type in ('formula','mirror','rollup')").bind(b).fetch_all(&mut *tx.c).await?,
            None => sqlx::query_scalar("select 'custom.' || key from custom_fields where resource = $1 and deleted_at is null and type = 'lookup'").bind(source).fetch_all(&mut *tx.c).await?,
        };
        Source::open(tx, source, &all, None).await
    }
    /// `asked` are the names the question uses: computed columns among them are worked out first, others cost nothing.
    /// `numeric` is the one it adds up.
    pub async fn open(tx: &mut Tx, source: &str, asked: &[String], numeric: Option<&str>) -> Result<Source> {
        if let Some(b) = source.strip_prefix("board:") {
            let board: Uuid = b.parse().map_err(|_| Error::Bad("`board:` needs a board id".into()))?;
            if !crud::check_ref(tx, "boards", board).await? || sqlx::query_scalar("select deleted_at is not null from boards where id = $1").bind(board).fetch_one(&mut *tx.c).await? { return Err(not_found("board")); }
            return Ok(Source::Board(board, board_fields(tx, board, asked, numeric).await?));
        }
        if source == "tasks" { return Ok(Source::Tasks(boards::roles(tx).await?.to_string().replace('\'', "''"))); }
        let r = keystead_core::registry::get(source).ok_or_else(|| Error::Bad(format!("Unknown source `{source}`")))?;
        tx.who.need(r.module, Access::Read)?;
        // Custom fields are typed by their definition; the generic resolver only knows them as text.
        let custom: Vec<(String, String, String, Value)> = sqlx::query_as("select key, name, type, settings from custom_fields where resource = $1 and deleted_at is null").bind(r.key).fetch_all(&mut *tx.c).await?;
        let wanted: Vec<&str> = asked.iter().filter_map(|n| n.strip_prefix("custom.")).collect(); let found = late::record_fields(tx, r.key, &wanted).await?;
        let known: HashMap<String, String> = custom.iter().map(|c| (format!("custom.{}", c.0), c.1.clone())).collect();
        let mut custom: HashMap<String, Field> = custom.into_iter().filter(|c| safe(&c.0) && c.2 != "lookup").map(|(k, n, t, s)| (format!("custom.{k}"), column("t.custom", &k, &n, &t, &s))).collect();
        for (k, t) in found { let f = late::record_field(known.get(&k).map_or(&k, |n| n), t); custom.insert(k, f); }
        if r.key == "projects" && let Some(f) = own_status(tx, r).await? { custom.insert("status".into(), f); }
        Ok(Source::Resource(r, custom))
    }
    /// A filter as people mean it: a built-in project status finds everything that counts as it, one of your own finds just that one.
    pub fn meant(&self, f: Filter) -> Filter {
        let Source::Resource(r, own) = self else { return f }; if r.key != "projects" || !own.contains_key("status") { return f; }
        let all = |l: Vec<Filter>| l.into_iter().map(|f| self.meant(f)).collect();
        match f {
            Filter::And { and } => Filter::And { and: all(and) }, Filter::Or { or } => Filter::Or { or: all(or) }, Filter::Not { not } => Filter::Not { not: Box::new(self.meant(*not)) },
            Filter::Cond { field, op, value } if field == "status" && matches!(op, Op::Eq | Op::In | Op::Ne | Op::NotIn) => {
                let (ids, words): (Vec<Value>, Vec<Value>) = match value { Value::Array(a) => a, v => vec![v] }.into_iter().partition(|v| v.as_str().is_some_and(|v| v.parse::<Uuid>().is_ok()));
                if ids.is_empty() { return Filter::Cond { field, op, value: if matches!(op, Op::Eq | Op::Ne) { words.into_iter().next().unwrap_or(Value::Null) } else { json!(words) } }; }
                let out = matches!(op, Op::Ne | Op::NotIn); let part = |field: &str, l: Vec<Value>| Filter::Cond { field: field.into(), op: if out { Op::NotIn } else { Op::In }, value: json!(l) };
                let l = vec![part("status", words), part("status_id", ids)]; if out { Filter::And { and: l } } else { Filter::Or { or: l } }
            }
            f => f,
        }
    }
    /// What a filter compares: the field itself, or the built-in status where projects have statuses of their own.
    pub fn compared(&self, tx: &Tx, name: &str) -> Option<Target> { match self { Source::Resource(r, _) if r.key == "projects" && name == "status" => crud::visible_target(&tx.who, r, name), _ => self.field(tx, name).map(|f| f.target) } }
    pub fn field(&self, tx: &Tx, name: &str) -> Option<Field> {
        match self {
            Source::Board(_, f) => f.get(name).cloned(), Source::Tasks(_) => task_field(name),
            Source::Resource(r, custom) => custom.get(name).cloned().or_else(|| {
                let target = crud::visible_target(&tx.who, r, name)?;
                let kind = r.field(name).map(|f| &f.kind);
                let label = match kind { Some(Kind::Ref(to)) => Label::Row(to.to_string()), Some(Kind::Enum(_)) => Label::Words, Some(Kind::Bool) => Label::YesNo, None if name == "created_by" => Label::People, _ => Label::None };
                let format = match kind { Some(Kind::Money) => Some("money"), Some(Kind::Pct) => Some("percent"), Some(Kind::Int) if name == "minutes" => Some("minutes"), Some(Kind::Num) if name.contains("hours") => Some("hours"), Some(Kind::Int | Kind::Num) => Some("number"), Some(Kind::Date | Kind::Datetime) => Some("date"), _ => None };
                Some(Field { name: humanise(name), target, label, format })
            }),
        }
    }
    /// Every field that can be asked about, titles first and bookkeeping last.
    pub async fn names(&self, tx: &mut Tx) -> Result<Vec<String>> {
        const LAST: [&str; 3] = ["created_at", "updated_at", "created_by"];
        let own = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mut out = match self {
            Source::Tasks(_) => own(&["name", "status", "assignee", "due", "project_id", "board_id", "done", "overdue"]),
            Source::Resource(r, custom) => { let mut c: Vec<_> = custom.keys().cloned().collect(); c.sort(); own(&[r.title]).into_iter().chain(r.fields.iter().filter(|f| f.name != r.title && !matches!(f.kind, Kind::Json)).map(|f| f.name.to_string())).chain(c).collect() }
            Source::Board(b, all) => {
                let order: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and scope = 'item' and deleted_at is null order by position, created_at").bind(b).fetch_all(&mut *tx.c).await?;
                own(&["name", "group_id"]).into_iter().chain(order.into_iter().flat_map(|k| { let end = format!("{k}.end"); let end = all.contains_key(&end).then_some(end); [Some(k), end] }).flatten().filter(|k| all.contains_key(k))).collect()
            }
        };
        out.extend(own(&LAST)); let mut seen = std::collections::HashSet::new(); out.retain(|n| seen.insert(n.clone()) && self.field(tx, n).is_some()); Ok(out)
    }
    /// ` from … where …` limited to rows the caller may see.
    pub fn push_from(&self, q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, joins: &str, subitems: bool) {
        match self {
            Source::Resource(r, _) => { q.push(format!(" from {} t {joins} where t.deleted_at is null", r.key)); crud::push_visible(q, tx, r); }
            Source::Tasks(roles) => { q.push(format!(" from items t join jsonb_to_recordset('{roles}'::jsonb) as r(board uuid, status text, options jsonb, done jsonb, people text, date text, part text) on r.board = t.board_id {joins} where t.deleted_at is null and t.archived_at is null{}", if subitems { "" } else { " and t.parent_id is null" })); }
            Source::Board(b, _) => { q.push(format!(" from items t {joins} where t.deleted_at is null and t.archived_at is null{} and t.board_id = ", if subitems { "" } else { " and t.parent_id is null" })); q.push_bind(*b); }
        }
    }
}
/// The status of a project under the organisation's own names and colours. Without any, the built-in field stays as it is.
async fn own_status(tx: &mut Tx, r: &Resource) -> Result<Option<Field>> {
    let (Some(base), Some(_)) = (crud::visible_target(&tx.who, r, "status"), crud::visible_target(&tx.who, r, "status_id")) else { return Ok(None) };
    let own: Vec<Value> = sqlx::query_scalar("select jsonb_build_object('id', id, 'label', name, 'color', color) from project_statuses where deleted_at is null order by position, name").fetch_all(&mut *tx.c).await?;
    if own.is_empty() { return Ok(None); }
    let built = match r.field("status").map(|f| &f.kind) { Some(Kind::Enum(l)) => l.iter().map(|s| json!({"id": s, "label": humanise(s)})).collect(), _ => vec![] };
    Ok(Some(Field { name: "Status".into(), target: Target { expr: format!("coalesce(t.status_id::text, {}::text)", base.expr), ty: Ty::Text }, label: Label::Options(built.into_iter().chain(own).collect()), format: None }))
}
/// What can be asked about tasks wherever they live.
fn task_field(name: &str) -> Option<Field> {
    let f = |label: &str, expr: String, ty, l, format| Some(Field { name: label.into(), target: Target { expr, ty }, label: l, format });
    let due = as_date("t.cells->r.date->>r.part"); let done = "coalesce(r.done ? (t.cells->>r.status), false)";
    match name {
        "id" => f("Id", "t.id".into(), Ty::Uuid, Label::None, None), "name" => f("Name", "t.name".into(), Ty::Text, Label::None, None), "board_id" => f("Board", "t.board_id".into(), Ty::Uuid, Label::Row("boards".into()), None),
        "project_id" => f("Project", "(select p.id from projects p where p.board_id = t.board_id and p.deleted_at is null order by p.created_at limit 1)".into(), Ty::Uuid, Label::Row("projects".into()), None),
        "status" => f("Status", "(r.options->>(t.cells->>r.status))".into(), Ty::Text, Label::None, None), "done" => f("Done", done.into(), Ty::Bool, Label::YesNo, None),
        "assignee" => f("Person", "(select coalesce(jsonb_agg(case jsonb_typeof(e) when 'object' then e->'id' else e end), '[]') from jsonb_array_elements(case when jsonb_typeof(t.cells->r.people) = 'array' then t.cells->r.people else '[]' end) e)".into(), Ty::List, Label::People, None),
        "due" => f("Due", due, Ty::Date, Label::None, Some("date")), "overdue" => f("Overdue", format!("coalesce({due} < org_today() and not {done}, false)"), Ty::Bool, Label::YesNo, None),
        "created_at" => f("Created", "t.created_at".into(), Ty::Datetime, Label::None, Some("date")), "updated_at" => f("Updated", "t.updated_at".into(), Ty::Datetime, Label::None, Some("date")), "created_by" => f("Created by", "t.created_by".into(), Ty::Uuid, Label::People, None),
        _ => None,
    }
}
fn safe(k: &str) -> bool { !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') }

/// Columns the caller may see on a board. Restricted ones are simply absent, except for the board's owners.
pub const VISIBLE: &str = "(c.view_restricted_to is null or cur_user() = any(c.view_restricted_to) or board_access(c.board_id) = 'owner')";

async fn board_fields(tx: &mut Tx, board: Uuid, asked: &[String], numeric: Option<&str>) -> Result<HashMap<String, Field>> {
    let f = |name: &str, expr: &str, ty, label, format| Field { name: name.into(), target: Target { expr: expr.into(), ty }, label, format };
    let mut m: HashMap<String, Field> = [
        ("name", f("Name", "t.name", Ty::Text, Label::None, None)), ("group_id", f("Group", "t.group_id", Ty::Uuid, Label::Group, None)), ("parent_id", f("Parent", "t.parent_id", Ty::Uuid, Label::Row("items".into()), None)), ("id", f("Id", "t.id", Ty::Uuid, Label::None, None)),
        ("created_by", f("Created by", "t.created_by", Ty::Uuid, Label::People, None)), ("created_at", f("Created", "t.created_at", Ty::Datetime, Label::None, Some("date"))), ("updated_at", f("Updated", "t.updated_at", Ty::Datetime, Label::None, Some("date"))),
    ].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let cols: Vec<(String, String, String, Value)> = sqlx::query_as(&format!("select key, name, type, settings from columns c where board_id = $1 and scope = 'item' and deleted_at is null and {VISIBLE}")).bind(board).fetch_all(&mut *tx.c).await?;
    let bare = |n: &str| n.strip_prefix("cells.").unwrap_or(n).to_string(); let asked: Vec<String> = asked.iter().map(|n| bare(n)).collect(); let numeric = numeric.map(bare);
    let late: Vec<(String, String, Value)> = cols.iter().filter(|c| matches!(c.2.as_str(), "formula" | "mirror" | "rollup") && asked.contains(&c.0)).map(|c| (c.0.clone(), c.1.clone(), c.3.clone())).collect();
    if !late.is_empty() { for (k, f) in late::board_fields(tx, board, &late, numeric.as_deref()).await? { m.entry(k.clone()).or_insert_with(|| f.clone()); m.insert(format!("cells.{k}"), f); } }
    for (key, name, ty, settings) in cols {
        if !safe(&key) || matches!(ty.as_str(), "formula" | "mirror" | "rollup" | "button" | "file") { continue; }
        for (suffix, part) in if matches!(ty.as_str(), "timeline" | "week") { vec![("", "start"), (".start", "start"), (".end", "end")] } else { vec![("", "")] } {
            let mut fd = column("t.cells", &key, &name, &ty, &settings);
            if !part.is_empty() { fd.target.expr = as_date(&format!("t.cells->'{key}'->>'{part}'")); }
            m.entry(format!("{key}{suffix}")).or_insert_with(|| fd.clone()); m.insert(format!("cells.{key}{suffix}"), fd);
        }
    }
    Ok(m)
}

/// Text that isn't a date counts as empty rather than failing the whole query.
fn as_date(e: &str) -> String { format!("(case when pg_input_is_valid({e}, 'date') then ({e})::date end)") }

/// One typed value inside a jsonb column. `key` has been checked with [`safe`].
fn column(json: &str, key: &str, name: &str, ty: &str, settings: &Value) -> Field {
    let v = format!("{json}->'{key}'");
    let list = |inner: &str| format!("(select coalesce(jsonb_agg({inner}), '[]') from jsonb_array_elements(case when jsonb_typeof({v}) = 'array' then {v} else '[]' end) e)");
    let multiple = settings.get("multiple") == Some(&Value::Bool(true));
    let options = || Label::Options(settings["options"].clone());
    let plain = |expr: String, ty, label, format| Field { name: name.into(), target: Target { expr, ty }, label, format };
    match ty {
        "number" | "rating" | "progress" | "money" | "num" | "int" | "pct" | "currency" => plain(format!("(case when jsonb_typeof({v}) = 'number' then ({json}->>'{key}')::numeric end)"), Ty::Num, Label::None, Some(if matches!(ty, "money" | "currency") { "money" } else if matches!(ty, "progress" | "pct") { "percent" } else { "number" })),
        "checkbox" | "bool" => plain(format!("coalesce({v} = 'true'::jsonb, false)"), Ty::Bool, Label::YesNo, None),
        "date" | "timeline" | "week" => plain(as_date(&format!("case jsonb_typeof({v}) when 'object' then {v}->>'date' when 'string' then {json}->>'{key}' end")), Ty::Date, Label::None, Some("date")),
        "status" => plain(format!("({json}->>'{key}')"), Ty::Text, options(), None),
        "dropdown" if multiple => plain(format!("(case when jsonb_typeof({v}) = 'array' then {v} else '[]' end)"), Ty::List, options(), None),
        "dropdown" => plain(format!("(case jsonb_typeof({v}) when 'array' then {v}->>0 else {json}->>'{key}' end)"), Ty::Text, options(), None),
        "tags" => plain(list("e"), Ty::List, Label::Row("tags".into()), None),
        "people" => plain(list("case jsonb_typeof(e) when 'object' then e->'id' else e end"), Ty::List, Label::People, None),
        "vote" => plain(list("e"), Ty::List, Label::People, None),
        "relation" => plain(list("e"), Ty::List, Label::Row("items".into()), None),
        "dependency" => plain(list("e->'id'"), Ty::List, Label::Row("items".into()), None),
        "record" => plain(list("e"), Ty::List, settings["resource"].as_str().filter(|r| keystead_core::registry::get(r).is_some()).map_or(Label::None, |r| Label::Row(r.into())), None),
        "time_tracking" => plain("(select coalesce(sum(x.minutes), 0)::numeric from time_entries x where x.item_id = t.id and x.deleted_at is null)".into(), Ty::Num, Label::None, Some("minutes")),
        "auto_number" | "item_id" => plain("t.seq::numeric".into(), Ty::Num, Label::None, Some("number")),
        "created_log" => plain("t.created_at".into(), Ty::Datetime, Label::None, Some("date")), "updated_log" => plain("t.updated_at".into(), Ty::Datetime, Label::None, Some("date")),
        _ => plain(format!("(case jsonb_typeof({v}) when 'object' then coalesce({v}->>'text', {v}->>'url', {v}->>'email', {v}->>'phone', {v}->>'address') else {json}->>'{key}' end)"), Ty::Text, Label::None, None),
    }
}

/// SQL giving the readable name of `id` (a uuid or text expression), or null when the caller may not know it.
pub fn label_sql(tx: &Tx, l: &Label, id: &str) -> Option<String> {
    let uuid = format!("(case when ({id})::text ~ '^[0-9a-f-]{{36}}$' then ({id})::text::uuid end)");
    match l {
        Label::Row(t) => crud::label_sql(&tx.who, t, &uuid),
        Label::People => Some(format!("coalesce((select name from users where id = {uuid} and exists (select 1 from memberships m where m.user_id = {uuid} and m.org_id = cur_org())), (select name from teams where id = {uuid}))")),
        Label::Group => Some(format!("(select name from groups where id = {uuid})")),
        _ => None,
    }
}
/// Adds `<key>_label` and `<key>_color` for values whose names live in settings rather than tables.
pub fn decorate(row: &mut Map<String, Value>, key: &str, l: &Label) {
    let Some(v) = row.get(key).cloned() else { return };
    let mut put = |k: &str, x: Value| { row.insert(format!("{key}_{k}"), x); };
    match l {
        Label::Options(o) => if let Some(o) = o.as_array().into_iter().flatten().filter_map(Value::as_object).find(|o| o.get("id") == Some(&v)) { put("label", text(o, "label").unwrap_or_default().into()); if let Some(c) = text(o, "color") { put("color", c.into()); } } else if v.is_null() { put("label", "Empty".into()); } else { put("label", v); },
        Label::Words => put("label", v.as_str().map(humanise).map_or("Empty".into(), Into::into)),
        Label::YesNo => put("label", if v == true { "Yes" } else { "No" }.into()),
        Label::None => {}
        _ => if row.get(&format!("{key}_label")).is_none_or(Value::is_null) { row.insert(format!("{key}_label"), if v.is_null() { "Empty" } else { "Unavailable" }.into()); }
    }
}
