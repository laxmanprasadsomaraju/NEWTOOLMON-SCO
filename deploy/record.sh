# Used by the other scripts here: writes down in the database what was done, so that owners see it under Settings → Backups and updates.
# record <backup|practice|update> <started, as `date -u +%FT%TZ`> <true|false> <bytes or ''> <version or ''> <what to say> [finished, now if left out]
record() {
  docker compose exec -T db psql -q -v ON_ERROR_STOP=1 -U postgres -d keystead -v kind="$1" -v started="$2" -v ok="$3" -v bytes="$4" -v version="$5" -v detail="$6" -v finished="${7:-now}" > /dev/null 2>&1 <<'SQL' || echo "This couldn't be noted in the database, so the app doesn't show it." >&2
insert into core.server_runs (kind, started_at, finished_at, ok, bytes, version, detail) values (:'kind', :'started', :'finished', :'ok', nullif(:'bytes', '')::bigint, nullif(:'version', ''), nullif(:'detail', ''));
delete from core.server_runs where kind = :'kind' and started_at < now() - interval '400 days';
SQL
}
# The containers run with no special rights. Copying what belongs to another user takes these three, for that one step.
reads="--cap-add DAC_OVERRIDE --cap-add CHOWN --cap-add FOWNER"
