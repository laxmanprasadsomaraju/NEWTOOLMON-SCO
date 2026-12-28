# Install Keystead

Three commands, then open your browser. The first start takes a while, because everything is built on your machine.

## You need

- A computer or server with 4 GB of memory and 15 GB of free disk
- [Docker](https://docs.docker.com/get-docker/), which includes Docker Compose, and Git

On **Windows**, install Docker Desktop with WSL and type the commands in the Ubuntu window. On a **Mac**, start Docker Desktop first.

## 1. Get the code

```bash
git clone https://github.com/laxmanprasadsomaraju/NEWTOOLMON-SCO.git keystead && cd keystead
```

## 2. Make the settings file

This copies the example and fills in four long random secrets:

```bash
awk -F= '/^(POSTGRES_PASSWORD|APP_DB_PASSWORD|PAYLOAD_SECRET|PROXY_SECRET)=$/ { c = "openssl rand -hex 32"; c | getline r; close(c); print $1 "=" r; next } 1' .env.example > .env
```

Do this once only. A new file means new passwords, and the database keeps the old ones.

## 3. Start

```bash
docker compose up -d --build --wait
```

Open **http://localhost:3000** and register. The first person to register is the owner; everybody else is invited under **Settings, People**.

## Look around with sample data

On a test installation, change `OPEN_SIGNUP=false` to `true` in `.env`, run step 3 again, and then this (it needs [Node 22](https://nodejs.org)):

```bash
node tools/demo.mjs http://localhost:3000
```

It makes a sample company and prints the email addresses and the password to sign in with. Set `OPEN_SIGNUP` back to `false` before real use.

## Every day

| What | Command |
|---|---|
| Is it running? | `docker compose ps` |
| What is it saying? | `docker compose logs --tail 100` |
| Stop, and keep all data | `docker compose stop` |
| Start again | `docker compose up -d` |
| Back up | `deploy/backup.sh` |
| Put a backup back | `deploy/restore.sh backups/<name>` |
| Update to the newest version | `deploy/update.sh` |

`docker compose down -v` deletes **all data**. Don't use it unless you mean to.

## Before real use

1. Put a proxy with HTTPS in front, and set `PUBLIC_URL=https://your-address` and `TRUSTED_PROXIES=1` in `.env`. [Ready-made settings for Caddy and nginx](docs/SELF-HOSTING.md#address-tls-and-proxy).
2. Set `SMTP_URL` and `MAIL_FROM`, so that invitations and reminders arrive. Until then they wait under Settings, Email.
3. Back up every night, to another machine. Keep a copy of `.env` somewhere safe as well.

After a change in `.env`, run `docker compose up -d`.

## Use the AI assistant and agents

- **Assistant**: Settings, Assistant, and enter the key of your AI provider there. Never put it in a file.
- **Agents and command line**: make a token under Settings, API. Agents connect to `<your address>/api/v1/mcp`.

## If something doesn't work

| You see | Do this |
|---|---|
| `set PAYLOAD_SECRET in .env` | Step 2 was skipped, or you are in another folder |
| `port is already allocated` | Set `PORT=3001` and `PUBLIC_URL=http://localhost:3001` in `.env`, then start again |
| The build stops, or `no space left on device` | Give Docker more memory or disk. `docker builder prune` clears old build files |
| `password authentication failed` | `.env` was made again after the first start. Put the old one back |
| The page doesn't open | `docker compose ps` shows which part isn't healthy, `docker compose logs api` says why |

## Run it from the source, for developers

You need Rust 1.100, Node 22 and PostgreSQL 16. Make the database once:

```bash
sudo -u postgres psql -c "create role keystead login password 'keystead' createdb" -c "create database keystead owner keystead"
```

Then this starts the engine and the web app together, on http://localhost:3000:

```bash
tools/dev.sh
```

Tests: `tools/test.sh` for the engine (it also needs `poppler-utils` and `openssl`), `npm test` in `apps/web` for the pages.

More detail: [Running it yourself](docs/SELF-HOSTING.md)
