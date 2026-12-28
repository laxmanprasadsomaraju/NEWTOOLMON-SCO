//! Where data comes from and what relies on it, read from the things themselves: forms, automations, imports, formulas,
//! metrics, reports, dashboards, goals and alerts. Each is only listed for people who may open it.
use super::catalogue::{Catalogue, List, plain, reach};
use crate::{automation::flow::inside, ctx::Tx, crud, error::Result, insight::ontology::{readable, table}, platform};
use chrono::{DateTime, Utc};
use keystead_core::{filter::Filter, matching, registry};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::QueryBuilder;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Something that reads data. `tables` holds the fields it looks at, by table.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Use { /** metric, report, dashboard, goal, alert, automation or form */ pub kind: &'static str, pub name: String, pub url: String, #[serde(skip)] pub tables: BTreeMap<String, BTreeSet<String>>, #[serde(skip)] pub metrics: BTreeSet<String>, /** A dashboard the people in charge look at. */ pub lead: bool, /** Addresses of the saved reports a dashboard shows. */ #[serde(skip_serializing_if = "BTreeSet::is_empty")] pub shows: BTreeSet<String>, /** What it reads without them. */ #[serde(skip)] own: BTreeMap<String, BTreeSet<String>> }
impl Use {
    pub fn touches(&self, t: &str) -> bool { self.tables.contains_key(t) }
    pub fn reads(&self, t: &str, key: &str) -> bool { self.tables.get(t).is_some_and(|f| f.contains(key)) }
    pub fn said(&self) -> String { format!("{}: {}", crate::insight::fields::humanise(self.kind), self.name) }
}
/// Something that fills or changes data. No `fields` means whole rows.
#[derive(Clone, Debug, Serialize)]
pub struct Flow { /** import, form, automation, agent, people */ pub kind: &'static str, pub name: String, #[serde(skip_serializing_if = "Option::is_none")] pub url: Option<String>, pub table: String, pub fields: List, pub how: String, #[serde(skip_serializing_if = "Option::is_none")] pub at: Option<DateTime<Utc>> }

pub fn filter_fields(f: &Value) -> List { Filter::parse(f).map(|f| matching::fields(&f).into_iter().map(Into::into).collect()).unwrap_or_default() }
/// What the built-in reports are worked out from.
pub fn report_tables(name: &str) -> &'static [&'static str] {
    match name { "availability" => &["bookings", "people_profiles", "time_off", "holidays", "work_schedules", "time_blocks"], "planned-vs-actual" => &["bookings", "time_entries", "time_off", "holidays"], "time-away" => &["time_off", "holidays", "work_schedules"], "utilization" | "team-performance" => &["time_entries", "people_profiles", "time_off", "holidays", "work_schedules", "time_blocks", "utilisation_targets"], "time" | "billable" => &["time_entries"], "profitability" => &["projects", "documents", "expenses", "time_entries"], "wip" => &["projects", "time_entries", "expenses", "documents"], "expected" => &["projects", "bookings", "time_entries", "expenses", "documents", "people_profiles"], "quoted-vs-actual" => &["projects", "project_phases", "documents", "time_entries", "expenses"],
        "revenue-recognition" => &["projects", "documents", "time_entries"], "revenue-forecast" => &["deals", "documents", "retainers"], "receivables-aging" => &["documents"], "cash-flow" => &["documents", "payments", "expenses"], "supplier-costs" => &["documents", "expenses"], "detailed-financial" => &["documents", "document_lines", "expenses", "ledger_accounts"], "targets" => &["budget_targets", "documents", "deals"], "sales-pipeline" | "sales-performance" => &["deals", "deal_stages"], _ => &[] }
}
fn sees(tx: &Tx, sql: &'static str, r: &str) -> Option<QueryBuilder<'static, sqlx::Postgres>> { let r = registry::get(r).filter(|r| tx.who.can(r.module, keystead_core::caps::Access::Read))?; let mut q = QueryBuilder::new(sql); crud::push_visible(&mut q, tx, r); Some(q) }

struct Reader<'a> { by_board: BTreeMap<String, String>, c: &'a Catalogue }
impl Reader<'_> {
    /// Adds everything a report, widget, goal or alert asks for. All of them keep their question in the same shapes.
    fn read(&self, u: &mut Use, s: &Value) {
        let mut asks = |src: &str, fields: List| { let src = self.by_board.get(src).cloned().unwrap_or_else(|| src.to_string()); u.tables.entry(src.clone()).or_default(); for f in &fields { u.tables.entry(src.clone()).or_default().insert(plain(f).to_string());
                // Through a link, the table it leads to is read too.
                for x in reach(&self.c.tables, &src, f) { if let Some((t, k)) = x.split_once('.') { u.tables.entry(t.into()).or_default().insert(k.into()); } } } };
        let names = |v: &Value| -> List { match v { Value::Array(a) => a.iter().filter_map(|x| x.as_str().or_else(|| x["field"].as_str()).map(Into::into)).collect(), Value::String(s) => s.split(',').map(|s| s.trim().trim_start_matches('-').to_string()).filter(|s| !s.is_empty()).collect(), _ => vec![] } };
        for q in [&s["query"], s] {
            let Some(src) = q["source"].as_str().or_else(|| q["resource"].as_str()).or_else(|| q["board_id"].as_str()) else { continue };
            let mut f = filter_fields(&q["filter"]); f.extend(filter_fields(&q["conditions"])); f.extend(names(&q["group_by"]).into_iter().chain(names(&q["measures"])));
            // Figures have names of their own in what is shown and sorted by.
            f.extend(names(&q["columns"]).into_iter().chain(names(&q["sort"])).filter(|k| !figure(k)));
            f.extend([&q["measure"]["field"], &q["measure"]["date_field"], &s["date_field"], &s["person_field"], &q["field"], &q["column"], &q["column_key"]].into_iter().filter_map(|x| x.as_str().map(Into::into))); f.retain(|k| k != "count");
            // A formula of the page itself is no field, but what it reads is.
            let own: Vec<(String, List)> = q["formulas"].as_array().into_iter().flatten().filter_map(|d| Some((format!("{}{}", crate::insight::formulas::WITHIN, d["key"].as_str()?), keystead_core::formula::Formula::parse(d["formula"].as_str()?).ok()?.refs()))).collect();
            f.extend(own.iter().flat_map(|o| o.1.iter().cloned())); f.retain(|k| !own.iter().any(|o| o.0 == plain(k)));
            asks(src, f);
        }
        if let Some(n) = s["report"]["name"].as_str().or_else(|| s["measure"]["name"].as_str().filter(|_| s["measure"]["type"] == "report")) { for t in report_tables(n) { asks(t, vec![]); } }
        for m in [&s["metric"], &s["measure"]["metric"], &s["key"]] { if let Some(k) = m.as_str() { u.metrics.insert(k.into()); } }
    }
}

pub async fn uses(tx: &mut Tx, c: &Catalogue) -> Result<Vec<Use>> {
    let r = Reader { c, by_board: c.tables.iter().filter_map(|t| Some((t.board?.to_string(), t.at.clone()))).collect() }; let mut out = vec![]; let mut kept: BTreeMap<Uuid, (String, Value)> = BTreeMap::new();
    for m in &c.metrics {
        let mut u = Use { kind: "metric", name: m.name.clone(), url: format!("/context?tab=metrics&metric={}", m.key), ..Default::default() };
        r.read(&mut u, &json!({"source": m.source, "measure": m.measure, "filter": m.filter, "group_by": m.dimensions})); out.push(u);
    }
    if let Some(mut q) = sees(tx, "select t.id, t.name, t.settings from saved_reports t where t.deleted_at is null", "saved_reports") {
        for (id, name, s) in q.build_query_as::<(Uuid, String, Value)>().fetch_all(&mut *tx.c).await? { let mut u = Use { kind: "report", name, url: platform::path_of("saved_report", id, None), ..Default::default() }; r.read(&mut u, &s); kept.insert(id, (u.url.clone(), s)); out.push(u); }
    }
    if let Some(mut q) = sees(tx, "select t.id, t.name, t.visibility <> 'private' and exists (select 1 from memberships m where m.user_id = t.created_by and m.org_id = cur_org() and m.role in ('owner','admin')) or t.name ~* '\\m(executive|leadership|management|board pack|company overview|ceo|cfo|directors)\\M' as lead,
        coalesce((select jsonb_agg(w.settings || jsonb_build_object('type', w.type)) from widgets w where w.dashboard_id = t.id and w.deleted_at is null), '[]') from dashboards t where t.deleted_at is null", "dashboards") {
        for (id, name, lead, ws) in q.build_query_as::<(Uuid, String, bool, Value)>().fetch_all(&mut *tx.c).await? { let mut u = Use { kind: "dashboard", name, lead, url: platform::path_of("dashboard", id, None), ..Default::default() }; for s in ws.as_array().into_iter().flatten() { r.read(&mut u, s); }
            // A linked report brings its question along, for those who may open the report.
            u.own = u.tables.clone(); for s in ws.as_array().into_iter().flatten() { if let Some((url, s)) = s["report_id"].as_str().and_then(|i| kept.get(&i.parse().ok()?)) { u.shows.insert(url.clone()); r.read(&mut u, s); } } out.push(u); }
    }
    if let Some(mut q) = sees(tx, "select t.id, t.name, (select jsonb_agg(k.source) from key_results k where k.goal_id = t.id and k.deleted_at is null) from goals t where t.deleted_at is null and exists (select 1 from key_results k where k.goal_id = t.id and k.deleted_at is null and k.source <> '{}')", "goals") {
        for (_, name, ss) in q.build_query_as::<(Uuid, String, Value)>().fetch_all(&mut *tx.c).await? { let mut u = Use { kind: "goal", name, url: "/goals".into(), ..Default::default() }; for s in ss.as_array().into_iter().flatten() { r.read(&mut u, s); } out.push(u); }
    }
    let alerts: Vec<(Uuid, String, Value)> = sqlx::query_as("select id, name, settings from alerts where deleted_at is null and enabled and (owner_id = cur_user() or shared) order by created_at desc limit 200").fetch_all(&mut *tx.c).await?;
    for (id, name, s) in alerts { if !platform::visible(tx, "alert", id).await? { continue; } let mut u = Use { kind: "alert", name, url: format!("/automations?tab=alerts&alert={id}"), ..Default::default() }; r.read(&mut u, &s); r.read(&mut u, &s["measure"]); out.push(u); }
    for (id, name, board, triggers, conditions, steps) in automations(tx).await? {
        let mut u = Use { kind: "automation", name, url: automation_url(id, board), ..Default::default() }; let at = board.map(|b| format!("board:{b}"));
        for t in triggers.as_array().into_iter().flatten() { let src = t["resource"].as_str().and_then(table).map(Into::into).or_else(|| at.clone()); if let Some(src) = src { let e = u.tables.entry(src).or_default(); e.extend([&t["column"], &t["field"]].into_iter().filter_map(|k| k.as_str().map(|k| plain(k).to_string()))); } }
        if let Some(at) = &at { u.tables.entry(at.clone()).or_default().extend(filter_fields(&conditions).iter().map(|k| plain(k).to_string())); }
        walk(&steps, &mut |s| if s["type"] == "if" && let Some(at) = &at { for b in s["branches"].as_array().into_iter().flatten() { u.tables.entry(at.clone()).or_default().extend(filter_fields(&b["conditions"]).iter().map(|k| plain(k).to_string())); } });
        out.push(u);
    }
    // Only what the caller can see counts, and a use that touches nothing they see says nothing.
    for u in &mut out { u.tables.retain(|t, _| c.table(t).is_some()); u.metrics.retain(|m| c.metric(m).is_some()); }
    // A dashboard showing a metric relies on the metric's table too.
    let direct: Vec<Use> = out.iter().filter(|u| u.kind == "metric").cloned().collect();
    for u in out.iter_mut().filter(|u| u.kind != "metric") { for m in &u.metrics { if let Some((_, d)) = c.metrics.iter().zip(&direct).find(|(k, _)| k.key == *m) { for (t, f) in &d.tables { u.tables.entry(t.clone()).or_default().extend(f.iter().cloned()); } } } }
    out.retain(|u| !u.tables.is_empty() || !u.metrics.is_empty()); Ok(out)
}
fn automation_url(id: Uuid, board: Option<Uuid>) -> String { board.map_or_else(|| format!("/automations?id={id}"), |b| format!("/boards/{b}?automations={id}")) }
fn walk<'a>(steps: &'a Value, f: &mut dyn FnMut(&'a Value)) { fn go<'a>(l: &'a [Value], f: &mut dyn FnMut(&'a Value)) { for s in l { f(s); for (_, i) in inside(s) { go(i, f); } } } go(steps.as_array().map(Vec::as_slice).unwrap_or_default(), f) }

type Auto = (Uuid, String, Option<Uuid>, Value, Value, Value);
/// Enabled automations and published workflows the caller may open. Only people who manage see how others automate.
async fn automations(tx: &mut Tx) -> Result<Vec<Auto>> {
    if !tx.who.manages() { return Ok(vec![]); }
    Ok(sqlx::query_as("select id, name, board_id, case when kind = 'workflow' then triggers else jsonb_build_array(trigger) end, conditions, case when kind = 'workflow' then flow else actions end from automations where deleted_at is null and enabled and (board_id is null or board_access(board_id) <> 'none') order by name, id limit 1000").fetch_all(&mut *tx.c).await?)
}

pub async fn flows(tx: &mut Tx, c: &Catalogue) -> Result<Vec<Flow>> {
    let mut out: Vec<Flow> = vec![]; let boards: Vec<Uuid> = c.tables.iter().filter_map(|t| t.board).collect();
    let forms: Vec<(Uuid, String, Uuid, Value)> = sqlx::query_as("select id, title, board_id, settings from forms where deleted_at is null and active and board_id = any($1) order by title").bind(&boards).fetch_all(&mut *tx.c).await?;
    for (id, name, b, s) in forms {
        let at = format!("board:{b}"); let mut fields: List = s["fields"].as_array().into_iter().flatten().filter_map(|f| f["column"].as_str().map(Into::into)).filter(|k: &String| c.table(&at).is_some_and(|t| t.fields.iter().any(|f| f.key == *k))).collect();
        if fields.is_empty() { fields = c.table(&at).into_iter().flat_map(|t| &t.fields).filter(|f| !f.readonly && !f.sub).map(|f| f.key.clone()).collect(); }
        out.push(Flow { kind: "form", name, url: Some(format!("/boards/{b}?form={id}")), table: at, fields, how: "People fill it in through this form".into(), at: None });
    }
    for (id, name, board, _, _, steps) in automations(tx).await? {
        let mut found: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
        walk(&steps, &mut |s| {
            let ty = s["type"].as_str().unwrap_or_default(); let own = board.map(|b| format!("board:{b}")); let keys = |v: &Value| v.as_object().map(|m| m.keys().map(|k| plain(k).to_string()).collect::<Vec<_>>()).unwrap_or_default();
            let (at, fields, how): (Option<String>, List, &str) = match ty {
                "set_status" => { let k = s["column"].as_str().map(Into::into).or_else(|| own.as_deref().and_then(|o| c.table(o)).and_then(|t| t.fields.iter().find(|f| f.raw == "status")).map(|f| f.key.clone())); (own, k.into_iter().collect(), "Sets it") }
                "set_column" | "set_date" | "increase_number" | "assign" | "round_robin" | "connect_item" | "create_doc" => (own.filter(|_| s["column"].is_string()), s["column"].as_str().map(Into::into).into_iter().collect(), "Sets it"), "clear_column" => (own, s["column"].as_str().map(Into::into).into_iter().collect(), "Empties it"),
                "create_item" => (s["board_id"].as_str().map(|b| format!("board:{b}")).or(own), keys(&s["cells"]), "Adds rows"), "duplicate_item" | "create_subitem" => (own, vec![], "Adds rows"), "move_to_board" => (s["board_id"].as_str().map(|b| format!("board:{b}")), vec![], "Moves rows here"),
                "create_record" => (s["resource"].as_str().map(Into::into), keys(&s["values"]), "Adds rows"), "update_record" => (s["resource"].as_str().map(Into::into), keys(&s["values"]), "Changes it"), _ => return,
            };
            if let Some(at) = at { found.entry((at, how.into())).or_default().extend(fields); }
        });
        for ((at, how), fields) in found { let Some(t) = c.table(&at) else { continue }; out.push(Flow { kind: "automation", name: name.clone(), url: Some(automation_url(id, board)), fields: fields.into_iter().filter(|k| t.fields.iter().any(|f| f.key == *k)).collect(), table: at, how, at: None }); }
    }
    out.extend(imports(tx, c).await?); Ok(out)
}
/// Imports tell which columns they filled. Their names are shown to whoever ran them and to admins; others see that and when it happened.
async fn imports(tx: &mut Tx, c: &Catalogue) -> Result<Vec<Flow>> {
    type Job = (Uuid, String, Option<String>, Option<DateTime<Utc>>, Value, Value, bool, Vec<Uuid>);
    let jobs: Vec<Job> = sqlx::query_as("select j.id, j.source, j.name, j.finished_at, coalesce((select jsonb_agg(jsonb_build_object('name', t->'name', 'target', t->'target', 'cols', (select jsonb_agg(jsonb_build_object('name', x->'name', 'target', x->'target', 'key', x->'key')) from jsonb_array_elements(case when jsonb_typeof(t->'cols') = 'array' then t->'cols' else '[]' end) x))) from jsonb_array_elements(case when jsonb_typeof(j.tables) = 'array' then j.tables else '[]' end) t), '[]'), j.mapping, coalesce(j.created_by = cur_user(), false) or $1,
        array(select distinct i.board_id from (select object_id from external_ids e where e.job_id = j.id and e.object_type = 'item' limit 2000) e join items i on i.id = e.object_id) from import_jobs j where j.deleted_at is null and j.status = 'done' order by j.finished_at desc nulls last limit 50").bind(tx.who.admin().is_ok()).fetch_all(&mut *tx.c).await?;
    let mut out = vec![];
    for (_, source, name, at, tables, mapping, open, boards) in jobs {
        for t in tables.as_array().into_iter().flatten() {
            let m = &mapping["tables"][t["name"].as_str().unwrap_or_default()]; let target = m["target"].as_str().or(t["target"].as_str()).unwrap_or("skip"); if target == "skip" || (m.is_null() && mapping["tables"].as_object().is_some_and(|x| !x.is_empty())) { continue; }
            let to: List = if target == "board" { m["board_id"].as_str().map(|b| vec![format!("board:{b}")]).unwrap_or_else(|| boards.iter().map(|b| format!("board:{b}")).collect()) } else { vec![target.to_string()] };
            for table in to.iter().filter_map(|t| c.table(t)) {
                let fields = t["cols"].as_array().into_iter().flatten().filter_map(|x| { let n = x["name"].as_str()?; let to = m["columns"][n].as_str().or(m["columns"][n]["target"].as_str()).or(x["target"].as_str())?; let to = to.strip_prefix("field:").unwrap_or(to); table.fields.iter().find(|f| f.key == to || to == "new" && f.name.eq_ignore_ascii_case(n)).map(|f| f.key.clone()) }).collect();
                out.push(Flow { kind: "import", name: if open { name.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| source.clone()) } else { "An import".into() }, url: open.then(|| "/import".into()), table: table.at.clone(), fields, how: "Brought in from outside".into(), at });
            }
        }
    }
    Ok(out)
}

/// Who has changed rows of a table lately, and which fields: `(source, field or "", last day)`. The names of sources only,
/// so nothing is said about rows the caller can't open.
pub async fn changed_by(tx: &mut Tx, t: &super::catalogue::Table) -> Result<Vec<Flow>> {
    let (ty, board) = match (&t.board, registry::get(&t.at)) { (Some(b), _) => ("item", Some(*b)), (_, Some(r)) if readable(tx, r.key) => (r.singular, None), _ => return Ok(vec![]) };
    let own = tx.who.limited() || registry::get(&t.at).is_some_and(|r| (r.private_rows || r.key == "agreements" || r.field("visibility").is_some()) && !tx.who.manages());
    let rows: Vec<(String, Vec<String>, DateTime<Utc>)> = sqlx::query_as("with e as (select source, created_at, verb, case when jsonb_typeof(data->'changes') = 'object' then data->'changes' else '{}' end as ch from events where object_type = $1 and ($2::uuid is null or board_id = $2) and created_at > now() - interval '90 days' and verb in ('created','updated') and (not $3 or actor_id = cur_user()) order by id desc limit 5000)
        select source, coalesce(array_agg(distinct k) filter (where k is not null), '{}'), max(created_at) from e left join lateral jsonb_object_keys(ch) k on true group by source").bind(ty).bind(board).bind(own).fetch_all(&mut *tx.c).await?;
    Ok(rows.into_iter().filter_map(|(source, keys, at)| {
        let (kind, name, how) = match source.as_str() { "api" => ("agent", "Agents and other systems", "Written through the API or an agent"), "user" => ("people", "People", "Typed in"), "import" => ("import", "An import", "Brought in from outside"), "form" => ("form", "A form", "Filled in through a form"), "automation" => ("automation", "Automations", "Changed by automations"), _ => return None };
        Some(Flow { kind, name: name.into(), url: None, table: t.at.clone(), fields: keys.iter().map(|k| plain(k).to_string()).filter(|k| t.fields.iter().any(|f| f.key == *k)).collect(), how: how.into(), at: Some(at) })
    }).collect())
}

/// `value`, `value_2`: a figure of the question, not a field like `value_base`.
fn figure(k: &str) -> bool { k.strip_prefix("value").is_some_and(|r| r.is_empty() || r.strip_prefix('_').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))) }
/// Everything before and after one table, field or metric: where it comes from, and what relies on it.
pub fn lineage(c: &Catalogue, at: &str, changed: &[Flow]) -> Value {
    let mut nodes: Vec<Value> = vec![]; let mut edges: Vec<Value> = vec![];
    let node = |nodes: &mut Vec<Value>, id: &str, kind: &str, name: &str, url: Option<&str>, more: Option<&str>| if !nodes.iter().any(|n| n["id"] == id) { let mut n = json!({"id": id, "kind": kind, "name": name}); if let Some(u) = url { n["url"] = u.into(); }
                if let Some(m) = more { n["detail"] = m.into(); } nodes.push(n); };
    let (_, key) = match at.split_once('.') { Some((t, k)) => (t, Some(k)), None => (at, None) };
    let metric = at.strip_prefix("metric:").and_then(|k| c.metric(k)); let mine = c.name(at).unwrap_or_default();
    node(&mut nodes, at, if metric.is_some() { "metric" } else if let Some((_, f)) = c.field(at) { f.node() } else { "table" }, &mine, None, c.field(at).and_then(|x| x.1.worked_out.as_deref()));
    // Up: what a field is worked out from, as far back as it goes.
    let mut todo: Vec<String> = match (metric, key) { (Some(m), _) => c.tables.iter().find(|t| t.source.as_deref() == Some(&m.source)).map(|t| { let mut f: List = [m.measure["field"].as_str(), m.measure["date_field"].as_str()].into_iter().flatten().map(|k| format!("{}.{}", t.at, plain(k))).chain(filter_fields(&m.filter).iter().map(|k| format!("{}.{}", t.at, plain(k)))).collect(); f.sort(); f.dedup(); f.retain(|f| c.field(f).is_some()); if f.is_empty() { vec![t.at.clone()] } else { f } }).unwrap_or_default(), (_, Some(_)) => c.field(at).map(|f| f.1.from.clone()).unwrap_or_default(), _ => vec![] };
    for f in &todo { if let Some(n) = c.name(f) { node(&mut nodes, f, c.field(f).map_or("table", |x| x.1.node()), &n, None, c.field(f).and_then(|x| x.1.worked_out.as_deref())); edges.push(json!({"from": f, "to": at, "how": if metric.is_some() { "is part of" } else { "worked out from" }})); } }
    let mut seen: BTreeSet<String> = todo.iter().cloned().collect();
    while let Some(f) = todo.pop() { if nodes.len() > 60 { break; } for up in c.field(&f).map(|x| x.1.from.clone()).unwrap_or_default() { if let Some(n) = c.name(&up) { node(&mut nodes, &up, c.field(&up).map_or("field", |x| x.1.node()), &n, None, c.field(&up).and_then(|x| x.1.worked_out.as_deref())); edges.push(json!({"from": up, "to": f, "how": "worked out from"})); if seen.insert(up.clone()) { todo.push(up); } } } }
    // What fills it, or what it is worked out from.
    let targets: List = if seen.is_empty() { vec![at.to_string()] } else { seen.into_iter().chain([at.to_string()]).collect() };
    let fills: Vec<&Flow> = c.flows.iter().chain(changed).filter(|f| targets.iter().any(|t| match t.split_once('.') { Some((x, k)) => f.table == x && (f.fields.iter().any(|y| y == k)), None => f.table == *t })).collect();
    for f in &fills { let id = format!("{}:{}:{}", f.kind, f.name, f.table); node(&mut nodes, &id, f.kind, &f.name, f.url.as_deref(), Some(&f.how)); for t in &targets { if match t.split_once('.') { Some((x, k)) => f.table == x && f.fields.iter().any(|y| y == k), None => f.table == *t } { let e = json!({"from": id, "to": t, "how": f.how}); if !edges.contains(&e) { edges.push(e); } } } }
    // Down: fields worked out from it, then metrics, reports, dashboards and the rest.
    let mut below: List = vec![]; if key.is_some() { let mut todo = vec![at.to_string()]; while let Some(x) = todo.pop() { for (_, f) in c.tables.iter().flat_map(|t| t.fields.iter().map(move |f| (t, f))).filter(|(_, f)| f.from.contains(&x)) { let e = json!({"from": x, "to": f.at, "how": "worked out from"}); if !edges.contains(&e) { edges.push(e); }
                if !below.contains(&f.at) && f.at != at { node(&mut nodes, &f.at, f.node(), &c.name(&f.at).unwrap_or_default(), None, f.worked_out.as_deref()); below.push(f.at.clone()); todo.push(f.at.clone()); } } } }
    let mut users: Vec<&Use> = vec![];
    for u in &c.uses {
        let hit: Option<String> = if let Some(m) = metric { u.metrics.contains(&m.key).then(|| at.to_string()) } else { std::iter::once(at.to_string()).chain(below.iter().cloned()).find(|x| match x.split_once('.') { Some((t, k)) => u.reads(t, k), None => u.touches(x) }) };
        let Some(from) = hit else { continue }; let id = if u.kind == "metric" { c.metrics.iter().find(|m| m.name == u.name).map_or(u.name.clone(), |m| m.at.clone()) } else { u.url.clone() }; if id == at { continue; }
        node(&mut nodes, &id, u.kind, &u.name, Some(&u.url), u.lead.then_some("Leads the organisation's figures"));
        // Through the metric it shows, when that is how it uses the field.
        let via: List = if metric.is_none() { u.metrics.iter().filter(|m| c.uses.iter().any(|x| x.kind == "metric" && c.metric(m).is_some_and(|k| k.name == x.name) && match from.split_once('.') { Some((t, k)) => x.reads(t, k), None => x.touches(&from) })).map(|m| format!("metric:{m}")).collect() } else { vec![] };
        // A dashboard that shows a report has it from there, unless a widget of its own reads it as well.
        let through: Vec<&String> = u.shows.iter().filter(|s| c.uses.iter().any(|x| x.url == **s && match from.split_once('.') { Some((t, k)) => x.reads(t, k), None => x.touches(&from) || metric.is_some_and(|m| x.metrics.contains(&m.key)) })).collect(); for s in &through { edges.push(json!({"from": s, "to": id, "how": "shown on"})); }
        if !through.is_empty() && !match from.split_once('.') { Some((t, k)) => u.own.get(t).is_some_and(|f| f.contains(k)), None => u.own.contains_key(&from) } { users.push(u); continue; }
        if via.is_empty() { edges.push(json!({"from": from, "to": id, "how": "used by"})); } else { for v in via { edges.push(json!({"from": v, "to": id, "how": "used by"})); } }
        users.push(u);
    }
    // How tables outside belong to ours. Not a way data takes, but a change there is felt here.
    if key.is_none() && metric.is_none() { for l in c.links.iter().filter(|l| l.id.is_some() && (l.from == at || l.to == at)) { let other = if l.from == at { &l.to } else { &l.from }; if let Some(t) = c.table(other) { node(&mut nodes, other, if t.kind == "outside" { "outside" } else { "table" }, &t.name, Some(&t.url), t.system.as_ref().and(t.place.as_deref())); edges.push(json!({"from": l.from, "to": l.to, "how": if l.same { "is the same as" } else { l.name.as_str() }})); } } }
    json!({"ref": at, "name": mine, "filled_by": fills, "used_by": users, "nodes": nodes, "edges": edges})
}

#[cfg(test)]
mod tests {
    #[test] fn figures_are_told_from_fields() { for (k, want) in [("value", true), ("value_2", true), ("value_12", true), ("value_base", false), ("value_", false), ("values", false), ("amount", false)] { assert_eq!(super::figure(k), want, "{k}"); } }
}
