//! One run of one automation: conditions, then actions in order, each in its own savepoint.
use super::{actions, catalog, items, validate};
use crate::{ctx::{App, Tx}, error::{Error, Result, not_found}, platform::{self, mail::absolute}};
use chrono::NaiveDate;
use keystead_core::{filter::Filter, filter_eval, registry::Resource};
use serde_json::{Map, Value, json};
use uuid::Uuid;

#[derive(Clone, sqlx::FromRow)]
pub struct Auto { pub id: Uuid, pub board_id: Option<Uuid>, pub name: String, pub enabled: bool, pub trigger: Value, pub conditions: Value, pub actions: Value, pub run_as: Option<Uuid>, pub last_error: Option<String> }
pub const AUTO: &str = "a.id, a.board_id, a.name, a.enabled, a.trigger, a.conditions, a.actions, a.run_as, a.last_error";
pub async fn load(tx: &mut Tx, id: Uuid) -> Result<Auto> {
    sqlx::query_as(&format!("select {AUTO} from automations a where a.id = $1 and a.deleted_at is null")).bind(id).fetch_optional(&mut *tx.c).await?.ok_or_else(|| not_found("Automation"))
}
impl Auto {
    pub fn steps(&self) -> &[Value] { self.actions.as_array().map(Vec::as_slice).unwrap_or_default() }
    /// Whether some action works on the triggering item. A scheduled automation then runs once per matching item.
    pub fn needs_item(&self) -> bool {
        self.steps().iter().any(|a| a["target"] != "created" && a["type"].as_str().and_then(|t| catalog::find(&catalog::ACTIONS, t)).is_some_and(|s| s.item))
    }
}

/// Stops a flood: an automation that ran very often in the last minute sits this one out.
pub async fn throttled(tx: &mut Tx, id: Uuid) -> Result<bool> {
    const PER_MINUTE: i64 = 300;
    let recent: i64 = sqlx::query_scalar("select count(*) from automation_runs where automation_id = $1 and created_at > now() - interval '1 minute'").bind(id).fetch_one(&mut *tx.c).await?;
    if recent < PER_MINUTE { return Ok(false); }
    sqlx::query("update automations set last_error = $2 where id = $1").bind(id).bind(format!("Paused briefly: more than {PER_MINUTE} runs in a minute")).execute(&mut *tx.c).await?;
    Ok(true)
}

pub struct Run<'a> {
    pub app: &'a App, pub auto: Auto,
    /// The triggering item, or the triggering registry record; `Null` when there is none.
    pub item: Value, pub record: Value, pub resource: Option<&'static Resource>, pub payload: Value,
    pub changes: Value, pub actor: Option<Uuid>,
    /// What the latest creating step made, and whether that is an item.
    pub created: Value, pub created_item: bool,
    pub today: NaiveDate, pub dry: bool, pub steps: Vec<Value>,
}
impl<'a> Run<'a> {
    pub async fn new(app: &'a App, tx: &mut Tx, auto: Auto, actor: Option<Uuid>) -> Result<Run<'a>> {
        let (_, today) = platform::local_day(tx).await?;
        Ok(Run { app, auto, actor, today, item: Value::Null, record: Value::Null, resource: None, payload: Value::Null, changes: Value::Null, created: Value::Null, created_item: false, dry: false, steps: vec![] })
    }
    pub fn conditions_hold(&self) -> Result<bool> {
        let row = if self.record.is_null() { &self.item } else { &self.record };
        let f = Filter::parse(&self.auto.conditions).map_err(Error::Bad)?;
        filter_eval::matches(&f, &|k| filter_eval::item_field(row, k), self.today).map_err(Error::Bad)
    }
    /// Runs the actions. The first failure stops the chain: later steps usually build on earlier ones. What was done
    /// before it stays done. Returns the failure.
    pub async fn perform(&mut self, tx: &mut Tx) -> Result<Option<String>> {
        for a in self.auto.actions.as_array().cloned().unwrap_or_default() {
            let who = tx.who.clone();
            sqlx::query("savepoint action").execute(&mut *tx.c).await?;
            match actions::run(tx, self, &a).await {
                Ok(summary) => { sqlx::query("release savepoint action").execute(&mut *tx.c).await?; self.steps.push(json!({"type": a["type"], "status": "ok", "summary": summary}));
                    // Later steps talk about the item as it is now, not as it was when this started.
                    if let Some(id) = self.item["id"].as_str().and_then(|s| s.parse().ok()) { match items::fetch(tx, id).await { Ok(v) => self.item = v, Err(Error::NotFound(_)) => {} Err(e) => return Err(e) } }
                }
                Err(e) => {
                    // Also puts the session settings back, so the identity must follow.
                    sqlx::query("rollback to savepoint action").execute(&mut *tx.c).await?;
                    tx.who = who;
                    let (status, _, message, _) = e.parts();
                    if status.is_server_error() { tracing::error!(error = ?e, automation = %self.auto.id, "automation action"); }
                    self.steps.push(json!({"type": a["type"], "status": "failed", "error": message}));
                    return Ok(Some(message));
                }
            }
        }
        Ok(None)
    }
    /// Runs once per `key`, however often the cause is delivered, and writes down what happened.
    pub async fn execute(&mut self, tx: &mut Tx, event: Option<i64>, key: &str) -> Result<()> {
        let started = std::time::Instant::now();
        let subject = [&self.record, &self.item].into_iter().find_map(|v| v["id"].as_str().and_then(|i| i.parse().ok()));
        if crate::privacy::paused(tx, subject).await? { return Ok(()); }
        let id: Option<i64> = sqlx::query_scalar("insert into automation_runs (automation_id, event_id, dedupe_key, status) values ($1,$2,$3,'running') on conflict (automation_id, dedupe_key) where dedupe_key is not null do nothing returning id").bind(self.auto.id).bind(event).bind(key).fetch_optional(&mut *tx.c).await?;
        let Some(id) = id else { return Ok(()) };
        // Events written from here on carry this automation's id, which keeps it from triggering itself.
        sqlx::query("select set_config('app.cause', $1, true)").bind(self.auto.id.to_string()).execute(&mut *tx.c).await?;
        let error = self.perform(tx).await?;
        sqlx::query("select set_config('app.cause', '', true)").execute(&mut *tx.c).await?;
        let subject = if self.record.is_null() { &self.item } else { &self.record };
        sqlx::query("update automation_runs set status = $2, detail = $3, ms = $4 where id = $1").bind(id).bind(if error.is_some() { "failed" } else { "ok" }).bind(json!({"object_id": subject["id"], "title": subject["name"], "actions": self.steps})).bind(started.elapsed().as_millis() as i32).execute(&mut *tx.c).await?;
        sqlx::query("update automations set runs = runs + 1, last_run_at = now(), last_error = $2 where id = $1").bind(self.auto.id).bind(&error).execute(&mut *tx.c).await?;
        // Say so when it breaks, not on every run after that.
        if let (Some(e), None, Some(owner), Some(board)) = (&error, &self.auto.last_error, self.auto.run_as, self.auto.board_id) {
            platform::notify::notify(tx, &[owner], platform::notify::Notice { kind: "automation", title: &format!("Automation \"{}\" failed", self.auto.name), body: Some(e), object_type: "board", object_id: board }).await?;
        }
        Ok(())
    }

    // ── text with {tokens} ──
    /// Fills in `{item.name}`-style tokens. One pass: text that comes out of a token is never read as a token.
    pub async fn text(&self, tx: &mut Tx, template: &str) -> Result<String> {
        let (mut out, mut rest) = (String::new(), template);
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]); rest = &rest[i..];
            let Some(j) = rest.find('}') else { break };
            let name = &rest[1..j];
            if name.contains('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) || matches!(name, "today") { out.push_str(&display(&self.token(tx, name).await?)); rest = &rest[j + 1..]; }
            else { out.push('{'); rest = &rest[1..]; }
        }
        out.push_str(rest);
        Ok(out)
    }
    /// Fills tokens anywhere in a JSON value. A string that is exactly one token keeps the token's own type.
    pub async fn value(&self, tx: &mut Tx, v: &Value) -> Result<Value> {
        Ok(match v {
            Value::String(s) => match s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
                Some(t) if !t.contains(['{', '}']) && (t.starts_with("payload.") || t.starts_with("record.")) => self.token(tx, t).await?,
                _ => self.text(tx, s).await?.into(),
            },
            Value::Array(a) => { let mut out = vec![]; for x in a { out.push(Box::pin(self.value(tx, x)).await?); } out.into() }
            Value::Object(m) => { let mut out = Map::new(); for (k, x) in m { out.insert(k.clone(), Box::pin(self.value(tx, x)).await?); } out.into() }
            o => o.clone(),
        })
    }
    async fn token(&self, tx: &mut Tx, name: &str) -> Result<Value> {
        let (head, path) = name.split_once('.').unwrap_or((name, ""));
        let dig = |v: &Value| path.split('.').fold(v.clone(), |v, k| match k.parse::<usize>() { Ok(i) if v.is_array() => v[i].clone(), _ => v[k].clone() });
        let subject = if self.record.is_null() { &self.item } else { &self.record };
        Ok(match head {
            "today" => self.today.to_string().into(),
            "item" => match path {
                "url" => absolute(&self.link(subject)).into(),
                "group" => sqlx::query_scalar::<_, String>("select name from groups where id::text = $1").bind(subject["group_id"].as_str()).fetch_optional(&mut *tx.c).await?.into(),
                "name" if !self.record.is_null() => self.record[self.resource.map_or("name", |r| r.title)].clone(),
                "id" | "name" | "key" | "created_at" | "updated_at" => subject[path].clone(),
                _ => Value::Null,
            },
            "column" => match self.auto.board_id { Some(b) => cell_text(tx, b, path, &self.item["cells"][path]).await?.into(), None => Value::Null },
            "record" => dig(&self.record),
            "payload" => dig(&self.payload),
            "created" => match path { "url" => absolute(&self.link(&self.created)).into(), "id" | "name" | "key" => self.created[path].clone(), _ => Value::Null },
            "parent" if path == "name" => sqlx::query_scalar::<_, String>("select name from items where id::text = $1").bind(self.item["parent_id"].as_str()).fetch_optional(&mut *tx.c).await?.into(),
            "board" if path == "name" => sqlx::query_scalar::<_, String>("select name from boards where id = $1").bind(self.auto.board_id).fetch_optional(&mut *tx.c).await?.into(),
            "user" if self.actor.is_none() => if path == "name" { "Someone".into() } else { Value::Null },
            "user" => { let (n, e): (String, String) = sqlx::query_as("select name, email from users where id = $1").bind(self.actor).fetch_one(&mut *tx.c).await?; match path { "name" => n.into(), "email" => e.into(), _ => Value::Null } }
            _ => Value::Null,
        })
    }
    fn link(&self, v: &Value) -> String {
        let id = v["id"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default();
        let board = v["board_id"].as_str().and_then(|s| s.parse().ok());
        platform::path_of(match (board, self.resource) { (Some(_), _) => "item", (None, Some(r)) => r.singular, _ => "" }, id, board)
    }
}
fn display(v: &Value) -> String { match v { Value::Null => String::new(), Value::String(s) => s.clone(), o => o.to_string() } }

/// A cell the way a person would read it: labels and names instead of ids.
async fn cell_text(tx: &mut Tx, board: Uuid, key: &str, v: &Value) -> Result<String> {
    let Some(col) = validate::columns(tx, board).await?.into_iter().find(|c| c.key == key) else { return Ok(String::new()) };
    let ids: Vec<String> = match v { Value::Array(a) => a.iter().filter_map(|x| x.as_str().or_else(|| x["id"].as_str())).map(str::to_string).collect(), Value::String(s) => vec![s.clone()], _ => vec![] };
    Ok(match col.ty.as_str() {
        "status" | "dropdown" | "tags" if col.settings["options"].is_array() => {
            let label = |id: &String| col.settings["options"].as_array().into_iter().flatten().find(|o| o["id"] == id.as_str()).and_then(|o| o["label"].as_str()).map(str::to_string);
            ids.iter().filter_map(label).collect::<Vec<_>>().join(", ")
        }
        "people" | "vote" => sqlx::query_scalar::<_, String>("select u.name from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where u.id::text = any($1) union all select name from teams where id::text = any($1)").bind(&ids).fetch_all(&mut *tx.c).await?.join(", "),
        "relation" => sqlx::query_scalar::<_, String>("select name from items where id::text = any($1)").bind(&ids).fetch_all(&mut *tx.c).await?.join(", "),
        _ => match v {
            Value::Object(m) => match (m.get("date"), m.get("start")) {
                (Some(d), _) => [Some(d), m.get("time")].into_iter().flatten().map(display).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "),
                (_, Some(s)) => format!("{} – {}", display(s), display(m.get("end").unwrap_or(&Value::Null))),
                _ => ["text", "url", "email", "phone", "address"].iter().find_map(|k| m.get(*k)).map(display).unwrap_or_default(),
            },
            Value::Array(_) => ids.join(", "),
            o => display(o),
        },
    })
}
