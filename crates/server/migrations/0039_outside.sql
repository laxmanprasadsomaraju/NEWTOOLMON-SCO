-- What a company keeps in other systems, described only: no data, no connection, no secrets. Words, rules, owners and
-- certificates about it are context notes like those about our own tables.
create table context_systems (key text not null check (key ~ '^[a-z][a-z0-9_]{0,59}$'), name text not null check (length(name) between 1 and 120), kind text not null default 'other', link text check (link ~ '^https?://'), description text check (length(description) <= 4000),
  -- Only for people who may change the data model.
  restricted boolean not null default false, origin text not null default 'person' check (origin in ('person','import','agent')), origin_name text);
select std('context_systems'); create unique index on context_systems (org_id, key) where deleted_at is null;
create table context_tables (system_id uuid not null references context_systems on delete cascade, key text not null check (key ~ '^[a-z][a-z0-9_]{0,59}$'), name text not null check (length(name) between 1 and 120), item_name text check (length(item_name) <= 120), description text check (length(description) <= 4000),
  fields jsonb not null default '[]' check (jsonb_typeof(fields) = 'array'), origin text not null default 'person' check (origin in ('person','import','agent')), origin_name text);
select std('context_tables'); create unique index on context_tables (org_id, system_id, key) where deleted_at is null;
-- How two tables belong together, one of them outside. `same`: a row on one side is the same thing as a row on the other.
create table context_links (from_ref text not null, to_ref text not null, name text not null check (length(name) between 1 and 120), same boolean not null default false, cardinality text not null default 'many_one' check (cardinality in ('one_one','one_many','many_one','many_many')),
  pairs jsonb not null default '[]' check (jsonb_typeof(pairs) = 'array'), description text check (length(description) <= 1000), origin text not null default 'person' check (origin in ('person','import','agent')), origin_name text);
select std('context_links'); create unique index on context_links (org_id, from_ref, to_ref, lower(name)) where deleted_at is null;
-- What a formula means may take as much room as any other description.
alter table formulas drop constraint formulas_description_check;
alter table formulas add constraint formulas_description_check check (length(description) <= 4000);
