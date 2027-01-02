# Running Keystead yourself

For whoever installs it, keeps it running and answers the security questionnaire. People who only use Keystead don't need this page.

## What runs

| Part | What it does | Keeps |
|---|---|---|
| `web` | The pages, and the only part people reach. Passes `/api/v1` on to the engine. | `media` volume: files of the content admin |
| `api` | The engine: API, permissions, automations, email, agent tools. | `files` volume: uploads, sealed agreements, and `secret.key` |
| `db` | Postgres 16. Everything else. | `db` volume |

Only `web` publishes a port. Keep it that way: nobody outside needs the engine or the database directly.

## Size

These are starting points from the shape of the software, not measured limits. Watch memory and the database, and give more where it is short.

| People | Machine | Remarks |
|---|---|---|
| up to 25 | 2 cores, 4 GB | All three on one machine |
| up to 200 | 4 cores, 8 GB | Fast disk for the database |
| more | 4 cores or more for the database alone | See [more than one instance](#more-than-one-instance) |

Building the images needs about 4 GB of memory and 15 GB of disk. A small server can run images built elsewhere.

## Install

```bash
cp .env.example .env     # then fill in the empty secrets: openssl rand -hex 32
docker compose up -d --build
```

The first person to register owns the installation. After that, registering is closed unless `OPEN_SIGNUP=true`, and people come by invitation or through [your provider](#single-sign-on).

### Address, TLS and proxy

Put a proxy that handles TLS in front of port 3000, and set in `.env`:

```bash
PUBLIC_URL=https://work.example.com
TRUSTED_PROXIES=1
```

`PUBLIC_URL` is the exact address people open. It turns on Secure cookies, appears in emails and links, and passkeys and single sign-on are bound to it. **Changing it later makes existing passkeys useless**, so choose it before people add them.

`TRUSTED_PROXIES` is how many proxies of yours a request passes. With too few, everybody seems to come from the proxy; with too many, visitors can invent their address. Sign-in limits, the security log and allowed networks all depend on it. Check it under Settings, Security, Rules: it shows the address you seem to come from.

Caddy needs nothing more than this, and fetches certificates itself:

```
work.example.com {
  reverse_proxy 127.0.0.1:3000
}
```

nginx:

```nginx
server {
  listen 443 ssl;
  server_name work.example.com;
  # ssl_certificate and ssl_certificate_key
  client_max_body_size 100m;
  location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Host $host;
    proxy_set_header X-Forwarded-Proto https;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_buffering off;        # live updates are a stream that stays open
    proxy_read_timeout 1h;
  }
}
```

With a proxy on the same machine, publish the port to that machine only: `PORT=127.0.0.1:3000`.

### Settings of the server

| Name | For | What it does |
|---|---|---|
| `POSTGRES_PASSWORD`, `APP_DB_PASSWORD` | db | The database's administrator, and the ordinary role the software uses. The engine refuses a role that can bypass row-level security. |
| `DATABASE_URL` | api, web | Compose sets it from the above. |
| `PUBLIC_URL` | api | The address people open. |
| `SECRET_KEY` | api | At least 32 characters. Encrypts stored secrets (two-factor keys, webhook and provider secrets) and seals the security log. Empty: `secret.key` in the files volume does it. Don't change it: what it encrypted can't be read any more, and the log no longer checks out. |
| `PROXY_SECRET` | api, web | Lets `web` vouch for visitors' addresses. Both need the same. |
| `TRUSTED_PROXIES` | web | See above. |
| `PAYLOAD_SECRET` | web | Secret of the content admin. |
| `OPEN_SIGNUP` | api, web | `true` lets anyone create an organisation. |
| `SMTP_URL`, `MAIL_FROM` | api | `smtp://user:password@host:587`. Without it, email waits under Settings, Email. |
| `SSO_PRIVATE_HOSTS` | api | Sign-in servers on private addresses that may be used, as `host` or `host:port` with commas between. |
| `MAIL_PROVIDERS_URL` | api | Only for testing: a stand-in asked instead of Google and Microsoft. Leave it empty. |
| `AI_PRIVATE_HOSTS` | api | Model servers of your own on private addresses that the assistant may use, as `host` or `host:port` with commas between. |
| `VIRUS_SCANNER` | api, web | A ClamAV server as `host:port` that checks every upload. See [below](#checking-uploads-for-viruses). |
| `METRICS_TOKEN` | api | Opens `/api/v1/metrics`. |
| `LOG_FORMAT`, `RUST_LOG` | api | `json` for one JSON object a line. `RUST_LOG=debug` says more. |
| `SECURE_COOKIES` | api | Follows `PUBLIC_URL`. |
| `BIND`, `DATA_DIR`, `API_URL`, `MEDIA_DIR` | | Set inside the images. `API_URL` counts when the web image is **built**. |
| `BACKUP_EVERY_HOURS` | api | How often you back up. Only decides when owners are told that a backup is late. 24 if left out. |
| `RELEASES_URL` | api | Where to look for newer versions, or `off`. |
| `ERASED_LIST` | | Set inside the image: who has to be erased again after a restore. |
| `IMPORT_SPACE_GB` | api | How much disk one organisation's large files may take while they wait to be loaded. 20 if left out. |
| `ALLOW_PRIVATE_EGRESS` | api | Lets webhooks and importers call private addresses. For development only: with it, any administrator can reach your internal network. |

## Backup and restore

```bash
deploy/backup.sh /srv/backups      # a folder for each run, the newest 14 are kept; KEEP=30 keeps more
deploy/restore.sh /srv/backups/keystead-20260101T020000Z
docker compose up -d
```

`deploy/backup.sh` also writes down in the database when it ran, how big the backup is and whether it worked. Owners see that under **Settings, Backups and updates**, with a warning when the last good one is older than one and a half times `BACKUP_EVERY_HOURS` (24 if left out). Backups made in another way aren't seen there.

A backup holds the database, the uploaded files with `secret.key`, the media files, checksums, and the sign-in server's database if you run it. It runs while people work. `.env` isn't in it: keep a copy somewhere safe, above all when you set `SECRET_KEY`.

Restoring checks the checksums first, loads the dump beside the current database and only then swaps the two, so a damaged backup changes nothing. The files are replaced afterwards. It also works on an empty new machine with the same `.env`: clone, copy `.env`, `docker compose build`, restore, start.

Run it every night from cron and copy the backups to another place. On the server only the account that runs the script can read them. Without a lock, whoever gets hold of a copy can read all of it.

**Lock them.** Make a key pair on your own computer, not on the server, and keep the private key and its password somewhere safe: without them a locked backup can't be opened by anybody.

```bash
gpg --quick-generate-key "Keystead backups" default default never
```

```bash
gpg --armor --export "Keystead backups" > backup-key.asc
```

Put `backup-key.asc` on the server and name it in `BACKUP_KEY`. Each backup is then one file, `keystead-….tar.gpg`. The server can lock but not open, so somebody who breaks into it can't read older backups. `deploy/restore.sh` and `deploy/practice.sh` take the locked file on a machine that has the private key; `PRACTICE=1` works without it, before the open copy is removed. The lock keeps others from reading, it doesn't prove who made the file: restore only from a place you trust. The backup made by `deploy/update.sh` stays open, so that going back works by itself; delete it once the new version runs well.

**Practise a restore.** `deploy/practice.sh [backup]` compares the checksums, loads the backup into a throwaway database beside the real one, counts what is in it, reads through the file archives, and drops it again. Nothing in use is touched; it needs as much free disk as the database takes. `PRACTICE=1 deploy/backup.sh …` does it after a backup, once a week for example. The result is shown to owners too. It doesn't start the app on that data, and doesn't try the sign-in server's database or your copy of `.env`, so a real restore on a second machine is still worth doing now and then.

```
15 2 * * * cd /srv/keystead && BACKUP_KEY=/srv/backup-key.asc deploy/backup.sh /srv/backups >> /var/log/keystead-backup.log 2>&1
```

To lose less than a day, add Postgres' own continuous archiving, or use a managed Postgres that has it.

## Erased stays erased

A backup from last week still holds the person you erased yesterday. So each erasure is also written to a small list outside the database: the volume `erased`, file `list` (`ERASED_LIST`). It holds the time, ids, and addresses as hashes made with this server's key. No names, no addresses. It is written within seconds of the erasure.

- `deploy/backup.sh` copies the list to `erased.list` **beside** the backup folders, never into one. When you copy backups to another place, copy that file every time as well: an old backup needs the newest list.
- `deploy/restore.sh` puts both lists together and erases everybody on them again who is in the backup, before anything is started, and says how many. If that fails it says so and stops; don't start the app then.
- Every start of the engine goes through the list too, in case a database came back in another way.

If you restore a dump by hand: `docker compose run --rm api keystead-server erase-again`, before `up`. Without the list, or with another `SECRET_KEY` or `secret.key`, people known only by an address can't be found again; accounts and contacts are found by their id. The sign-in server's own database isn't covered: remove people there yourself. If an organisation was deleted as a whole, a backup from before brings it back.

## Upgrade

```bash
deploy/update.sh            # the newest release; or a version: deploy/update.sh v0.2.0
```

It builds the new version while people go on working, stops, makes a backup, starts the engine, waits until it is ready (`WAIT=300` seconds), then starts the pages and looks whether they open. If anything fails it goes back by itself: the old version, and the backup from just before. If it can't be built, nothing is touched. It needs a clone made with git, without changes by hand, and an app that has been started once. People see an error page from the backup until the end; what somebody saves in the seconds between the pages starting and the last check is lost if that check fails. The result is shown to owners. The sign-in server isn't updated.

Owners can see under **Settings, Backups and updates** whether there is a newer version, if they look or switch on looking once a day. The server then asks the address in `RELEASES_URL`. The question names neither your organisation nor your version; whoever runs that list sees your server's address. `RELEASES_URL=off` switches it off for everybody.

By hand:

```bash
deploy/backup.sh && git pull && docker compose build && docker compose up -d
```

The database is migrated when the engine starts; people see an error page for the few seconds that takes. Migrations only go forward: to go back, check out the old version and restore the backup from before.

## Checking uploads for viruses

Off until you switch it on. It uses [ClamAV](https://www.clamav.net), which is free, runs beside Keystead and needs about 2 GB of memory of its own. Put these two lines into `.env`:

```
COMPOSE_PROFILES=antivirus
VIRUS_SCANNER=clamav:3310
```

Then run `docker compose up -d`. It takes a minute or two until the scanner is ready. Settings → Security shows when it answers. If you have a ClamAV server already, leave the first line out and put its address into the second. Its `StreamMaxLength` and `MaxFileSize` have to be above 100 MB.

- **What is checked:** everything people hand in, before it is kept: files and pictures anywhere in the app, in forms, by clients and signers, brought over from other tools, suppliers' electronic invoices, and pictures in the website's editor. Your files stay on your server.
- **When something is found:** the file is refused, and the security log says who sent it and what was found.
- **When the scanner doesn't answer:** uploads are refused with a note to try again in a few minutes. Everything else goes on working.
- **Files from before:** `docker compose exec api keystead-server scan-files` looks through all that is kept and lists what it finds. It deletes nothing. Run it now and then, as the lists of viruses grow.

No scanner knows every virus, and none can look into a file locked with a password. It adds to the protection on people's devices and doesn't replace it.

## Watching it

| Address | Answers |
|---|---|
| `/api/v1/health` | 200 while the process runs. Restart it when this fails. |
| `/api/v1/ready` | 200 when the database answers and files can be stored, otherwise 503. Send people elsewhere when this fails; don't restart. |
| `/api/v1/metrics` | Counts in Prometheus' format, with `Authorization: Bearer <METRICS_TOKEN>`. No names and no organisations. |

Worth an alarm: `keystead_events_waiting_seconds` over 300 (automations are behind), `keystead_mail_failed` rising, `keystead_database_connections_idle` at 0 for minutes, and the disk.

Logs go to standard output, one event a line: `docker compose logs api`. They hold no passwords, tokens or message text. Who did what is in the product, under Settings, Security, Security log.

When stopped, the engine finishes requests for up to 8 seconds.

## More than one instance

You can run several `api` and `web` containers against one database.

Safe: all lasting state is in Postgres and the volumes. Background work (automations, webhooks, email, recurring work, reports, retention, the log copy) is claimed row by row, so it is done once however many run. Live updates travel through Postgres to every instance. Sign-ins may start on one instance and end on another. Migrations wait for each other.

You have to provide:

- **The same `files` volume** for every `api`, and the same `media` volume for every `web`: a network file system. There is no object storage support yet.
- **The same `SECRET_KEY`**, set, rather than a generated file two instances could race to make.
- **A direct or session-pooled database connection.** Live updates use `LISTEN`, which a transaction-mode pooler drops.
- **Enough connections**: up to 20 for each `api` and 10 for each `web`.

Limits:

- Rate limits are counted in each instance, so with three a password guesser gets three times the tries. Limit sign-in at your proxy too.
- Start one instance alone after an upgrade, then the others. Old and new versions side by side aren't supported.
- One Postgres is still one Postgres. If it has to survive a machine, use a replica with automatic failover.

## Single sign-on

An owner sets it up under **Settings, Security, Single sign-on**. Any provider that speaks OpenID Connect with discovery works.

1. **Domain.** Add your email domain and put the TXT record shown there into your DNS. Only addresses in a verified domain can be signed in or provisioned. The record has to stay: if the domain ever changes hands, the new holder can only take over once it is gone.
2. **Provider.** Register a web application (confidential client, authorization code) with the redirect address `https://work.example.com/api/v1/auth/sso/callback`, and enter issuer, client ID and secret.
3. **Test.** You go to the provider and back, stay signed in as yourself, and see what it said about you.
4. **Switch on**, and later, if you like, make it the only way in.

| Provider | Address to enter | Remarks |
|---|---|---|
| Google Workspace | `https://accounts.google.com` | Sends no groups. |
| Microsoft Entra ID | `https://login.microsoftonline.com/<tenant id>/v2.0` | Use your tenant's own address, not `common`. Add the optional claims `email` and `xms_edov`, which says the address is verified. Groups arrive as ids unless you send names. |
| Okta | `https://<you>.okta.com` or your custom domain | Add a groups claim to the ID token. |
| Keycloak | `https://<host>/realms/<realm>` | See below. |

**An address is only trusted when the provider calls it verified.** "Trust addresses it doesn't call verified" turns that off. Do that only where people can't change their own address at the provider: whoever can would get into other people's accounts in your organisation.

**Existing accounts.** Members of your organisation are connected by their address the first time they sign in this way. Somebody who has an account on this server but isn't a member yet is connected only if they have shown that the address is theirs: by resetting their password through the emailed link and then signing in. They are told how. They can also sign in as before and connect under Settings, Sign-in and security. This matters because an account can belong to several organisations, and yours has no say over the others: a sign-in through your provider opens your organisation only.

**Required.** Passwords and passkeys then no longer open the organisation. Owners always keep theirs, so there is a way in when the provider is down; that is why an owner must have two-factor authentication before switching this on. Access tokens go on working; limit them under Rules. Two-factor authentication is then the provider's job: a sign-in through it isn't asked for a second step here.

**Leaving.** Switching somebody off at the provider stops new sign-ins, but a session that is open stays open until it ends, unless provisioning is on. Set a session length under Rules.

### Provisioning (SCIM 2.0)

Turn it on in the same place; enter the address and token at your provider. It creates people, updates them, and switches them off, which ends their sessions and access tokens at once. Groups can give a team, a bundle, or both. The last owner can't be switched off this way. Allowed networks don't apply to it, because it comes from the provider.

### SAML, LDAP and Active Directory

Keystead doesn't speak SAML itself. The optional sign-in server does, and translates. It is Keycloak, open source under Apache-2.0, connected like any other provider. Nothing in Keystead depends on it, and built-in sign-in works the same with or without it.

1. In `.env`, set `KEYCLOAK_DB_PASSWORD`, `KEYCLOAK_ADMIN`, `KEYCLOAK_ADMIN_PASSWORD`, `KEYCLOAK_CLIENT_SECRET` and `KEYCLOAK_URL`. It refuses to start while one is empty; there are no default passwords.
2. Give `KEYCLOAK_URL`, for example `https://login.example.com`, to your proxy and send it to `127.0.0.1:8180`, with the same headers as above. Keep `/admin` and `/realms/master` to your own network.
3. `docker compose --profile sso up -d`. It gets a database and a role of its own on the same Postgres, which can't open Keystead's.
4. Under Settings, Security, connect the provider `<KEYCLOAK_URL>/realms/keystead` with client ID `keystead` and the `KEYCLOAK_CLIENT_SECRET`.

If the engine reaches that address at a private one (a company network, or a name that resolves to the same machine), name the host in `SSO_PRIVATE_HOSTS`. Everything else private stays out of reach, whatever an organisation's administrators enter.

To try it on one machine, use `KEYCLOAK_URL=http://sso.localhost:8180` and `SSO_PRIVATE_HOSTS=sso.localhost:8180`. Plain http is accepted for hosts on that list only.

The realm `keystead` is imported once with the client, PKCE required, one exact redirect address and a `groups` claim. Change it in Keycloak afterwards. There:

- **LDAP or Active Directory**: User federation, add an LDAP provider. Choose the vendor, use `ldaps://`, a read-only bind account, and edit mode `READ_ONLY`. Turn on *Trust email*, which is right here because the directory decides addresses. Add a `group-ldap-mapper` for groups.
- **SAML**: Identity providers, SAML v2.0, and give the address of the provider's metadata. Leave signature validation on. Add mappers for email, first and last name. Turn on *Trust email* only if that provider controls the addresses.
- **People kept in Keycloak itself**: create them there, with a verified address.

Set a mail server for the realm if Keycloak should confirm addresses or reset passwords. Upgrade by changing the version in `docker-compose.yml`, after a backup.

## Gmail and Microsoft mailboxes

People can connect their own mailbox to read and answer mail with clients and to bring contacts over. An admin sets each provider up once, under Settings, Email accounts, where the steps and the redirect address to register are shown.

- **Google**: a project with the Gmail API and the People API switched on, a consent screen, and an OAuth client of the type "Web application". It asks for `gmail.readonly`, `gmail.send` and `contacts.readonly`. Choose "Internal" for the consent screen if everybody is in your own Google Workspace; otherwise Google wants to review the app before people outside your list of test users can connect.
- **Microsoft**: an app registration with a redirect URI of the type "Web", a client secret, and the delegated Graph permissions `User.Read`, `Mail.Read`, `Mail.Send`, `Contacts.Read` and `offline_access`. Client secrets run out; put the date in your calendar. In many organisations an administrator has to consent for everybody.

Mail is read from the provider when somebody looks and isn't stored. Keystead keeps one sealed key per mailbox (see `SECRET_KEY`), which goes when its owner disconnects, when the account is handed over on leaving, and when the provider is removed. The server needs to reach `accounts.google.com`, `oauth2.googleapis.com`, `openidconnect.googleapis.com`, `gmail.googleapis.com`, `people.googleapis.com`, `login.microsoftonline.com` and `graph.microsoft.com`.

## Locked out

If an owner locked everybody out with allowed networks or a provider that stopped working, whoever has the server's shell can open the door again:

```bash
docker compose exec api keystead-server unlock <short name of the organisation>
```

It removes the allowed networks and the rule that single sign-on is the only way in, and says so in the security log. It also opens an organisation again that was closed to everybody except owners. Without a name it lists the names there are.

## The security log

Under Settings, Security, Security log: sign-ins and failures, changes to access, tokens, links, exports, single sign-on and provisioning, with address and device. It can be filtered and downloaded.

Each entry is sealed to the one before with a key that isn't in the database, so somebody with the database alone can't change or remove an entry in the middle unnoticed: *Check the log* finds it. Two limits, plainly: whoever has the server itself has the key as well, and entries cut off the **end** can't be missed from the inside. Send a copy to another system if either matters to you. The copy is signed the same way as webhooks and says each entry's number, so a gap shows.

Erasing a person on request removes their details from the log and keeps the chain whole.

## Checklist

- [ ] `PUBLIC_URL` is https, and port 3000 can't be reached around the proxy
- [ ] The address under Settings, Security, Rules is your own, not the proxy's
- [ ] Backups run, are copied elsewhere, and one has been restored
- [ ] `.env` is kept safe, readable by its owner only
- [ ] `/ready` is watched, and the disk
- [ ] Owners use two-factor authentication, and there are two of them
