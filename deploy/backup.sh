#!/usr/bin/env bash
# Backs up everything Keystead keeps: the database, uploaded files with the key for stored secrets, and the content admin's media.
# Usage: deploy/backup.sh [folder]   (default: ./backups). Keeps the newest $KEEP backups (default 14; 0 keeps all).
set -euo pipefail
cd "$(dirname "$(dirname "$(readlink -f "$0")")")"
into=${1:-backups}; keep=${KEEP:-14}; name=keystead-$(date -u +%Y%m%dT%H%M%SZ); umask 077
mkdir -p "$into"; work="$into/.$name.partial"; mkdir "$work"; trap 'rm -rf "$work"' EXIT
dc() { docker compose "$@"; }
# The database first: a file uploaded a moment later is an extra file, whereas the other way round one would be missing.
dc exec -T db pg_dump -U postgres -Fc keystead > "$work/keystead.dump"
if [ "$(dc exec -T db psql -U postgres -Atc "select 1 from pg_database where datname = 'keycloak'")" = 1 ]; then dc exec -T db pg_dump -U postgres -Fc keycloak > "$work/keycloak.dump"; fi
dc run --rm --no-deps -T --user 0 --entrypoint tar api -C /data -cf - . > "$work/files.tar"
dc run --rm --no-deps -T --user 0 --entrypoint tar web -C /data -cf - . > "$work/media.tar"
dc exec -T db pg_restore --list < "$work/keystead.dump" > /dev/null
(cd "$work" && sha256sum -- * > SHA256SUMS)
mv "$work" "$into/$name"; trap - EXIT
if [ "$keep" -gt 0 ]; then find "$into" -maxdepth 1 -type d -name 'keystead-*Z' | sort -r | tail -n +$((keep + 1)) | while read -r old; do rm -rf -- "$old"; done; fi
echo "$into/$name"
grep -q '^SECRET_KEY=.' .env 2>/dev/null && echo "SECRET_KEY is set in .env and isn't part of the backup. Keep .env somewhere safe as well." >&2 || true
