-- Every change to the data model: which type and field, what it was and became, and what it did to the values.
-- One row per field; rows of one request share `batch`.
create table schema_changes (type_key text not null, field_key text, action text not null, before jsonb, after jsonb, effect jsonb not null default '{}',
  source text not null default 'user', batch bigint not null default txid_current());
select std('schema_changes');
create index on schema_changes (org_id, type_key, created_at desc);
-- Lookups go back along a link column from many records at once.
create index on links (column_id, to_id) where deleted_at is null;
