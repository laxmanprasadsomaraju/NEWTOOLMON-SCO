# Security
Report vulnerabilities privately through GitHub's "Report a vulnerability" on this repository. Please don't open a public issue.

**Model.** Tenants are separated by forced Postgres row-level security; the server refuses to start with a database role that bypasses it. Passwords use Argon2id. Session and API tokens are stored only as SHA-256 hashes. Cookie-authenticated writes need a custom header, so cross-site requests can't make them. Outbound webhooks and importers can't reach private addresses, and don't follow redirects. Every change is recorded in an append-only event log; sign-ins and changes to access also go to a hash-chained security log.

**Who might try what** is in [the threat model](docs/THREAT-MODEL.md), and what was tried in [the list of checks](docs/SECURITY-CHECKS.md).

**Identity providers.** What an organisation's provider says counts in that organisation only, for addresses in domains it has proven by DNS, opens no other organisation, and never brings in an account from outside whose owner hasn't shown that the address is theirs. Client secrets are encrypted at rest. There is no SAML code here; the optional sign-in server translates it.

**Your part.** Serve over HTTPS and set `PUBLIC_URL` to the `https://` address, so cookies are marked Secure. Back up the database and both volumes with `deploy/backup.sh`, and see [Running Keystead yourself](docs/SELF-HOSTING.md).

**Packages.** Every one is pinned with its checksum and checked weekly and at each change. Our aim for a known weakness that can be reached in Keystead: critical within 3 days, high within 14, everything else with the next release. One that can't be reached is written down with the reason.
