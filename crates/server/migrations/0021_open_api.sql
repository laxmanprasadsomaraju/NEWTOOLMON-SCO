-- The open API: requests that happen once, and loading and unloading at any size.

-- An answer kept for a day under the key its request came with. `answer` is sealed: it can hold a new token.
create table idempotency_keys (org_id uuid not null default cur_org() references orgs on delete cascade, user_id uuid not null default cur_user() references users on delete cascade,
  key text not null, request text not null, status int, answer text, created_at timestamptz not null default now(), primary key (org_id, user_id, key));
select secure('idempotency_keys');
create index on idempotency_keys (org_id, created_at);

-- One file on its way in. The file itself lies in the data directory; everything needed to go on after a restart is here.
create table bulk_jobs (target text not null, board_id uuid references boards on delete cascade, name text, format text not null, operation text not null default 'create' check (operation in ('create', 'update', 'upsert')),
  options jsonb not null default '{}',           -- source, match_on, mapping, date_order, decimal, create_missing, history, sheet
  status text not null default 'open' check (status in ('open', 'queued', 'running', 'done', 'failed', 'cancelled', 'undoing', 'undone')),
  bytes bigint not null default 0, read bigint not null default 0, -- received so far, and worked through
  seen bigint not null default 0,                -- rows read and dealt with; a restart goes on after them
  created int not null default 0, updated int not null default 0, unchanged int not null default 0, rejected int not null default 0,
  seed bigint not null default 0,                -- the first half of the ids of the records it makes, by which undoing finds them
  message text, claimed_at timestamptz, started_at timestamptz, finished_at timestamptz, seconds double precision not null default 0);
select std('bulk_jobs'); create index on bulk_jobs (status) where status in ('queued', 'running', 'undoing');

-- Rows that weren't taken, as they came, to correct and send again.
create table bulk_rejects (org_id uuid not null default cur_org() references orgs on delete cascade, job_id uuid not null references bulk_jobs on delete cascade, row_no bigint not null,
  field text, message text not null, data jsonb not null, primary key (job_id, row_no));
select secure('bulk_rejects');

-- A load announces itself once at the end. A notice per row would keep every open page busy with half a million of them.
create or replace function notify_event() returns trigger language plpgsql as $$
begin
  if current_setting('app.quiet', true) = 'on' then return new; end if;
  perform pg_notify('events', json_build_object('id',new.id,'org_id',new.org_id,'verb',new.verb,
  'object_type',new.object_type,'object_id',new.object_id,'board_id',new.board_id,'actor_id',new.actor_id)::text);
  return new; end $$;

-- Reading what changed since a moment, in order, however large the table has grown.
do $$ declare t text; begin
  foreach t in array array['companies', 'contacts', 'deals', 'projects', 'time_entries', 'documents', 'expenses', 'products'] loop execute format('create index on %I (org_id, updated_at, id)', t); end loop;
  create index on items (board_id, updated_at, id);
end $$;
-- The next place in a group, and records by the name someone writes.
create index on items (board_id, group_id, position) where parent_id is null;
do $$ declare t text; begin
  foreach t in array array['companies', 'contacts', 'deals', 'projects', 'products', 'items'] loop execute format('create index on %I using hash (name)', t); end loop;
  create index on contacts using hash (email); create index on companies using hash (email);
  create index on external_ids (org_id, external_id);
end $$;
