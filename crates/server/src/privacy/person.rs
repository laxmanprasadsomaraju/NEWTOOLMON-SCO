//! Finding everything held about one person, over every table in [`super::map`].
use super::map::{K, MAP, STANDARD, Table};
use crate::{auth::valid_email, ctx::Tx, error::{Result, field}, platform};
use serde_json::{Value, json};
use sqlx::{Postgres, postgres::PgArguments, query::{Query, QueryAs, QueryScalar}};
use std::collections::HashMap;
use uuid::Uuid;

/// Column types by table, read from the database so that `custom`, `id` and the like needn't be declared.
pub struct Catalog(HashMap<String, Vec<(String, String)>>);
impl Catalog {
    pub async fn load(tx: &mut Tx) -> Result<Self> {
        let rows: Vec<(String, String, String)> = sqlx::query_as("select c.relname::text, a.attname::text, t.typname::text from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attnum > 0 and not a.attisdropped join pg_type t on t.oid = a.atttypid where c.relnamespace = 'core'::regnamespace and c.relkind = 'r'").fetch_all(&mut *tx.c).await?;
        let mut m: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for (t, c, ty) in rows { m.entry(t).or_default().push((c, ty)); }
        Ok(Self(m))
    }
    pub fn tables(&self) -> impl Iterator<Item = (&String, &Vec<(String, String)>)> { self.0.iter() }
    pub fn ty(&self, table: &str, col: &str) -> Option<&str> { self.0.get(table)?.iter().find(|c| c.0 == col).map(|c| c.1.as_str()) }
    pub fn has(&self, table: &str, col: &str) -> bool { self.ty(table, col).is_some() }
    /// Declared columns plus the standard ones this table has.
    pub fn cols(&self, t: &Table) -> Vec<(&'static str, K)> { t.cols.iter().copied().chain(STANDARD.iter().copied().filter(|s| self.has(t.name, s.0) && !t.cols.iter().any(|c| c.0 == s.0))).collect() }
    /// Keeps a query inside the organisation, also for the few tables without row security.
    pub fn scope(&self, table: &str) -> &'static str { if table == "orgs" { "t.id = cur_org()" } else if self.has(table, "org_id") { "t.org_id = cur_org()" } else { "false" } }
}

/// Everything that identifies the person in the data.
#[derive(Debug, Default, Clone)]
pub struct Person { pub emails: Vec<String>, pub users: Vec<Uuid>, pub contacts: Vec<Uuid>, pub names: Vec<String>, pub phones: Vec<String>, pub notes: Vec<String>, pub member: bool }

fn escape(s: &str) -> String {
    let mut out = String::new();
    for w in s.split_whitespace() { if !out.is_empty() { out.push_str("\\s+"); } for c in w.chars() { if c.is_ascii() && !c.is_ascii_alphanumeric() { out.push('\\'); } out.push(c); } }
    out
}
/// Matches the address as a whole: not `ann@x.com` inside `joann@x.com` or `ann@x.com.au`.
pub fn email_pattern(e: &str) -> String { format!("(?<![[:alnum:]._%+-]){}(?![[:alnum:]-]|\\.[[:alnum:]])", escape(e)) }
pub fn name_pattern(n: &str) -> String { format!("(?<![[:alnum:]]){}(?![[:alnum:]])", escape(n)) }
/// Two words or more. A first name alone is far too common to look for or replace.
pub fn distinctive(n: &str) -> bool { n.split_whitespace().count() > 1 && n.chars().count() >= 5 }

/// The values every generated condition refers to: $1 emails, $2 members, $3 contacts, $4 text pattern, $5 id pattern.
pub struct Keys { pub emails: Vec<String>, pub users: Vec<Uuid>, pub contacts: Vec<Uuid>, pub pattern: Option<String>, pub ids: Option<String> }
impl Keys {
    pub fn on<'q>(&'q self, q: Query<'q, Postgres, PgArguments>) -> Query<'q, Postgres, PgArguments> { q.bind(&self.emails).bind(&self.users).bind(&self.contacts).bind(&self.pattern).bind(&self.ids) }
    pub fn on_as<'q, O>(&'q self, q: QueryAs<'q, Postgres, O, PgArguments>) -> QueryAs<'q, Postgres, O, PgArguments> { q.bind(&self.emails).bind(&self.users).bind(&self.contacts).bind(&self.pattern).bind(&self.ids) }
    pub fn on_scalar<'q, O>(&'q self, q: QueryScalar<'q, Postgres, O, PgArguments>) -> QueryScalar<'q, Postgres, O, PgArguments> { q.bind(&self.emails).bind(&self.users).bind(&self.contacts).bind(&self.pattern).bind(&self.ids) }
}

impl Person {
    pub async fn by_email(tx: &mut Tx, email: &str) -> Result<Self> {
        let email = email.trim().to_lowercase();
        if !valid_email(&email) { return field("email", "Enter a valid email address"); }
        // A shared sign-in account counts only where this organisation has something to do with it.
        let users: Vec<Uuid> = sqlx::query_scalar("select u.id from users u where lower(u.email) = $1 and (exists (select 1 from memberships m where m.user_id = u.id and m.org_id = cur_org())
            or exists (select 1 from people_profiles p where p.user_id = u.id) or exists (select 1 from events e where e.actor_id = u.id or e.object_id = u.id))").bind(&email).fetch_all(&mut *tx.c).await?;
        let contacts = sqlx::query_scalar("select id from contacts where lower(email) = $1").bind(&email).fetch_all(&mut *tx.c).await?;
        Self { emails: vec![email], users, contacts, ..Default::default() }.complete(tx).await
    }
    pub async fn by_contact(tx: &mut Tx, id: Uuid) -> Result<Self> {
        let email: Option<Option<String>> = sqlx::query_scalar("select lower(email) from contacts where id = $1").bind(id).fetch_optional(&mut *tx.c).await?;
        match email.flatten().filter(|e| valid_email(e)) { Some(e) => Self::by_email(tx, &e).await, None => Self { contacts: vec![id], ..Default::default() }.complete(tx).await }
    }
    /// Somebody of whom only ids and addresses are known.
    pub async fn of(tx: &mut Tx, emails: Vec<String>, users: Vec<Uuid>, contacts: Vec<Uuid>) -> Result<Self> { Self { emails, users, contacts, ..Default::default() }.complete(tx).await }
    async fn complete(mut self, tx: &mut Tx) -> Result<Self> {
        self.member = sqlx::query_scalar("select exists(select 1 from memberships where org_id = cur_org() and active and user_id = any($1))").bind(&self.users).fetch_one(&mut *tx.c).await?;
        // Records merged into theirs were theirs too, under whatever address they had.
        let merged: Vec<(Uuid, Option<String>)> = sqlx::query_as("select c.id, lower(c.email) from contacts c where not (c.id = any($1)) and c.id in (select x from unnest($1::uuid[]) t(i), unnest(with_merged(coalesce(merged_into(t.i), t.i))) x)").bind(&self.contacts).fetch_all(&mut *tx.c).await?;
        for (id, email) in merged { self.contacts.push(id); if let Some(e) = email.filter(|e| valid_email(e) && !self.emails.contains(e)) { self.emails.push(e); } }
        let names: Vec<String> = sqlx::query_scalar("select distinct trim(n) from (select name n from contacts where id = any($1) union all select name from users where id = any($2) union all select name from agreement_recipients where lower(email) = any($3)) x where trim(n) <> 'Removed person'").bind(&self.contacts).bind(&self.users).bind(&self.emails).fetch_all(&mut *tx.c).await?;
        for n in names.into_iter().filter(|n| distinctive(n)) {
            // Replacing a name two people share would damage the other one's records.
            let shared: bool = sqlx::query_scalar("select exists(select 1 from contacts where lower(name) = lower($1) and id <> all($2)) or exists(select 1 from users u join memberships m on m.user_id = u.id and m.org_id = cur_org() where lower(u.name) = lower($1) and u.id <> all($3))").bind(&n).bind(&self.contacts).bind(&self.users).fetch_one(&mut *tx.c).await?;
            if shared { self.notes.push("Someone else has the same name, so mentions by name are left alone. Search for the name and check them by hand.".into()); } else { self.names.push(n); }
        }
        let phones: Vec<String> = sqlx::query_scalar("select distinct trim(p) from (select phone p from contacts where id = any($1) union all select phone from users where id = any($2) union all select phone from agreement_recipients where lower(email) = any($3)) x where p is not null").bind(&self.contacts).bind(&self.users).bind(&self.emails).fetch_all(&mut *tx.c).await?;
        for p in phones.into_iter().filter(|p| p.chars().filter(char::is_ascii_digit).count() >= 7) {
            let shared: bool = sqlx::query_scalar("select exists(select 1 from contacts where phone = $1 and id <> all($2)) or exists(select 1 from companies where phone = $1)").bind(&p).bind(&self.contacts).fetch_one(&mut *tx.c).await?;
            if !shared { self.phones.push(p); }
        }
        if !self.emails.is_empty() || !self.names.is_empty() { self.notes.push("A first name alone, pictures and the inside of attached files can't be searched. Check those by hand.".into()); }
        Ok(self)
    }
    pub fn keys(&self) -> Keys {
        let mut p: Vec<String> = self.emails.iter().map(|e| email_pattern(e)).collect();
        for n in &self.names {
            p.push(name_pattern(n));
            if let Some((first, last)) = n.rsplit_once(' ') { p.push(name_pattern(&format!("{last}, {first}"))); }
        }
        p.extend(self.phones.iter().map(|x| format!("(?<![0-9]){}(?![0-9])", escape(x))));
        let ids: Vec<String> = self.users.iter().chain(&self.contacts).map(Uuid::to_string).collect();
        Keys { emails: self.emails.clone(), users: self.users.clone(), contacts: self.contacts.clone(), pattern: (!p.is_empty()).then(|| p.join("|")), ids: (!ids.is_empty()).then(|| ids.join("|")) }
    }
}

/// Rows about the person themselves.
pub fn about(t: &Table) -> String {
    let mut c: Vec<String> = t.cols.iter().filter_map(|(n, k)| Some(match k { K::Email => format!("lower(t.{n}) = any($1)"), K::Who => format!("t.{n} = any($2)"), K::About => format!("t.{n} = any($3)"), _ => return None })).collect();
    if matches!(t.name, "files" | "updates") { c.push("t.object_type in ('contact','contacts') and t.object_id = any($3)".into()); }
    if t.name == "contacts" { c.push("t.id = any($3)".into()); }
    any(c)
}
/// Rows about something else that point at the person.
pub fn linked(cat: &Catalog, t: &Table) -> String {
    let mut c: Vec<String> = cat.cols(t).iter().filter_map(|(n, k)| Some(match k { K::User | K::Trace => format!("t.{n} = any($2)"), K::Users => format!("t.{n} && $2"), K::Contact => format!("t.{n} = any($3)"), K::Addr => format!("lower(t.{n}) = any($1)"), _ => return None })).collect();
    if t.name == "events" { c.push("t.object_id = any($2) or t.object_id = any($3)".into()); }
    any(c)
}
/// Condition for one column naming the person in its text.
pub fn mentions_in(cat: &Catalog, table: &str, col: &str, k: K) -> Option<String> {
    if !matches!(k, K::Own | K::Text | K::Texts | K::Json) { return None; }
    Some(match cat.ty(table, col)? { "jsonb" => format!("(t.{col}::text ~* $4 or t.{col}::text ~ $5)"), "_text" => format!("array_to_string(t.{col}, ' ') ~* $4"), "text" => format!("t.{col} ~* $4"), _ => return None })
}
pub fn mentioned(cat: &Catalog, t: &Table) -> String { any(cat.cols(t).iter().filter_map(|(n, k)| mentions_in(cat, t.name, n, *k)).collect()) }
fn any(c: Vec<String>) -> String { if c.is_empty() { "false".into() } else { format!("coalesce({}, false)", c.iter().map(|x| format!("({x})")).collect::<Vec<_>>().join(" or ")) } }
/// The column that names a row to a reader.
pub fn title(cat: &Catalog, table: &str) -> Option<&'static str> { ["name", "title", "subject"].into_iter().find(|c| cat.has(table, c)) }

/// What there is about the person, counted per table with a few examples.
pub async fn find(tx: &mut Tx, p: &Person) -> Result<Value> {
    let (cat, keys) = (Catalog::load(tx).await?, p.keys());
    let mut tables = vec![];
    for t in MAP.iter() {
        let scope = if t.name == "users" { "t.id = any($2)" } else { cat.scope(t.name) };
        if scope == "false" { continue; }
        let (a, l, m) = (about(t), linked(&cat, t), mentioned(&cat, t));
        let sql = format!("select count(*) filter (where {a}), count(*) filter (where {l} and not {a}), count(*) filter (where {m} and not {a} and not {l}) from {} t where {scope}", t.name);
        let (n, links, mentions): (i64, i64, i64) = keys.on_as(sqlx::query_as(&sql)).fetch_one(&mut *tx.c).await?;
        if n + links + mentions == 0 { continue; }
        let mut sample = vec![];
        if let (true, Some(title)) = (cat.has(t.name, "id") && !matches!(t.name, "events" | "sessions" | "api_tokens" | "users"), title(&cat, t.name)) {
            let board = if t.name == "items" { "t.board_id" } else { "null::uuid" };
            let rows: Vec<(Uuid, Option<String>, Option<Uuid>)> = keys.on_as(sqlx::query_as(&format!("select t.id, t.{title}::text, {board} from {} t where {scope} and ({a} or {l} or {m}) order by case when {a} then 0 else 1 end, t.id limit 5", t.name))).fetch_all(&mut *tx.c).await?;
            let kind = platform::resource_for(t.name).map_or(t.name.trim_end_matches('s'), |r| r.singular);
            for (id, title, board) in rows { sample.push(json!({"id": id, "title": title, "url": platform::path_of(kind, id, board)})); }
        }
        tables.push(json!({"table": t.name, "label": t.label, "about": n, "linked": links, "mentions": mentions, "sample": sample}));
    }
    tables.extend(super::mirror::find(tx, p).await?);
    let (restricted, blocked): (bool, bool) = match p.emails.first() { Some(e) => sqlx::query_as("select exists(select 1 from restrictions where email_hash = person_hash($1)), exists(select 1 from suppressions where email_hash = person_hash($1) and deleted_at is null)").bind(e).fetch_one(&mut *tx.c).await?, None => (false, false) };
    Ok(json!({"found": !tables.is_empty(), "email": p.emails.first(), "names": p.names, "contacts": p.contacts, "member": p.member, "restricted": restricted, "do_not_contact": blocked, "tables": tables, "notes": p.notes}))
}
