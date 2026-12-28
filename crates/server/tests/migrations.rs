//! Changes to the database are made side by side, so one with a lower number can arrive after a higher one.
use sqlx::{Connection, Executor, PgConnection, Row, migrate::Migrator};
use std::borrow::Cow;

static ALL: Migrator = sqlx::migrate!("./migrations");
/// Those that may come later than their number says.
const LATE: &[i64] = &[36, 39];

fn without(late: &[i64]) -> Migrator { let mut m = sqlx::migrate!("./migrations"); m.migrations = Cow::Owned(ALL.iter().filter(|x| !late.contains(&x.version)).cloned().collect()); m }
/// Everything the database is made of, in words.
async fn shape(c: &mut PgConnection) -> Vec<String> {
    let q = "select 'column ' || table_name || '.' || column_name || ' ' || data_type || ' ' || is_nullable || ' ' || coalesce(column_default, '') from information_schema.columns where table_schema = 'core'
        union all select 'index ' || indexdef from pg_indexes where schemaname = 'core' union all select 'policy ' || tablename || ' ' || policyname || ' ' || cmd || ' ' || coalesce(qual, '') || ' ' || coalesce(with_check, '') from pg_policies where schemaname = 'core'
        union all select 'check ' || conrelid::regclass || ' ' || pg_get_constraintdef(oid) from pg_constraint where connamespace = 'core'::regnamespace union all select 'trigger ' || tgrelid::regclass || ' ' || pg_get_triggerdef(oid) from pg_trigger where not tgisinternal
        union all select 'function ' || pg_get_functiondef(p.oid) from pg_proc p where pronamespace = 'core'::regnamespace and prokind = 'f' and not exists (select 1 from pg_depend d where d.objid = p.oid and d.deptype = 'e') order by 1";
    c.fetch_all(q).await.unwrap().into_iter().map(|r| r.get(0)).collect()
}

#[tokio::test]
async fn formulas_may_arrive_after_the_dashboard_builder() {
    let base = std::env::var("TEST_DATABASE_URL").unwrap_or_else(|_| "postgres://keystead:keystead@localhost/postgres".into()); let mut admin = PgConnection::connect(&base).await.expect("test Postgres");
    let names = [0, 1].map(|_| format!("ks_test_{}", uuid::Uuid::new_v4().simple())); let mut open = vec![]; for n in &names { admin.execute(format!("create database {n}").as_str()).await.unwrap(); open.push(PgConnection::connect(&format!("{}/{n}", base.rsplit_once('/').unwrap().0)).await.unwrap()); }
    for c in &mut open { c.execute("create schema if not exists core; set search_path = core, public").await.unwrap(); }
    // As in boot(): the first migration locks thousands of objects.
    sqlx::query("select pg_advisory_lock(7411, 0)").execute(&mut admin).await.unwrap(); let (mut late, mut fresh) = (open.pop().unwrap(), open.pop().unwrap());
    ALL.run_direct(&mut fresh).await.unwrap(); without(LATE).run_direct(&mut late).await.unwrap(); sqlx::query("select pg_advisory_unlock_all()").execute(&mut admin).await.unwrap();
    // In use before the late ones arrive.
    let data = "select set_config('app.system', 'on', false); insert into orgs (id, name, slug) values ('00000000-0000-0000-0000-0000000000a1', 'Acme', 'acme'); select set_config('app.org_id', '00000000-0000-0000-0000-0000000000a1', false);
        insert into users (id, name, email, password_hash) values ('00000000-0000-0000-0000-0000000000b1', 'Ada', 'ada@example.com', 'x'); insert into saved_reports (id, name, type, settings, created_by) values ('00000000-0000-0000-0000-0000000000c1', 'Won', 'number', '{\"query\":{\"source\":\"deals\"}}', '00000000-0000-0000-0000-0000000000b1');
        insert into report_authors (object_type, object_id, user_id, n) values ('saved_report', '00000000-0000-0000-0000-0000000000c1', '00000000-0000-0000-0000-0000000000b1', 3)";
    late.execute(data).await.unwrap(); let kept = "select (select settings::text || everyone from saved_reports) || (select n::text from report_authors)"; let before: String = sqlx::query_scalar(kept).fetch_one(&mut late).await.unwrap();
    late.execute("select set_config('app.system', '', false), set_config('app.org_id', '', false)").await.unwrap(); ALL.run_direct(&mut late).await.unwrap();
    let (a, b) = (shape(&mut fresh).await, shape(&mut late).await); let odd: Vec<&String> = a.iter().filter(|x| !b.contains(x)).chain(b.iter().filter(|x| !a.contains(x))).collect(); assert!(a.len() > 1000 && odd.is_empty(), "differs by order: {odd:?}");
    late.execute("select set_config('app.system', 'on', false), set_config('app.org_id', '00000000-0000-0000-0000-0000000000a1', false)").await.unwrap(); assert_eq!(sqlx::query_scalar::<_, String>(kept).fetch_one(&mut late).await.unwrap(), before);
    late.execute("insert into formulas (source, key, name, formula) values ('deals', 'double', 'Double', '{value} * 2')").await.unwrap(); assert_eq!(sqlx::query_scalar::<_, i64>("select count(*) from formulas").fetch_one(&mut late).await.unwrap(), 1);
    // Starting again changes nothing.
    ALL.run_direct(&mut late).await.unwrap(); drop((late, fresh)); for n in names { let _ = admin.execute(format!("drop database if exists {n} with (force)").as_str()).await; }
}

/// A database remembers what it applied and refuses to start when that was changed since. So a change that went out stays as it is, and a correction is a change of its own.
#[test]
fn what_went_out_is_never_edited() {
    let list: std::collections::BTreeMap<&str, &str> = include_str!("../migrations.sums").lines().filter_map(|l| l.split_once("  ")).map(|(sum, file)| (file.split_once('_').unwrap().0, sum)).collect();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>(); let mut bad = vec![];
    for m in ALL.iter() { let n = format!("{:04}", m.version); match list.get(n.as_str()) { None => bad.push(format!("{n} is not listed. Add it: sha384sum {n}_*.sql, run in migrations/, belongs into migrations.sums")), Some(s) if *s != hex(&m.checksum) => bad.push(format!("{n} was edited. If it is on main already, put it back and write a new one")), _ => {} } }
    assert!(bad.is_empty(), "{}", bad.join("\n")); assert_eq!(list.len(), ALL.iter().count());
}
