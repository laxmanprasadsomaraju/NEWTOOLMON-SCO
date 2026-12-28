//! Tells people when somebody signs in as them with a kind of device, or from a network, that they haven't used lately.
//! What is known comes from the security log, so nothing more is kept about anybody than before.
use crate::{ctx::{App, Tx, Who}, error::Result, platform::{limits::Client, mail::{self, Mail, Purpose}}};
use uuid::Uuid;

/// "Chrome on Windows". Versions stay out: they change every few weeks.
pub fn kind(agent: &str) -> String {
    let pick = |l: &[(&str, &'static str)], other: &'static str| l.iter().find(|(k, _)| agent.contains(k)).map_or(other, |x| x.1);
    let app = pick(&[("Edg", "Edge"), ("OPR/", "Opera"), ("SamsungBrowser", "Samsung Internet"), ("Firefox/", "Firefox"), ("FxiOS", "Firefox"), ("CriOS", "Chrome"), ("Chrome/", "Chrome"), ("Safari/", "Safari")], "another program");
    let on = pick(&[("iPhone", "an iPhone"), ("iPad", "an iPad"), ("Android", "Android"), ("Windows", "Windows"), ("Mac OS X", "a Mac"), ("CrOS", "ChromeOS"), ("Linux", "Linux")], "an unknown system");
    format!("{app} on {on}")
}
/// The wider network: a phone or an office line gets another address all the time, but mostly out of the same block.
fn net(ip: &str) -> String {
    match ip.parse::<std::net::IpAddr>().map(|i| i.to_canonical()) { Ok(std::net::IpAddr::V4(i)) => { let [a, b, ..] = i.octets(); format!("{a}.{b}") } Ok(std::net::IpAddr::V6(i)) => { let [a, b, ..] = i.segments(); format!("{a:x}:{b:x}") } Err(_) => ip.into() }
}
/// To be asked before this sign-in is logged. Never for the first one ever: there is nothing to compare with.
pub async fn tell(app: &App, user: Uuid, org: Uuid, client: &Client) -> Result<()> {
    let before: Vec<(String, String)> = { let mut c = Tx::all_orgs(&app.pool).await?; sqlx::query_as("select coalesce(detail::jsonb->>'agent', ''), coalesce(detail::jsonb->>'ip', '') from security_log where actor_id = $1 and action = 'signed_in' and ok and detail is not null and at > now() - interval '180 days' order by at desc limit 500").bind(user).fetch_all(&mut *c).await? };
    let (now, here) = (kind(client.agent.as_deref().unwrap_or("")), net(&client.ip));
    // Without a proxy that is trusted, everybody seems to come from the same place. Then only the device counts.
    if before.is_empty() || before.iter().any(|b| kind(&b.0) == now) && (!client.known || before.iter().any(|b| net(&b.1) == here)) { return Ok(()); }
    let mut tx = Tx::begin(&app.pool, Who::system(org, "system")).await?;
    let to: String = sqlx::query_scalar("select email from users where id = $1").bind(user).fetch_one(&mut *tx.c).await?;
    let at = chrono::Utc::now().format("%-d %B %Y, %H:%M UTC"); let from = if client.known { format!(", from {}", client.ip) } else { String::new() }; let url = mail::absolute("/settings/profile");
    mail::queue(&mut tx, Mail { to: &to, subject: "New sign-in to your account", heading: "Was this you?", body: &format!("Somebody signed in to your account with {now}{from}, on {at}.\n\nIf it was you, there is nothing to do.\n\nIf not, change your password now and sign out everywhere, and tell an administrator."), button: Some(("Check my account", &url)), purpose: Purpose::Essential, ..Default::default() }).await?;
    Ok(tx.commit().await?)
}
#[cfg(test)]
mod tests {
    #[test]
    fn devices_and_networks_have_plain_names() {
        for (a, k) in [("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36", "Chrome on Windows"), ("Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 Chrome/140.0 Safari/537.36 Edg/140.0", "Edge on Windows"), ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605 Version/18.0 Mobile Safari/604", "Safari on an iPhone"), ("Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0", "Firefox on Linux"), ("curl/8", "another program on an unknown system")] { assert_eq!(super::kind(a), k); }
        assert_eq!(super::net("203.0.113.7"), super::net("203.0.99.1")); assert_ne!(super::net("203.0.113.7"), super::net("198.51.100.1")); assert_eq!(super::net("::ffff:203.0.113.7"), "203.0"); assert_eq!(super::net("2001:db8:1::1"), super::net("2001:db8:2::1"));
    }
}
