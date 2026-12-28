-- Who was erased, until it is written down outside the database: ids and keyed hashes. A line that comes back with a backup says that the backup already knows.
create table erasures (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, at timestamptz not null default now(),
  keys text[] not null default '{}', dropped boolean not null default false, written_at timestamptz); select secure('erasures');
create index erasures_open on erasures (at) where written_at is null;

-- What was done to the whole server, by the scripts in deploy/ and by looking for updates. Belongs to no organisation.
create table server_runs (id bigserial primary key, kind text not null check (kind in ('backup','practice','update','look')), started_at timestamptz not null default now(), finished_at timestamptz,
  ok boolean, bytes bigint, version text, detail text);
create index server_runs_last on server_runs (kind, started_at desc);
alter table org_security add column look_for_updates boolean not null default false;

-- Tables that came between the emergency stop and here and name a project or a board: a stopped project hides them as well.
do $$ declare t record; begin
  for t in select c.relname n, a.attname k from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname in ('project_id','board_id') and not a.attisdropped where c.relnamespace = 'core'::regnamespace and c.relkind = 'r'
      and c.relname not in ('org_stops','time_entries','projects') and not exists (select 1 from pg_policy p where p.polrelid = c.oid and p.polname = case a.attname when 'project_id' then 'stopped_project' else 'stopped_board' end) loop
    execute format('create policy %I on %I as restrictive using (not (select stops_on()) or %I is null or not %I = any((select ids(%L))::uuid[]))', case t.k when 'project_id' then 'stopped_project' else 'stopped_board' end, t.n, t.k, t.k, case t.k when 'project_id' then 'app.stopped_projects' else 'app.stopped_boards' end); end loop; end $$;
