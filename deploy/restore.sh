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
trap 'echo "The restore stopped before it was finished. Fix what is said above and run it again. Without a line that says a database was replaced, nothing was changed." >&2' ERR
dc stop web api keycloak 2>/dev/null || dc stop web api
dc up -d --wait db
set -E
load() { # database, role
  # Next to the old one first: if the backup can't be read, what was there is still there.
  dc exec -T db psql -v ON_ERROR_STOP=1 -U postgres -d postgres -qc "set client_min_messages = warning" -c "drop database if exists $1_new" -c "create database $1_new owner $2"
  # As postgres, which may create the extension and write into protected tables; every object goes back to its owner.
  dc exec -T db pg_restore -U postgres --exit-on-error -d "$1_new" < "$from/$1.dump"
  dc exec -T db psql -v ON_ERROR_STOP=1 -U postgres -d postgres -qc "select pg_terminate_backend(pid) from pg_stat_activity where datname = '$1'" -c "drop database if exists $1" -c "alter database $1_new rename to $1" > /dev/null
  echo "Database $1 replaced"
}
load keystead keystead
again="docker compose up -d"
if [ -f "$from/keycloak.dump" ]; then
  # On a new machine its role and database come first.
  if dc --profile sso run --rm -T keycloak-db > /dev/null; then load keycloak keycloak; again="docker compose --profile sso up -d"
  else echo "The sign-in server's data was NOT restored: set the KEYCLOAK_ values in .env and run this again." >&2; fi
fi
fill() { dc run --rm --no-deps -T --user 0 --entrypoint sh "$1" -c 'find /data -mindepth 1 -delete && tar -C /data -xpf -' < "$from/$2.tar"; }
fill api files; fill web media
echo "Restored. Start again with: $again"
