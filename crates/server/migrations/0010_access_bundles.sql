-- Bundles: named sets of rights given to people or whole teams. Rights add up across bundles.
-- Reach: which clients' records a person works with. Row security applies it, so lists, reports, exports, search and
-- agents all obey the same limit without each having to remember it.
create table access_bundles (name text not null, description text, color text not null default '#5b5bd6', grants text[] not null default '{}',
  reach text check (reach in ('assigned','team','all')),            -- null: this bundle says nothing about reach
  company_ids uuid[] not null default '{}', project_ids uuid[] not null default '{}');
select std('access_bundles');
create unique index access_bundles_name on access_bundles (org_id, lower(name)) where deleted_at is null;
create table bundle_holders (org_id uuid not null default cur_org() references orgs on delete cascade, bundle_id uuid not null references access_bundles on delete cascade,
  user_id uuid references users on delete cascade, team_id uuid references teams on delete cascade, created_at timestamptz not null default now(),
  check (num_nonnulls(user_id, team_id) = 1), unique nulls not distinct (bundle_id, user_id, team_id));
select secure('bundle_holders');
create index on bundle_holders (user_id); create index on bundle_holders (team_id);

alter table memberships drop constraint memberships_role_check;
alter table memberships add check (role in ('owner','admin','manager','member','viewer','custom','guest')),
  -- Worked out from bundles by refresh_access(), so that signing in costs no extra lookups.
  add column bundle_grants text[] not null default '{}', add column reach text not null default 'all' check (reach in ('assigned','team','all')),
  add column reach_companies uuid[] not null default '{}', add column reach_projects uuid[] not null default '{}';
alter table orgs add column default_reach text not null default 'all' check (default_reach in ('assigned','team','all'));
alter table invites add column bundle_ids uuid[] not null default '{}';

create function refresh_access(o uuid) returns void language sql as $$
  with held as (
    select distinct m.user_id, b.id, b.grants, b.reach, b.company_ids, b.project_ids
    from memberships m join bundle_holders h on h.org_id = m.org_id
      and (h.user_id = m.user_id or exists (select 1 from team_members tm join teams t on t.id = tm.team_id and t.deleted_at is null where tm.team_id = h.team_id and tm.user_id = m.user_id))
      join access_bundles b on b.id = h.bundle_id and b.deleted_at is null
    where m.org_id = o),
  worked as (
    select m.user_id,
      array(select distinct g from held h, unnest(h.grants) g where h.user_id = m.user_id order by g) as grants,
      -- The widest reach wins, as rights do. Nobody with a bundle that sets it: the organisation's default.
      case when m.role in ('owner','admin') then 'all' else coalesce((select (array['assigned','team','all'])[max(array_position(array['assigned','team','all'], h.reach))] from held h where h.user_id = m.user_id), org.default_reach) end as reach,
      array(select distinct c from held h, unnest(h.company_ids) c where h.user_id = m.user_id order by c) as companies,
      array(select distinct p from held h, unnest(h.project_ids) p where h.user_id = m.user_id order by p) as projects
    from memberships m join orgs org on org.id = m.org_id where m.org_id = o)
  update memberships m set bundle_grants = w.grants, reach = w.reach, reach_companies = w.companies, reach_projects = w.projects
  from worked w where m.org_id = o and m.user_id = w.user_id
    and (m.bundle_grants, m.reach, m.reach_companies, m.reach_projects) is distinct from (w.grants, w.reach, w.companies, w.projects) $$;

create function access_changed() returns trigger language plpgsql as $$
begin perform refresh_access(coalesce(cur_org(), case when tg_op <> 'DELETE' then new.org_id else old.org_id end)); return null; end $$;
create trigger access_changed after insert or update or delete on access_bundles for each row execute function access_changed();
create trigger access_changed after insert or update or delete on bundle_holders for each row execute function access_changed();
create trigger access_changed after insert or update or delete on team_members for each row execute function access_changed();
create trigger access_changed after update of deleted_at on teams for each row execute function access_changed();
create trigger access_changed after insert or update of role on memberships for each row execute function access_changed();
create function default_reach_changed() returns trigger language plpgsql as $$ begin perform refresh_access(new.id); return null; end $$;
create trigger access_changed after update of default_reach on orgs for each row when (old.default_reach is distinct from new.default_reach) execute function default_reach_changed();

-- ───────────── reach, per transaction ─────────────
-- Worked out once when the transaction takes on an identity, then read by the policies below.
--   app.companies  records of the company itself and its contacts    app.clients   everything about the client
--   app.projects   projects and what hangs off them                  app.closed    boards of projects out of reach
create function ids(setting text) returns uuid[] language sql stable as $$ select coalesce(nullif(current_setting(setting, true), ''), '{}')::uuid[] $$;
create function limited() returns boolean language sql stable as $$ select coalesce(current_setting('app.reach', true), '') = 'some' $$;
create function enter_reach(kind text, given_companies uuid[], given_projects uuid[]) returns void language plpgsql as $$
declare us uuid[]; cl uuid[]; pr uuid[]; co uuid[]; bd uuid[];
begin
  perform set_config('app.reach', '', true);
  if kind = 'all' then return; end if;
  us := array[cur_user()];
  if kind = 'team' then us := us || array(select b.user_id from team_members a join teams t on t.id = a.team_id and t.deleted_at is null join team_members b on b.team_id = a.team_id where a.user_id = cur_user()); end if;
  cl := array(select id from companies where owner_id = any(us) or created_by = any(us) or id = any(given_companies));
  pr := array(select p.id from projects p where p.manager_id = any(us) or p.created_by = any(us) or p.company_id = any(cl) or p.id = any(given_projects)
    or exists (select 1 from project_members m where m.project_id = p.id and m.user_id = any(us) and m.deleted_at is null)
    or exists (select 1 from bookings b where b.project_id = p.id and b.user_id = any(us) and b.deleted_at is null));
  co := cl || array(select distinct company_id from projects where id = any(pr) and company_id is not null) || array(select distinct company_id from deals where owner_id = any(us) and company_id is not null);
  bd := array(select board_id from projects where board_id is not null and deleted_at is null and not id = any(pr) except select board_id from projects where id = any(pr));
  perform set_config('app.clients', cl::text, true), set_config('app.projects', pr::text, true), set_config('app.companies', co::text, true), set_config('app.closed', bd::text, true), set_config('app.reach', 'some', true);
end $$;

-- The bracketed selects run once per statement, so people with full reach pay next to nothing.
create policy reach on companies as restrictive using (not (select limited()) or id = any((select ids('app.companies'))::uuid[]) or created_by = cur_user());
create policy reach on contacts as restrictive using (not (select limited()) or company_id = any((select ids('app.companies'))::uuid[]) or created_by = cur_user());
create policy reach on projects as restrictive using (not (select limited()) or id = any((select ids('app.projects'))::uuid[]) or created_by = cur_user());
create policy reach on deals as restrictive using (not (select limited()) or company_id = any((select ids('app.clients'))::uuid[]) or owner_id = cur_user() or created_by = cur_user());
create policy reach on activities as restrictive using (not (select limited()) or company_id = any((select ids('app.clients'))::uuid[]) or created_by = cur_user() or (deal_id is not null and exists (select 1 from deals d where d.id = deal_id)));
create policy reach on documents as restrictive using (not (select limited()) or project_id = any((select ids('app.projects'))::uuid[]) or company_id = any((select ids('app.clients'))::uuid[]) or owner_id = cur_user() or created_by = cur_user());
create policy reach on retainers as restrictive using (not (select limited()) or project_id = any((select ids('app.projects'))::uuid[]) or company_id = any((select ids('app.clients'))::uuid[]) or created_by = cur_user());
create policy reach on rate_cards as restrictive using (not (select limited()) or company_id is null or company_id = any((select ids('app.clients'))::uuid[]));
create policy reach on expenses as restrictive using (not (select limited()) or project_id = any((select ids('app.projects'))::uuid[]) or user_id = cur_user() or created_by = cur_user());
create policy reach on time_entries as restrictive using (not (select limited()) or project_id = any((select ids('app.projects'))::uuid[]) or company_id = any((select ids('app.clients'))::uuid[]) or user_id = cur_user() or created_by = cur_user());
create policy reach on bookings as restrictive using (not (select limited()) or project_id = any((select ids('app.projects'))::uuid[]) or user_id = cur_user() or created_by = cur_user());
-- What belongs to a project or a document is exactly as reachable as its parent.
create policy reach on project_phases as restrictive using (not (select limited()) or exists (select 1 from projects p where p.id = project_id));
create policy reach on project_members as restrictive using (not (select limited()) or exists (select 1 from projects p where p.id = project_id));
create policy reach on risks as restrictive using (not (select limited()) or project_id is null or exists (select 1 from projects p where p.id = project_id));
create policy reach on document_lines as restrictive using (not (select limited()) or exists (select 1 from documents d where d.id = document_id));
create policy reach on payments as restrictive using (not (select limited()) or exists (select 1 from documents d where d.id = document_id));

create or replace function board_access(b uuid) returns text language sql stable as $$
  select case
    when current_setting('app.system', true) = 'on' then 'owner'
    when current_setting('app.trusted', true) = 'on' then case when exists (select 1 from boards where id = b) then 'owner' else 'none' end
    else coalesce((
      select case
        when bo.created_by = cur_user() then 'owner'
        when bm.access is not null then case when current_setting('app.role', true) = 'viewer' then 'viewer' else bm.access end
        when current_setting('app.role', true) = 'guest' or bo.visibility <> 'main' then 'none'
        -- The board of a project out of reach, unless they were added to the board by name.
        when bo.id = any(ids('app.closed')) and limited() then 'none'
        when w.visibility = 'closed' and wm.user_id is null and w.created_by is distinct from cur_user() then 'none'
        when current_setting('app.role', true) in ('owner','admin') or wm.access = 'owner' then 'owner'
        when current_setting('app.role', true) = 'viewer' or wm.access = 'viewer' or bo.permissions = 'view' then 'viewer'
        else 'editor' end
      from boards bo join workspaces w on w.id = bo.workspace_id
      left join board_members bm on bm.board_id = bo.id and bm.user_id = cur_user()
      left join workspace_members wm on wm.workspace_id = w.id and wm.user_id = cur_user()
      where bo.id = b), 'none') end $$;
