//! Environment configuration. Secrets have no defaults outside development.
use anyhow::{Context, Result};

#[derive(Clone)]
pub struct Config {
    pub database_url: String, pub bind: String, pub public_url: String, pub data_dir: String,
    pub secure_cookies: bool, pub open_signup: bool, pub smtp_url: Option<String>, pub mail_from: String,
    /// Shared with the web app so it may forward the real client IP.
    pub proxy_secret: Option<String>,
    /// Encrypts stored secrets. Without it a key is generated in `data_dir`.
    pub secret_key: Option<String>,
    /// Hosts (with a port, unless it is the usual one) of sign-in servers inside the operator's own network. Only single sign-on may reach them.
    pub sso_private_hosts: Vec<String>,
    /// The same for model servers, which the assistant may use.
    pub ai_private_hosts: Vec<String>,
    /// What a monitoring system has to show to read `/metrics`. Without it there is no such page.
    pub metrics_token: Option<String>,
    /// Lets webhooks and importers reach private addresses. Development and tests only.
    pub allow_private_egress: bool,
    /// Bytes one organisation's large files may take up while they wait to be loaded.
    pub import_space: u64,
}
impl Config {
    pub fn from_env() -> Result<Self> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let flag = |k: &str, d: bool| var(k).map(|v| v == "1" || v == "true").unwrap_or(d);
        let hosts = |k: &str| var(k).map(|v| v.split(',').map(|h| h.trim().to_lowercase()).filter(|h| !h.is_empty()).collect()).unwrap_or_default();
        let public_url = var("PUBLIC_URL").unwrap_or_else(|| "http://localhost:3000".into());
        Ok(Self {
            database_url: var("DATABASE_URL").context("DATABASE_URL is required")?,
            bind: var("BIND").unwrap_or_else(|| "127.0.0.1:8080".into()),
            data_dir: var("DATA_DIR").unwrap_or_else(|| "./data".into()),
            secure_cookies: flag("SECURE_COOKIES", public_url.starts_with("https://")),
            open_signup: flag("OPEN_SIGNUP", false),
            smtp_url: var("SMTP_URL"), mail_from: var("MAIL_FROM").unwrap_or_else(|| "keystead@localhost".into()),
            proxy_secret: var("PROXY_SECRET"), secret_key: var("SECRET_KEY"),
            sso_private_hosts: hosts("SSO_PRIVATE_HOSTS"), ai_private_hosts: hosts("AI_PRIVATE_HOSTS"),
            metrics_token: var("METRICS_TOKEN"),
            allow_private_egress: flag("ALLOW_PRIVATE_EGRESS", false),
            import_space: var("IMPORT_SPACE_GB").map(|v| v.parse::<u64>().context("IMPORT_SPACE_GB is a whole number of gigabytes")).transpose()?.unwrap_or(20).saturating_mul(1 << 30),
            public_url,
        })
    }
}
