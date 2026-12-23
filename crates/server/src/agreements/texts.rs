//! What signers read outside the document: mails and the consent wording, in fourteen languages.
use crate::{ctx::Tx, error::Result};
use serde_json::Value;
use std::sync::LazyLock;

static TEXTS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../data/signing_texts.json")).unwrap_or_default());
/// Unknown languages read English.
pub fn text(language: &str, key: &str, vars: &[(&str, &str)]) -> String {
    let t = TEXTS[language][key].as_str().or_else(|| TEXTS["en"][key].as_str()).unwrap_or_default();
    // One pass, so a title containing "{code}" isn't expanded.
    let (mut out, mut rest) = (String::new(), t);
    while let Some(i) = rest.find('{') { let Some(j) = rest[i..].find('}') else { break }; out.push_str(&rest[..i]); out.push_str(vars.iter().find(|v| v.0 == &rest[i + 1..i + j]).map_or("", |v| v.1)); rest = &rest[i + j + 1..]; }
    out + rest
}
/// (version, language, text). The organisation's own wording if it has any for this language, else ours as version 0.
pub async fn disclosure(tx: &mut Tx, language: &str, org: &str, email: &str) -> Result<(i32, String, String)> {
    let own: Option<(i32, String)> = sqlx::query_as("select version, text from disclosures where language = $1 and active and deleted_at is null").bind(language).fetch_optional(&mut *tx.c).await?;
    let fill = |t: String| t.replace("{org}", org).replace("{email}", email);
    if let Some((v, t)) = own { return Ok((v, language.into(), fill(t))); }
    let lang = if TEXTS[language].is_object() { language } else { "en" };
    Ok((0, lang.into(), text(lang, "disclosure", &[("org", org), ("email", email)])))
}
/// The wording ships with every organisation so that someone can review it.
pub async fn seed(tx: &mut Tx) -> Result<()> {
    for (l, t) in TEXTS.as_object().into_iter().flatten() {
        sqlx::query("insert into disclosures (language, version, text, reviewed_by) select $1, 1, $2, null where not exists (select 1 from disclosures where language = $1)").bind(l).bind(t["disclosure"].as_str()).execute(&mut *tx.c).await?;
    }
    Ok(())
}
#[cfg(test)]
mod tests { #[test] fn fills_once() { let s = super::text("de", "code_subject", &[("code", "{org}")]); assert!(s.ends_with("{org}")); assert_eq!(super::text("xx", "open", &[]), "Open the document"); } }
