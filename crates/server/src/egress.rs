//! Every request to an address a user supplied goes through here. It must not become a way to reach the server's own
//! network, so the name is resolved once, every resulting address is checked, and the connection is pinned to them.
use crate::{ctx::App, error::{Error, Result, bad, field}};
use reqwest::{Method, header::HeaderMap};
use std::{net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr}, time::Duration};
use url::{Host, Url};

pub struct Req { pub method: Method, pub url: String, pub headers: Vec<(String, String)>, pub body: Option<Vec<u8>>, pub timeout: Duration, /** Longer responses are an error. */ pub max_bytes: usize, /** Which of the operator's own servers it may reach. */ pub lane: Lane }
/// Addresses inside the operator's network are closed, except those the operator listed for one purpose. An organisation can't add to these lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Lane { Public, /** Single sign-on: `SSO_PRIVATE_HOSTS`. */ SignIn, /** Model servers: `AI_PRIVATE_HOSTS`. */ Model }
impl Req {
    pub fn new(method: Method, url: impl Into<String>) -> Self { Self { method, url: url.into(), headers: vec![], body: None, timeout: Duration::from_secs(15), max_bytes: 1 << 20, lane: Lane::Public } }
    pub fn header(mut self, k: &str, v: impl Into<String>) -> Self { self.headers.push((k.into(), v.into())); self }
    pub fn json(self, v: &serde_json::Value) -> Self { let mut s = self.header("content-type", "application/json"); s.body = Some(v.to_string().into_bytes()); s }
}
#[derive(Debug)] pub struct Res { pub status: u16, pub headers: HeaderMap, pub body: Vec<u8> }

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_documentation() || a == 0 || a >= 224
        || (a == 100 && (64..128).contains(&b)) || (a == 192 && b == 0 && c == 0) || (a == 192 && b == 88 && c == 99) || (a == 198 && (b == 18 || b == 19)))
}
fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // NAT64 carries an IPv4 address in its tail; judge it by that.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] { return public_v4(Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8)); }
    // Only global unicast is allowed, minus the tunnelling, benchmarking and documentation blocks inside it.
    s[0] & 0xe000 == 0x2000 && !(s[0] == 0x2001 && s[1] < 0x200) && !(s[0] == 0x2001 && s[1] == 0xdb8) && s[0] != 0x2002 && !(s[0] == 0x3fff && s[1] < 0x1000)
}
pub fn is_public(ip: IpAddr) -> bool { match ip.to_canonical() { IpAddr::V4(v) => public_v4(v), IpAddr::V6(v) => public_v6(v) } }

fn listed(app: &App, u: &Url, lane: Lane) -> bool {
    let list = match lane { Lane::Public => return false, Lane::SignIn => &app.cfg.sso_private_hosts, Lane::Model => &app.cfg.ai_private_hosts }; let Some(h) = u.host_str() else { return false };
    let name = match u.port() { Some(p) => format!("{h}:{p}"), None => h.to_string() };
    list.contains(&name)
}
/// What can be judged before resolving anything; used when an address is saved.
pub fn check_url(app: &App, url: &str) -> Result<Url> { check(app, url, Lane::Public) }
/// An address secrets are sent to, of a sign-in or a model server: https, unless the operator listed it.
pub fn check_lane(app: &App, url: &str, lane: Lane) -> Result<Url> {
    let u = check(app, url, lane)?;
    if u.scheme() != "https" && !app.cfg.allow_private_egress && !listed(app, &u, lane) { return field("url", "Use an address starting with https://"); }
    Ok(u)
}
fn check(app: &App, url: &str, lane: Lane) -> Result<Url> {
    let u = match Url::parse(url.trim()) { Ok(u) => u, Err(_) => return field("url", "Enter a full address starting with https://") };
    if !matches!(u.scheme(), "http" | "https") || u.host().is_none() { return field("url", "Enter a full address starting with https://"); }
    if !u.username().is_empty() || u.password().is_some() { return field("url", "Put credentials in a header, not in the address"); }
    if u.as_str().len() > 2000 { return field("url", "That address is too long"); }
    if app.cfg.allow_private_egress || listed(app, &u, lane) { return Ok(u); }
    let blocked = match u.host() { Some(Host::Ipv4(i)) => !is_public(i.into()), Some(Host::Ipv6(i)) => !is_public(i.into()), Some(Host::Domain(d)) => { let d = d.trim_end_matches('.'); d == "localhost" || d.ends_with(".localhost") || d.ends_with(".internal") || d.ends_with(".local") || !d.contains('.') } None => true };
    if blocked { return field("url", "That address is on a private network"); }
    Ok(u)
}

/// Sends one request. Redirects are returned, not followed: the target would escape the check.
pub async fn send(app: &App, r: Req) -> Result<Res> {
    let max = r.max_bytes; let mut res = open(app, r).await?;
    let (status, headers) = (res.status().as_u16(), res.headers().clone());
    let mut body = vec![];
    while let Some(chunk) = res.chunk().await.map_err(failed)? {
        if body.len() + chunk.len() > max { return bad("The other server's answer is too large"); }
        body.extend_from_slice(&chunk);
    }
    Ok(Res { status, headers, body })
}
pub fn failed(e: reqwest::Error) -> Error { Error::Bad(if e.is_timeout() { "The other server took too long to answer".into() } else if e.is_connect() { "Couldn't connect to the other server".into() } else { "The request to the other server failed".to_string() }) }
/// The answer before its body is read, for callers that keep it on disk. They must limit how much they read.
pub async fn open(app: &App, r: Req) -> Result<reqwest::Response> {
    let u = if r.lane == Lane::Public { check_url(app, &r.url)? } else { check_lane(app, &r.url, r.lane)? };
    let open = app.cfg.allow_private_egress || listed(app, &u, r.lane);
    let port = u.port_or_known_default().unwrap_or(443);
    let mut client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(r.timeout).connect_timeout(Duration::from_secs(10)).user_agent("Keystead")
        // A proxy would resolve the name again and undo the pinning.
        .no_proxy();
    if let Some(Host::Domain(d)) = u.host() {
        let addrs: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(10), tokio::net::lookup_host((d, port))).await.ok().and_then(|r| r.ok()).into_iter().flatten().collect();
        if addrs.is_empty() { return bad(format!("Couldn't find {d}")); }
        if !open && addrs.iter().any(|a| !is_public(a.ip())) { return field("url", "That address is on a private network"); }
        client = client.resolve_to_addrs(d, &addrs);
    }
    let mut q = client.build().map_err(anyhow::Error::from)?.request(r.method, u);
    for (k, v) in r.headers { q = q.header(k, v); }
    if let Some(b) = r.body { q = q.body(b); }
    q.send().await.map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_ranges_are_blocked() {
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "192.168.1.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "224.0.0.1", "255.255.255.255", "198.18.0.1", "::1", "::", "fe80::1", "fc00::1", "fd12::1", "::ffff:127.0.0.1", "::ffff:169.254.169.254", "64:ff9b::a00:1", "2002:7f00:1::", "2001::1", "ff02::1", "::127.0.0.1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "172.32.0.1", "2606:4700::1111", "64:ff9b::808:808", "::ffff:8.8.8.8"] { assert!(is_public(ip.parse().unwrap()), "{ip}"); }
    }
}
