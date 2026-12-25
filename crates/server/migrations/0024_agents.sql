-- Agents: helpers that work on a person's behalf within limits of their own. Never more than the person may do.
create function cur_agent() returns uuid language sql stable as $$ select nullif(current_setting('app.agent', true), '')::uuid $$;

create table agents (user_id uuid not null references users on delete cascade, name text not null, description text, color text not null default '#5b5bd6', template text,
  rules jsonb not null default '{}', status text not null default 'active' check (status in ('active','paused','ended')), expires_at timestamptz,
  approver_id uuid references users on delete set null,             -- null: the person themselves
  last_used_at timestamptz);
select std('agents');
create index on agents (org_id, user_id);
alter table api_tokens add column agent_id uuid references agents on delete cascade;

-- What it asked for before doing it. `body` and `answer` are sealed and go when the matter is settled. Runs once, after a yes, with the rights that hold at that moment.
create table agent_requests (agent_id uuid not null references agents on delete cascade, user_id uuid not null references users on delete cascade, approver_id uuid references users on delete set null,
  method text not null, path text not null, body text, acts text[] not null default '{}', title text not null, preview jsonb not null default '[]', fingerprint text not null, repeats boolean not null default false,  -- repeats: a yes lets the agent make the call again, once
  status text not null default 'pending' check (status in ('pending','approved','running','done','failed','declined','withdrawn','expired')),
  decided_by uuid references users on delete set null, decided_at timestamptz, note text, answer_status int, answer text, finished_at timestamptz, expires_at timestamptz not null default now() + interval '7 days');
select std('agent_requests');
create unique index agent_requests_open on agent_requests (agent_id, fingerprint) where status in ('pending','approved');
create index on agent_requests (org_id, status, created_at desc);

create table agent_calls (id bigserial primary key, org_id uuid not null default cur_org() references orgs on delete cascade, agent_id uuid not null references agents on delete cascade,
  at timestamptz not null default now(), method text not null, path text not null, outcome text not null check (outcome in ('ok','failed','refused','asked')), status int not null, note text, ms int not null default 0,
  request_id uuid references agent_requests on delete set null);
select secure('agent_calls');
create index on agent_calls (agent_id, id desc); create index on agent_calls (at);
create table agent_days (org_id uuid not null default cur_org() references orgs on delete cascade, agent_id uuid not null references agents on delete cascade, day date not null, calls int not null default 0, changes int not null default 0, primary key (agent_id, day));
select secure('agent_days');

-- What an agent set up to act later, by kind and id. The agent's limits hold when it runs. `acts`: what somebody said yes to when it was made.
create table agent_marks (org_id uuid not null default cur_org() references orgs on delete cascade, kind text not null, object_id uuid not null, agent_id uuid not null references agents on delete cascade, acts text[] not null default '{}', primary key (kind, object_id));
select secure('agent_marks');
create index on agent_marks (agent_id);
create function agent_stopped(k text, o uuid) returns boolean language sql stable as $$
  select exists (select 1 from agent_marks m join agents a on a.id = m.agent_id where m.kind = k and m.object_id = o and (a.status <> 'active' or a.expires_at <= now() or a.deleted_at is not null
    or k = 'share_link' and coalesce(a.rules->'acts'->>'share', 'no') = 'no')) $$;  -- a link to the outside also closes when sharing was taken away

alter table events add column agent_id uuid default cur_agent() references agents on delete set null;
create index on events (agent_id, id desc) where agent_id is not null;
alter table updates add column agent_id uuid default cur_agent() references agents on delete set null;
-- What an agent sets up keeps the agent's limits until a person saves or publishes it themselves.
alter table automations add column agent_id uuid references agents on delete set null;
create function automation_author() returns trigger language plpgsql as $$ begin new.agent_id := cur_agent(); return new; end $$;
create trigger author before insert or update of run_as on automations for each row when (coalesce(current_setting('app.system', true), '') <> 'on') execute function automation_author();

-- ───────────── limits, per transaction ─────────────
create function agent_scoped() returns boolean language sql stable as $$ select coalesce(current_setting('app.agent_scope', true), '') = 'on' $$;
-- Worked out from what the person can see, before the limit itself is switched on.
create function enter_agent(agent uuid, work text, given_companies uuid[], given_projects uuid[], given_boards uuid[]) returns void language plpgsql as $$
declare pr uuid[]; co uuid[]; bd uuid[];
begin
  perform set_config('app.agent', agent::text, true), set_config('app.agent_work', work, true), set_config('app.agent_scope', '', true);
  if cardinality(given_companies) + cardinality(given_projects) + cardinality(given_boards) = 0 then return; end if;
  pr := array(select id from projects where id = any(given_projects) or company_id = any(given_companies));
  co := given_companies || array(select distinct company_id from projects where id = any(pr) and company_id is not null);
  bd := given_boards || array(select board_id from projects where id = any(pr) and board_id is not null);
  perform set_config('app.agent_clients', given_companies::text, true), set_config('app.agent_projects', pr::text, true), set_config('app.agent_companies', co::text, true), set_config('app.agent_boards', bd::text, true), set_config('app.agent_scope', 'on', true);
end $$;

-- A second set of limits beside `reach`: both have to agree, and here having made something is no way in.
create policy agent on companies as restrictive using (not (select agent_scoped()) or id = any((select ids('app.agent_companies'))::uuid[]));
create policy agent on contacts as restrictive using (not (select agent_scoped()) or company_id = any((select ids('app.agent_companies'))::uuid[]));
create policy agent on projects as restrictive using (not (select agent_scoped()) or id = any((select ids('app.agent_projects'))::uuid[]) or company_id = any((select ids('app.agent_clients'))::uuid[]));
create policy agent on deals as restrictive using (not (select agent_scoped()) or company_id = any((select ids('app.agent_clients'))::uuid[]));
create policy agent on activities as restrictive using (not (select agent_scoped()) or company_id = any((select ids('app.agent_clients'))::uuid[]) or (deal_id is not null and exists (select 1 from deals d where d.id = deal_id)));
create policy agent on rate_cards as restrictive using (not (select agent_scoped()) or company_id is null or company_id = any((select ids('app.agent_clients'))::uuid[]));
create policy agent on bookings as restrictive using (not (select agent_scoped()) or project_id = any((select ids('app.agent_projects'))::uuid[]));
create policy agent on expenses as restrictive using (not (select agent_scoped()) or project_id = any((select ids('app.agent_projects'))::uuid[]));
create policy agent on boards as restrictive using (not (select agent_scoped()) or id = any((select ids('app.agent_boards'))::uuid[]));
create policy agent on rooms as restrictive using (not (select agent_scoped()) or company_id = any((select ids('app.agent_clients'))::uuid[]) or (deal_id is not null and exists (select 1 from deals d where d.id = deal_id)));
do $$ declare t text; begin
  foreach t in array array['documents','retainers','time_entries','agreements','ledger_lines','work_ledger'] loop
    if (select relkind from pg_class where oid = ('core.' || t)::regclass) = 'r' then
      execute format('create policy agent on %I as restrictive using (not (select agent_scoped()) or project_id = any((select ids(''app.agent_projects''))::uuid[]) or company_id = any((select ids(''app.agent_clients''))::uuid[]))', t); end if;
  end loop;
  foreach t in array array['project_phases','project_members','portal_messages','risks'] loop
    execute format('create policy agent on %I as restrictive using (not (select agent_scoped()) or exists (select 1 from projects p where p.id = project_id))', t); end loop;
  foreach t in array array['document_lines','payments'] loop
    execute format('create policy agent on %I as restrictive using (not (select agent_scoped()) or exists (select 1 from documents d where d.id = document_id))', t); end loop;
  foreach t in array array['room_entries','room_events'] loop
    execute format('create policy agent on %I as restrictive using (not (select agent_scoped()) or exists (select 1 from rooms r where r.id = room_id))', t); end loop;
  foreach t in array array['items','groups','columns','views','forms','sprints','baselines'] loop
    execute format('create policy agent on %I as restrictive using (not (select agent_scoped()) or board_id = any((select ids(''app.agent_boards''))::uuid[]))', t); end loop;
end $$;
-- A page belongs to what it hangs on; one that hangs on nothing is outside every limit.
create policy agent on docs as restrictive using (not (select agent_scoped()) or object_id = any((select ids('app.agent_projects'))::uuid[]) or object_id = any((select ids('app.agent_companies'))::uuid[]) or object_id = any((select ids('app.agent_boards'))::uuid[])
  or (object_type = 'item' and exists (select 1 from items i where i.id = object_id)));

-- Definitions belong to nobody, but one made for a client, project or board outside the limits names it. Read with the person's rights,
-- or what is out of sight couldn't be recognised.
create function names_outside(t text) returns boolean language plpgsql stable as $$
declare out boolean; ids_ uuid[] := array(select distinct m[1]::uuid from regexp_matches(t, '([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})', 'g') m);
begin
  if cardinality(ids_) = 0 then return false; end if;
  perform set_config('app.agent_scope', '', true);
  out := exists (select 1 from companies where id = any(ids_) and not id = any(ids('app.agent_companies'))) or exists (select 1 from projects where id = any(ids_) and not id = any(ids('app.agent_projects')))
    or exists (select 1 from boards where id = any(ids_) and not id = any(ids('app.agent_boards'))) or exists (select 1 from deals where id = any(ids_) and (company_id is null or not company_id = any(ids('app.agent_clients'))))
    or exists (select 1 from contacts where id = any(ids_) and (company_id is null or not company_id = any(ids('app.agent_companies'))));
  perform set_config('app.agent_scope', 'on', true); return out;
end $$;
create policy agent on recurring_rules as restrictive using (not (select agent_scoped()) or not names_outside(template::text));
create policy agent on saved_reports as restrictive using (not (select agent_scoped()) or not names_outside(settings::text));
create policy agent on alerts as restrictive using (not (select agent_scoped()) or not names_outside(settings::text));
create policy agent on automations as restrictive using (not (select agent_scoped()) or not names_outside(concat_ws(' ', trigger, conditions, actions)));
create policy agent on metrics as restrictive using (not (select agent_scoped()) or not names_outside(filter::text));
create policy agent on filter_sets as restrictive using (not (select agent_scoped()) or not names_outside(choices::text));
create policy agent on widgets as restrictive using (not (select agent_scoped()) or not names_outside(settings::text));

alter function board_access(uuid) rename to person_board_access;
create function board_access(b uuid) returns text language sql stable as $$
  select case
    when cur_agent() is null then person_board_access(b)
    when current_setting('app.agent_work', true) = 'none' or agent_scoped() and not b = any(ids('app.agent_boards')) then 'none'
    when current_setting('app.agent_work', true) = 'view' then case person_board_access(b) when 'none' then 'none' else 'viewer' end
    else person_board_access(b) end $$;
