-- Emergency stop: what an organisation has switched off for now. A layer of its own, so what was paused one by one stays as it was.
create table org_stops (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade,
  kind text not null check (kind in ('outside','agents','sending','people','project')), project_id uuid references projects on delete cascade,
  note text, started_by uuid default cur_user() references users on delete set null, started_at timestamptz not null default now(),
  check ((kind = 'project') = (project_id is not null))); select secure('org_stops');
create unique index org_stops_once on org_stops (org_id, kind, coalesce(project_id, org_id));
alter table org_security add column stop_by text not null default 'owners' check (stop_by in ('owners','admins'));

create or replace function org_gate(o uuid, u uuid) returns jsonb language plpgsql as $$
declare was text := current_setting('app.system', true); r jsonb; begin
  perform set_config('app.system', 'on', true);
  select jsonb_build_object('ip_ranges', coalesce(s.ip_ranges, '{}'), 'session_hours', s.session_hours, 'idle_minutes', s.idle_minutes, 'token_max_days', s.token_max_days,
    'tokens', coalesce(s.tokens, 'anyone'), 'links', coalesce(s.links, 'anyone'), 'guests', coalesce(s.guests, 'anyone'), 'exports', coalesce(s.exports, 'anyone'),
    'stops', array(select x.kind from org_stops x where x.org_id = o and x.kind <> 'project'),
    'sso', c.enabled is true, 'must_sso', c.enabled is true and m.role <> 'guest' and (c.required = 'everyone' or (c.required = 'domains' and exists (
      select 1 from org_domains d join users p on p.id = u where d.org_id = o and d.verified_at is not null and d.domain = lower(split_part(p.email, '@', 2))))))
  into r from (select 1) one left join org_security s on s.org_id = o left join sso_connections c on c.org_id = o left join memberships m on m.org_id = o and m.user_id = u;
  perform set_config('app.system', coalesce(was, ''), true); return r; end $$;

create function stops_on() returns boolean language sql stable as $$ select coalesce(current_setting('app.stops', true), '') = 'on' $$;
-- Nothing starts by itself or leaves the organisation: all of it, or one board of a project that is switched off. For the workers, which look across organisations.
create function org_held(o uuid, board uuid default null) returns boolean language plpgsql stable as $$ begin
  -- Where the project is out of sight already, its board is known by name.
  return coalesce(stops_on() and board = any(ids('app.stopped_boards')), false) or exists (select 1 from org_stops s where s.org_id = o and (s.kind = 'sending' or s.kind = 'project' and board is not null and exists (select 1 from projects p where p.id = s.project_id and p.board_id = board))); end $$;

-- ───────────── one project ─────────────
-- Called with every change of identity. Says what is off, and hides projects that are from everybody it isn't told to spare.
create function enter_stops(o uuid, spare boolean) returns text[] language plpgsql as $$
declare kinds text[]; pr uuid[]; begin
  perform set_config('app.stops', '', true), set_config('app.system', 'on', true);
  select coalesce(array_agg(distinct s.kind), '{}'), coalesce(array_agg(s.project_id) filter (where s.project_id is not null), '{}') into kinds, pr from org_stops s where s.org_id = o;
  if cardinality(pr) > 0 and not spare then
    perform set_config('app.stopped_projects', pr::text, true), set_config('app.stopped_boards', array(select board_id from projects where id = any(pr) and board_id is not null)::text, true), set_config('app.stops', 'on', true);
  end if;
  perform set_config('app.system', '', true); return kinds; end $$;

do $$ declare t text; begin
  -- Every table that names a project or a board. Hours somebody logged stay in their own week, or it would add up to something else.
  for t in select c.relname from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'project_id' and not a.attisdropped where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' and c.relname not in ('org_stops','time_entries') loop
    execute format('create policy stopped_project on %I as restrictive using (not (select stops_on()) or project_id is null or not project_id = any((select ids(''app.stopped_projects''))::uuid[]))', t); end loop;
  for t in select c.relname from pg_class c join pg_attribute a on a.attrelid = c.oid and a.attname = 'board_id' and not a.attisdropped where c.relnamespace = 'core'::regnamespace and c.relkind = 'r' and c.relname <> 'projects' loop
    execute format('create policy stopped_board on %I as restrictive using (not (select stops_on()) or board_id is null or not board_id = any((select ids(''app.stopped_boards''))::uuid[]))', t); end loop;
  foreach t in array array['document_lines','payments'] loop
    execute format('create policy stopped on %I as restrictive using (not (select stops_on()) or exists (select 1 from documents d where d.id = document_id))', t); end loop;
end $$;
create policy stopped on time_entries as restrictive using (not (select stops_on()) or project_id is null or not project_id = any((select ids('app.stopped_projects'))::uuid[]) or user_id = cur_user())
  with check (not (select stops_on()) or project_id is null or not project_id = any((select ids('app.stopped_projects'))::uuid[]));
create policy stopped on projects as restrictive using (not (select stops_on()) or not id = any((select ids('app.stopped_projects'))::uuid[]));
create policy stopped on boards as restrictive using (not (select stops_on()) or not id = any((select ids('app.stopped_boards'))::uuid[]));
create policy stopped on docs as restrictive using (not (select stops_on()) or object_id is null or not (object_id = any((select ids('app.stopped_projects'))::uuid[]) or object_id = any((select ids('app.stopped_boards'))::uuid[]))
  and (object_type is distinct from 'item' or exists (select 1 from items i where i.id = object_id)));

create or replace function board_access(b uuid) returns text language sql stable as $$
  select case
    when stops_on() and b = any(ids('app.stopped_boards')) then 'none'
    when cur_agent() is null then person_board_access(b)
    when current_setting('app.agent_work', true) = 'none' or agent_scoped() and not b = any(ids('app.agent_boards')) then 'none'
    when current_setting('app.agent_work', true) = 'view' then case person_board_access(b) when 'none' then 'none' else 'viewer' end
    else person_board_access(b) end $$;
-- What an agent set up stands still while all agents are off.
create or replace function agent_stopped(k text, o uuid) returns boolean language sql stable as $$
  select exists (select 1 from agent_marks m join agents a on a.id = m.agent_id where m.kind = k and m.object_id = o and (a.status <> 'active' or a.expires_at <= now() or a.deleted_at is not null
    or exists (select 1 from org_stops s where s.org_id = m.org_id and s.kind = 'agents')
    or k = 'share_link' and coalesce(a.rules->'acts'->>'share', 'no') = 'no')) $$;
