# Security: checked, and still to check

Last updated: 26 December 2026. How the protection works is in [SECURITY.md](../SECURITY.md). No software can be promised to be impossible to break into; this page says what was tried and what wasn't.

## Checked, with tests that run on every change to `main`

| Area | What is tested | Tests in `crates/server/tests` |
|---|---|---|
| Companies apart | The database itself separates them on every table that belongs to a company; one can't see, change or link to another's records | `foundation` |
| Passwords and sign-in | Slowed guessing, no locking out of others, codes that work once, safe resets, sessions that run out | `platform_identity`, `security_policy` |
| Passkeys and networks | Passkeys as second step, only from allowed networks | `security_policy` |
| Single sign-on | False or replayed answers refused, proven domains only, no way into another company | `security_sso` |
| User sync | Its key opens only that door, the last owner stays | `security_scim` |
| Roles and limits | Rights per role, bundles, only chosen clients and projects, outside people, client portal | `access`, `bundles`, `assigned`, `outside`, `portal` |
| Agents | Never more than their person, limits hold everywhere, careful steps wait for a yes | `agents`, `agents_later`, `mcp` |
| AI assistant | Planted instructions change nothing, no reach into the own network, no redirects followed | `assistant` |
| Agreements | Who may read and sign, the signing journey, signing providers | `agreements_access`, `agreements_reach`, `agreements_signing`, `agreements_provider` |
| Exports | No secrets, only what the person may see | `exports_rights`, `platform_identity` |
| Privacy | Every column has a rule, requests of a person, erasure | `privacy_*` |
| Security log | Shows when it was touched, copied elsewhere in order | `security_policy` |

## This pass, on `wip/guide`, not on `main` yet

| Check | Result |
|---|---|
| Every route without signing in (560 asked) | All closed, except eight that are open on purpose: steps of signing in, health checks and a chart guide. Most of them were described wrongly in the API description; corrected. Passed |
| Another company tries nearly every route with real ids (about 16,000 tries) | Passed: nothing leaked, nothing changed, no crash. 937 of the tries in the first run were stopped by the limits on how often |
| A guest invited to nothing tries to read, change and delete | Passed |
| Links from one company's records to another's (73 fields) | One gap: a list of people accepted somebody from another company. Fixed for every such list, with a test. Passed |
| Known weaknesses in web packages | All serious ones fixed by updates. One moderate one left in a developer tool, no fix exists |
| Known weaknesses in engine packages | Four listed. Two are never built in, two are in a part our documents don't use. Reasons in `.cargo/audit.toml` |
| Engine packages nobody maintains any more | Eight, no known weakness. To be replaced over time |
| Keys and passwords in the whole code history | Searched for the common kinds, none found |
| Browser rules | Pages may only send data to our own server; https is kept once used. Changed, not tested yet |
| Containers | Run with fewer rights. Changed, not tested yet |
| Automatic check of packages | New, every week and when packages change. Not run on GitHub yet |
| Building blocks of the automatic checks | Pinned to an exact version |

## Known gap on `main`

People with finance rights who are limited to certain clients can see more of the **approval rules** than they should. The fix is on `wip/guide` with the report builder and goes to `main` with it. Until then, don't set up approval rules for single clients if you have such people.

## Still to do, in this order

1. Last checks of `wip/guide` (see [STATUS.md](STATUS.md)), then merge it. The attack tests pass there.
2. Security review of formula fields and of the dashboard builder. The review of the report builder is done: linked tables, saved layouts, approval checks and its database change.
3. The same attack with **every role** and with limited people inside one company, not only from outside.
4. The same attack with **agent keys**, and with keys that may only read.
5. **Public links**: guess, reuse, expired, taken back; for shares, forms, bookings, signing and rooms.
6. **Uploads**: disguised files, very large ones, archives that unpack to a huge size, pictures and PDFs made to break the reader, file names that try to leave their folder.
7. **Text that carries code** in every field that shows on a page, in a PDF, in an email or in a spreadsheet, formulas in exported cells included.
8. **Addresses the server opens** (webhooks, imports, previews, AI): the own network, redirects, names that change their address.
9. **Sessions**: taken over, kept after a password change or after leaving a company, several companies at once.
10. **Same moment**: two requests at once for approvals, payments, invoice numbers, invitations and limits.
11. **Random input** to everything that reads text: filters, formulas, imports, rich text, documents.
12. **Overload**: slow and huge requests, expensive reports, many sign-ins from many addresses.
13. **Backup**: restore one on an empty machine; check who can read it.
14. **Page rules**: scripts written into the page are still allowed; see whether they can be closed off.
15. Automatic search for weak code and for leaked keys on GitHub.
16. Go through the lists of the OWASP project (web application standard, API top ten, top ten for language models) line by line, and write down a threat model.
17. A test by an **outside specialist** before real client data goes in.

## Run it yourself

```bash
cargo test -p keystead-server --test attack_sweep
```

```bash
cargo audit
```

```bash
cd apps/web && npm audit --audit-level=high
```
