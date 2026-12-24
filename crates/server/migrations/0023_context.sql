-- What people add to the catalogue. Everything else in it is worked out from what is there.
-- `about` names what a note is about: `org`, a table (`companies`, `board:<id>`, `type:<key>`), one of its fields
-- (`companies.kind`, `board:<id>.status`) or `metric:<key>`. Boards, columns, object types and metrics keep their own
-- description where people already edit it; the note then only holds who looks after it and who certified which text.
create table context_notes (about text not null default 'org',
  kind text not null check (kind in ('description','rule','caution','example','term')),
  title text, body text not null default '', synonyms text[] not null default '{}', query jsonb,
  owner_id uuid references users on delete set null,
  certified_by uuid references users on delete set null, certified_at timestamptz, certified_text text, certified_via text,
  origin text not null default 'person' check (origin in ('person','suggestion','import','agent')), origin_name text);
select std('context_notes');
create unique index context_one_description on context_notes (org_id, about) where kind = 'description' and deleted_at is null;
create index on context_notes (org_id, kind) where deleted_at is null;
create table context_history (note_id uuid references context_notes on delete cascade, about text not null, kind text not null,
  action text not null check (action in ('added','changed','removed','restored','certified','uncertified')),
  before jsonb, after jsonb, origin text not null default 'person', origin_name text);
select std('context_history'); create index on context_history (org_id, about, created_at desc);
-- The newest event says whether anything changed since something was measured.
create index events_newest on events (org_id, id desc);
