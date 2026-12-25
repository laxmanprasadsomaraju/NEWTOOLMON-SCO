-- Files made from dashboards and reports. The ones behind a link wait a few minutes for the person who asked, with the key kept as a hash only;
-- the ones that go with a mail have no key at all and leave with it.
create table export_files (user_id uuid not null references users on delete cascade default cur_user(), key_hash text, name text not null, mime text not null, body bytea not null check (length(body) <= 26214400), expires_at timestamptz not null, taken int not null default 0);
select std('export_files'); create index on export_files (expires_at); create index on export_files (org_id, user_id);

-- A dashboard mailed as a file. People inside get it with their own rights; addresses outside get what the person who set it up may see.
create table dashboard_schedules (dashboard_id uuid not null references dashboards on delete cascade, user_id uuid not null references users on delete cascade default cur_user(), every text not null check (every in ('day','week','month')),
  weekday int not null default 1 check (weekday between 0 and 6), month_day int not null default 1 check (month_day between 1 and 28), hour int not null default 7 check (hour between 0 and 23), format text not null default 'pdf' check (format in ('pdf','xlsx')),
  filters jsonb, recipients uuid[] not null default '{}', outside text[] not null default '{}', note text, enabled boolean not null default true, next_at timestamptz not null, last_at timestamptz, last_result text);
select std('dashboard_schedules'); create index on dashboard_schedules (org_id, dashboard_id); create index on dashboard_schedules (next_at) where enabled and deleted_at is null;
alter table saved_reports add column attach text not null default 'none' check (attach in ('none','pdf','xlsx'));

-- Readable addresses inside the app: /d/<name>. A name given up keeps leading to its page until another page of the organisation takes it.
create table addresses (object_type text not null check (object_type in ('dashboard','saved_report')), object_id uuid not null, name text not null check (name ~ '^[a-z0-9]+(-[a-z0-9]+)*$' and length(name) between 2 and 60), current boolean not null default true);
select std('addresses'); create unique index on addresses (org_id, name); create unique index on addresses (org_id, object_type, object_id) where current;

-- Web pages that may show what a public link leads to. None unless someone names them.
alter table share_links add column embed text[] not null default '{}';

-- What a dashboard or saved report was after each change.
create table report_versions (object_type text not null check (object_type in ('dashboard','saved_report')), object_id uuid not null, n int not null, source text not null default 'user', through text, action text not null default 'changed' check (action in ('first','created','changed','moved','restored')),
  words text[] not null default '{}', snapshot jsonb not null);
select std('report_versions'); create unique index on report_versions (object_type, object_id, n);
-- Who may open it, its schedule and its links are no part of this, so going back never opens anything again.
create function report_snapshot(kind text, o uuid) returns jsonb language sql stable as $$
  select case kind when 'dashboard' then (select jsonb_build_object('name', d.name, 'description', d.description, 'settings', d.settings,
      'widgets', coalesce((select jsonb_agg(jsonb_build_object('id', w.id, 'type', w.type, 'title', w.title, 'settings', w.settings, 'x', w.x, 'y', w.y, 'w', w.w, 'h', w.h) order by w.y, w.x, w.id) from widgets w where w.dashboard_id = d.id and w.deleted_at is null), '[]')) from dashboards d where d.id = o)
    else (select jsonb_build_object('name', r.name, 'description', r.description, 'type', r.type, 'settings', r.settings) from saved_reports r where r.id = o) end $$;
select set_config('app.system', 'on', true);
insert into report_versions (org_id, created_by, created_at, object_type, object_id, n, action, words, snapshot) select org_id, created_by, updated_at, 'dashboard', id, 1, 'first', '{As it was when history began}', report_snapshot('dashboard', id) from dashboards where deleted_at is null;
insert into report_versions (org_id, created_by, created_at, object_type, object_id, n, action, words, snapshot) select org_id, created_by, updated_at, 'saved_report', id, 1, 'first', '{As it was when history began}', report_snapshot('saved_report', id) from saved_reports where deleted_at is null;
select set_config('app.system', '', true);

-- Openings of saved reports and through links count like those of dashboards by people.
create table report_opens (object_type text not null check (object_type in ('dashboard','saved_report')), object_id uuid not null, user_id uuid references users on delete cascade, link_id uuid references share_links on delete cascade, source text not null default 'user' check (source in ('user','token','agent','link','embed')), through text,
  day date not null default org_today(), times int not null default 1, last_at timestamptz not null default now(), org_id uuid not null default cur_org() references orgs on delete cascade, id uuid primary key default gen_random_uuid());
select secure('report_opens'); create unique index on report_opens (object_type, object_id, day, source, coalesce(user_id, link_id), coalesce(through, '')); create index on report_opens (org_id, day);
insert into report_opens (org_id, object_type, object_id, user_id, day, times, last_at) select org_id, 'dashboard', dashboard_id, user_id, day, times, last_at from (select set_config('app.system', 'on', true)) on_, dashboard_opens;
select set_config('app.system', '', true);
drop table dashboard_opens;

-- Guests may pick from the organisation's chart colours too, so charts look the same to them.
create or replace function org_outside(o orgs) returns jsonb language sql stable as $$
  select jsonb_build_object('id', o.id, 'name', o.name, 'slug', o.slug, 'base_currency', o.base_currency, 'timezone', o.timezone, 'week_start', o.week_start, 'workdays', o.workdays, 'hours_per_day', o.hours_per_day,
    'require_2fa', o.require_2fa, 'time_locked_until', null, 'settings', jsonb_strip_nulls(jsonb_build_object('branding', o.settings->'branding', 'brand_palettes', o.settings->'brand_palettes'))) $$;
