-- Dashboards: who may look, change and share; who opened them; and the filters people keep.

-- What everyone who can see a dashboard may do with it. Until now they could all change it.
alter table dashboards add column everyone text not null default 'edit' check (everyone in ('view','edit'));
create table dashboard_shares (dashboard_id uuid not null references dashboards on delete cascade, user_id uuid references users on delete cascade, team_id uuid references teams on delete cascade,
  level text not null check (level in ('view','edit','share')), check (num_nonnulls(user_id, team_id) = 1)); select std('dashboard_shares');
create unique index on dashboard_shares (dashboard_id, user_id) where user_id is not null; create unique index on dashboard_shares (dashboard_id, team_id) where team_id is not null;

-- One row per person and day, so "who has opened it" stays small.
create table dashboard_opens (dashboard_id uuid not null references dashboards on delete cascade, user_id uuid not null references users on delete cascade, day date not null default org_today(), times int not null default 1, primary key (dashboard_id, user_id, day),
  org_id uuid not null default cur_org() references orgs on delete cascade, last_at timestamptz not null default now()); select secure('dashboard_opens');

-- Filters kept under a name. `starts`: what this person sees first.
create table filter_sets (dashboard_id uuid not null references dashboards on delete cascade, user_id uuid not null references users on delete cascade, name text not null, choices jsonb not null default '{}', shared boolean not null default false, starts boolean not null default false); select std('filter_sets');
create index on filter_sets (dashboard_id); create unique index on filter_sets (dashboard_id, user_id) where starts;

-- none | view | edit | share, like board_access. The most that applies wins; people who only view never get more.
create function dashboard_access(d uuid) returns text language sql stable as $$
  select case when current_setting('app.system', true) = 'on' then 'share' else coalesce((
    select (array['none','view','edit','share'])[case current_setting('app.role', true) when 'guest' then 1 when 'viewer' then least(l.rank, 2) else l.rank end]
    from dashboards x cross join lateral (select greatest(
      case when x.created_by = cur_user() then 4 when x.visibility = 'private' or not sees_workspace(x.workspace_id) then 1 when current_setting('app.role', true) in ('owner','admin') then 4 when x.everyone = 'edit' then 3 else 2 end,
      coalesce((select max(array_position(array['none','view','edit','share'], s.level)) from dashboard_shares s where s.dashboard_id = x.id and (s.user_id = cur_user() or s.team_id in (select m.team_id from team_members m where m.user_id = cur_user()))), 1)) as rank) l
    where x.id = d), 'none') end $$;
