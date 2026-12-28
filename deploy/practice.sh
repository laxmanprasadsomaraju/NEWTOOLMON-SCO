#!/usr/bin/env bash
# Practises a restore: puts a backup into a throwaway database beside the real one, looks whether everything can be read, and drops it again. Nothing in use is touched.
# Usage: deploy/practice.sh [backup folder]   (default: the newest in ./backups). Needs as much free disk as the database takes.
# What it doesn't try: starting the app on top of it, the sign-in server's database, and whether .env is kept somewhere safe.
set -euo pipefail
cd "$(dirname "$(dirname "$(readlink -f "$0")")")"
. deploy/record.sh; . deploy/unlock.sh
from=${1:-$(find backups -maxdepth 1 \( -type d -name 'keystead-*Z' -o -type f -name 'keystead-*Z.tar.gpg' \) 2>/dev/null | sort -r | head -n 1)}
name=${NAME:-$(basename "${from:-none}")}
if [ -n "$from" ] && [ -f "$from" ]; then trap 'rm -rf "$unlocked"' EXIT; unlock "$from"; from=$unlocked; fi
[ -n "$from" ] && [ -f "$from/keystead.dump" ] || { echo "There is no backup to try" >&2; exit 1; }
started=$(date -u +%FT%TZ); step="starting"; db=keystead_practice
dc() { docker compose "$@"; }
drop() { dc exec -T db psql -q -U postgres -d postgres -c "set client_min_messages = warning" -c "drop database if exists $db" > /dev/null; }
trap 'drop || true; rm -rf "$unlocked"; record practice "$started" false "" "" "$name could not be put back: it failed while $step"; echo "$name could not be put back: it failed while $step" >&2' EXIT
step="comparing the checksums"; (cd "$from" && sha256sum --quiet -c SHA256SUMS)
step="loading the database"; drop
dc exec -T db psql -q -v ON_ERROR_STOP=1 -U postgres -d postgres -c "create database $db"
dc exec -T db pg_restore -U postgres --exit-on-error --no-owner -d "$db" < "$from/keystead.dump"
step="reading what was loaded"
said=$(dc exec -T db psql -v ON_ERROR_STOP=1 -U postgres -d "$db" -At -F ' ' -c "select (select count(*) from core.orgs), (select count(*) from core.users), (select count(*) from core._sqlx_migrations where success)")
read -r orgs users migrations <<< "$said"
[ "${migrations:-0}" -gt 0 ]
step="reading the files"
# The key for stored secrets is one of them, unless SECRET_KEY in .env takes its place.
n=$(tar -tf "$from/files.tar" | grep -vc '/$' || true); m=$(tar -tf "$from/media.tar" | grep -vc '/$' || true)
tar -tf "$from/files.tar" > /dev/null; tar -tf "$from/media.tar" > /dev/null
trap 'rm -rf "$unlocked"' EXIT; drop
say="$name: $orgs organisation(s), $users people and $((n + m)) files could be read"
record practice "$started" true "" "" "$say"; echo "$say"
