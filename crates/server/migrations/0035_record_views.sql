-- How people laid out the records behind a figure, per table: the last way a person kept, and one for everybody (without a person).
-- New reports and widgets start with it; what a report keeps is in its own settings.
create table record_views (user_id uuid references users on delete cascade, source text not null check (length(source) <= 120), view jsonb not null);
select std('record_views'); create unique index on record_views (org_id, source, coalesce(user_id, '00000000-0000-0000-0000-000000000000'));
