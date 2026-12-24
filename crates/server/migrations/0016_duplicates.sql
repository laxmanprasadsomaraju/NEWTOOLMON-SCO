-- Finding records that describe the same thing, and merging them.

-- What an organisation changed about the rules in code; no row means the defaults.
create table duplicate_rules (org_id uuid not null default cur_org() references orgs on delete cascade, object_type text not null,
  enabled boolean not null default true, on_create text not null default 'warn' check (on_create in ('warn', 'block', 'off')), fields jsonb not null,
  updated_at timestamptz not null default now(), updated_by uuid default cur_user() references users on delete set null, primary key (org_id, object_type));
select secure('duplicate_rules');

-- One row per live record that can have a twin. The trigger below keeps it complete, so a scan only reads what changed.
create table duplicate_index (org_id uuid not null default cur_org() references orgs on delete cascade, object_type text not null, object_id uuid primary key,
  keyed boolean not null default false,          -- its keys are in duplicate_keys
  scanned_at timestamptz);                       -- null: compare it again
select secure('duplicate_index');
create index on duplicate_index (org_id, object_type) where scanned_at is null;
create index on duplicate_index (org_id, object_type, object_id);

-- Hashes of what a record can be found by, so no address or name is stored twice.
create table duplicate_keys (org_id uuid not null default cur_org() references orgs on delete cascade, object_type text not null, key bigint not null, object_id uuid not null,
  primary key (org_id, object_type, key, object_id));
select secure('duplicate_keys');
create index on duplicate_keys (object_id);

create table duplicate_pairs (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, object_type text not null,
  a uuid not null, b uuid not null, score int not null, level text not null, reasons jsonb not null default '[]',
  dismissed_at timestamptz, dismissed_by uuid references users on delete set null, created_at timestamptz not null default now(), check (a < b));
select secure('duplicate_pairs');
create unique index on duplicate_pairs (org_id, a, b);
create index on duplicate_pairs (b);
create index on duplicate_pairs (org_id, object_type, score desc) where dismissed_at is null;

-- A merged record is in the trash and its id leads to the one that was kept.
create table merges (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, object_type text not null,
  from_id uuid not null, into_id uuid not null, title text,
  moves jsonb not null default '[]',             -- what pointed at the merged record, for undo; emptied after 30 days
  before jsonb not null default '{}',            -- the kept record's values that the merge changed
  created_by uuid default cur_user() references users on delete set null, created_at timestamptz not null default now(), undone_at timestamptz, undone_by uuid references users on delete set null);
select secure('merges');
create unique index on merges (from_id) where undone_at is null;
create index on merges (into_id);
create index on merges (org_id, created_at);

create function duplicate_touch() returns trigger language plpgsql as $$ declare k uuid = case when tg_op = 'DELETE' then old.id else new.id end; begin
  -- The index row goes first: a scan locks it before it writes keys.
  if tg_op = 'DELETE' or new.deleted_at is not null then
    delete from duplicate_index where object_id = k;
    delete from duplicate_pairs where (a = k or b = k) and (tg_op = 'DELETE' or dismissed_at is null);
  else
    insert into duplicate_index (org_id, object_type, object_id) values (new.org_id, tg_table_name, k) on conflict (object_id) do update set keyed = false, scanned_at = null;
  end if;
  if tg_op <> 'INSERT' then delete from duplicate_keys where object_id = k; end if;
  return null; end $$;
do $$ declare t text; begin
  -- Migrations run without an organisation; the existing records of all of them are listed here.
  perform set_config('app.system', 'on', true);
  foreach t in array array['companies', 'contacts', 'products', 'deals', 'projects'] loop
    execute format('create trigger duplicates after insert or update or delete on %I for each row execute function duplicate_touch()', t);
    execute format('insert into duplicate_index (org_id, object_type, object_id) select org_id, %L, id from %I where deleted_at is null', t, t);
  end loop;
  perform set_config('app.system', '', true);
end $$;

-- The record an old id leads to now.
create function merged_into(i uuid) returns uuid language sql stable as $$
  with recursive p as (select into_id, 1 as n from merges where from_id = i and undone_at is null
    union all select m.into_id, n + 1 from p join merges m on m.from_id = p.into_id and m.undone_at is null where n < 50)
  select into_id from p order by n desc limit 1 $$;

-- That record and every one merged into it, for reading their history together.
create function with_merged(i uuid) returns uuid[] language sql stable as $$
  with recursive p as (select i as id, 1 as n union all select m.from_id, n + 1 from p join merges m on m.into_id = p.id and m.undone_at is null where n < 50)
  select array_agg(id) from p $$;

-- Swaps one id for another wherever it is a value of its own, and drops the repeat this can leave in a list.
create function merge_id(j jsonb, a text, b text) returns jsonb language plpgsql immutable as $$ begin
  case jsonb_typeof(j)
    when 'string' then return case when j #>> '{}' = a then to_jsonb(b) else j end;
    when 'array' then return (select coalesce(jsonb_agg(x order by n), '[]') from (select x, n, row_number() over (partition by x order by n) as r, x = to_jsonb(b) or x->>'id' = b as moved
        from (select merge_id(e, a, b) as x, n from jsonb_array_elements(j) with ordinality z(e, n)) y) w where r = 1 or not coalesce(moved, false));
    when 'object' then return (select coalesce(jsonb_object_agg(case when key = a then b else key end, merge_id(value, a, b) order by key = b), '{}') from jsonb_each(j));
    else return j;
  end case; end $$;

-- Client details as they were when an issued document's client was merged into another record.
alter table documents add column kept_company jsonb;
-- Another id for a record that already has one from the same source: importing it again only fills gaps.
alter table external_ids add column alias boolean not null default false;
