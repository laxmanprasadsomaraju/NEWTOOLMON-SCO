-- Bringing people on board. A plan is made once per role; a journey is one person going through one or several plans.
-- Whoever runs onboarding sees everything. Everybody else sees what they are part of; the policies below say so once, for every way of asking.
create function runs_onboarding() returns boolean language sql stable as $$
  select coalesce(current_setting('app.trusted', true), '') = 'on' or coalesce(current_setting('app.system', true), '') = 'on'
    or exists (select 1 from memberships m where m.org_id = cur_org() and m.user_id = cur_user() and m.active and (m.role in ('owner','admin') or 'onboarding:write' = any(m.grants || m.bundle_grants))) $$;
-- People who look after plans without running everything: managers, and whoever holds a right to onboarding.
create function reads_plans() returns boolean language sql stable as $$
  select runs_onboarding() or exists (select 1 from memberships m where m.org_id = cur_org() and m.user_id = cur_user() and m.active and (m.role = 'manager' or (m.grants || m.bundle_grants) && array['onboarding:read','onboarding:edit','onboarding:write'])) $$;

create table onboarding_plans (name text not null, description text, purpose text not null default 'onboarding' check (purpose in ('onboarding','new_role','project','leaving')), icon text,
  status text not null default 'draft' check (status in ('draft','live','archived')),
  -- Who it is suggested for: everybody, or people with these roles, levels or this kind of work.
  everybody boolean not null default false, job_role_ids uuid[] not null default '{}', job_level_ids uuid[] not null default '{}', freelancers boolean not null default false,
  owner_id uuid references users on delete set null,
  -- What is being written. `rev` counts saves, so that two people can't overwrite each other; `version` is the newest published one, 0 before the first.
  draft jsonb not null default '{"phases":[]}', rev int not null default 1, version int not null default 0, changed boolean not null default true, published_at timestamptz,
  steps_count int not null default 0, minutes int not null default 0, ready_key text);
select std('onboarding_plans'); create index on onboarding_plans using gin (job_role_ids);
-- Published versions never change.
create table onboarding_versions (plan_id uuid not null references onboarding_plans on delete cascade, version int not null, content jsonb not null, note text, unique (plan_id, version));
select std('onboarding_versions');

create table onboarding_journeys (user_id uuid references users on delete cascade,
  -- Somebody who is invited but hasn't an account yet: the journey begins by itself when this address joins.
  email text, name text not null,
  purpose text not null default 'onboarding' check (purpose in ('onboarding','new_role','project','leaving')), status text not null default 'active' check (status in ('waiting','active','paused','done','ended')),
  start_date date not null, finished_on date, ended_on date, why text, days int, on_time boolean,
  plan_ids uuid[] not null default '{}', versions jsonb not null default '{}', plan_id uuid references onboarding_plans on delete set null, plan_version int,
  job_role_id uuid references job_roles on delete set null, job_level_id uuid references job_levels on delete set null,
  buddy_id uuid references users on delete set null, manager_id uuid references users on delete set null, helper_ids uuid[] not null default '{}', note text,
  steps_total int not null default 0, steps_done int not null default 0, late_count int not null default 0, last_step_on date,
  check (user_id is not null or email is not null));
select std('onboarding_journeys'); create index on onboarding_journeys (user_id); create index on onboarding_journeys (buddy_id); create index on onboarding_journeys (manager_id); create index on onboarding_journeys using gin (helper_ids);
create index on onboarding_journeys using gin (plan_ids); create index on onboarding_journeys (org_id, status) where deleted_at is null; create index on onboarding_journeys (org_id, lower(email)) where status = 'waiting';

create table onboarding_steps (journey_id uuid not null references onboarding_journeys on delete cascade, user_id uuid references users on delete cascade, plan_id uuid references onboarding_plans on delete set null,
  -- The step of the plan this came from; the same in every version.
  step_key uuid, phase text not null, phase_day int not null default 0, phase_position int not null default 0, ordered boolean not null default false, position int not null default 0,
  kind text not null check (kind in ('read','watch','do','confirm','questions','upload','meet','sign')), title text not null, content jsonb not null default '{}', minutes int not null default 0, required boolean not null default true,
  who text not null default 'newcomer' check (who in ('newcomer','buddy','manager','person','role','team')), owner_ids uuid[] not null default '{}', approver text check (approver in ('buddy','manager')), approver_id uuid references users on delete set null,
  due_on date, due_set boolean not null default false,
  status text not null default 'open' check (status in ('open','check','done','skipped','dropped')), done_on date, done_at timestamptz, done_by uuid references users on delete set null, days_late int, why text, note text, tries int not null default 0,
  -- Which version of a document was read and confirmed: [{id, version, title}].
  confirmed jsonb not null default '[]', activity_id uuid references activities on delete set null, agreement_id uuid references agreements on delete set null, asked_again_at timestamptz, late_told_at timestamptz);
select std('onboarding_steps'); create index on onboarding_steps (journey_id); create index on onboarding_steps (plan_id, step_key); create index on onboarding_steps using gin (owner_ids) where status in ('open','check'); create index on onboarding_steps (approver_id) where status = 'check';
create index on onboarding_steps (agreement_id) where agreement_id is not null;

-- Answers to questions and surveys, apart from the steps because fewer people may read them.
create table onboarding_answers (step_id uuid not null references onboarding_steps on delete cascade, journey_id uuid not null references onboarding_journeys on delete cascade, user_id uuid references users on delete cascade, try int not null default 1, answers jsonb not null default '{}', points int, out_of int, passed boolean, survey boolean not null default false);
select std('onboarding_answers'); create index on onboarding_answers (step_id); create index on onboarding_answers (journey_id);
-- Questions that were answered and stay with the step for whoever comes next. A draft comes from an agent and is seen only by those who look after the plan.
create table onboarding_faq (plan_id uuid not null references onboarding_plans on delete cascade, step_key uuid, question text not null, answer text not null, source jsonb, update_id uuid references updates on delete set null, status text not null default 'kept' check (status in ('draft','kept')), answered_by uuid references users on delete set null);
select std('onboarding_faq'); create index on onboarding_faq (plan_id, step_key);
-- One summary a day per person, whoever sends it.
create table onboarding_told (org_id uuid not null default cur_org() references orgs on delete cascade, user_id uuid not null references users on delete cascade, day date not null, primary key (org_id, user_id, day)); select secure('onboarding_told');

create policy sees on onboarding_journeys as restrictive for select using ((select runs_onboarding()) or cur_user() in (user_id, buddy_id, manager_id, created_by) or cur_user() = any(helper_ids)
  or exists (select 1 from people_profiles p where p.user_id = onboarding_journeys.user_id and p.manager_id = cur_user() and p.deleted_at is null));
-- Buddy, manager and the person see the whole way; helpers only what they have to do themselves.
create policy sees on onboarding_steps as restrictive for select using ((select runs_onboarding()) or cur_user() = any(owner_ids) or approver_id = cur_user() or user_id = cur_user() or exists (select 1 from onboarding_journeys j where j.id = journey_id and (cur_user() in (j.buddy_id, j.manager_id, j.created_by)
  or exists (select 1 from people_profiles p where p.user_id = j.user_id and p.manager_id = cur_user() and p.deleted_at is null))));
create policy sees on onboarding_answers as restrictive for select using ((select runs_onboarding()) or user_id = cur_user() or exists (select 1 from onboarding_journeys j where j.id = journey_id and (j.manager_id = cur_user() or exists (select 1 from people_profiles p where p.user_id = j.user_id and p.manager_id = cur_user() and p.deleted_at is null))));
create policy sees on onboarding_plans as restrictive for select using ((select reads_plans()) or exists (select 1 from onboarding_journeys j where onboarding_plans.id = any(j.plan_ids)));
create policy sees on onboarding_versions as restrictive for select using ((select reads_plans()));
create policy sees on onboarding_faq as restrictive for select using ((select reads_plans()) or status = 'kept' and exists (select 1 from onboarding_journeys j where onboarding_faq.plan_id = any(j.plan_ids)));
