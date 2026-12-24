#!/usr/bin/env bash
# Puts a backup made by deploy/backup.sh back. Replaces everything there is now.
# Usage: deploy/restore.sh <backup folder> [--yes]
set -euo pipefail
from=$(readlink -f "${1:?Usage: deploy/restore.sh <backup folder> [--yes]}")
cd "$(dirname "$(dirname "$(readlink -f "$0")")")"
[ -f "$from/keystead.dump" ] || { echo "$from isn't a backup" >&2; exit 1; }
(cd "$from" && sha256sum --quiet -c SHA256SUMS) || { echo "The backup is damaged; nothing was changed" >&2; exit 1; }
if [ "${2:-}" != --yes ]; then read -rp "This replaces all data on this server with $(basename "$from"). Type yes to go on: " a; [ "$a" = yes ] || exit 1; fi
dc() { docker compose "$@"; }
dc stop web api keycloak 2>/dev/null || dc stop web api
dc up -d --wait db
load() { # database, role
  # Next to the old one first: if the backup can't be read, what was there is still there.
  dc exec -T db psql -v ON_ERROR_STOP=1 -U postgres -d postgres -qc "drop database if exists $1_new" -c "create database $1_new owner $2"
  # As postgres, which may create the extension and write into protected tables; every object goes back to its owner.
  dc exec -T db pg_restore -U postgres --exit-on-error -d "$1_new" < "$from/$1.dump"
  dc exec -T db psql -v ON_ERROR_STOP=1 -U postgres -d postgres -qc "select pg_terminate_backend(pid) from pg_stat_activity where datname = '$1'" -c "drop database if exists $1" -c "alter database $1_new rename to $1" > /dev/null
}
load keystead keystead
if [ -f "$from/keycloak.dump" ] && [ "$(dc exec -T db psql -U postgres -Atc "select 1 from pg_roles where rolname = 'keycloak'")" = 1 ]; then load keycloak keycloak; fi
fill() { dc run --rm --no-deps -T --user 0 --entrypoint sh "$1" -c 'find /data -mindepth 1 -delete && tar -C /data -xpf -' < "$from/$2.tar"; }
fill api files; fill web media
echo "Restored. Start again with: docker compose up -d"
