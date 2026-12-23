//! Is this still what was signed? Three independent answers: the evidence chain, the hash of what was shown, and the seal
//! on the file.
use super::{access, evidence, finish::{answers_hash, answers_now}, freeze, paper, plain::one_file};
use crate::{boards::files, ctx::{App, Ctx, Tx}, error::{Result, field}, platform::limits::Client};
use axum::{Json, extract::{Multipart, Path, State}};
use serde_json::{Value, json};
use uuid::Uuid;

fn seal(reports: &[paper::SealReport]) -> (Value, Value, bool) {
    let Some(last) = reports.last() else { return (Value::Null, Value::Null, false) };
    let ok = reports.iter().all(|r| r.ok) && last.covers_whole_file;
    (json!({"ok": ok, "certificate": last.certificate, "self_made": last.self_made, "covers_whole_file": last.covers_whole_file, "problems": reports.iter().flat_map(|r| r.problems.clone()).collect::<Vec<_>>(), "signatures": reports,
        "note": if last.self_made { "The certificate was made by the organisation itself. It shows whether the file changed, not who the organisation is." } else { "The certificate names an issuer. Whether that issuer is on a trusted list was not checked." }}), json!(last.timestamp), ok)
}
pub async fn verify(tx: &mut Tx, app: &App, id: Uuid) -> Result<Value> {
    let a = access::load(tx, id).await?; let chain = evidence::check(tx, id).await?; let mut content_ok = None; let mut file_ok = None; let mut problems: Vec<String> = vec![];
    if let Some(b) = chain.broken_at { problems.push(format!("Evidence entry {b} doesn't fit the chain.")); }
    if a.version > 0 && a.status != "draft" {
        let v = freeze::version(tx, id, a.version).await?; let mut ok = evidence::hash_json(&v.snapshot) == v.content_hash && a.content_hash.as_ref() == Some(&v.content_hash);
        // The chain says which hashes were sent and signed, so changing version and agreement together shows as well.
        let logged: Vec<(Option<String>, Option<String>)> = sqlx::query_as("select data->>'content_hash', data->>'pdf_sha256' from agreement_events where agreement_id = $1 and kind in ('sent','signed') and (data->>'version')::int = $2").bind(id).bind(a.version).fetch_all(&mut *tx.c).await?;
        ok &= !logged.is_empty() && logged.iter().all(|l| l.0.as_ref() == Some(&v.content_hash) && l.1.as_ref() == Some(&v.pdf_sha256));
        if let Some(f) = v.pdf_file_id { ok &= files::bytes(tx, app, f).await.is_ok_and(|b| evidence::sha(&b) == v.pdf_sha256); }
        if !ok { problems.push("What was sent no longer matches its hash.".into()); }
        // Every signature's answers, against what the fields say now. A person who was erased has none left to compare.
        let signed: Vec<(Uuid, Value)> = sqlx::query_as("select recipient_id, data from agreement_events where agreement_id = $1 and kind = 'signed' and (data->>'version')::int = $2 and personal->'name'->>'value' is not null").bind(id).bind(a.version).fetch_all(&mut *tx.c).await?;
        for (r, d) in signed { let now = answers_now(tx, r).await?; if d["answers_hash"].as_str() != Some(&answers_hash(d["answers_salt"].as_str().unwrap_or(""), &now)) { problems.push("An answer changed after it was signed.".into()); ok = false; } }
        content_ok = Some(ok);
    }
    let (mut s, mut t) = (Value::Null, Value::Null);
    if let Some(f) = a.signed_file_id {
        let logged: Option<String> = sqlx::query_scalar("select data->>'signed_sha256' from agreement_events where agreement_id = $1 and kind = 'sealed' order by seq desc limit 1").bind(id).fetch_optional(&mut *tx.c).await?.flatten();
        match files::bytes(tx, app, f).await { Ok(b) => { let same = logged.as_deref() == Some(&evidence::sha(&b)); let ok; (s, t, ok) = seal(&paper::verify(b).await?); file_ok = Some(same && ok); } Err(_) => file_ok = Some(false) }
        if file_ok == Some(false) { problems.push("The signed file isn't the one that was sealed.".into()); }
    }
    Ok(json!({"valid": problems.is_empty(), "problems": problems, "broken_at": chain.broken_at, "events": chain.count, "evidence_hash": chain.head, "content_hash": a.content_hash, "content_hash_ok": content_ok, "signed_file_ok": file_ok, "seal": s, "timestamp": t}))
}
pub async fn verify_h(ctx: Ctx, Path(id): Path<Uuid>) -> Result<Json<Value>> { let mut tx = ctx.tx().await?; Ok(Json(verify(&mut tx, &ctx.app, id).await?)) }
/// Anyone may check a file. It is read, answered and forgotten.
pub async fn public_h(State(app): State<App>, client: Client, mut form: Multipart) -> Result<Json<Value>> {
    app.limits.take("verify", &client.ip, 30, 900)?;
    let (Some((_, bytes)), _) = one_file(&mut form, super::plain::MAX_FILE).await? else { return field("file", "Choose a PDF") };
    let sha = evidence::sha(&bytes); let reports = paper::verify(bytes).await?; let (s, t, ok) = seal(&reports);
    Ok(Json(json!({"valid": ok, "sealed": !reports.is_empty(), "sha256": sha, "seal": s, "timestamp": t, "problems": if reports.is_empty() { vec!["This file carries no seal, so there is nothing to check it against."] } else { vec![] }})))
}
