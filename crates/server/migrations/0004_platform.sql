-- Platform: identity hardening, sharing, automations, delivery queues.

-- System work (forms, automations, recurring rules, share links) runs without a user. Row security still pins it to one
-- organisation; `app.trusted` lets it reach that organisation's private boards.
create or replace function board_access(b uuid) returns text language sql stable as $$
  select case
    when current_setting('app.system', true) = 'on' then 'owner'
    when current_setting('app.trusted', true) = 'on' then case when exists (select 1 from boards where id = b) then 'owner' else 'none' end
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

-- ───────────── identity ─────────────
alter table users add column totp_last_step bigint not null default 0,          -- a code is accepted once
  add column recovery_codes text[] not null default '{}';                       -- sha-256, removed when used
alter table sessions add column id uuid not null default gen_random_uuid() unique, add column last_seen_at timestamptz not null default now();

-- ───────────── events ─────────────
-- Which automation caused this event: an automation never re-triggers itself.
alter table events add column cause_id uuid default nullif(current_setting('app.cause', true), '')::uuid;
alter table events add column attempts int not null default 0;                  -- an event that keeps failing must not block the queue
create index on events (org_id, id desc);

-- Notifications reach the browser over the same channel, addressed to one person.
create function notify_inbox() returns trigger language plpgsql as $$
begin perform pg_notify('events', json_build_object('id',0,'org_id',new.org_id,'verb','notified','object_type','notification',
  'object_id',new.id,'board_id',null,'actor_id',null,'user_id',new.user_id)::text);
  return new; end $$;
create trigger notify_inbox after insert on notifications for each row execute function notify_inbox();

-- ───────────── sharing ─────────────
alter table share_links add column view_id uuid references views on delete cascade, add column decided_at timestamptz;

-- ───────────── automations & queues ─────────────
alter table automations add column hook_token text unique,                      -- inbound webhook trigger
  add column next_run_at timestamptz,                                           -- `every` trigger
  add column armed_at timestamptz not null default now(),                       -- moments before this never fire
  add column run_as uuid references users on delete set null,                   -- whoever last saved the definition; their rights apply
  add column state jsonb not null default '{}';                                 -- round-robin positions
create index on automations (board_id);
create index automations_due on automations (next_run_at) where next_run_at is not null and enabled;
create index on automation_runs (automation_id, created_at desc);
-- An automation's outgoing call uses the same queue as webhooks, without a subscription behind it.
alter table webhook_deliveries alter column webhook_id drop not null,
  add column automation_id uuid references automations on delete set null, add column url text, add column method text not null default 'POST';
create index webhook_deliveries_due on webhook_deliveries (next_attempt_at) where next_attempt_at is not null;
create index on webhook_deliveries (webhook_id, id desc);
alter table email_outbox add column next_attempt_at timestamptz not null default now(),
  add column sensitive boolean not null default false;                          -- carries a sign-in link; never shown to admins
create index email_outbox_due on email_outbox (next_attempt_at) where status = 'queued';
