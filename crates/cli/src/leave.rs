//! `keystead leave`: what somebody has here, and ending all of it in one go.
use crate::{Res, client::{Client, Fail, usage}, list, show};
use serde_json::{Value, json};

/// A member by id, address or name.
fn find(all: &[Value], s: &str) -> Res<Value> {
    let hits: Vec<&Value> = all.iter().filter(|m| ["user_id", "email", "name"].iter().any(|k| m[*k].as_str().is_some_and(|x| x.eq_ignore_ascii_case(s)))).collect();
    match hits[..] { [m] => Ok(m["user_id"].clone()), [] => Err(Fail::NotFound(format!("Nobody here is called “{s}”"))), _ => usage(format!("Several people are called “{s}”. Use their address.")) }
}
fn counts(title: &str, l: &Value) { let t = list(l).iter().map(|x| format!("{} ({})", show::cell(&x["label"]), x["count"])).collect::<Vec<_>>().join(", "); if !t.is_empty() { show::out(&format!("{title}: {t}")); } }

pub async fn run(c: &Client, who: &str, to: Option<&str>, remove: bool, yes: bool, raw: bool) -> Res<()> {
    let all = list(&c.get("/org/members").await?); let user = find(&all, who)?; let to = to.map(|t| find(&all, t)).transpose()?; let at = format!("/org/members/{}/leave", user.as_str().unwrap_or_default());
    if !yes {
        let v = c.get(&at).await?; if raw { show::json(&v); return Ok(()); }
        for h in list(&v["has"]) { show::out(&format!("{:<34} {:>4}  {}", show::cell(&h["label"]), h["count"].to_string(), show::cell(&h["without"]))); }
        counts("Open work", &v["work"]["work"]);
        show::out("Nothing has changed. Add --yes to end their access, and --to to hand over what a colleague should have."); return Ok(());
    }
    let v = c.post(&at, &json!({"to": to, "remove": remove})).await?; if raw { show::json(&v); return Ok(()); }
    counts("Ended", &v["ended"]); counts("Handed on", &v["handed_on"]); counts("Goes on", &v["goes_on"]); counts("Not handed on", &json!(list(&v["refused"]).iter().map(|r| json!({"label": r["label"], "count": 1})).collect::<Vec<_>>()));
    if let Some(n) = v["work"]["total"].as_i64() { show::out(&format!("Open work handed over: {n}")); }
    if let Some(e) = v["work_error"].as_str() { show::out(&format!("Access has ended, but the open work was not handed over: {e}")); }
    show::out(if v["removed"] == true { "They are off the member list." } else { "They can be let back in. Old keys and links stay ended." }); Ok(())
}
