#!/usr/bin/env bash
# Brings this server to a newer version: builds it, makes a backup, starts it, looks whether it works, and goes back by itself if it doesn't.
# Usage: deploy/update.sh [version]   e.g. deploy/update.sh v0.2.0. Without one: the newest release, or the newest state of the branch where there are no releases.
# WAIT=300 is how many seconds the new version gets to become ready; the database is brought up to date in that time.
set -euo pipefail
cd "$(dirname "$(dirname "$(readlink -f "$0")")")"
. deploy/record.sh
dc() { docker compose "$@"; }
version() { sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml; }
ready() { # what to ask, from inside the engine's container
  local until=$((SECONDS + ${WAIT:-300}))
  while [ "$SECONDS" -lt "$until" ]; do if dc exec -T api curl -fsS -o /dev/null --max-time 10 "$1" 2> /dev/null; then return 0; fi; sleep "${PAUSE:-3}"; done
  return 1
}
keep_image() { local c; c=$(dc ps -aq "$1" | head -n 1); [ -n "$c" ] || { echo "$1 has never run here. Start with docker compose up -d first." >&2; exit 1; }; docker tag "$(docker inspect -f '{{.Image}}' "$c")" "keystead-previous:$1"; docker inspect -f '{{.Config.Image}}' "$c"; }
code_back() { if [ -n "$branch" ]; then git checkout -q "$branch" && git reset -q --keep "$old"; else git checkout -q --detach "$old"; fi; }
go_back() { # why
  echo "$1 Going back to $was." >&2; trap 'echo "Going back did not work either. The backup from just before is $backup: put it back with deploy/restore.sh $backup" >&2' ERR
  dc logs --tail 40 api >&2 || true
  dc stop web api; code_back; docker tag keystead-previous:api "$api_name"; docker tag keystead-previous:web "$web_name"
  deploy/restore.sh "$backup" --yes >&2; dc up -d --no-build
  record update "$started" false "" "$was" "$1 Back on $was, as it was before."
  echo "Back on $was, as it was before the update. The backup stays in $backup." >&2; exit 1
}
# A function, so that the script can replace itself while it runs.
main() {
  [ -z "$(git status --porcelain --untracked-files=no)" ] || { echo "Files here were changed by hand. Put them back or commit them first: git status" >&2; exit 1; }
  started=$(date -u +%FT%TZ); old=$(git rev-parse HEAD); branch=$(git symbolic-ref -q --short HEAD || true); was=$(version); backup=""
  git fetch -q --tags
  local to=${1:-$(git tag -l 'v[0-9]*' --sort=-v:refname | grep -v -- - | head -n 1)}
  if [ -z "$to" ]; then [ -n "$branch" ] || { echo "Say which version" >&2; exit 1; }; to='@{upstream}'; fi
  local new; new=$(git rev-parse -q --verify "$to^{commit}") || { echo "There is no version $to" >&2; exit 1; }
  if [ -z "${1:-}" ] && git merge-base --is-ancestor "$new" "$old"; then echo "$was is the newest there is"; exit 0; fi
  git merge-base --is-ancestor "$old" "$new" || { echo "$to is older than what runs here, or has gone another way. To go back, put a backup from then back." >&2; exit 1; }
  api_name=$(keep_image api); web_name=$(keep_image web)
  # On a branch it stays on the branch; otherwise at that very version.
  if [ -n "$branch" ]; then git merge -q --ff-only "$new"; else git checkout -q --detach "$new"; fi
  local now; now=$(version); echo "From $was to $now"
  # People go on working while this runs.
  dc build api web || { code_back; docker tag keystead-previous:api "$api_name"; docker tag keystead-previous:web "$web_name"; record update "$started" false "" "$was" "$now could not be built. Nothing was changed."; echo "It could not be built. Nothing was changed." >&2; exit 1; }
  # Nobody writes anything any more from here on, so the backup has everything.
  dc stop web api
  # Open, because going back has to work by itself, without the private key.
  backup=$(BACKUP_KEY= deploy/backup.sh "${BACKUPS:-backups}") || { code_back; docker tag keystead-previous:api "$api_name"; docker tag keystead-previous:web "$web_name"; dc up -d --no-build; echo "There was no backup, so nothing was updated. $was runs again." >&2; exit 1; }
  # The engine first, and only when it is ready the pages through which people come in.
  dc up -d --no-build --no-deps api || go_back "$now did not start."
  ready http://127.0.0.1:8080/api/v1/ready || go_back "$now did not become ready."
  dc up -d --no-build --no-deps web || go_back "The pages of $now did not start."
  ready http://web:3000/login || go_back "The pages of $now did not open."
  record update "$started" true "" "$now" "From $was to $now"
  echo "$now runs. The backup from just before is $backup."
}
main "$@"; exit
