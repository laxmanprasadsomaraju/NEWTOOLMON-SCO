-- Mails that follow each other to one person, from the mailbox of whoever started them, until that person answers.
create table mail_series (name text not null, note text, steps jsonb not null default '[]', send_at time not null default '09:00', paused boolean not null default false, agreed_only boolean not null default false); select std('mail_series');
create table mail_runs (series_id uuid not null references mail_series on delete cascade, contact_id uuid not null references contacts on delete cascade, deal_id uuid references deals on delete set null,
  user_id uuid not null references users on delete cascade, mailbox_id uuid references mailboxes on delete set null, status text not null default 'active' check (status in ('active','done','replied','stopped','unsubscribed','failed')),
  step int not null default 0, next_at timestamptz, started_at timestamptz not null default now(), ended_at timestamptz, reason text, checked_at timestamptz not null default now(),
  busy_until timestamptz, sending boolean not null default false); select std('mail_runs');
-- Nobody gets the same series twice at once, nor two series.
create unique index on mail_runs (org_id, contact_id) where status = 'active' and deleted_at is null;
create index on mail_runs (series_id); create index on mail_runs (contact_id); create index on mail_runs (deal_id); create index on mail_runs (user_id); create index on mail_runs (mailbox_id); create index on mail_runs (next_at) where status = 'active';
create table mail_run_mails (run_id uuid not null references mail_runs on delete cascade, step int not null, mailbox_id uuid references mailboxes on delete set null, subject text not null, sent_at timestamptz not null default now(), unique (run_id, step)); select std('mail_run_mails');
create index on mail_run_mails (mailbox_id, sent_at);
-- Whoever is limited to some clients sees the series that run with those.
do $$ declare t text; begin foreach t in array array['agent','reach'] loop
  execute format('create policy %I on mail_runs as restrictive using (not (select %s()) or exists (select 1 from contacts c where c.id = contact_id))', t, case t when 'agent' then 'agent_scoped' else 'limited' end);
  execute format('create policy %I on mail_run_mails as restrictive using (not (select %s()) or exists (select 1 from mail_runs r where r.id = run_id))', t, case t when 'agent' then 'agent_scoped' else 'limited' end);
end loop; end $$;
-- The n-th working day from today, at that time where the organisation is.
create function mail_day(n int, at_ time) returns timestamptz language sql stable as $$
  select (d::date + at_) at time zone (select timezone from orgs where id = cur_org()) from generate_series(org_today() + 1, org_today() + n * 2 + 7, interval '1 day') d where extract(isodow from d) < 6 order by d offset greatest(n, 1) - 1 limit 1 $$;
