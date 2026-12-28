#!/usr/bin/env bash
# Backs up everything Keystead keeps: the database, uploaded files with the key for stored secrets, and the content admin's media.
# Usage: deploy/backup.sh [folder]   (default: ./backups). Keeps the newest $KEEP backups (default 14; 0 keeps all).
# BACKUP_KEY=<file with a public key> locks each backup with it: one file, <name>.tar.gpg, that only the holder of the private key can open. See docs/SELF-HOSTING.md.
# PRACTICE=1 puts the finished backup into a throwaway database afterwards, to see that it can be read.
# The list of erased people goes beside the backups, as erased.list, never inside one: it has to outlive them.
set -euo pipefail
cd "$(dirname "$(dirname "$(readlink -f "$0")")")"
. deploy/record.sh
into=${1:-backups}; keep=${KEEP:-14}; name=keystead-$(date -u +%Y%m%dT%H%M%SZ); umask 077
key=${BACKUP_KEY:-}
if [ -n "$key" ]; then command -v gpg > /dev/null || { echo "BACKUP_KEY needs gpg on this machine" >&2; exit 1; }; fi
started=$(date -u +%FT%TZ); step="starting"
mkdir -p "$into"; work="$into/.$name.partial"; mkdir "$work"
trap 'rm -rf "$work" "$into/.erased.$$" "$work.gpg"; record backup "$started" false "" "" "It failed while $step"; echo "The backup failed while $step" >&2' EXIT
dc() { docker compose "$@"; }
# The database first: a file uploaded a moment later is an extra file, whereas the other way round one would be missing.
step="reading the database"
dc exec -T db pg_dump -U postgres -Fc keystead > "$work/keystead.dump"
if [ "$(dc exec -T db psql -U postgres -Atc "select 1 from pg_database where datname = 'keycloak'")" = 1 ]; then step="reading the sign-in server's database"; dc exec -T db pg_dump -U postgres -Fc keycloak > "$work/keycloak.dump"; fi
step="copying the files"
dc run --rm --no-deps -T --user 0 $reads --entrypoint tar api -C /data -cf - . > "$work/files.tar"
dc run --rm --no-deps -T --user 0 $reads --entrypoint tar web -C /data -cf - . > "$work/media.tar"
step="checking the copy"
dc exec -T db pg_restore --list < "$work/keystead.dump" > /dev/null
(cd "$work" && sha256sum -- * > SHA256SUMS)
step="copying the list of erased people"
# Not being there yet is fine. Being there and not readable is not: somebody erased could come back.
{ dc run --rm --no-deps -T --user 0 $reads --entrypoint sh api -c '[ ! -e /erased/list ] || cat /erased/list'; if [ -e "$into/erased.list" ]; then cat "$into/erased.list"; fi; } | sort -u > "$into/.erased.$$"
mv "$into/.erased.$$" "$into/erased.list"
made="$into/$name"
if [ -n "$key" ]; then
  step="locking the backup"; made="$made.tar.gpg"
  tar -C "$work" -cf - . | gpg --batch --quiet --no-tty --trust-model always --recipient-file "$key" --encrypt > "$work.gpg"
fi
step="putting the backup in its place"
# The open copy of a locked backup stays hidden, for practising, and goes at the end whatever happens.
if [ -n "$key" ]; then mv "$work.gpg" "$made"; open="$work"; trap 'rm -rf "$work"' EXIT; else mv "$work" "$made"; open="$made"; trap - EXIT; fi
bytes=$(du -sb "$made" | cut -f1); record backup "$started" true "$bytes" "" "$(basename "$made")"
if [ "$keep" -gt 0 ]; then find "$into" -maxdepth 1 \( -type d -name 'keystead-*Z' -o -type f -name 'keystead-*Z.tar.gpg' \) | sort -r | tail -n +$((keep + 1)) | while read -r old; do rm -rf -- "$old"; done; fi
echo "$made"
grep -q '^SECRET_KEY=.' .env 2>/dev/null && echo "SECRET_KEY is set in .env and isn't part of the backup. Keep .env somewhere safe as well." >&2 || true
if [ "${PRACTICE:-0}" = 1 ]; then NAME=$(basename "$made") deploy/practice.sh "$open" >&2; fi
