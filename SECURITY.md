# Security
Report vulnerabilities privately through GitHub's "Report a vulnerability" on this repository. Please don't open a public issue.

**Model.** Tenants are separated by forced Postgres row-level security; the server refuses to start with a database role that bypasses it. Passwords use Argon2id. Session and API tokens are stored only as SHA-256 hashes. Cookie-authenticated writes need a custom header, so cross-site requests can't make them. Outbound webhooks and importers can't reach private addresses, and don't follow redirects. Every change is recorded in an append-only event log.

**Your part.** Serve over HTTPS and set `PUBLIC_URL` to the `https://` address, so cookies are marked Secure. Back up both the database and the `files` and `media` volumes.
