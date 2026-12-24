-- Workflows with several steps, branches, waits and approvals; alerts; and how each person wants to be told.

-- ───────────── workflows ─────────────
-- A simple automation is one trigger and a flat list of actions and stays exactly that. A workflow keeps its published
-- definition in `flow`/`triggers` and what is being edited in `draft`.
alter table automations add column kind text not null default 'simple' check (kind in ('simple','workflow')),
  add column folder text,
  add column flow jsonb not null default '[]',                                  -- published steps, nested
  add column triggers jsonb not null default '[]',                              -- published triggers; any one starts it
  add column draft jsonb,                                                       -- {triggers, conditions, flow, settings}; null when nothing is unpublished
  add column settings jsonb not null default '{}',                              -- {"repeat": "always"|"one_at_a_time"|"once"}
  add column version int not null default 0,                                    -- 0: never published
  add column published_at timestamptz;
-- `id` is now the id of a step, so an action that names a record says `record_id`.
select set_config('app.system', 'on', true);
update automations set actions = (select jsonb_agg(case when a->>'type' in ('update_record','remind_invoice') and a ? 'id' then a - 'id' || jsonb_build_object('record_id', a->'id') else a end order by n) from jsonb_array_elements(actions) with ordinality x(a, n))
  where actions @? '$[*] ? ((@.type == "update_record" || @.type == "remind_invoice") && exists(@.id))';
select set_config('app.system', '', true);

-- Every published definition. A run keeps following the version it started with.
create table automation_versions (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade,
  automation_id uuid not null references automations on delete cascade, version int not null,
  triggers jsonb not null, conditions jsonb not null default '{}', flow jsonb not null, settings jsonb not null default '{}', note text,
  published_by uuid default cur_user() references users on delete set null, published_at timestamptz not null default now(), unique (automation_id, version));
select secure('automation_versions');

-- A run that lasts: `state` is what the steps know, `wake_at` when to look again, the lease who is on it.
-- status: running | waiting | ok | failed | stopped | cancelled | skipped
alter table automation_runs add column version int,
  add column object_type text, add column object_id uuid, add column title text,
  add column state jsonb not null default '{}',
  add column wake_at timestamptz, add column lease_until timestamptz, add column attempts int not null default 0,
  add column wait_for jsonb,                                                    -- set while events on the object can wake it
  add column depth int not null default 0, add column error text, add column finished_at timestamptz,
  add column retry_of bigint;
create index automation_runs_due on automation_runs (wake_at) where status in ('running','waiting') and wake_at is not null;
create index automation_runs_open on automation_runs (org_id, object_id) where status in ('running','waiting');
create index on automation_runs (org_id, id desc);

-- One row per step of a run. The unique path is what makes "never twice" a fact rather than an intention.
create table automation_run_steps (id bigserial primary key, org_id uuid not null default cur_org() references orgs on delete cascade,
  run_id bigint not null references automation_runs on delete cascade, path text not null, step_id text not null, type text not null,
  status text not null check (status in ('ok','failed','waiting','skipped')), summary text, detail jsonb not null default '{}',
  started_at timestamptz not null default now(), finished_at timestamptz, unique (run_id, path));
select secure('automation_run_steps');

-- Someone has to say yes. `rule` any: the first answer counts; all: everyone approves, and one refusal decides.
create table workflow_approvals (run_id bigint not null references automation_runs on delete cascade, step_path text not null,
  automation_id uuid not null references automations on delete cascade, title text not null, message text, object_type text, object_id uuid,
  rule text not null default 'any' check (rule in ('any','all')), status text not null default 'pending' check (status in ('pending','approved','declined','cancelled')),
  due_at timestamptz, remind_at timestamptz, escalated_at timestamptz, decided_at timestamptz, note text);
select std('workflow_approvals'); create unique index on workflow_approvals (run_id, step_path);
create table workflow_approvers (approval_id uuid not null references workflow_approvals on delete cascade, user_id uuid not null references users on delete cascade,
  org_id uuid not null default cur_org() references orgs on delete cascade, escalated boolean not null default false,
  decision text check (decision in ('approved','declined')), note text, decided_at timestamptz, primary key (approval_id, user_id));
select secure('workflow_approvers'); create index on workflow_approvers (org_id, user_id) where decision is null;

-- ───────────── alerts ─────────────
create table alerts (name text not null, kind text not null check (kind in ('change','threshold','summary')), enabled boolean not null default true,
  owner_id uuid not null default cur_user() references users on delete cascade,
  shared boolean not null default false, recipients jsonb not null default '[]',  -- people, teams and roles; empty means only the owner
  settings jsonb not null, channels jsonb not null default '{"inbox": true}', chat_url text, chat_format text not null default 'text' check (chat_format in ('text','json')),
  next_check_at timestamptz, last_checked_at timestamptz, last_sent_at timestamptz, sent int not null default 0, last_error text);
select std('alerts'); create index alerts_due on alerts (next_check_at) where enabled and deleted_at is null and next_check_at is not null;
create index alerts_change on alerts (org_id) where kind = 'change' and enabled and deleted_at is null;
-- What each person was already told. A row stays until the number has recovered, so nobody hears the same news twice.
-- `reader` is nobody's id for the chat channel, which is worked out separately with the owner's rights.
create table alert_states (alert_id uuid not null references alerts on delete cascade, reader uuid not null, key text not null,
  org_id uuid not null default cur_org() references orgs on delete cascade, value numeric, since timestamptz not null default now(), primary key (alert_id, reader, key));
select secure('alert_states');
alter table webhook_deliveries add column alert_id uuid references alerts on delete cascade;  -- the address is read, sealed, from the alert

-- ───────────── personal delivery ─────────────
alter table notifications add column source_type text, add column source_id uuid,  -- the automation or alert that said it
  add column count int not null default 1, add column earlier jsonb not null default '[]';  -- repeats folded into one line
create index notifications_open on notifications (user_id, object_id, kind) where read_at is null and archived_at is null;
create trigger notify_inbox_again after update of count on notifications for each row execute function notify_inbox();
-- Mail that waits: for the digest, for the end of quiet hours, or to be sent together with what follows.
create table notification_mail (id bigserial primary key, org_id uuid not null default cur_org() references orgs on delete cascade,
  user_id uuid not null references users on delete cascade, kind text not null, title text not null, body text, object_type text not null, object_id uuid not null,
  url text not null, source_type text, source_id uuid, digest boolean not null default false, due_at timestamptz not null, created_at timestamptz not null default now());
select secure('notification_mail'); create index on notification_mail (due_at); create index on notification_mail (user_id, due_at);
-- The address a mail program calls for one-click unsubscribing.
alter table email_outbox add column unsubscribe text;
