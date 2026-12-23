#!/bin/sh
# Drops databases left behind by the test suite (names start with ks_test_).
U="${TEST_DATABASE_URL:-postgres://keystead:keystead@localhost/postgres}"
psql "$U" -Atc "select datname from pg_database where datname like 'ks\_test\_%'" | xargs -r -P4 -I{} psql "$U" -qc 'drop database if exists "{}"'
