-- Who was erased, until it is written down outside the database: ids and keyed hashes. A line that comes back with a backup says that the backup already knows.
create table erasures (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, at timestamptz not null default now(),
  keys text[] not null default '{}', dropped boolean not null default false, written_at timestamptz); select secure('erasures');
create index erasures_open on erasures (at) where written_at is null;

-- What was done to the whole server, by the scripts in deploy/ and by looking for updates. Belongs to no organisation.
create table server_runs (id bigserial primary key, kind text not null check (kind in ('backup','practice','update','look')), started_at timestamptz not null default now(), finished_at timestamptz,
  ok boolean, bytes bigint, version text, detail text);
create index server_runs_last on server_runs (kind, started_at desc);
alter table org_security add column look_for_updates boolean not null default false;
