//! What Google and Microsoft are asked for, and their answers in one shape. Written from their public API descriptions.
use crate::{ctx::App, egress::{self, Lane, Req, Res}, error::{Error, Result, bad, not_found}};
use base64::{Engine, engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD}};
use chrono::{DateTime, Utc};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::form_urlencoded::{Serializer, byte_serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "lowercase")] pub enum Provider { Google, Microsoft }
use Provider::*;
impl Provider {
    pub const ALL: [Self; 2] = [Google, Microsoft];
    pub fn key(self) -> &'static str { match self { Google => "google", Microsoft => "microsoft" } }
    pub fn name(self) -> &'static str { match self { Google => "Google", Microsoft => "Microsoft" } }
    pub fn parse(s: &str) -> Result<Self> { Self::ALL.into_iter().find(|p| p.key() == s).ok_or_else(|| not_found("Provider")) }
    fn scopes(self) -> &'static str { match self {
        Google => "openid email https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.send https://www.googleapis.com/auth/contacts.readonly",
        Microsoft => "openid offline_access https://graph.microsoft.com/User.Read https://graph.microsoft.com/Mail.Read https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/Contacts.Read" } }
}
pub struct Keys { pub provider: Provider, pub client_id: String, pub client_secret: String, pub tenant: String }
#[derive(Debug, Default, Clone, Serialize)] pub struct Person { pub name: String, pub address: String }
#[derive(Debug, Clone, Serialize)] pub struct Letter { pub id: String, pub thread: Option<String>, pub subject: String, pub from: Person, pub to: Vec<Person>, pub cc: Vec<Person>, pub at: Option<DateTime<Utc>>, pub snippet: String, pub attachments: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub text: Option<String>, /** The id every copy of this mail carries. */ #[serde(skip)] pub message_id: Option<String>, #[serde(skip)] hidden: Vec<Person>, #[serde(skip)] pub references: String }
impl Letter { pub fn with(&self, l: &[String]) -> bool { std::iter::once(&self.from).chain(&self.to).chain(&self.cc).chain(&self.hidden).any(|p| l.contains(&p.address)) } }
impl Letter { pub fn written(from: Person, to: Vec<Person>, cc: Vec<Person>, subject: String, text: String) -> Self { Letter { id: String::new(), thread: None, subject, from, to, cc, at: Some(Utc::now()), snippet: String::new(), attachments: vec![], text: Some(text), message_id: None, hidden: vec![], references: String::new() } } }
pub struct Draft<'a> { pub from: &'a str, pub name: &'a str, pub to: &'a [String], pub cc: &'a [String], pub subject: &'a str, pub text: &'a str, pub answers: Option<&'a Letter>, /** Where a mail program's own button asks for no more of these. */ pub stop: Option<&'a str> }

const NOT_NOW: &str = "The mail provider can't answer right now. Try again in a moment.";
fn enc(s: &str) -> String { byte_serialize(s.as_bytes()).collect() }
/// Normally the provider's own address. An operator can put a stand-in before it to try things out.
fn at(app: &App, url: &str) -> String { match &app.cfg.mail_providers_url { Some(b) => format!("{}/{}", b.trim_end_matches('/'), url.trim_start_matches("https://")), None => url.into() } }
async fn call(app: &App, method: Method, url: &str, token: Option<&str>, edit: impl FnOnce(Req) -> Req) -> Result<Res> {
    let mut r = edit(Req::new(method, at(app, url)).header("accept", "application/json")); r.lane = Lane::SignIn; r.max_bytes = 30 << 20; if let Some(t) = token { r = r.header("authorization", format!("Bearer {t}")); }
    egress::send(app, r).await
}
/// What went wrong, in our words: a provider's answer can name accounts and addresses.
fn read(r: Res, what: &str) -> Result<Value> {
    match r.status {
        200..=299 => Ok(serde_json::from_slice(&r.body).unwrap_or(Value::Null)), 404 => Err(not_found(what)), 401 => bad("The provider no longer accepts this connection. Connect the mailbox again."),
        403 => bad("The provider refuses this. When connecting, every box has to stay ticked, and your company's Google or Microsoft administrator may have to allow it."),
        429 => bad("The provider asks to slow down. Try again in a minute."), 400 => bad("The provider didn't accept this request"), s => { tracing::warn!(status = s, "mail provider"); bad(NOT_NOW) }
    }
}
async fn get(app: &App, token: &str, url: &str, what: &str) -> Result<Value> { read(call(app, Method::GET, url, Some(token), |r| r.header("prefer", "outlook.body-content-type=\"text\"")).await?, what) }

// ── connecting ──
fn login(k: &Keys, what: &str) -> String { match (k.provider, what) { (Google, "authorize") => "https://accounts.google.com/o/oauth2/v2/auth".into(), (Google, _) => "https://oauth2.googleapis.com/token".into(), (Microsoft, w) => format!("https://login.microsoftonline.com/{}/oauth2/v2.0/{w}", k.tenant) } }
pub fn leave(app: &App, k: &Keys, redirect: &str, state: &str, verifier: &str) -> String {
    let mut q = Serializer::new(String::new()); q.append_pair("response_type", "code").append_pair("client_id", &k.client_id).append_pair("redirect_uri", redirect).append_pair("scope", k.provider.scopes()).append_pair("state", state)
        .append_pair("code_challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))).append_pair("code_challenge_method", "S256");
    match k.provider { Google => q.append_pair("access_type", "offline").append_pair("prompt", "consent select_account"), Microsoft => q.append_pair("response_mode", "query").append_pair("prompt", "select_account") };
    format!("{}?{}", at(app, &login(k, "authorize")), q.finish())
}
#[derive(Deserialize)] pub struct Tokens { pub access_token: String, #[serde(default)] pub refresh_token: Option<String>, #[serde(default)] pub expires_in: i64, #[serde(default)] pub scope: String }
/// `None` when the person or their company took the permission back.
async fn token(app: &App, k: &Keys, more: &[(&str, &str)]) -> Result<Option<Tokens>> {
    let body = Serializer::new(String::new()).extend_pairs([("client_id", k.client_id.as_str()), ("client_secret", &k.client_secret)]).extend_pairs(more).finish();
    let r = call(app, Method::POST, &login(k, "token"), None, |r| { let mut r = r.header("content-type", "application/x-www-form-urlencoded"); r.body = Some(body.into_bytes()); r }).await?;
    if r.status == 200 { return serde_json::from_slice(&r.body).map(Some).or_else(|_| bad("The provider's answer can't be read")); }
    let e = serde_json::from_slice::<Value>(&r.body).unwrap_or_default(); match e["error"].as_str() { Some("invalid_grant" | "interaction_required" | "consent_required") => Ok(None), Some("invalid_client" | "unauthorized_client") => bad("The provider doesn't accept the client ID and secret. An admin has to check them under Settings, Email accounts."), _ => bad(NOT_NOW) }
}
pub async fn trade(app: &App, k: &Keys, code: &str, redirect: &str, verifier: &str) -> Result<Option<Tokens>> { token(app, k, &[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect), ("code_verifier", verifier)]).await }
pub async fn renew(app: &App, k: &Keys, refresh: &str) -> Result<Option<Tokens>> { token(app, k, &[("grant_type", "refresh_token"), ("refresh_token", refresh)]).await }
/// Only Google lets an app give a permission back. At Microsoft people do it in their account.
pub async fn give_back(app: &App, p: Provider, refresh: &str) { if p == Google { let _ = call(app, Method::POST, "https://oauth2.googleapis.com/revoke", None, |r| { let mut r = r.header("content-type", "application/x-www-form-urlencoded"); r.body = Some(format!("token={}", enc(refresh)).into_bytes()); r }).await; } }
pub async fn whose(app: &App, p: Provider, t: &str) -> Result<Person> {
    let v = get(app, t, match p { Google => "https://openidconnect.googleapis.com/v1/userinfo", Microsoft => "https://graph.microsoft.com/v1.0/me?$select=displayName,mail,userPrincipalName" }, "Account").await?; let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let (name, address) = match p { Google => (s("name"), s("email")), Microsoft => (s("displayName"), if s("mail").is_empty() { s("userPrincipalName") } else { s("mail") }) };
    if !crate::auth::valid_email(&address) { return bad("The provider didn't say which address this is"); } Ok(Person { name, address: address.to_lowercase() })
}

// ── reading ──
pub fn id_ok(id: &str) -> bool { (1..=600).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=".contains(&b)) }
/// "Ada <a@x.org>, b@y.org" → people. Quoted names may hold commas.
fn people(s: &str) -> Vec<Person> {
    let (mut out, mut cur, mut quoted) = (vec![], String::new(), false); for c in s.chars().chain([',']) { match c { '"' => quoted = !quoted, ',' if !quoted => { let t = std::mem::take(&mut cur); let t = t.trim(); if t.is_empty() { continue }
        let (name, a) = match t.rfind('<') { Some(i) => (t[..i].trim(), t[i + 1..].trim_end_matches('>')), None => ("", t) }; out.push(Person { name: name.into(), address: a.trim().to_lowercase() }); } c => cur.push(c) } } out
}
fn header(v: &Value, k: &str) -> String { v["payload"]["headers"].as_array().into_iter().flatten().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(k))).and_then(|h| h["value"].as_str()).unwrap_or("").to_string() }
fn from_google(v: &Value, whole: bool) -> Letter {
    let (mut plain, mut html, mut files) = (String::new(), String::new(), vec![]); let mut todo = vec![&v["payload"]];
    while let Some(p) = todo.pop() {
        if let Some(f) = p["filename"].as_str().filter(|f| !f.is_empty()) { files.push(f.to_string()); continue }
        let text = || p["body"]["data"].as_str().and_then(|d| URL_SAFE.decode(d).or_else(|_| URL_SAFE_NO_PAD.decode(d)).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        match p["mimeType"].as_str() { Some("text/plain") => plain.push_str(&text()), Some("text/html") => html.push_str(&text()), _ => {} } todo.extend(p["parts"].as_array().into_iter().flatten().rev());
    }
    Letter { id: v["id"].as_str().unwrap_or("").into(), thread: v["threadId"].as_str().map(Into::into), subject: header(v, "subject"), from: people(&header(v, "from")).into_iter().next().unwrap_or_default(), to: people(&header(v, "to")), cc: people(&header(v, "cc")), hidden: people(&header(v, "bcc")),
        at: v["internalDate"].as_str().and_then(|s| s.parse().ok()).and_then(DateTime::from_timestamp_millis), snippet: words(v["snippet"].as_str().unwrap_or("")), attachments: files, text: whole.then(|| if plain.trim().is_empty() { words(&html) } else { plain }), message_id: Some(header(v, "message-id")).filter(|s| !s.is_empty()), references: header(v, "references") }
}
fn from_microsoft(v: &Value, whole: bool) -> Letter {
    let one = |v: &Value| Person { name: v["emailAddress"]["name"].as_str().unwrap_or("").into(), address: v["emailAddress"]["address"].as_str().unwrap_or("").to_lowercase() }; let all = |k: &str| v[k].as_array().into_iter().flatten().map(one).collect::<Vec<_>>(); let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    Letter { id: s("id"), thread: v["conversationId"].as_str().map(Into::into), subject: s("subject"), from: one(&v["from"]), to: all("toRecipients"), cc: all("ccRecipients"), hidden: all("bccRecipients"), at: v["receivedDateTime"].as_str().and_then(|s| s.parse().ok()), snippet: s("bodyPreview"),
        attachments: v["attachments"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str().map(Into::into)).collect(), text: whole.then(|| { let b = v["body"]["content"].as_str().unwrap_or(""); if v["body"]["contentType"] == "html" { words(b) } else { b.into() } }), message_id: v["internetMessageId"].as_str().map(Into::into), references: String::new() }
}
/// The words of an HTML mail. Nothing of its markup, pictures or links ever reaches the page.
pub fn words(html: &str) -> String {
    let (mut out, mut rest, mut skip) = (String::new(), html, None::<String>);
    while let Some(i) = rest.find('<') {
        if skip.is_none() { out.push_str(&rest[..i].replace(['\r', '\n'], " ")); } let tail = &rest[i..];
        if tail.starts_with("<!--") { rest = tail.find("-->").map_or("", |e| &tail[e + 3..]); continue }
        if !tail[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') { if skip.is_none() { out.push('<'); } rest = &tail[1..]; continue }
        let Some(e) = tail.find('>') else { rest = ""; break }; let tag = tail[1..e].to_ascii_lowercase(); let name: String = tag.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect(); rest = &tail[e + 1..];
        match &skip { Some(s) if tag.starts_with('/') && *s == name => skip = None, Some(_) => {}, None if !tag.starts_with('/') && matches!(name.as_str(), "style" | "script" | "head" | "title") => skip = Some(name), None if matches!(name.as_str(), "br" | "p" | "div" | "tr" | "li" | "h1" | "h2" | "h3" | "blockquote") => out.push('\n'), None if name == "td" => out.push(' '), _ => {} }
    }
    if skip.is_none() { out.push_str(rest); }
    let out = ["&nbsp;", "&lt;", "&gt;", "&quot;", "&#39;", "&amp;"].iter().zip([" ", "<", ">", "\"", "'", "&"]).fold(out, |s, (a, b)| s.replace(a, b)); let mut kept = String::new(); let mut empty = 0;
    for l in out.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")) { if l.is_empty() { empty += 1; if empty > 1 { continue } } else { empty = 0; } kept.push_str(&l); kept.push('\n'); } kept.trim().into()
}
const LIST: &str = "id,conversationId,subject,from,toRecipients,ccRecipients,bccRecipients,receivedDateTime,bodyPreview,internetMessageId";
/// Mail with any of these addresses, newest first, and where to go on.
pub async fn letters(app: &App, p: Provider, t: &str, with: &[String], page: Option<&str>) -> Result<(Vec<Letter>, Option<String>)> {
    if page.is_some_and(|p| p.len() > 2000 || !p.bytes().all(|b| b.is_ascii_graphic())) { return bad("Start again from the first page"); }
    // Quotes, brackets and spaces would be read as part of the search.
    let with: Vec<&String> = with.iter().filter(|a| a.bytes().all(|b| b.is_ascii_alphanumeric() || b"@.-_+".contains(&b))).collect(); if with.is_empty() { return Ok((vec![], None)); }
    match p {
        Google => {
            let q = format!("{{{}}}", with.iter().flat_map(|a| ["from", "to", "cc", "bcc"].map(|f| format!("{f}:{a}"))).collect::<Vec<_>>().join(" "));
            let v = get(app, t, &format!("https://gmail.googleapis.com/gmail/v1/users/me/messages?maxResults=20&q={}{}", enc(&q), page.map(|p| format!("&pageToken={}", enc(p))).unwrap_or_default()), "Mailbox").await?;
            let heads = ["From", "To", "Cc", "Bcc", "Subject", "Message-ID"].map(|h| format!("&metadataHeaders={h}")).concat();
            let ids: Vec<&str> = v["messages"].as_array().into_iter().flatten().filter_map(|m| m["id"].as_str()).filter(|i| id_ok(i)).collect();
            let l = futures::future::try_join_all(ids.iter().map(|i| { let u = format!("https://gmail.googleapis.com/gmail/v1/users/me/messages/{i}?format=metadata{heads}"); async move { get(app, t, &u, "Mail").await.map(|v| from_google(&v, false)) } })).await?;
            Ok((l, v["nextPageToken"].as_str().map(Into::into)))
        }
        Microsoft => {
            let q = with.iter().map(|a| format!("participants:{a}")).collect::<Vec<_>>().join(" OR ");
            let v = get(app, t, &format!("https://graph.microsoft.com/v1.0/me/messages?$top=20&$select={LIST}&$search={}{}", enc(&format!("\"{q}\"")), page.map(|p| format!("&$skiptoken={}", enc(p))).unwrap_or_default()), "Mailbox").await?;
            Ok((v["value"].as_array().into_iter().flatten().map(|m| from_microsoft(m, false)).collect(), next(&v)))
        }
    }
}
/// Only the token of the next page: the address itself is never followed.
fn next(v: &Value) -> Option<String> { let u = url::Url::parse(v["@odata.nextLink"].as_str()?).ok()?; u.query_pairs().find(|(k, _)| k.eq_ignore_ascii_case("$skiptoken")).map(|(_, v)| v.into_owned()) }
pub async fn letter(app: &App, p: Provider, t: &str, id: &str) -> Result<Letter> {
    if !id_ok(id) { return Err(not_found("Mail")); }
    Ok(match p { Google => from_google(&get(app, t, &format!("https://gmail.googleapis.com/gmail/v1/users/me/messages/{id}?format=full"), "Mail").await?, true), Microsoft => from_microsoft(&get(app, t, &format!("https://graph.microsoft.com/v1.0/me/messages/{id}?$select={LIST},body&$expand=attachments($select=name)"), "Mail").await?, true) })
}
/// Returns the new mail's id where the provider tells it.
pub async fn send(app: &App, p: Provider, t: &str, d: &Draft<'_>) -> Result<Option<String>> {
    match p {
        Google => {
            use lettre::message::{Mailbox, Message, header::{ContentType, InReplyTo, References}}; let a = |s: &str| s.parse::<lettre::Address>().map_err(|_| Error::Bad(format!("{s} isn't an address")));
            let mut m = Message::builder().from(Mailbox::new(Some(d.name.to_string()).filter(|n| !n.is_empty()), a(d.from)?)).subject(d.subject).header(ContentType::TEXT_PLAIN); for x in d.to { m = m.to(Mailbox::new(None, a(x)?)); } for x in d.cc { m = m.cc(Mailbox::new(None, a(x)?)); }
            if let Some(id) = d.answers.and_then(|l| l.message_id.clone()) { let refs = format!("{} {id}", d.answers.map(|l| l.references.as_str()).unwrap_or("")).trim().to_string(); m = m.header(InReplyTo::from(id)).header(References::from(refs)); }
            if let Some(u) = d.stop { use lettre::message::header::{HeaderName, HeaderValue}; let h = |n: &'static str, v: String| HeaderValue::new(HeaderName::new_from_ascii_str(n), v); m = m.raw_header(h("List-Unsubscribe", format!("<{u}>"))).raw_header(h("List-Unsubscribe-Post", "List-Unsubscribe=One-Click".into())); }
            let raw = m.body(d.text.to_string()).map_err(anyhow::Error::from)?.formatted(); let mut b = json!({"raw": URL_SAFE.encode(raw)}); if let Some(th) = d.answers.and_then(|l| l.thread.as_ref()) { b["threadId"] = json!(th); }
            Ok(read(call(app, Method::POST, "https://gmail.googleapis.com/gmail/v1/users/me/messages/send", Some(t), |r| r.json(&b)).await?, "Mailbox")?["id"].as_str().map(Into::into))
        }
        Microsoft => {
            let l = |v: &[String]| v.iter().map(|a| json!({"emailAddress": {"address": a}})).collect::<Vec<_>>(); let mut m = json!({"body": {"contentType": "Text", "content": d.text}, "toRecipients": l(d.to), "ccRecipients": l(d.cc)});
            let url = match d.answers { Some(a) => format!("https://graph.microsoft.com/v1.0/me/messages/{}/reply", a.id), None => { m["subject"] = json!(d.subject); "https://graph.microsoft.com/v1.0/me/sendMail".into() } };
            read(call(app, Method::POST, &url, Some(t), |r| r.json(&json!({"message": m}))).await?, "Mail").map(|_| None)
        }
    }
}
#[derive(Debug, Default, Serialize)] pub struct Card { pub first_name: String, pub last_name: String, pub email: Option<String>, pub phone: Option<String>, pub company: Option<String>, pub position: Option<String> }
pub async fn cards(app: &App, p: Provider, t: &str, page: Option<&str>) -> Result<(Vec<Card>, Option<String>)> {
    if page.is_some_and(|p| p.len() > 2000 || !p.bytes().all(|b| b.is_ascii_graphic())) { return bad("Start again from the first page"); }
    let s = |v: &Value| v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let (l, next) = match p {
        Google => { let v = get(app, t, &format!("https://people.googleapis.com/v1/people/me/connections?pageSize=200&personFields=names,emailAddresses,phoneNumbers,organizations{}", page.map(|p| format!("&pageToken={}", enc(p))).unwrap_or_default()), "Contacts").await?;
            (v["connections"].as_array().into_iter().flatten().map(|c| { let (n, o) = (&c["names"][0], &c["organizations"][0]); Card { first_name: s(&n["givenName"]).or(s(&n["displayName"])).unwrap_or_default(), last_name: s(&n["familyName"]).unwrap_or_default(), email: s(&c["emailAddresses"][0]["value"]), phone: s(&c["phoneNumbers"][0]["value"]), company: s(&o["name"]), position: s(&o["title"]) } }).collect::<Vec<_>>(), v["nextPageToken"].as_str().map(Into::into)) }
        Microsoft => { let skip: u32 = page.map(|p| p.parse()).transpose().or_else(|_| bad("Start again from the first page"))?.unwrap_or(0); let v = get(app, t, &format!("https://graph.microsoft.com/v1.0/me/contacts?$top=200&$skip={skip}&$select=displayName,givenName,surname,emailAddresses,businessPhones,mobilePhone,companyName,jobTitle"), "Contacts").await?;
            (v["value"].as_array().into_iter().flatten().map(|c| Card { first_name: s(&c["givenName"]).or(s(&c["displayName"])).unwrap_or_default(), last_name: s(&c["surname"]).unwrap_or_default(), email: s(&c["emailAddresses"][0]["address"]), phone: s(&c["mobilePhone"]).or(s(&c["businessPhones"][0])), company: s(&c["companyName"]), position: s(&c["jobTitle"]) }).collect(), v.get("@odata.nextLink").map(|_| (skip + 200).to_string())) }
    };
    // Entries that are only an address have no name to show.
    Ok((l.into_iter().filter_map(|mut c| { c.email = c.email.map(|e| e.to_lowercase()).filter(|e| crate::auth::valid_email(e)); if c.first_name.is_empty() { c.first_name = c.email.as_ref()?.split('@').next()?.into(); } Some(c) }).collect(), next))
}
/// Used only to recognise a mail again, so that two colleagues don't add it twice.
pub fn fingerprint(id: &str) -> String { STANDARD.encode(Sha256::digest(id.trim().as_bytes())) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mail_becomes_words() {
        assert_eq!(words("<head><style>p{color:red}</style></head><p>Dear&nbsp;Ada,</p><p>1 &lt; 2 <img src=x onerror=y>&amp;lt;b</p><script>alert(1)</script><!-- <p>no --><div>Bye</div>"), "Dear Ada,\n\n1 < 2 &lt;b\n\nBye"); assert_eq!(words("a <3 b"), "a <3 b"); assert_eq!(words("<p>cut off <a href='"), "cut off");
    }
    #[test]
    fn names_may_hold_commas() { let p = people("\"Lovelace, Ada\" <Ada@X.org>, b@y.org ,"); assert_eq!(p.iter().map(|p| (p.name.as_str(), p.address.as_str())).collect::<Vec<_>>(), [("Lovelace, Ada", "ada@x.org"), ("", "b@y.org")]); }
    #[test]
    fn ids_cant_lead_elsewhere() { assert!(id_ok("AAMkAGI2-_=")); for x in ["", "../me", "a/b", "a?b", "a%2f"] { assert!(!id_ok(x), "{x}"); } }
}
