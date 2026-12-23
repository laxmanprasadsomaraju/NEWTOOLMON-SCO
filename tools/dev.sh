#!/bin/sh
# Runs the engine on :8080 and the web app on :3000. Needs a local Postgres with the role and database from apps/web/.env.example.
set -eu
cd "$(dirname "$0")/.."
export DATABASE_URL="${DATABASE_URL:-postgres://keystead:keystead@localhost/keystead}" OPEN_SIGNUP="${OPEN_SIGNUP:-true}" PUBLIC_URL="${PUBLIC_URL:-http://localhost:3000}"
[ -f apps/web/.env ] || cp apps/web/.env.example apps/web/.env
[ -d apps/web/node_modules ] || (cd apps/web && npm ci)
cargo run -p keystead-server & trap 'kill $! 2>/dev/null' EXIT INT TERM
cd apps/web && npm run dev
