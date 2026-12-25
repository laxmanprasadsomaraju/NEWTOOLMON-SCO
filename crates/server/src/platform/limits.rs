//! In-memory rate limits and the caller's network identity.
use crate::{ctx::App, error::{Error, Result}};
use axum::{extract::{ConnectInfo, FromRef, FromRequestParts}, http::{header, request::Parts}};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, net::{IpAddr, SocketAddr}, sync::Mutex, time::{Duration, Instant}};
use subtle::ConstantTimeEq;

/// Fixed-window counters. Per process: several servers each allow their own quota, which is fine for slowing guesses.
#[derive(Default)]
pub struct Limits(Mutex<HashMap<Key, Window>>);
type Key = (&'static str, String);
type Window = (u32, Instant);
impl Limits {
    pub fn take(&self, kind: &'static str, key: &str, max: u32, secs: u64) -> Result<()> {
        match self.hit(kind, key, max, secs) { (Some(_), _) => Ok(()), (None, wait) => Err(Error::TooMany(wait)) }
    }
    /// Counts one: how many are left (`None` = one too many) and the seconds until the count starts again.
    pub fn hit(&self, kind: &'static str, key: &str, max: u32, secs: u64) -> (Option<u32>, u64) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if m.len() > 20_000 { m.retain(|_, (_, until)| *until > now); }
        let e = m.entry((kind, key.into())).or_insert((0, now + Duration::from_secs(secs)));
        if e.1 <= now { *e = (0, now + Duration::from_secs(secs)); }
        let wait = (e.1 - now).as_secs() + 1;
        if e.0 >= max { return (None, wait); }
        e.0 += 1;
        (Some(max - e.0), wait)
    }
    /// Gives one back: used when the attempt turned out to be legitimate.
    pub fn refund(&self, kind: &'static str, key: &str) {
        if let Some(e) = self.0.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&(kind, key.to_string())) { e.0 = e.0.saturating_sub(1); }
    }
}

/// Who is on the other end of the connection. Never fails, so public routes can use it.
#[derive(Debug, Clone)]
pub struct Client { pub ip: String, pub agent: Option<String>, /** False when a proxy we don't trust says whom it speaks for: then everybody seems to come from the proxy. */ pub known: bool }
impl<S> FromRequestParts<S> for Client where App: FromRef<S>, S: Send + Sync {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let cfg = App::from_ref(state).cfg;
        let head = |k: &str| parts.headers.get(k).and_then(|h| h.to_str().ok());
        let trusted = cfg.proxy_secret.as_deref().zip(head("x-proxy-secret")).is_some_and(|(want, got)| Sha256::digest(want).ct_eq(&Sha256::digest(got)).into());
        // The last hop is the one our own proxy saw; anything before it is whatever the client claimed.
        let forwarded = head("x-forwarded-for").filter(|_| trusted).and_then(|h| h.rsplit(',').next()).and_then(|s| s.trim().parse::<IpAddr>().ok());
        let known = forwarded.is_some() || head("x-forwarded-for").is_none();
        let ip = forwarded.or_else(|| parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip()));
        Ok(Client { ip: ip.map_or_else(|| "unknown".into(), |i| i.to_canonical().to_string()), agent: head(header::USER_AGENT.as_str()).map(|s| s.chars().take(300).collect()), known })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_count_and_refund() {
        let l = Limits::default();
        assert!(l.take("a", "x", 2, 60).is_ok() && l.take("a", "x", 2, 60).is_ok() && l.take("a", "x", 2, 60).is_err());
        assert!(l.take("a", "y", 2, 60).is_ok() && l.take("b", "x", 2, 60).is_ok());
        l.refund("a", "x"); assert!(l.take("a", "x", 2, 60).is_ok());
        assert!(l.take("c", "x", 1, 0).is_ok() && l.take("c", "x", 1, 0).is_ok(), "expired windows restart");
    }
}
