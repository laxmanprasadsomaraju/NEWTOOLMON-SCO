-- One view for people outside: a client's own projects, tasks, files, conversation, quotes and invoices.
-- Everything starts private. A project shows up once someone shares it, and only with the parts they ticked.
alter table projects add column portal text[]                       -- null: not shared
  check (portal <@ array['tasks','budget','time','messages']::text[]);
create table portal_people (org_id uuid not null default cur_org() references orgs on delete cascade, user_id uuid not null references users on delete cascade, company_id uuid not null references companies on delete cascade,
  finance boolean not null default false, decide boolean not null default false,   -- see quotes and invoices; accept them
  project_ids uuid[],                                                -- null: every shared project of the company
  invited_by uuid default cur_user() references users on delete set null, created_at timestamptz not null default now(), last_seen_at timestamptz, primary key (org_id, user_id, company_id));
select secure('portal_people'); create index on portal_people (company_id);
create table portal_messages (project_id uuid not null references projects on delete cascade, body text not null, file_ids uuid[] not null default '{}', from_client boolean not null default false);
select std('portal_messages'); create index on portal_messages (project_id, created_at);
-- Tasks the team keeps to itself although the project shares its tasks.
create table portal_hidden_items (org_id uuid not null default cur_org() references orgs on delete cascade, item_id uuid primary key references items on delete cascade); select secure('portal_hidden_items');
alter table invites add column portal jsonb;
