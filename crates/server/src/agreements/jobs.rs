//! Work without anyone waiting: the signed file, starting the project, deadlines and reminders.
use super::{access::{self, Agreement}, evidence::{self, Entry}, fields, freeze, links::{self, Letter}, paper, send, settings};
use crate::{boards::files, business::{kickoff, util}, ctx::{App, Tx, Who}, error::{Error, Result}, platform::mail::backoff};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

/// Runs everything that is due. Every step claims its row, so several servers can do this at once.
pub async fn run_due(app: &App) -> Result<usize> { Ok(jobs(app).await? + deadlines(app).await? + reminders(app).await? + follow_ups(app).await?) }
pub async fn run(app: App) { loop { if let Err(e) = run_due(&app).await { tracing::error!(error = ?e, "agreement jobs failed"); } tokio::time::sleep(std::time::Duration::from_secs(5)).await; } }

async fn jobs(app: &App) -> Result<usize> {
    let mut n = 0;
    loop {
        // The lease outlives any job; if the server dies, the next run picks it up again.
        let mut c = Tx::all_orgs(&app.pool).await?;
        let job: Option<(Uuid, Uuid, Uuid, String, i32)> = sqlx::query_as("update agreement_jobs set attempts = attempts + 1, next_attempt_at = now() + interval '5 minutes' where id = (select id from agreement_jobs where done_at is null and next_attempt_at <= now() and attempts < 20 order by next_attempt_at limit 1 for update skip locked) returning id, org_id, agreement_id, kind, attempts").fetch_optional(&mut *c).await?;
        c.commit().await?;
        let Some((job, org, agreement, kind, attempts)) = job else { return Ok(n) }; n += 1;
        let done = if kind == "finalise" { finalise(app, org, agreement, job).await } else { start_project(app, org, agreement, job).await };
        if let Err(e) = done {
            tracing::warn!(error = ?e, %agreement, kind, "agreement job failed");
            let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query("update agreement_jobs set error = $2, next_attempt_at = now() + make_interval(secs => $3) where id = $1").bind(job).bind(e.to_string()).bind(backoff(attempts)).execute(&mut *c).await?; c.commit().await?;
            // Tried again later, but often only a person can put it right, and nobody would find out.
            if attempts == 1 && kind == "kickoff" && !matches!(e, Error::Internal(_)) {
                let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let a = access::load(&mut tx, agreement).await?;
                access::tell_owner(&mut tx, &a, &format!("“{}” is signed, but its project couldn’t be started", a.title), Some(&format!("{e} Put it right, or start the project from the quote itself."))).await?; tx.commit().await?;
            }
        }
    }
}
async fn done(tx: &mut Tx, job: Uuid) -> Result<()> { sqlx::query("update agreement_jobs set done_at = now(), error = null where id = $1").bind(job).execute(&mut *tx.c).await?; Ok(()) }

fn stamp(t: DateTime<Utc>) -> String { t.format("%Y-%m-%d %H:%M:%S UTC").to_string() }
/// The file as the last person signed it with a provider.
pub async fn provided(tx: &mut Tx, a: &Agreement) -> Result<Option<Uuid>> { Ok(sqlx::query_scalar("select id from files where object_type = 'agreement' and object_id = $1 and column_key = 'provider_signed:' || $2 order by created_at desc, id desc limit 1").bind(a.id).bind(a.version.to_string()).fetch_optional(&mut *tx.c).await?) }
/// The frozen file with everyone's answers. With a provider, each signature was put on a file that already carries them.
pub async fn filled(tx: &mut Tx, app: &App, a: &Agreement) -> Result<Vec<u8>> {
    if let Some(f) = provided(tx, a).await? { return files::bytes(tx, app, f).await; }
    let v = freeze::version(tx, a.id, a.version).await?; let Some(f) = v.pdf_file_id else { return Err(crate::error::not_found("file")) };
    let pdf = files::bytes(tx, app, f).await?; if evidence::sha(&pdf) != v.pdf_sha256 { return Err(Error::Conflict("The file that was signed has changed".into())); }
    let m = marks(tx, app, a, None).await?; paper::overlay(pdf, m).await
}
/// The signed file, sealed, and the certificate. Safe to repeat: it stops when the file exists.
async fn finalise(app: &App, org: Uuid, id: Uuid, job: Uuid) -> Result<()> {
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    let a = access::load(&mut tx, id).await?;
    if a.signed_file_id.is_some() { done(&mut tx, job).await?; return tx.commit().await; }
    let identity = settings::identity(&mut tx, app).await?; let set = settings::load(&mut tx).await?;
    let v = freeze::version(&mut tx, id, a.version).await?; let rs = access::recipients(&mut tx, id).await?; let pdf = filled(&mut tx, app, &a).await?;
    let brand = paper::brand(&mut tx).await?; let head = evidence::check(&mut tx, id).await?.head.unwrap_or_default();
    let cert = certificate(&mut tx, app, &a, &v, &rs, head, &set).await?;
    tx.commit().await?; // Sealing can take a while when a timestamp service is asked.

    let info = |what: &str| paper::SealInfo { at: Utc::now(), name: Some(brand.name.clone()), reason: Some(format!("{} {what}", a.number.clone().unwrap_or_default())), location: None };
    let tsa = set.timestamp_url.as_deref().map(|u| paper::tsa(app, u));
    let signed = paper::seal(pdf, &identity, tsa.as_ref(), &info("signed copy")).await?; let sealed_cert = paper::seal(paper::certificate(cert, brand.clone()).await?, &identity, tsa.as_ref(), &info("certificate")).await?;

    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let a = access::lock(&mut tx, id).await?;
    if a.signed_file_id.is_some() { done(&mut tx, job).await?; return tx.commit().await; }
    let on = |k| files::On { object_type: Some("agreement"), object_id: Some(id), column_key: Some(k), replaces: None };
    let s = files::store(&mut tx, app, &signed, &format!("{} - signed.pdf", a.title), "application/pdf", on("signed")).await?; let c = files::store(&mut tx, app, &sealed_cert, &format!("{} - certificate.pdf", a.title), "application/pdf", on("certificate")).await?;
    util::system_update(&mut tx, "agreements", id, json!({"signed_file_id": s, "certificate_file_id": c})).await?;
    evidence::append(&mut tx, id, Entry { kind: "sealed", data: json!({"signed_sha256": evidence::sha(&signed), "certificate_sha256": evidence::sha(&sealed_cert), "timestamped": tsa.is_some()}), ..Default::default() }).await?;
    for r in access::recipients(&mut tx, id).await? { links::write(&mut tx, &a, &r, Letter::Done).await?; if r.role == "cc" { sqlx::query("update agreement_recipients set status = 'copied', sent_at = now() where id = $1").bind(r.id).execute(&mut *tx.c).await?; } }
    done(&mut tx, job).await?; tx.commit().await
}

/// Answers and signatures as things to print on the frozen pages. `only` limits it to one person.
pub async fn marks(tx: &mut Tx, app: &App, a: &Agreement, only: Option<Uuid>) -> Result<Vec<paper::Mark>> {
    let rs = access::recipients(tx, a.id).await?; let mut out = vec![];
    for f in fields::of(tx, a.id).await? {
        let (Some(v), Some(r)) = (&f.value, rs.iter().find(|r| Some(r.id) == f.recipient_id)) else { continue };
        let (Some(page), Some(x), Some(y), Some(w), Some(h)) = (f.page, f.x, f.y, f.w, f.h) else { continue };
        if only.is_some_and(|o| o != r.id) { continue; }
        let ink = match f.kind.as_str() {
            "signature" | "initials" => {
                let Some(m) = signature(tx, app, v).await? else { continue };
                if f.kind == "signature" { paper::Ink::Signature(paper::Signature { mark: m, name: r.name.clone(), at: stamp(r.signed_at.unwrap_or_else(Utc::now)), meaning: r.meaning.clone() }) } else { match m { paper::SignatureMark::Typed(t) => paper::Ink::Text(t), paper::SignatureMark::Image(b) => paper::Ink::Image(b) } }
            }
            "checkbox" => paper::Ink::Check(v == &Value::Bool(true)),
            "image" | "stamp" => match v.as_str().and_then(|s| s.parse().ok()) { Some(i) => paper::Ink::Image(files::bytes(tx, app, i).await?), None => continue },
            "file" => match v.as_str() { Some(i) => paper::Ink::Text(sqlx::query_scalar("select name || ' (SHA-256 ' || left(sha256, 16) || '…)' from files where id::text = $1").bind(i).fetch_one(&mut *tx.c).await?), None => continue },
            _ => paper::Ink::Text(fields::shown(&f, v)),
        };
        out.push(paper::Mark { page: page as u32, x, y, w, h, ink, language: Some(r.lang(a).into()) });
    }
    Ok(out)
}
async fn signature(tx: &mut Tx, app: &App, v: &Value) -> Result<Option<paper::SignatureMark>> {
    if let Some(t) = v["text"].as_str() { return Ok(Some(paper::SignatureMark::Typed(t.into()))); }
    Ok(match v["file_id"].as_str().and_then(|s| s.parse().ok()) { Some(i) => Some(paper::SignatureMark::Image(files::bytes(tx, app, i).await?)), None => None })
}
async fn certificate(tx: &mut Tx, app: &App, a: &Agreement, v: &freeze::Version, rs: &[access::Recipient], head: String, set: &settings::Settings) -> Result<paper::Certificate> {
    let events = evidence::list(tx, a.id).await?; let mut people = vec![];
    for r in rs {
        let signed = events.iter().rfind(|e| e["kind"] == "signed" && e["recipient_id"] == json!(r.id));
        let s = |k: &str| signed.and_then(|e| e[k].as_str()).map(str::to_string);
        let mark = match &r.signature { Some(v) => signature(tx, app, v).await?, None => None };
        people.push(paper::Person { name: r.name.clone(), email: r.email.clone(), role: r.role.clone(), meaning: r.must_finish().then(|| r.meaning.clone()), auth: r.auth.clone(), ip: s("ip"), agent: s("user_agent"), consent: r.consent.as_ref().map(|c| format!("{} ({})", c["version"], c["language"].as_str().unwrap_or(""))), sent_at: r.sent_at, viewed_at: r.viewed_at, signed_at: r.signed_at, mark });
    }
    let text = |e: &Value| [Some(e["kind"].as_str().unwrap_or("").replace('_', " ")), e["name"].as_str().or(e["actor_name"].as_str()).map(str::to_string), e["reason"].as_str().map(str::to_string)].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let mut notes: Vec<String> = events.iter().filter(|e| e["kind"] == "fit_overridden").flat_map(|e| e["data"]["findings"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|f| f["text"].as_str().map(str::to_string)).chain(e["reason"].as_str().map(|r| format!("Sent anyway: {r}")))).collect();
    if set.keep_ip != "full" { notes.push(if set.keep_ip == "none" { "Internet addresses were not kept." } else { "Internet addresses were shortened." }.into()); }
    Ok(paper::Certificate { language: a.language.clone(), title: a.title.clone(), number: a.number.clone().unwrap_or_default(), agreement_id: a.id.to_string(), completed_at: a.completed_at, content_hash: v.content_hash.clone(), file_hash: Some(v.pdf_sha256.clone()), evidence_hash: head, level: a.level_achieved.clone().unwrap_or_else(|| "simple".into()), provider: a.level_declared_by.clone(), people, notes,
        events: events.iter().map(|e| paper::Event { at: e["at"].as_str().and_then(|s| s.parse().ok()).unwrap_or_default(), text: text(e), hash: e["hash"].as_str().unwrap_or("").into() }).collect(), ..Default::default() })
}

async fn start_project(app: &App, org: Uuid, id: Uuid, job: Uuid) -> Result<()> {
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let a = access::lock(&mut tx, id).await?;
    let project: Option<Uuid> = sqlx::query_scalar("select project_id from documents where id = $1").bind(a.document_id).fetch_optional(&mut *tx.c).await?.flatten();
    if let (Some(doc), None) = (a.document_id, project) {
        let p = kickoff::create(&mut tx, doc, &kickoff::Create { template_id: util::id(&a.kickoff["template_id"]), with_tasks: a.kickoff["with_tasks"] == true, with_bookings: a.kickoff["with_bookings"] == true, billing: serde_json::from_value(a.kickoff["billing"].clone()).unwrap_or_default(), maximum: a.kickoff["maximum"] == true && a.kickoff["billing"] == "time_materials", ..Default::default() }, a.owner_id).await?;
        util::system_update(&mut tx, "agreements", id, json!({"project_id": p["id"]})).await?;
    }
    done(&mut tx, job).await?; tx.commit().await
}

/// Agreements to look at, over all organisations: (organisation, agreement).
async fn due(app: &App, sql: &str) -> Result<Vec<(Uuid, Uuid)>> { let mut c = Tx::all_orgs(&app.pool).await?; Ok(sqlx::query_as(sql).fetch_all(&mut *c).await?) }
async fn deadlines(app: &App) -> Result<usize> {
    let rows = due(app, "select org_id, id from agreements where status in ('sent','viewed','partially_signed') and expires_at <= now() and deleted_at is null limit 200").await?; let mut n = 0;
    for (org, id) in rows {
        let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let mut a = access::lock(&mut tx, id).await?; if !a.overdue() { continue; }
        send::stop(&mut tx, &mut a, "expired").await?; evidence::append(&mut tx, id, Entry { kind: "expired", ..Default::default() }).await?;
        access::tell_owner(&mut tx, &a, &format!("{} expired before everyone signed", a.name()), None).await?; tx.commit().await?; n += 1;
    }
    Ok(n)
}
async fn reminders(app: &App) -> Result<usize> {
    let when = "r.status in ('sent','viewed') and r.role in ('signer','approver') and r.deleted_at is null and r.reminders_sent < coalesce((a.reminders->>'max')::int, 0) and coalesce(r.reminded_at + make_interval(days => (a.reminders->>'every_days')::int), r.sent_at + make_interval(days => (a.reminders->>'first_days')::int)) <= now()";
    let rows = due(app, &format!("select distinct a.org_id, a.id from agreements a join agreement_recipients r on r.agreement_id = a.id where a.status in ('sent','viewed','partially_signed') and (a.expires_at is null or a.expires_at > now()) and a.deleted_at is null and {when} limit 200")).await?; let mut n = 0;
    for (org, id) in rows {
        let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?; let a = access::lock(&mut tx, id).await?; if !a.out() || a.overdue() { continue; }
        // Asked again behind the lock: another server may have sent it meanwhile.
        let who: Vec<Uuid> = sqlx::query_scalar(&format!("select r.id from agreement_recipients r join agreements a on a.id = r.agreement_id where a.id = $1 and {when}")).bind(id).fetch_all(&mut *tx.c).await?;
        for r in who { n += send::remind(&mut tx, &a, Some(r)).await?; }
        tx.commit().await?;
    }
    Ok(n)
}
/// Tells owners once per term that a contract is about to renew or end.
async fn follow_ups(app: &App) -> Result<usize> {
    // A coarse net over all organisations; `lifecycle` then decides with the organisation's own date.
    let orgs = due(app, "select distinct org_id, org_id from agreements where status = 'completed' and deleted_at is null and end_date is not null and (renewal_told is null or renewal_told < current_date - 27) and end_date - greatest(notice_days, 30) <= current_date + 1").await?; let mut n = 0;
    for (org, _) in orgs {
        let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
        let rows: Vec<(Uuid, bool, Option<chrono::NaiveDate>)> = sqlx::query_as("with d as (select a.id, coalesce(a.renewal_date, a.end_date) as at from agreements a where a.lifecycle = 'expiring' and a.deleted_at is null and (a.renewal_told is null or a.renewal_told <> coalesce(a.renewal_date, a.end_date)))
            update agreements a set renewal_told = d.at from d where a.id = d.id returning a.id, a.auto_renew, d.at").fetch_all(&mut *tx.c).await?;
        for (id, renews, at) in rows { let a = access::load(&mut tx, id).await?; let day = at.map(|d| d.to_string()).unwrap_or_default(); access::tell_owner(&mut tx, &a, &if renews { format!("{} renews on {day}", a.name()) } else { format!("{} ends on {day}", a.name()) }, None).await?; n += 1; }
        tx.commit().await?;
    }
    Ok(n)
}
