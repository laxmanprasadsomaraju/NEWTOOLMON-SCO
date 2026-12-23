-- Reports people build and keep. Everyone who opens one, or gets it by email, sees it computed with their own rights.
create table saved_reports (name text not null, description text, type text not null default 'bar', settings jsonb not null default '{}',
  visibility text not null default 'private' check (visibility in ('main','private')),
  every text not null default 'never' check (every in ('never','day','week','month')), recipients uuid[] not null default '{}', next_send date);
select std('saved_reports');
create index on saved_reports (next_send) where every <> 'never' and deleted_at is null;
