//! What can be asked about a resource or a board: each field's SQL, type and how its values are labelled.
use super::{formulas::{self, Def, Worked}, late};
use crate::{boards, business::util::text, ctx::Tx, crud, error::{Error, Result, not_found}, sqlfilter::{Target, Ty}};
use keystead_core::{caps::Access, filter::{Filter, Op}, registry::{self, Kind, Resource}};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Clone)] pub enum Label { None, /** Row of this table. */ Row(String), People, Group, Options(Value), Words, YesNo }
#[derive(Clone)] pub struct Field { pub name: String, pub target: Target, pub label: Label, pub format: Option<&'static str> }

/// Where the rows of a question come from.
pub enum Base { Resource(&'static Resource, HashMap<String, Field>), Board(Uuid, HashMap<String, Field>, /** Columns that hold one linked record, not several. */ HashSet<String>), /** Items of every open board, with what each board calls its status, people and date. */ Tasks(String) }
/// Those rows, and what was asked of the records they link to.
pub struct Source { pub of: Base, links: Vec<Link>, /** Formulas of the question and of the table, see `formulas`. */ pub worked: Worked }
/// One link followed: `company_id` of a project leads to one company. The other side is asked with the reader's own rights,
/// so a record out of reach is as if there were none, and a field out of reach can't be named.
struct Link { via: String, on: String, src: Source, cols: Vec<Via> }
struct Via { rest: String, field: Field, /** What a filter compares, where that is something else. */ compared: Target }
/// `company_id.owner_id` is two, as is `project_id.company_id.industry`.
const DEEPEST: usize = 3;

pub fn humanise(s: &str) -> String { let s = s.trim_end_matches("_id").replace('_', " "); let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }

/// A field as a question names it, its own short name, and the table it opens.
pub struct Known { pub key: String, pub name: String, pub field: Field, pub link: Option<&'static str> }
impl Source {
    /// The fields of a table, or of the one `via` leads to, and which of them lead on. Also the key of the table they stand in.
    pub async fn known(tx: &mut Tx, source: &str, via: Option<&str>) -> Result<(String, Vec<Known>)> {
        let src = Source::whole(tx, source, &via.map(|v| format!("{v}.id")).into_iter().collect::<Vec<_>>()).await?;
        let Some(via) = via else { let mut names = src.of.names(tx).await?; names.extend(src.worked.fields.iter().map(|f| f.0.clone())); return Ok((source.into(), names.into_iter().filter_map(|n| { let f = src.field(tx, &n)?; Some(Known { link: src.of.link(tx, &n).map(|l| l.0), name: f.name.clone(), key: n, field: f }) }).collect())) };
        let no = || Error::Bad(format!("`{via}` leads to no table you can open")); let mut at = &src; let mut rest = via; let mut deep = 0;
        loop { let l = at.links.iter().find(|l| rest == l.via || rest.strip_prefix(l.via.as_str()).is_some_and(|r| r.starts_with('.'))).ok_or_else(no)?; deep += 1; at = &l.src; if rest == l.via { break; } rest = &rest[l.via.len() + 1..]; }
        let names = at.of.names(tx).await?; let full = Source::open(tx, source, &names.iter().map(|n| format!("{via}.{n}")).collect::<Vec<_>>(), &[]).await?; let table = match &at.of { Base::Resource(r, _) => r.key.to_string(), Base::Board(b, ..) => format!("board:{b}"), Base::Tasks(_) => "tasks".into() };
        let kept = formulas::of_table(tx, &table).await?; let through = if kept.is_empty() { None } else { Some(Source::open(tx, source, &kept.iter().map(|d| format!("{via}.{}{}", formulas::WITHIN, d.key)).collect::<Vec<_>>(), &[]).await?) };
        let kept: Vec<Known> = kept.iter().filter_map(|d| { let key = format!("{via}.{}{}", formulas::WITHIN, d.key); Some(Known { field: through.as_ref()?.field(tx, &key)?, link: None, name: d.called(), key }) }).collect();
        Ok((table, names.into_iter().filter_map(|n| { let key = format!("{via}.{n}"); let own = at.of.field(tx, &n)?; Some(Known { field: full.field(tx, &key)?, link: at.of.link(tx, &n).map(|l| l.0).filter(|_| deep < DEEPEST), name: own.name, key }) }).chain(kept).collect()))
    }
    /// With every computed column worked out: for choosing among the fields, not for asking one question.
    /// `also` are names through links, which are only there when somebody asks.
    pub async fn whole(tx: &mut Tx, source: &str, also: &[String]) -> Result<Source> { Source::whole_with(tx, source, also, &[]).await }
    /// `own` are the formulas the question brings along.
    pub async fn whole_with(tx: &mut Tx, source: &str, also: &[String], own: &[Def]) -> Result<Source> {
        let all: Vec<String> = match source.strip_prefix("board:").and_then(|b| b.parse::<Uuid>().ok()) {
            Some(b) => sqlx::query_scalar("select key from columns where board_id = $1 and deleted_at is null and type in ('formula','mirror','rollup')").bind(b).fetch_all(&mut *tx.c).await?,
            None => sqlx::query_scalar("select 'custom.' || key from custom_fields where resource = $1 and deleted_at is null and type = 'lookup'").bind(source).fetch_all(&mut *tx.c).await?,
        };
        Source::at(tx, source, &all.into_iter().chain(also.iter().cloned()).collect::<Vec<_>>(), &[], 0, own, true).await
    }
    /// `asked` are the names the question uses: computed columns among them are worked out first, others cost nothing.
    /// `numeric` are the ones it adds up. A name can go through links: `company_id.owner_id`.
    pub async fn open(tx: &mut Tx, source: &str, asked: &[String], numeric: &[String]) -> Result<Source> { Source::open_with(tx, source, asked, numeric, &[]).await }
    pub async fn open_with(tx: &mut Tx, source: &str, asked: &[String], numeric: &[String], own: &[Def]) -> Result<Source> { Source::at(tx, source, asked, numeric, 0, own, false).await }
    async fn at(tx: &mut Tx, source: &str, asked: &[String], numeric: &[String], deep: usize, own: &[Def], all: bool) -> Result<Source> {
        // What formulas read is asked for as well. Columns without any value so far count as numbers there.
        let set = formulas::gather(tx, source, asked, own, all).await?; let more = |l: &[String]| l.iter().chain(&set.refs).filter(|n| !n.starts_with(formulas::WITHIN)).cloned().collect::<Vec<_>>(); let (asked, numeric) = (&more(asked)[..], &more(numeric)[..]);
        let of = Base::open(tx, source, asked, numeric).await?; let mut ways: Vec<(String, Vec<String>)> = vec![];
        for n in asked.iter().chain(numeric) {
            let Some((via, rest)) = of.split(tx, n) else { continue }; if deep == DEEPEST { return Err(Error::Bad(format!("`{n}` follows too many links. {DEEPEST} is the most"))); }
            let i = ways.iter().position(|w| w.0 == via).unwrap_or_else(|| { ways.push((via.to_string(), vec![])); ways.len() - 1 }); if !ways[i].1.iter().any(|r| r == rest) { ways[i].1.push(rest.to_string()); }
        }
        let mut links = vec![];
        for (via, mut rests) in ways {
            let Some((table, on)) = of.link(tx, &via) else { continue };
            // A status of one's own is looked for in both columns, see `meant`.
            if table == "projects" && rests.iter().any(|r| r == "status") && !rests.iter().any(|r| r == "status_id") { rests.push("status_id".into()); }
            let sums: Vec<String> = numeric.iter().filter_map(|n| n.strip_prefix(&format!("{via}.")).map(String::from)).collect(); let src = Box::pin(Source::at(tx, table, &rests, &sums, deep + 1, &[], false)).await?;
            let k = links.len(); let mut size = 0; let from = of.field(tx, &via).map_or_else(|| humanise(&via), |f| f.name); let mut cols: Vec<Via> = vec![];
            for rest in rests {
                let (Some(f), Some(own)) = (src.field(tx, &rest), src.compared(tx, &rest)) else { continue }; let i = cols.len();
                // Without a record there, a tick isn't set.
                let reach = |ty: Ty, c: String| Target { expr: if ty == Ty::Bool { format!("coalesce({c}, false)") } else { c }, ty };
                size += f.target.expr.len() + own.expr.len(); crate::sqlfilter::room(size)?;
                cols.push(Via { rest, compared: reach(own.ty, format!("k{k}.e{i}")), field: Field { name: format!("{from} › {}", f.name), target: reach(f.target.ty, format!("k{k}.c{i}")), ..f } });
            }
            links.push(Link { via, on, src, cols });
        }
        let mut src = Source { of, links, worked: Worked::default() }; src.worked = Worked::out(tx, &src, set).await?; Ok(src)
    }
    /// The table that holds a field, the links that lead there, and its name in it.
    pub fn place(&self, tx: &Tx, name: &str) -> Option<(String, Vec<String>, String)> {
        if self.of.field(tx, name).is_some() { return Some((match &self.of { Base::Resource(r, _) => r.key.to_string(), Base::Board(b, ..) => format!("board:{b}"), Base::Tasks(_) => "tasks".into() }, vec![], name.into())); }
        let (l, c) = self.through(name)?; let (table, mut via, rest) = l.src.place(tx, &c.rest)?; via.insert(0, l.via.clone()); Some((table, via, rest))
    }
    /// The records a field leads to, one at most: `company_id` of a project leads to `companies`.
    pub fn link(&self, tx: &Tx, name: &str) -> Option<&'static str> { self.of.link(tx, name).map(|l| l.0) }
    fn through(&self, name: &str) -> Option<(&Link, &Via)> { self.links.iter().find_map(|l| { let rest = name.strip_prefix(l.via.as_str())?.strip_prefix('.')?; l.cols.iter().find(|c| c.rest == rest).map(|c| (l, c)) }) }
    /// What a filter compares: the field itself, or the built-in status where projects have statuses of their own.
    pub fn compared(&self, tx: &Tx, name: &str) -> Option<Target> { self.worked.field(name).map(|f| f.target.clone()).or_else(|| self.of.compared(tx, name)).or_else(|| self.through(name).map(|x| x.1.compared.clone())) }
    pub fn field(&self, tx: &Tx, name: &str) -> Option<Field> { self.worked.field(name).cloned().or_else(|| self.plain_field(tx, name)) }
    /// Without formulas.
    pub fn plain_field(&self, tx: &Tx, name: &str) -> Option<Field> { self.of.field(tx, name).or_else(|| self.through(name).map(|x| x.1.field.clone())) }
    /// A filter as people mean it, on this side of the links and on the other.
    pub fn meant(&self, f: Filter) -> Filter {
        let all = |l: Vec<Filter>| l.into_iter().map(|f| self.meant(f)).collect();
        match f {
            Filter::And { and } => Filter::And { and: all(and) }, Filter::Or { or } => Filter::Or { or: all(or) }, Filter::Not { not } => Filter::Not { not: Box::new(self.meant(*not)) },
            Filter::Cond { field, op, value } => match self.through(&field) { Some((l, c)) => l.src.meant(Filter::Cond { field: c.rest.clone(), op, value }).under(&l.via), None => self.of.meant(Filter::Cond { field, op, value }) },
            f => f,
        }
    }
    pub async fn names(&self, tx: &mut Tx) -> Result<Vec<String>> { let mut l = self.of.names(tx).await?; l.extend(self.links.iter().flat_map(|k| k.cols.iter().map(move |c| format!("{}.{}", k.via, c.rest)))); l.extend(self.worked.fields.iter().map(|f| f.0.clone())); Ok(l) }
    /// The field a record is known by.
    pub fn title(&self) -> &'static str { match &self.of { Base::Resource(r, _) if r.field(r.title).is_some() => r.title, Base::Resource(r, _) => r.fields[0].name, _ => "name" } }
    /// What kind of record a row is.
    pub fn record(&self) -> &'static str { match &self.of { Base::Resource(r, _) => r.key, _ => "items" } }
    /// ` from … where …` limited to rows the caller may see.
    pub fn push_from(&self, q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, joins: &str, subitems: bool) {
        self.of.push_table(q);
        for (k, l) in self.links.iter().enumerate() {
            // Joined by its own id, so a link never makes two rows of one.
            q.push(" left join (select t.id"); for (i, c) in l.cols.iter().enumerate() { let (f, own) = (l.src.field(tx, &c.rest), l.src.compared(tx, &c.rest)); if let (Some(f), Some(own)) = (f, own) { q.push(format!(", {} as c{i}, {} as e{i}", f.target.expr, own.expr)); } }
            l.src.push_from(q, tx, "", true); q.push(format!(") k{k} on k{k}.id = {}", l.on));
        }
        if !self.worked.lits.is_empty() { q.push(" cross join (select ").push_bind(self.worked.lits.clone()).push("::text[] as v) fx"); }
        q.push(format!(" {joins}")); self.of.push_where(q, tx, subitems);
    }
}
impl Base {
    async fn open(tx: &mut Tx, source: &str, asked: &[String], numeric: &[String]) -> Result<Base> {
        if let Some(b) = source.strip_prefix("board:") {
            let board: Uuid = b.parse().map_err(|_| Error::Bad("`board:` needs a board id".into()))?;
            if !crud::check_ref(tx, "boards", board).await? || sqlx::query_scalar("select deleted_at is not null from boards where id = $1").bind(board).fetch_one(&mut *tx.c).await? { return Err(not_found("board")); }
            let one = sqlx::query_scalar("select key from columns where board_id = $1 and type = 'record' and settings->'multiple' = 'false'::jsonb and deleted_at is null").bind(board).fetch_all(&mut *tx.c).await?.into_iter().collect();
            return Ok(Base::Board(board, board_fields(tx, board, asked, numeric).await?, one));
        }
        if source == "tasks" { return Ok(Base::Tasks(boards::roles(tx).await?.to_string().replace('\'', "''"))); }
        let r = keystead_core::registry::get(source).ok_or_else(|| Error::Bad(format!("Unknown source `{source}`")))?;
        tx.who.need_on(r, Access::Read)?;
        // Custom fields are typed by their definition; the generic resolver only knows them as text.
        let custom: Vec<(String, String, String, Value)> = sqlx::query_as("select key, name, type, settings from custom_fields where resource = $1 and deleted_at is null").bind(r.key).fetch_all(&mut *tx.c).await?;
        let wanted: Vec<&str> = asked.iter().filter_map(|n| n.strip_prefix("custom.")).collect(); let found = late::record_fields(tx, r.key, &wanted).await?;
        let known: HashMap<String, String> = custom.iter().map(|c| (format!("custom.{}", c.0), c.1.clone())).collect();
        let mut custom: HashMap<String, Field> = custom.into_iter().filter(|c| safe(&c.0) && c.2 != "lookup").map(|(k, n, t, s)| (format!("custom.{k}"), column("t.custom", &k, &n, &t, &s))).collect();
        for (k, t) in found { let f = late::record_field(known.get(&k).map_or(&k, |n| n), t); custom.insert(k, f); }
        if r.key == "projects" && let Some(f) = own_status(tx, r).await? { custom.insert("status".into(), f); }
        Ok(Base::Resource(r, custom))
    }
    /// Where a field leads, and the SQL of the id there. `None` when it isn't a link, leads to several, or the reader has no access to that kind of record.
    fn link(&self, tx: &Tx, name: &str) -> Option<(&'static str, String)> {
        let f = self.field(tx, name)?; let Label::Row(t) = &f.label else { return None }; let r = registry::get(t).filter(|r| tx.who.can_on(r, Access::Read))?;
        match (f.target.ty, self) { (Ty::Uuid, _) => Some((r.key, f.target.expr)), (Ty::List, Base::Board(_, _, one)) if one.contains(name.trim_start_matches("cells.")) => Some((r.key, format!("(case when pg_input_is_valid({0}->>0, 'uuid') then ({0}->>0)::uuid end)", f.target.expr))), _ => None }
    }
    /// `company_id.owner_id` as the link and what is asked beyond it. A field of one's own that has a dot in its name comes first.
    fn split<'a>(&self, tx: &Tx, name: &'a str) -> Option<(&'a str, &'a str)> { if self.field(tx, name).is_some() { return None; } name.match_indices('.').map(|(i, _)| (&name[..i], &name[i + 1..])).find(|(a, _)| self.link(tx, a).is_some()) }
    /// One condition as people mean it: a built-in project status finds everything that counts as it, one of your own finds just that one.
    fn meant(&self, f: Filter) -> Filter {
        let Base::Resource(r, own) = self else { return f }; if r.key != "projects" || !own.contains_key("status") { return f; }
        match f {
            Filter::Cond { field, op, value } if field == "status" && matches!(op, Op::Eq | Op::In | Op::Ne | Op::NotIn) => {
                let (ids, words): (Vec<Value>, Vec<Value>) = match value { Value::Array(a) => a, v => vec![v] }.into_iter().partition(|v| v.as_str().is_some_and(|v| v.parse::<Uuid>().is_ok()));
                if ids.is_empty() { return Filter::Cond { field, op, value: if matches!(op, Op::Eq | Op::Ne) { words.into_iter().next().unwrap_or(Value::Null) } else { json!(words) } }; }
                let out = matches!(op, Op::Ne | Op::NotIn); let part = |field: &str, l: Vec<Value>| Filter::Cond { field: field.into(), op: if out { Op::NotIn } else { Op::In }, value: json!(l) };
                let l = vec![part("status", words), part("status_id", ids)]; if out { Filter::And { and: l } } else { Filter::Or { or: l } }
            }
            f => f,
        }
    }
    fn compared(&self, tx: &Tx, name: &str) -> Option<Target> { match self { Base::Resource(r, _) if r.key == "projects" && name == "status" => crud::visible_target(&tx.who, r, name), _ => self.field(tx, name).map(|f| f.target) } }
    fn field(&self, tx: &Tx, name: &str) -> Option<Field> {
        match self {
            Base::Board(_, f, _) => f.get(name).cloned(), Base::Tasks(_) => task_field(name),
            Base::Resource(r, custom) => custom.get(name).cloned().or_else(|| {
                let target = crud::visible_target(&tx.who, r, name)?;
                let kind = r.field(name).map(|f| &f.kind);
                let label = match kind { Some(Kind::Ref(to)) => Label::Row(to.to_string()), Some(Kind::Enum(_)) => Label::Words, Some(Kind::Bool) => Label::YesNo, None if name == "created_by" => Label::People, _ => Label::None };
                let format = match kind { Some(Kind::Money) => Some("money"), Some(Kind::Pct) => Some("percent"), Some(Kind::Int) if name == "minutes" => Some("minutes"), Some(Kind::Num) if name.contains("hours") => Some("hours"), Some(Kind::Int | Kind::Num) => Some("number"), Some(Kind::Date | Kind::Datetime) => Some("date"), _ => None };
                Some(Field { name: humanise(name), target, label, format })
            }),
        }
    }
    /// Every field that can be asked about, titles first and bookkeeping last.
    async fn names(&self, tx: &mut Tx) -> Result<Vec<String>> {
        const LAST: [&str; 3] = ["created_at", "updated_at", "created_by"];
        let own = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mut out = match self {
            Base::Tasks(_) => own(&["name", "status", "assignee", "due", "project_id", "board_id", "done", "overdue"]),
            Base::Resource(r, custom) => { let mut c: Vec<_> = custom.keys().cloned().collect(); c.sort(); own(&[r.title]).into_iter().chain(r.fields.iter().filter(|f| f.name != r.title && !matches!(f.kind, Kind::Json)).map(|f| f.name.to_string())).chain(c).collect() }
            Base::Board(b, all, _) => {
                let order: Vec<String> = sqlx::query_scalar("select key from columns where board_id = $1 and scope = 'item' and deleted_at is null order by position, created_at").bind(b).fetch_all(&mut *tx.c).await?;
                own(&["name", "group_id"]).into_iter().chain(order.into_iter().flat_map(|k| { let end = format!("{k}.end"); let end = all.contains_key(&end).then_some(end); [Some(k), end] }).flatten().filter(|k| all.contains_key(k))).collect()
            }
        };
        out.extend(own(&LAST)); let mut seen = std::collections::HashSet::new(); out.retain(|n| seen.insert(n.clone()) && self.field(tx, n).is_some()); Ok(out)
    }
    fn push_table(&self, q: &mut QueryBuilder<'_, Postgres>) {
        match self {
            Base::Resource(r, _) => { q.push(format!(" from {} t", r.key)); }
            Base::Tasks(roles) => { q.push(format!(" from items t join jsonb_to_recordset('{roles}'::jsonb) as r(board uuid, status text, options jsonb, done jsonb, people text, date text, part text) on r.board = t.board_id")); }
            Base::Board(..) => { q.push(" from items t"); }
        }
    }
    fn push_where(&self, q: &mut QueryBuilder<'_, Postgres>, tx: &Tx, subitems: bool) {
        q.push(" where t.deleted_at is null"); if let Base::Resource(r, _) = self { return crud::push_visible(q, tx, r); }
        q.push(" and t.archived_at is null"); if !subitems { q.push(" and t.parent_id is null"); }
        if let Base::Board(b, ..) = self { q.push(" and t.board_id = ").push_bind(*b); }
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

async fn board_fields(tx: &mut Tx, board: Uuid, asked: &[String], numeric: &[String]) -> Result<HashMap<String, Field>> {
    let f = |name: &str, expr: &str, ty, label, format| Field { name: name.into(), target: Target { expr: expr.into(), ty }, label, format };
    let mut m: HashMap<String, Field> = [
        ("name", f("Name", "t.name", Ty::Text, Label::None, None)), ("group_id", f("Group", "t.group_id", Ty::Uuid, Label::Group, None)), ("parent_id", f("Parent", "t.parent_id", Ty::Uuid, Label::Row("items".into()), None)), ("id", f("Id", "t.id", Ty::Uuid, Label::None, None)),
        ("created_by", f("Created by", "t.created_by", Ty::Uuid, Label::People, None)), ("created_at", f("Created", "t.created_at", Ty::Datetime, Label::None, Some("date"))), ("updated_at", f("Updated", "t.updated_at", Ty::Datetime, Label::None, Some("date"))),
    ].into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    let cols: Vec<(String, String, String, Value)> = sqlx::query_as(&format!("select key, name, type, settings from columns c where board_id = $1 and scope = 'item' and deleted_at is null and {VISIBLE}")).bind(board).fetch_all(&mut *tx.c).await?;
    let bare = |n: &str| n.strip_prefix("cells.").unwrap_or(n).to_string(); let asked: Vec<String> = asked.iter().map(|n| bare(n)).collect(); let numeric: Vec<String> = numeric.iter().map(|n| bare(n)).collect();
    let late: Vec<(String, String, Value)> = cols.iter().filter(|c| matches!(c.2.as_str(), "formula" | "mirror" | "rollup") && asked.contains(&c.0)).map(|c| (c.0.clone(), c.1.clone(), c.3.clone())).collect();
    if !late.is_empty() { for (k, f) in late::board_fields(tx, board, &late, &numeric).await? { m.entry(k.clone()).or_insert_with(|| f.clone()); m.insert(format!("cells.{k}"), f); } }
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
    // Cast once and apart: a cast inside the lookup may fail, so under row security Postgres reads the whole table for every group instead of using the index.
    let name = match l {
        Label::Row(t) => crud::label_sql(&tx.who, t, "k.i")?,
        Label::People => "coalesce((select name from users where id = k.i and exists (select 1 from memberships m where m.user_id = k.i and m.org_id = cur_org())), (select name from teams where id = k.i))".into(),
        Label::Group => "(select name from groups where id = k.i)".into(),
        _ => return None,
    };
    Some(format!("(select {name} from (select case when ({id})::text ~ '^[0-9a-f-]{{36}}$' then ({id})::text::uuid end as i offset 0) k)"))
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
