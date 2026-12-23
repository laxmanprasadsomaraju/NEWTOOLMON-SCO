-- Keystead core schema. Rust owns every table here; Payload owns the separate `payload` schema.
-- Conventions: identity tables are global; every other table is made tenant-scoped by std().
create extension if not exists pg_trgm;

create function touch() returns trigger language plpgsql as $$
begin new.updated_at = now(); return new; end $$;

create function cur_org() returns uuid language sql stable as
$$ select nullif(current_setting('app.org_id', true), '')::uuid $$;
create function cur_user() returns uuid language sql stable as
$$ select nullif(current_setting('app.user_id', true), '')::uuid $$;

-- ───────────── identity (global, reached only through auth code) ─────────────
create table orgs (
  id uuid primary key default gen_random_uuid(),
  name text not null, slug text not null unique,
  base_currency text not null default 'USD',
  timezone text not null default 'UTC',
  week_start int not null default 1,
  workdays int[] not null default '{1,2,3,4,5}',
  hours_per_day numeric not null default 8,
  time_locked_until date,
  require_2fa boolean not null default false,
  settings jsonb not null default '{}',
  created_at timestamptz not null default now()
);
create table users (
  id uuid primary key default gen_random_uuid(),
  email text not null, name text not null, password_hash text not null,
  avatar_url text, color text not null default '#5b5bd6', title text, phone text,
  timezone text, locale text not null default 'en',
  totp_secret text, totp_enabled boolean not null default false,
  settings jsonb not null default '{}',
  failed_logins int not null default 0, locked_until timestamptz,
  last_seen_at timestamptz, created_at timestamptz not null default now()
);
create unique index users_email on users (lower(email));
create table memberships (
  org_id uuid not null references orgs on delete cascade,
  user_id uuid not null references users on delete cascade,
  role text not null default 'member' check (role in ('owner','admin','manager','member','viewer','guest')),
  grants text[] not null default '{}',           -- extra capabilities, e.g. finance:read
  active boolean not null default true,
  created_at timestamptz not null default now(),
  primary key (org_id, user_id)
);
create index on memberships (user_id);
create table sessions (
  token_hash text primary key, user_id uuid not null references users on delete cascade,
  org_id uuid references orgs on delete cascade,
  user_agent text, ip text, expires_at timestamptz not null, created_at timestamptz not null default now()
);
create index on sessions (user_id);
create table api_tokens (
  id uuid primary key default gen_random_uuid(),
  org_id uuid not null references orgs on delete cascade,
  user_id uuid not null references users on delete cascade,
  name text not null, token_hash text not null unique, prefix text not null,
  scope text not null default 'write' check (scope in ('read','write')),
  expires_at timestamptz, last_used_at timestamptz, revoked_at timestamptz,
  created_at timestamptz not null default now()
);
create table invites (
  id uuid primary key default gen_random_uuid(),
  org_id uuid not null references orgs on delete cascade,
  email text not null, role text not null default 'member', token_hash text not null unique,
  invited_by uuid references users, accepted_at timestamptz,
  expires_at timestamptz not null default now() + interval '14 days', created_at timestamptz not null default now()
);
create table password_resets (
  token_hash text primary key, user_id uuid not null references users on delete cascade,
  expires_at timestamptz not null, used_at timestamptz
);

-- ───────────── std(): the one definition of "a tenant table" ─────────────
create function std(t text) returns void language plpgsql as $$
begin
  execute format('alter table %I
    add column id uuid primary key default gen_random_uuid(),
    add column org_id uuid not null default cur_org() references orgs on delete cascade,
    add column custom jsonb not null default ''{}'',
    add column created_by uuid default cur_user() references users on delete set null,
    add column created_at timestamptz not null default now(),
    add column updated_at timestamptz not null default now(),
    add column deleted_at timestamptz', t);
  execute format('create index on %I (org_id, created_at)', t);
  execute format('create trigger touch before update on %I for each row execute function touch()', t);
  perform secure(t);
end $$;
create function secure(t text) returns void language plpgsql as $$
begin
  execute format('alter table %I enable row level security', t);
  execute format('alter table %I force row level security', t);
  execute format('create policy tenant on %I using (org_id = cur_org() or current_setting(''app.system'', true) = ''on'')', t);
end $$;

-- ───────────── event spine: activity log, audit, realtime, automations, webhooks ─────────────
create table events (
  id bigserial primary key,
  org_id uuid not null default cur_org() references orgs on delete cascade,
  actor_id uuid default cur_user() references users on delete set null,
  source text not null default 'user',              -- user|api|automation|import|form|system
  depth int not null default 0,                     -- automation recursion guard
  verb text not null,                               -- created|updated|deleted|restored|commented|...
  object_type text not null, object_id uuid not null,
  board_id uuid, title text,
  data jsonb not null default '{}',                 -- {"changes":{"field":{"from":..,"to":..}}, ...}
  processed_at timestamptz,
  created_at timestamptz not null default now()
);
create index on events (org_id, object_type, object_id, id desc);
create index on events (org_id, board_id, id desc);
create index events_pending on events (id) where processed_at is null;
select secure('events');
create function notify_event() returns trigger language plpgsql as $$
begin perform pg_notify('events', json_build_object('id',new.id,'org_id',new.org_id,'verb',new.verb,
  'object_type',new.object_type,'object_id',new.object_id,'board_id',new.board_id,'actor_id',new.actor_id)::text);
  return new; end $$;
create trigger notify_event after insert on events for each row execute function notify_event();

create table counters (
  org_id uuid not null default cur_org() references orgs on delete cascade,
  key text not null, value bigint not null default 0, primary key (org_id, key)
);
select secure('counters');

-- ───────────── people ─────────────
create table teams (name text not null, description text, color text default '#5b5bd6', icon text); select std('teams');
create table team_members (
  org_id uuid not null default cur_org() references orgs on delete cascade,
  team_id uuid not null references teams on delete cascade,
  user_id uuid not null references users on delete cascade, lead boolean not null default false,
  primary key (team_id, user_id));
select secure('team_members');
create table job_roles (name text not null, bill_rate numeric(14,2) default 0, cost_rate numeric(14,2) default 0, color text); select std('job_roles');
create table people_profiles (
  user_id uuid not null references users on delete cascade, job_role_id uuid references job_roles on delete set null,
  weekly_hours numeric not null default 40, cost_rate numeric(14,2) not null default 0, bill_rate numeric(14,2) not null default 0,
  billable_target numeric not null default 75, skills text[] not null default '{}', department text, manager_id uuid references users on delete set null,
  start_date date, location text, bio text);
select std('people_profiles'); create unique index on people_profiles (org_id, user_id);
create table holidays (name text not null, date date not null, region text); select std('holidays');

-- ───────────── work management ─────────────
create table workspaces (name text not null, description text, icon text default 'layers', color text default '#5b5bd6',
  visibility text not null default 'open' check (visibility in ('open','closed')), position double precision not null default 0);
select std('workspaces');
create table workspace_members (
  org_id uuid not null default cur_org() references orgs on delete cascade,
  workspace_id uuid not null references workspaces on delete cascade, user_id uuid not null references users on delete cascade,
  access text not null default 'editor' check (access in ('owner','editor','viewer')), primary key (workspace_id, user_id));
select secure('workspace_members');
create table folders (name text not null, workspace_id uuid not null references workspaces on delete cascade,
  color text, position double precision not null default 0); select std('folders');
alter table folders add column parent_id uuid references folders on delete cascade;

create table boards (
  name text not null, description text, workspace_id uuid not null references workspaces on delete cascade,
  folder_id uuid references folders on delete set null, icon text default 'table', color text default '#5b5bd6',
  visibility text not null default 'main' check (visibility in ('main','private','shareable')),
  item_name text not null default 'Item', key_prefix text not null default 'T',
  object_type_id uuid,                              -- ontology binding
  permissions text not null default 'edit' check (permissions in ('edit','content','assigned','view')),
  settings jsonb not null default '{}', archived_at timestamptz, position double precision not null default 0);
select std('boards'); create index on boards (workspace_id);
create table board_members (
  org_id uuid not null default cur_org() references orgs on delete cascade,
  board_id uuid not null references boards on delete cascade, user_id uuid not null references users on delete cascade,
  access text not null default 'editor' check (access in ('owner','editor','viewer')), primary key (board_id, user_id));
select secure('board_members');
create table groups (board_id uuid not null references boards on delete cascade, name text not null, color text not null default '#5b5bd6',
  position double precision not null default 0, collapsed boolean not null default false, archived_at timestamptz);
select std('groups'); create index on groups (board_id);
create table columns (
  board_id uuid not null references boards on delete cascade, key text not null, name text not null, type text not null,
  description text, settings jsonb not null default '{}', width int not null default 150, position double precision not null default 0,
  required boolean not null default false, uniq boolean not null default false, locked boolean not null default false,
  hidden boolean not null default false, scope text not null default 'item' check (scope in ('item','subitem')),
  view_restricted_to uuid[] );
select std('columns'); create unique index on columns (board_id, scope, key) where deleted_at is null;
create table items (
  board_id uuid not null references boards on delete cascade, group_id uuid references groups on delete set null,
  name text not null, seq bigint not null default 0,
  cells jsonb not null default '{}',                -- { column.key: typed value }, validated in keystead-core
  position double precision not null default 0, description jsonb, version int not null default 1, archived_at timestamptz);
select std('items');
alter table items add column parent_id uuid references items on delete cascade;
create index on items (board_id, group_id, position) where deleted_at is null;
create index on items (parent_id); create index items_cells on items using gin (cells jsonb_path_ops);
create index items_name on items using gin (name gin_trgm_ops);
create table views (
  board_id uuid not null references boards on delete cascade, name text not null,
  type text not null default 'table' check (type in ('table','kanban','calendar','timeline','gantt','workload','chart','cards','files','form','doc','map','list','mindmap','activity','team','embed')),
  settings jsonb not null default '{}',             -- filter, sort, group_by, hidden_columns, color_rules, type-specific keys
  personal boolean not null default false, locked boolean not null default false, is_default boolean not null default false,
  position double precision not null default 0);
select std('views'); create index on views (board_id);
create table updates (                              -- comments on any object
  object_type text not null, object_id uuid not null, parent_id uuid, body jsonb not null default '{}', body_text text not null default '',
  mentions uuid[] not null default '{}', assigned_to uuid references users on delete set null, resolved_at timestamptz, pinned boolean not null default false, edited_at timestamptz);
select std('updates'); create index on updates (object_type, object_id);
create table reactions (
  org_id uuid not null default cur_org() references orgs on delete cascade,
  update_id uuid not null references updates on delete cascade, user_id uuid not null references users on delete cascade,
  emoji text not null, primary key (update_id, user_id, emoji)); select secure('reactions');
create table files (object_type text, object_id uuid, column_key text, name text not null, mime text not null, size bigint not null,
  storage_key text not null, sha256 text not null, version int not null default 1, replaces_id uuid, approved boolean, annotations jsonb not null default '[]');
select std('files'); create index on files (object_type, object_id);
create table favorites (user_id uuid not null references users on delete cascade default cur_user(), object_type text not null, object_id uuid not null,
  label text not null default '', url text, position double precision not null default 0); select std('favorites');
create unique index on favorites (user_id, object_type, object_id) where deleted_at is null;
create table subscriptions (
  org_id uuid not null default cur_org() references orgs on delete cascade, user_id uuid not null references users on delete cascade,
  object_type text not null, object_id uuid not null, muted boolean not null default false, primary key (user_id, object_type, object_id));
select secure('subscriptions');
create table notifications (user_id uuid not null references users on delete cascade, kind text not null, title text not null, body text,
  object_type text, object_id uuid, url text, read_at timestamptz, snoozed_until timestamptz, archived_at timestamptz);
select std('notifications'); create index on notifications (user_id, read_at);
create table tags (name text not null, color text not null default '#5b5bd6'); select std('tags');
create unique index on tags (org_id, lower(name)) where deleted_at is null;
create table baselines (board_id uuid not null references boards on delete cascade, name text not null, snapshot jsonb not null); select std('baselines');
create table sprints (board_id uuid not null references boards on delete cascade, name text not null, goal text, start_date date, end_date date,
  state text not null default 'planned' check (state in ('planned','active','completed')), capacity numeric, stats jsonb not null default '{}'); select std('sprints');
create table sprint_items (org_id uuid not null default cur_org() references orgs on delete cascade,
  sprint_id uuid not null references sprints on delete cascade, item_id uuid not null references items on delete cascade,
  added_at timestamptz not null default now(), primary key (sprint_id, item_id)); select secure('sprint_items');
create table templates (kind text not null default 'board' check (kind in ('board','project','document','item','doc','dashboard','email')),
  name text not null, description text, category text, icon text, content jsonb not null, builtin boolean not null default false); select std('templates');
create table forms (board_id uuid not null references boards on delete cascade, title text not null, description text, token text not null unique,
  settings jsonb not null default '{}', active boolean not null default true, submissions int not null default 0); select std('forms');
create table share_links (object_type text not null, object_id uuid not null, token text not null unique, password_hash text,
  access text not null default 'view' check (access in ('view','approve')), expires_at timestamptz, views int not null default 0); select std('share_links');
create table recurring_rules (kind text not null check (kind in ('item','document')), name text not null, template jsonb not null, rrule jsonb not null,
  next_run date not null, end_date date, active boolean not null default true, last_run_at timestamptz, runs int not null default 0); select std('recurring_rules');
create table docs (kind text not null default 'doc' check (kind in ('doc','canvas','note')), title text not null default 'Untitled', icon text, cover text,
  workspace_id uuid references workspaces on delete cascade, content jsonb not null default '{}', content_text text not null default '',
  visibility text not null default 'main' check (visibility in ('main','private')), object_type text, object_id uuid, version int not null default 1, position double precision not null default 0, locked boolean not null default false);
select std('docs'); alter table docs add column parent_id uuid references docs on delete cascade;
create index docs_text on docs using gin (to_tsvector('simple', title || ' ' || content_text));
create table doc_versions (doc_id uuid not null references docs on delete cascade, version int not null, title text not null, content jsonb not null); select std('doc_versions');
create table dashboards (name text not null, description text, workspace_id uuid references workspaces on delete cascade,
  visibility text not null default 'main' check (visibility in ('main','private')), settings jsonb not null default '{}', position double precision not null default 0); select std('dashboards');
create table widgets (dashboard_id uuid not null references dashboards on delete cascade, type text not null, title text not null default '',
  settings jsonb not null default '{}', x int not null default 0, y int not null default 0, w int not null default 4, h int not null default 3); select std('widgets');
create table goals (name text not null, description text, owner_id uuid references users on delete set null, team_id uuid references teams on delete set null,
  start_date date, due_date date, status text not null default 'on_track' check (status in ('on_track','at_risk','off_track','done')), color text);
select std('goals'); alter table goals add column parent_id uuid references goals on delete set null;
create table key_results (goal_id uuid not null references goals on delete cascade, name text not null,
  kind text not null default 'number' check (kind in ('number','percent','currency','boolean','items','metric')),
  start_value numeric not null default 0, target_value numeric not null default 100, current_value numeric not null default 0,
  source jsonb not null default '{}', owner_id uuid references users on delete set null, weight numeric not null default 1); select std('key_results');
create table automations (board_id uuid references boards on delete cascade, name text not null, description text, enabled boolean not null default true,
  trigger jsonb not null, conditions jsonb not null default '{}', actions jsonb not null default '[]', runs int not null default 0, last_run_at timestamptz, last_error text); select std('automations');
create table automation_runs (id bigserial primary key, org_id uuid not null default cur_org() references orgs on delete cascade,
  automation_id uuid not null references automations on delete cascade, event_id bigint, dedupe_key text, status text not null, detail jsonb not null default '{}', ms int, created_at timestamptz not null default now());
select secure('automation_runs'); create index on automation_runs (automation_id, id desc);
create unique index on automation_runs (automation_id, dedupe_key) where dedupe_key is not null;
create table webhooks (url text not null, secret text not null, events text[] not null default '{*}', board_id uuid references boards on delete cascade, active boolean not null default true, failures int not null default 0); select std('webhooks');
create table webhook_deliveries (id bigserial primary key, org_id uuid not null default cur_org() references orgs on delete cascade,
  webhook_id uuid not null references webhooks on delete cascade, event_id bigint, payload jsonb not null, status int, attempts int not null default 0,
  next_attempt_at timestamptz default now(), delivered_at timestamptz, error text, created_at timestamptz not null default now()); select secure('webhook_deliveries');
create table email_outbox (to_email text not null, subject text not null, body_text text not null, body_html text, status text not null default 'queued', attempts int not null default 0, sent_at timestamptz, error text, related_type text, related_id uuid); select std('email_outbox');
create table custom_fields (resource text not null, key text not null, name text not null, type text not null, settings jsonb not null default '{}', required boolean not null default false, position double precision not null default 0);
select std('custom_fields'); create unique index on custom_fields (org_id, resource, key) where deleted_at is null;

-- ───────────── CRM ─────────────
create table companies (name text not null, kind text not null default 'client' check (kind in ('client','supplier','partner','lead','internal')),
  email text, phone text, website text, vat_number text, reg_number text, industry text, size text, address jsonb not null default '{}', currency text,
  payment_terms_days int not null default 14, owner_id uuid references users on delete set null, tags text[] not null default '{}', notes text, credit_limit numeric(14,2));
select std('companies'); alter table companies add column parent_id uuid references companies on delete set null;
create index companies_name on companies using gin (name gin_trgm_ops);
create table contacts (first_name text not null, last_name text not null default '', name text generated always as (trim(first_name || ' ' || last_name)) stored,
  company_id uuid references companies on delete set null, email text, phone text, position text, birthday date, tags text[] not null default '{}', owner_id uuid references users on delete set null, notes text, marketing_consent boolean not null default false);
select std('contacts'); create index on contacts (company_id);
create table pipelines (name text not null, is_default boolean not null default false); select std('pipelines');
create table deal_stages (pipeline_id uuid not null references pipelines on delete cascade, name text not null, color text default '#5b5bd6', probability int not null default 50, position double precision not null default 0,
  kind text not null default 'open' check (kind in ('open','won','lost'))); select std('deal_stages');
create table deals (name text not null, company_id uuid references companies on delete set null, contact_id uuid references contacts on delete set null,
  pipeline_id uuid references pipelines on delete set null, stage_id uuid references deal_stages on delete set null, value numeric(14,2) not null default 0, currency text,
  probability int, expected_close date, closed_at timestamptz, lost_reason text, source text, owner_id uuid references users on delete set null, tags text[] not null default '{}', notes text, position double precision not null default 0);
select std('deals');
create table activities (kind text not null default 'note' check (kind in ('call','meeting','email','note','task')), subject text not null, body text,
  company_id uuid references companies on delete cascade, contact_id uuid references contacts on delete set null, deal_id uuid references deals on delete cascade,
  starts_at timestamptz, ends_at timestamptz, done boolean not null default false, owner_id uuid references users on delete set null default cur_user()); select std('activities');

-- ───────────── projects & resourcing ─────────────
create table projects (name text not null, number text, company_id uuid references companies on delete set null, contact_id uuid references contacts on delete set null, deal_id uuid references deals on delete set null,
  board_id uuid references boards on delete set null, manager_id uuid references users on delete set null,
  status text not null default 'active' check (status in ('planned','active','on_hold','completed','cancelled')), health text not null default 'on_track' check (health in ('on_track','at_risk','off_track')),
  billing text not null default 'time_materials' check (billing in ('time_materials','fixed','retainer','non_billable')),
  start_date date, due_date date, completed_at timestamptz, budget_amount numeric(14,2), budget_hours numeric(12,2), currency text, tags text[] not null default '{}', color text, description text);
select std('projects'); create index on projects (board_id);
create table project_phases (project_id uuid not null references projects on delete cascade, name text not null, start_date date, due_date date, budget_hours numeric(12,2), budget_amount numeric(14,2),
  is_milestone boolean not null default false, status text not null default 'planned' check (status in ('planned','active','completed')), position double precision not null default 0); select std('project_phases');
create table project_members (project_id uuid not null references projects on delete cascade, user_id uuid not null references users on delete cascade, job_role_id uuid references job_roles on delete set null, bill_rate numeric(14,2)); select std('project_members');
create table work_types (name text not null, billable boolean not null default true, color text); select std('work_types');
create table rate_cards (name text not null, currency text, company_id uuid references companies on delete cascade, is_default boolean not null default false); select std('rate_cards');
create table rates (rate_card_id uuid not null references rate_cards on delete cascade, job_role_id uuid references job_roles on delete cascade, user_id uuid references users on delete cascade, work_type_id uuid references work_types on delete cascade, hourly numeric(14,2) not null); select std('rates');
create table retainers (name text not null, company_id uuid not null references companies on delete cascade, project_id uuid references projects on delete set null, period text not null default 'month' check (period in ('week','month','quarter','year')),
  start_date date not null, end_date date, hours numeric(12,2) not null default 0, amount numeric(14,2) not null default 0, currency text, overage_rate numeric(14,2) not null default 0, rollover boolean not null default false, rollover_cap numeric(12,2), auto_invoice boolean not null default false, active boolean not null default true); select std('retainers');
create table retainer_periods (retainer_id uuid not null references retainers on delete cascade, start_date date not null, end_date date not null, hours numeric(12,2) not null, rolled_in numeric(12,2) not null default 0, used numeric(12,2) not null default 0, amount numeric(14,2) not null, invoice_id uuid, closed boolean not null default false);
select std('retainer_periods'); create unique index on retainer_periods (retainer_id, start_date);
create table timesheets (user_id uuid not null references users on delete cascade default cur_user(), week_start date not null, status text not null default 'open' check (status in ('open','submitted','approved','rejected')), submitted_at timestamptz, reviewed_by uuid references users on delete set null, reviewed_at timestamptz, note text);
select std('timesheets'); create unique index on timesheets (org_id, user_id, week_start) where deleted_at is null;
create table bookings (user_id uuid references users on delete cascade, job_role_id uuid references job_roles on delete set null, project_id uuid references projects on delete cascade, item_id uuid references items on delete cascade,
  start_date date not null, end_date date not null, hours_per_day numeric not null default 8, tentative boolean not null default false, note text, check (end_date >= start_date)); select std('bookings');
create table time_off (user_id uuid not null references users on delete cascade default cur_user(), kind text not null default 'vacation' check (kind in ('vacation','sick','parental','public_holiday','other')), start_date date not null, end_date date not null, half_day boolean not null default false,
  status text not null default 'requested' check (status in ('requested','approved','rejected')), reviewed_by uuid references users on delete set null, note text, check (end_date >= start_date)); select std('time_off');
create table risks (project_id uuid references projects on delete cascade, kind text not null default 'risk' check (kind in ('risk','assumption','issue','dependency','decision','change_request')), title text not null, description text, severity int not null default 2, likelihood int not null default 2, owner_id uuid references users on delete set null, mitigation text, status text not null default 'open' check (status in ('open','mitigating','closed')), due_date date, cost_impact numeric(14,2)); select std('risks');

-- ───────────── finance ─────────────
create table exchange_rates (currency text not null, date date not null, rate numeric(18,8) not null check (rate > 0)); -- 1 unit of currency = rate × base currency
select std('exchange_rates'); create unique index on exchange_rates (org_id, currency, date) where deleted_at is null;
create table taxes (name text not null, rate numeric(7,4) not null default 0, is_default boolean not null default false); select std('taxes');
create table ledger_accounts (code text not null, name text not null, kind text not null default 'income' check (kind in ('income','cost','overhead'))); select std('ledger_accounts');
create table products (name text not null, code text, kind text not null default 'service' check (kind in ('service','product','expense')), unit text not null default 'h', price numeric(14,2) not null default 0, cost numeric(14,2) not null default 0, tax_id uuid references taxes on delete set null,
  job_role_id uuid references job_roles on delete set null, ledger_account_id uuid references ledger_accounts on delete set null, category text, description text, active boolean not null default true, components jsonb not null default '[]'); select std('products');
create table documents (
  kind text not null check (kind in ('quote','order','contract','invoice','prepayment_invoice','credit_note','purchase_order','bill')),
  number text, title text, status text not null default 'draft' check (status in ('draft','pending_approval','approved','sent','viewed','accepted','declined','partially_paid','paid','overdue','void','received','closed')),
  company_id uuid references companies on delete restrict, contact_id uuid references contacts on delete set null, project_id uuid references projects on delete set null, deal_id uuid references deals on delete set null, retainer_id uuid references retainers on delete set null,
  issue_date date not null default current_date, due_date date, currency text not null, fx_rate numeric(18,8) not null default 1, discount_pct numeric(7,4) not null default 0,
  subtotal numeric(14,2) not null default 0, tax_total numeric(14,2) not null default 0, total numeric(14,2) not null default 0, cost_total numeric(14,2) not null default 0, paid_total numeric(14,2) not null default 0, balance numeric(14,2) not null default 0, total_base numeric(14,2) not null default 0,
  hours_total numeric(12,2) not null default 0, intro text, terms text, reference text, owner_id uuid references users on delete set null default cur_user(), approved_by uuid references users on delete set null, sent_at timestamptz, accepted_at timestamptz, accepted_by_name text, last_reminded_at timestamptz);
select std('documents'); alter table documents add column source_id uuid references documents on delete set null;  -- conversion lineage
create index on documents (org_id, kind, status); create index on documents (company_id); create index on documents (project_id);
create unique index on documents (org_id, kind, number) where number is not null;
create table document_lines (document_id uuid not null references documents on delete cascade, position double precision not null default 0, section text, name text not null, description text, product_id uuid references products on delete set null, job_role_id uuid references job_roles on delete set null, phase_id uuid references project_phases on delete set null, ledger_account_id uuid references ledger_accounts on delete set null,
  quantity numeric(14,4) not null default 1, unit text not null default 'pc', unit_price numeric(14,4) not null default 0, unit_cost numeric(14,4) not null default 0, discount_pct numeric(7,4) not null default 0, tax_rate numeric(7,4) not null default 0,
  hours numeric(12,2) not null default 0, amount numeric(14,2) not null default 0, tax_amount numeric(14,2) not null default 0, optional boolean not null default false, selected boolean not null default true, supplier_id uuid references companies on delete set null, source_line_id uuid);
select std('document_lines'); create index on document_lines (document_id);
create table payments (document_id uuid not null references documents on delete restrict, date date not null default current_date, amount numeric(14,2) not null check (amount <> 0), method text not null default 'bank' check (method in ('bank','card','cash','online','credit','other')), reference text); select std('payments');
create index on payments (document_id);
create table expenses (name text not null, project_id uuid references projects on delete set null, supplier_id uuid references companies on delete set null, user_id uuid references users on delete set null default cur_user(), date date not null default current_date, amount numeric(14,2) not null, tax_amount numeric(14,2) not null default 0, currency text, fx_rate numeric(18,8) not null default 1, category text,
  billable boolean not null default false, markup_pct numeric(7,4) not null default 0, status text not null default 'draft' check (status in ('draft','submitted','approved','rejected','reimbursed')), document_line_id uuid references document_lines on delete set null, file_id uuid references files on delete set null, ledger_account_id uuid references ledger_accounts on delete set null, note text); select std('expenses');
create table time_entries (user_id uuid not null references users on delete cascade default cur_user(), item_id uuid references items on delete set null, project_id uuid references projects on delete set null, phase_id uuid references project_phases on delete set null, company_id uuid references companies on delete set null, work_type_id uuid references work_types on delete set null,
  date date not null default current_date, started_at timestamptz, ended_at timestamptz, minutes int not null default 0 check (minutes >= 0), running boolean not null default false, billable boolean not null default true, note text,
  bill_rate numeric(14,2) not null default 0, cost_rate numeric(14,2) not null default 0, status text not null default 'confirmed' check (status in ('planned','confirmed','approved','invoiced')), document_line_id uuid references document_lines on delete set null);
select std('time_entries'); create index on time_entries (org_id, user_id, date); create index on time_entries (project_id); create index on time_entries (item_id);
create unique index one_timer on time_entries (org_id, user_id) where running and deleted_at is null;
create table budget_targets (scope text not null default 'company' check (scope in ('company','team','user')), team_id uuid references teams on delete cascade, user_id uuid references users on delete cascade, metric text not null, period_start date not null, period_end date not null, amount numeric(14,2) not null); select std('budget_targets');
create table approvals (object_type text not null, object_id uuid not null, approver_id uuid not null references users on delete cascade, status text not null default 'pending' check (status in ('pending','approved','rejected')), note text, decided_at timestamptz); select std('approvals');

-- ───────────── ontology ─────────────
create table object_types (key text not null, name text not null, plural text, description text, icon text, color text, parent_key text, synonyms text[] not null default '{}', properties jsonb not null default '[]', certified boolean not null default false, owner_id uuid references users on delete set null);
select std('object_types'); create unique index on object_types (org_id, key) where deleted_at is null;
alter table boards add foreign key (object_type_id) references object_types on delete set null;
create table link_types (key text not null, name text not null, inverse_name text not null, from_type text not null, to_type text not null, cardinality text not null default 'many_many' check (cardinality in ('one_one','one_many','many_one','many_many')), description text, builtin boolean not null default false);
select std('link_types'); create unique index on link_types (org_id, key) where deleted_at is null;
create table links (type_key text not null, from_type text not null, from_id uuid not null, to_type text not null, to_id uuid not null, column_id uuid references columns on delete cascade, data jsonb not null default '{}');
select std('links'); create unique index on links (org_id, type_key, from_id, to_id, coalesce(column_id, '00000000-0000-0000-0000-000000000000')) where deleted_at is null;
create index on links (from_id); create index on links (to_id);
create table metrics (key text not null, name text not null, description text, source text not null, measure jsonb not null, dimensions text[] not null default '{}', filter jsonb not null default '{}', format text not null default 'number', synonyms text[] not null default '{}', certified boolean not null default false);
select std('metrics'); create unique index on metrics (org_id, key) where deleted_at is null;

-- ───────────── migration ─────────────
create table import_jobs (source text not null, name text, status text not null default 'draft' check (status in ('draft','running','done','failed')), mapping jsonb not null default '{}', stats jsonb not null default '{}', errors jsonb not null default '[]', finished_at timestamptz); select std('import_jobs');
create table external_ids (org_id uuid not null default cur_org() references orgs on delete cascade, source text not null, external_type text not null, external_id text not null, object_type text not null, object_id uuid not null, job_id uuid references import_jobs on delete set null,
  primary key (org_id, source, external_type, external_id)); select secure('external_ids'); create index on external_ids (object_id);

-- ───────────── board access: the one rule deciding who sees a board (none|viewer|editor|owner) ─────────────
create function board_access(b uuid) returns text language sql stable as $$
  select case
    when current_setting('app.system', true) = 'on' then 'owner'
    else coalesce((
      select case
        when bo.created_by = cur_user() then 'owner'
        when bm.access is not null then case when current_setting('app.role', true) = 'viewer' then 'viewer' else bm.access end
        when current_setting('app.role', true) = 'guest' or bo.visibility <> 'main' then 'none'
        when w.visibility = 'closed' and wm.user_id is null and w.created_by is distinct from cur_user() then 'none'
        when current_setting('app.role', true) in ('owner','admin') or wm.access = 'owner' then 'owner'
        when current_setting('app.role', true) = 'viewer' or wm.access = 'viewer' or bo.permissions = 'view' then 'viewer'
        else 'editor' end
      from boards bo join workspaces w on w.id = bo.workspace_id
      left join board_members bm on bm.board_id = bo.id and bm.user_id = cur_user()
      left join workspace_members wm on wm.workspace_id = w.id and wm.user_id = cur_user()
      where bo.id = b), 'none') end $$;
