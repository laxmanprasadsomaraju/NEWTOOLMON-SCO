# Security: checked, and still to check

Last updated: 27 December 2026. How the protection works is in [SECURITY.md](../SECURITY.md). No software can be promised to be impossible to break into; this page says what was tried and what wasn't.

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

## This pass, first part

| Check | Result |
|---|---|
| Every route without signing in (560 asked) | All closed, except eight that are open on purpose: steps of signing in, health checks and a chart guide. Most of them were described wrongly in the API description; corrected. Passed |
| Another company tries nearly every route with real ids (about 16,000 tries) | Passed: nothing leaked, nothing changed, no crash. 937 of the tries in the first run were stopped by the limits on how often |
| A guest invited to nothing tries to read, change and delete | Passed |
| Every role inside a company: member, viewer and manager ask every route with real ids | Passed: no money for people without that right, nothing private for anybody else, no change to rights or to money. A counter-check makes sure the search would notice a leak |
| Somebody limited to one client looks for another | Passed on every route: no name, number or note of the other client, no change to it |
| Keys that may only read, and agents that only look | Passed: thousands of attempts to change something, nothing changed |
| The same moment: six requests at once for one invoice number, payment, acceptance, project, invitation, timer and week, and two owners who demote each other | Passed. One gap on the screens: a payment whose answer got lost could be booked twice with a second click. Closed: payments, sending and converting now carry a key and happen once |
| Links from one company's records to another's (73 fields) | One gap: a list of people accepted somebody from another company. Fixed for every such list, with a test. Passed |
| Known weaknesses in web packages | All serious ones fixed by updates. One moderate one left in a developer tool, no fix exists |
| Known weaknesses in engine packages | Four listed. Two are never built in, two are in a part our documents don't use. Reasons in `.cargo/audit.toml` |
| Engine packages nobody maintains any more | Eight, no known weakness. To be replaced over time |
| Keys and passwords in the whole code history | Searched for the common kinds, none found |
| Browser rules | Pages may only send data to our own server; https is kept once used. Changed, tested with the browser walks |
| Containers | Run with fewer rights. Tested by the fresh install on GitHub |
| Automatic check of packages | New, every week and when packages change. Runs on GitHub |
| Building blocks of the automatic checks | Pinned to an exact version |

## Found and closed in this pass

- Lists of people, teams and projects accepted entries of another company
- People limited to certain clients saw approval rules of other clients
- Limits of an order, an agreed maximum or a billing plan were not checked when the sender could not see what sets them
- The full export of a company held private conversations with the assistant

## Still to do, in this order

1. Security review of the dashboard builder (formula fields: done). The review of the report builder is done: linked tables, saved layouts, approval checks and its database change. Public links and mails to people outside: done. Still to decide: named metrics keep no history, so a link doesn't notice when somebody else changes one.
2. **Public links**: guess, reuse, expired, taken back; for shares, forms, bookings, signing and rooms.
3. **Uploads**: disguised files, very large ones, archives that unpack to a huge size, pictures and PDFs made to break the reader, file names that try to leave their folder.
4. **Text that carries code** in every field that shows on a page, in a PDF, in an email or in a spreadsheet, formulas in exported cells included.
5. **Addresses the server opens** (webhooks, imports, previews, AI): the own network, redirects, names that change their address.
6. **Sessions**: taken over, kept after a password change or after leaving a company, several companies at once.
7. **Random input** to everything that reads text: filters, formulas, imports, rich text, documents.
8. **Overload**: slow and huge requests, expensive reports, many sign-ins from many addresses.
9. **Backup**: restore one on an empty machine; check who can read it.
10. **Page rules**: scripts written into the page are still allowed; see whether they can be closed off.
11. Automatic search for weak code and for leaked keys on GitHub.
12. Go through the lists of the OWASP project (web application standard, API top ten, top ten for language models) line by line, and write down a threat model.
13. A test by an **outside specialist** before real client data goes in.

## Run it yourself

```bash
cargo test -p keystead-server --test attack_sweep --test attack_inside --test attack_moment
```

```bash
cargo audit
```

```bash
cd apps/web && npm audit --audit-level=high
```
