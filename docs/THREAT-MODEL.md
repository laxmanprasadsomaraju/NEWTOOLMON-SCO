# Threat model

Who could want what, what stands in the way, and what stays your job. What was tried is in [SECURITY-CHECKS.md](SECURITY-CHECKS.md). This page was written by the people who built it; it doesn't replace a test by somebody from outside.

## What is worth protecting

Clients' records and documents, money (invoices, bank details, payment files), people's data (hours, pay, days off), signed agreements and their evidence, keys to other systems, and being able to work at all.

## Who might try, and what stands in the way

| Who | What they would try | What stands in the way |
|---|---|---|
| **Somebody from the internet**, without an account | Guess passwords or links, send odd input, stop the server, trick staff into clicking | Slowed sign-in and codes, a second step, long random links that can end and need a password, limits on every public page, limits on size and time, page rules that run no foreign script, a custom header on every write |
| **Another company on the same server** | Reach records with known ids, link to them | The database separates companies on every table, whatever the program above it asks. The server refuses to start with a database account that could bypass it |
| **A client or contractor** | See prices, other clients, other tasks | They see only what was shared, checked on the server for lists, search, files, exports and live updates alike |
| **A member of staff** | See pay or margins, change their own rights, approve their own payments | Rights by role and by record, hidden values stay hidden in totals, filters and exports, a second person for approvals where you ask for it, a log nobody can quietly change |
| **Somebody with a stolen laptop or session** | Go on working as that person | Sessions end by themselves and can all be ended at once; careful steps ask for the password again; a new device is reported |
| **An AI agent**, or text that tries to steer one | Read or send more than its person may | Never more than its person, less where you say so, careful steps wait for a yes, daily limits, its own log, one switch that stops all of them |
| **Somebody with a copy of a backup** | Read everything offline | Backups can be locked with a key the server doesn't have |
| **Somebody who gets into the server itself** | Everything there | Little: whoever controls the machine controls what runs on it. Stored keys are encrypted, but the server must be able to open them. Keep the machine updated, few people on it, and backups elsewhere |
| **A package we use turns bad** | Run in the browser or on the server | Fixed versions with checksums, a check every week, pages may send data only to our own server, containers with few rights |

## The ten risks for APIs (OWASP, 2023)

| Risk | Here |
|---|---|
| 1 Records of others by their id | Checked in the database for every query. About 16,000 tries from another company, and every role inside one |
| 2 Weak sign-in | Argon2id, common passwords refused, slowed guessing, second step and passkeys, tokens stored only as fingerprints |
| 3 Single fields that shouldn't be read or set | Every column has its rule; unknown fields are refused, hidden ones leave no trace in totals or errors |
| 4 Using without measure | Limits on calls, size, time in the database, rows, connections and files. Against floods from many addresses you need a service in front |
| 5 Functions of others | Each route names the right it needs; a test asks all of them without signing in and as every role |
| 6 Abusing a normal procedure | Limits on public forms, invitations and mails; each payment and sending happens once |
| 7 Making the server call addresses | One place opens all of them: no private networks, no redirects, the address is checked again when it is opened |
| 8 Wrong settings | Safe when nothing is set; containers without special rights; errors say nothing about the inside |
| 9 Forgotten routes | One version. A test compares the description with the routes there are |
| 10 Trusting others' answers | What comes from imports, providers and webhooks is checked like input from people |

## The ten risks for AI (OWASP, 2025)

| Risk | Here |
|---|---|
| 1 Planted instructions | They can't be ruled out, so the model never decides about rights: each step is checked as the person's own, and changes wait for a yes |
| 2 Giving away what is private | It only gets what the person may see. **What you ask goes to the provider you choose** |
| 3 Models and packages from others | You choose the provider, or run your own; nothing is loaded from a model store |
| 4 Poisoned training | Nothing is trained here |
| 5 Trusting what it writes | Shown as text, never run; figures come from the database with their source |
| 6 Too much power | Limits per agent on areas, acts, records and calls |
| 7 Giving away its instructions | They hold no secrets |
| 8 Search by similarity | Not used; it looks things up with the person's rights |
| 9 Wrong answers | Sources stand beside an answer. **People still have to read them** |
| 10 Using without measure | Limits on tokens, cost, steps and time, per question, person and organisation |

## What stays your job

HTTPS and `PUBLIC_URL`; the [virus check](SELF-HOSTING.md#checking-uploads-for-viruses) for uploads; the second step for everybody; few owners; updates; locked backups in another place, and a restore tried now and then; a service against floods if you are open to the internet; ending access when somebody leaves (one action); a test by an outside specialist before real client data goes in.
