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

-- Links and outside mails show what others changed once whoever made them says so.
-- Who changed a page, and the last of its versions that is theirs. Kept apart from the versions, which are thinned out. A person or agent that is gone
-- stays in the list without a name; nobody can stand in for them.
create table report_authors (object_type text not null check (object_type in ('dashboard','saved_report')), object_id uuid not null, user_id uuid references users on delete set null, agent_id uuid, n int not null,
  org_id uuid not null default cur_org() references orgs on delete cascade, id uuid primary key default gen_random_uuid());
select secure('report_authors'); create index on report_authors (object_type, object_id);
-- `stood`: the version of each page (its id) that whoever made it stands by. `held`: the versions at which a part was held back first; null while nothing is.
alter table share_links add column stood jsonb not null default '{}', add column held jsonb;
alter table dashboard_schedules add column stood jsonb not null default '{}', add column held jsonb;
select set_config('app.system', 'on', true);
-- The first version of a page older than its history doesn't say who last changed it.
insert into report_authors (org_id, object_type, object_id, user_id, agent_id, n)
  select org_id, object_type, object_id, case when action = 'first' then null else created_by end,
    case when source = 'agent' then coalesce((select a.id from agents a where a.org_id = v.org_id and a.user_id = v.created_by and a.name = v.through order by a.created_at desc limit 1), '00000000-0000-0000-0000-000000000000'::uuid) end, max(n)
  from report_versions v where action <> 'moved' group by 1, 2, 3, 4, 5;
update share_links s set stood = jsonb_build_object(s.object_id, coalesce((select max(v.n) from report_versions v where v.object_type = s.object_type and v.object_id = s.object_id and v.created_at <= s.created_at), 0)) where s.object_type in ('dashboard','saved_report');
update dashboard_schedules s set stood = jsonb_build_object(s.dashboard_id, coalesce((select max(v.n) from report_versions v where v.object_type = 'dashboard' and v.object_id = s.dashboard_id and v.created_at <= s.created_at), 0));
select set_config('app.system', '', true);
