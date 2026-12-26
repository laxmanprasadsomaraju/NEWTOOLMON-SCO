//! Where the server is, who we are to it, and how its answers become errors with an exit code.
use reqwest::{Method, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};

/// Exit codes scripts can rely on.
#[derive(Debug)]
pub enum Fail { /** The server said no. */ Api(String), Usage(String), Auth(String), NotFound(String), Network(String), /** Not done yet: a person has been asked. */ Waiting(String) }
impl Fail {
    pub fn code(&self) -> u8 { match self { Fail::Api(_) => 1, Fail::Usage(_) => 2, Fail::Auth(_) => 3, Fail::NotFound(_) => 4, Fail::Network(_) => 5, Fail::Waiting(_) => 6 } }
    pub fn message(&self) -> &str { match self { Fail::Api(m) | Fail::Usage(m) | Fail::Auth(m) | Fail::NotFound(m) | Fail::Network(m) | Fail::Waiting(m) => m } }
}
pub type Res<T> = Result<T, Fail>;
pub fn usage<T>(m: impl Into<String>) -> Res<T> { Err(Fail::Usage(m.into())) }

#[derive(Serialize, Deserialize)]
pub struct Saved { pub url: String, pub token: String }

pub fn config_path() -> Res<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = var("KEYSTEAD_CONFIG_DIR").or_else(|| var("XDG_CONFIG_HOME").map(|d| d.join("keystead"))).or_else(|| var("APPDATA").map(|d| d.join("keystead"))).or_else(|| var("HOME").map(|d| d.join(".config/keystead")));
    dir.map(|d| d.join("config.json")).ok_or_else(|| Fail::Usage("No home directory. Set KEYSTEAD_CONFIG_DIR, or KEYSTEAD_URL and KEYSTEAD_TOKEN.".into()))
}
pub fn load() -> Option<Saved> { serde_json::from_slice(&std::fs::read(config_path().ok()?).ok()?).ok() }
/// Written readable by the owner only from the first byte, then moved into place.
pub fn save(s: &Saved) -> Res<PathBuf> {
    let path = config_path()?; let io = |e: std::io::Error| Fail::Usage(format!("Can't write {}: {e}", path.display()));
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(io)?; }
    let tmp = path.with_extension(format!("tmp{}", std::process::id())); let mut o = std::fs::OpenOptions::new(); o.write(true).create_new(true);
    #[cfg(unix)] std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp).map_err(io)?; std::io::Write::write_all(&mut f, &serde_json::to_vec_pretty(s).unwrap_or_default()).map_err(io)?; drop(f);
    std::fs::rename(&tmp, &path).map_err(io)?; Ok(path)
}

/// Accepts "keystead.example.com" and strips trailing paths. Tokens only travel over TLS, except to this machine.
pub fn base(url: &str) -> Res<String> {
    let u = url.trim(); let u = if u.contains("://") { u.to_string() } else { format!("https://{u}") };
    let p = Url::parse(&u).map_err(|_| Fail::Usage(format!("`{url}` is not a web address")))?;
    let local = matches!(p.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if p.scheme() != "https" && !(p.scheme() == "http" && (local || std::env::var_os("KEYSTEAD_ALLOW_HTTP").is_some())) { return usage(format!("{url} isn't encrypted, so your token could be read on the way. Use https, or set KEYSTEAD_ALLOW_HTTP=1 on a network you trust.")); }
    Ok(p.as_str().trim_end_matches('/').trim_end_matches("/api/v1").trim_end_matches('/').to_string())
}

pub struct Client { pub http: reqwest::Client, pub url: String, pub token: String }
impl Client {
    pub fn new(url: &str, token: &str) -> Res<Client> {
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) { return Err(Fail::Auth("That doesn't look like an access token".into())); }
        let http = reqwest::Client::builder().timeout(Duration::from_secs(120)).redirect(reqwest::redirect::Policy::none()).user_agent(concat!("keystead-cli/", env!("CARGO_PKG_VERSION"))).build().map_err(|e| Fail::Network(e.to_string()))?;
        Ok(Client { http, url: format!("{}/api/v1", base(url)?), token: token.into() })
    }
    /// The environment wins over the saved login, whole: a token is only ever sent to the server it was given for.
    pub fn connect() -> Res<Client> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty()); let saved = load();
        match (var("KEYSTEAD_URL"), var("KEYSTEAD_TOKEN"), saved) {
            (Some(u), Some(t), _) => Client::new(&u, t.trim()),
            (Some(u), None, Some(s)) if base(&u)? == s.url => Client::new(&s.url, &s.token), (None, Some(t), Some(s)) => Client::new(&s.url, t.trim()),
            (None, None, Some(s)) => Client::new(&s.url, &s.token),
            (Some(u), None, _) => Err(Fail::Auth(format!("No token for {u}. Set KEYSTEAD_TOKEN or run `keystead login --url {u}`."))), (None, Some(_), None) => Err(Fail::Auth("KEYSTEAD_TOKEN is set but KEYSTEAD_URL isn't".into())),
            (None, None, None) => Err(Fail::Auth("Not signed in. Run `keystead login`, or set KEYSTEAD_URL and KEYSTEAD_TOKEN.".into())),
        }
    }
    pub fn request(&self, m: Method, path: &str) -> reqwest::RequestBuilder { self.http.request(m, format!("{}{path}", self.url)).bearer_auth(&self.token) }
    pub async fn bytes(&self, r: reqwest::RequestBuilder) -> Res<Vec<u8>> {
        let res = r.send().await.map_err(|e| offline(&self.url, &e))?; if !res.status().is_success() { return Err(self.refusal(res).await); }
        res.bytes().await.map(|b| b.to_vec()).map_err(|e| offline(&self.url, &e))
    }
    /// What the server had against it, in its own words.
    pub async fn refusal(&self, res: reqwest::Response) -> Fail {
        let st = res.status(); let b = res.bytes().await.unwrap_or_default(); let e = serde_json::from_slice::<Value>(&b).unwrap_or_default()["error"].clone();
        let m = match (e["message"].as_str(), e["field"].as_str()) { (Some(m), Some(f)) => format!("{m} ({f})"), (Some(m), None) => m.to_string(), _ if st.is_redirection() => format!("{} redirects elsewhere. Check the address.", self.url), _ => format!("The server answered {st}") };
        match st { StatusCode::UNAUTHORIZED => Fail::Auth("Your access token was refused. It may have expired or been revoked; run `keystead login` again.".into()), StatusCode::NOT_FOUND => Fail::NotFound(m), _ => Fail::Api(m) }
    }
    pub async fn send(&self, r: reqwest::RequestBuilder) -> Res<Value> { let b = self.bytes(r).await?; if b.is_empty() { return Ok(Value::Null); }
        // An agent's call that waits for a person isn't done, and a script must be able to tell.
        if b.starts_with(b"{\"approval\"") && let Ok(v) = serde_json::from_slice::<Value>(&b) && v["approval"]["status"] == "pending" { return Err(Fail::Waiting(format!("Waiting for a yes from your person: {}. See the answer with `keystead agents requests {}`.", v["approval"]["summary"].as_str().unwrap_or_default(), v["approval"]["id"].as_str().unwrap_or_default()))); }
        serde_json::from_slice(&b).map_err(|_| Fail::Network(format!("{} didn't answer like a Keystead server", self.url))) }
    pub async fn get(&self, path: &str) -> Res<Value> { self.send(self.request(Method::GET, path)).await }
    pub async fn post(&self, path: &str, b: &Value) -> Res<Value> { self.send(self.request(Method::POST, path).json(b)).await }
}
pub fn offline(url: &str, e: &reqwest::Error) -> Fail { Fail::Network(if e.is_timeout() { format!("{url} took too long to answer") } else { format!("Can't reach {url}") }) }
