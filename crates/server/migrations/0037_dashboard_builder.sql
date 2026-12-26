-- Folders for dashboards and reports, and the same choice of who may do what for reports as dashboards have.

-- Everyone may look, change, or also share. Reports people already share stay open to changes, as they were.
alter table dashboards drop constraint dashboards_everyone_check, add constraint dashboards_everyone_check check (everyone in ('view','edit','share'));
alter table saved_reports add column everyone text not null default 'edit' check (everyone in ('view','edit','share'));

-- A tree of folders. Only the topmost one says who may see it: everything inside follows it.
create table report_folders (name text not null check (length(name) between 1 and 120), parent_id uuid, visibility text not null default 'private' check (visibility in ('main','private')),
  everyone text not null default 'view' check (everyone in ('view','edit','share'))); select std('report_folders');
alter table report_folders add foreign key (parent_id) references report_folders on delete cascade, add check (parent_id <> id); create index on report_folders (parent_id);
-- What lies in a folder. The same report can lie in somebody's own folder and in a shared one. A folder shows it only to those who may open it anyway.
create table report_folder_items (folder_id uuid not null references report_folders on delete cascade, object_type text not null check (object_type in ('dashboard','saved_report')), object_id uuid not null,
  org_id uuid not null default cur_org() references orgs on delete cascade, created_by uuid default cur_user() references users on delete set null, created_at timestamptz not null default now(), primary key (folder_id, object_type, object_id));
select secure('report_folder_items'); create index on report_folder_items (object_type, object_id);
-- Named people and teams, for reports and for folders. Dashboards keep theirs in dashboard_shares.
create table report_shares (object_type text not null check (object_type in ('saved_report','folder')), object_id uuid not null, user_id uuid references users on delete cascade, team_id uuid references teams on delete cascade,
  level text not null check (level in ('view','edit','share')), check (num_nonnulls(user_id, team_id) = 1)); select std('report_shares');
create unique index on report_shares (object_type, object_id, user_id) where user_id is not null; create unique index on report_shares (object_type, object_id, team_id) where team_id is not null;

-- none | view | edit | share for whoever asks. The most that applies wins; people who only view never get more, guests nothing.
create function page_level(owner uuid, visibility text, everyone text, given int) returns text language sql stable as $$
  select case when current_setting('app.system', true) = 'on' then 'share' else (array['none','view','edit','share'])[case current_setting('app.role', true) when 'guest' then 1 when 'viewer' then least(l.rank, 2) else l.rank end] end
  from (select greatest(case when owner = cur_user() then 4 when visibility = 'private' then 1 when current_setting('app.role', true) in ('owner','admin') then 4 else array_position(array['none','view','edit','share'], everyone) end, coalesce(given, 1)) as rank) l $$;
create function report_access(r uuid) returns text language sql stable as $$
  select coalesce((select page_level(x.created_by, x.visibility, x.everyone, (select max(array_position(array['none','view','edit','share'], s.level)) from report_shares s where s.object_type = 'saved_report' and s.object_id = x.id and s.deleted_at is null and (s.user_id = cur_user() or s.team_id in (select m.team_id from team_members m where m.user_id = cur_user()))))
    from saved_reports x where x.id = r), 'none') $$;
create function folder_access(f uuid) returns text language sql stable as $$
  with recursive up as (select id, parent_id, 0 as deep from report_folders where id = f union all select p.id, p.parent_id, up.deep + 1 from report_folders p join up on p.id = up.parent_id where up.deep < 20)
  select coalesce((select page_level(x.created_by, x.visibility, x.everyone, (select max(array_position(array['none','view','edit','share'], s.level)) from report_shares s where s.object_type = 'folder' and s.object_id = x.id and s.deleted_at is null and (s.user_id = cur_user() or s.team_id in (select m.team_id from team_members m where m.user_id = cur_user()))))
    from report_folders x join up on up.id = x.id where x.parent_id is null), 'none') $$;
create or replace function dashboard_access(d uuid) returns text language sql stable as $$
  select coalesce((select page_level(x.created_by, case when sees_workspace(x.workspace_id) then x.visibility else 'private' end, x.everyone, (select max(array_position(array['none','view','edit','share'], s.level)) from dashboard_shares s where s.dashboard_id = x.id and (s.user_id = cur_user() or s.team_id in (select m.team_id from team_members m where m.user_id = cur_user()))))
    from dashboards x where x.id = d), 'none') $$;
