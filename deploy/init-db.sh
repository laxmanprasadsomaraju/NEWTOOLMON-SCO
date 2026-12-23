#!/bin/sh
# Row-level security does not apply to superusers, so the app gets its own ordinary role.
set -eu
psql -v ON_ERROR_STOP=1 -v pw="$APP_DB_PASSWORD" -U "$POSTGRES_USER" -d postgres <<'SQL'
create role keystead login nosuperuser nobypassrls password :'pw';
create database keystead owner keystead;
SQL
psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d keystead -c 'create extension if not exists pg_trgm'
