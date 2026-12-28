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

## This pass, second part

| Check | Result |
|---|---|
| Odd input to every route that takes any: 10,000 tries with broken text, extreme numbers, impossible dates, deep nesting and wrong kinds of values | One route stopped without an answer when it got a list instead of a design. Fixed. A fault in any route now answers like other errors. Passed |
| Files that are not what they say: pages named as pictures, names that try to leave their folder, a new name afterwards | Passed: what a browser could run is only ever downloaded |
| Archives of a few MB that unpack to more than a GB | Passed: turned away |
| Guessed, cut, changed and revoked links on every public route, and a link of one kind tried on every other | Passed |
| Text that carries code: in names, web addresses and spreadsheet cells | A client's website could be saved as an address that runs something. Our own pages never opened it, exports would have passed it on. Now refused. Passed |
| Addresses the server opens | Read through: one place checks all of them, against the own network, redirects and names that change their address. Tested there |
| Sessions: password changed or reset, signed out everywhere, somebody leaves | Passed, tests were there |
| Very expensive questions to the database | Most had no time limit. Now two minutes at the longest, half a minute for formulas |
| Scripts written into a page | Were allowed by the page rules. Now every view of a page has a code of its own, and a script without it doesn't run. A browser opens all 97 pages, plants a script on each and none runs |
| What our pages load from others | The content admin asked an outside service for profile pictures, which told it a fingerprint of the address. Switched off |
| Somebody loses access while calls to other systems are failing | The two could block each other, and access stayed. Fixed, with a test |

## Found and closed in this pass

- Lists of people, teams and projects accepted entries of another company
- People limited to certain clients saw approval rules of other clients
- Limits of an order, an agreed maximum or a billing plan were not checked when the sender could not see what sets them
- The full export of a company held private conversations with the assistant
- Scripts written into a page were allowed to run
- Database questions without a time limit
- Ending access could get stuck

## Still to do, in this order

1. Security review of the dashboard builder (formula fields, report builder, public links and mails to people outside: done). Still to decide: named metrics keep no history, so a link doesn't notice when somebody else changes one.
2. **PDFs and pictures made to break the reader**, and text that carries code inside a finished PDF and an email.
3. **Overload** from many addresses at once, and very slow requests. The limits per address are tested; the rest needs a server like the real one.
4. **Backup**: the fresh install on GitHub makes one, practises and restores it. Still open: who can read it.
5. Automatic search for weak code on GitHub. The search for leaked keys is switched on there.
6. Go through the lists of the OWASP project (web application standard, API top ten, top ten for language models) line by line, and write down a threat model.
7. A test by an **outside specialist** before real client data goes in.

## Run it yourself

```bash
cargo test -p keystead-server --test attack_sweep --test attack_inside --test attack_moment --test attack_input
```

```bash
cargo audit
```

```bash
cd apps/web && npm audit --audit-level=high
```
