#!/bin/sh
# Gives the optional sign-in server a role and a database of its own. Safe to run at every start; it also carries over a changed password.
set -eu
[ -n "$KEYCLOAK_DB_PASSWORD" ] || { echo "Set KEYCLOAK_DB_PASSWORD in .env" >&2; exit 1; }
psql -v ON_ERROR_STOP=1 -v pw="$KEYCLOAK_DB_PASSWORD" -h db -U postgres -d postgres <<'SQL'
select 'create role keycloak login nosuperuser nobypassrls' where not exists (select 1 from pg_roles where rolname = 'keycloak') \gexec
alter role keycloak password :'pw';
select 'create database keycloak owner keycloak' where not exists (select 1 from pg_database where datname = 'keycloak') \gexec
revoke connect on database keystead from public;
grant connect on database keystead to keystead;
SQL
