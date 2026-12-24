-- Calendars, holidays by country, working hours, rules for timesheets, reminders.
select set_config('app.system', 'on', true);

-- ───────────── when people work ─────────────
-- Where somebody is, for dates and reminders. An unusable name falls back like org_date().
create function person_date(u uuid, t timestamptz) returns date language plpgsql stable as $$
declare z text;
begin
  select timezone into z from users where id = u;
  if z is null then return org_date(t); end if;
  return (t at time zone z)::date;
exception when others then return org_date(t);
end $$;

-- The last day somebody works here. Without it, whoever left would vanish from the capacity of months that are over.
alter table people_profiles add column end_date date;
create function membership_ends() returns trigger language plpgsql as $$
declare today date;
begin
  select (now() at time zone timezone)::date into today from orgs where id = coalesce(new.org_id, old.org_id);
  if tg_op = 'UPDATE' and old.active and not new.active then
    insert into people_profiles (org_id, user_id, end_date) values (new.org_id, new.user_id, today)
      on conflict (org_id, user_id) do update set end_date = coalesce(people_profiles.end_date, excluded.end_date);
  elsif tg_op = 'UPDATE' and new.active and not old.active then
    update people_profiles set end_date = null where org_id = new.org_id and user_id = new.user_id and end_date <= today;
  end if;
  return null;
end $$;
create trigger membership_ends after update of active on memberships for each row execute function membership_ends();

-- Hours for each weekday from a date on, Monday first. The latest one that has started counts, so a change never rewrites the past.
create table work_schedules (user_id uuid not null references users on delete cascade, starts_on date not null, hours jsonb not null default '[8,8,8,8,8,0,0]', day_start text not null default '09:00', note text);
select std('work_schedules'); create unique index on work_schedules (org_id, user_id, starts_on) where deleted_at is null;

create table holiday_calendars (name text not null, country text, region text, is_default boolean not null default false, source text not null default 'own' check (source in ('own','country','file')));
select std('holiday_calendars');
create table holiday_calendar_people (calendar_id uuid not null references holiday_calendars on delete cascade, user_id uuid references users on delete cascade, team_id uuid references teams on delete cascade, check (num_nonnulls(user_id, team_id) = 1));
select std('holiday_calendar_people'); create unique index on holiday_calendar_people (calendar_id, user_id, team_id) nulls not distinct;
-- `rule` names the entry of the country's list a date came from, so a removed one isn't added again next year.
alter table holidays add column calendar_id uuid references holiday_calendars on delete cascade, add column half_day boolean not null default false, add column rule text;
create index on holidays (org_id, date); create index on holidays (calendar_id);

-- Time taken out of everybody's calendar, or some people's: a company day, an all-hands, a training.
create table time_blocks (name text not null, note text, start_date date not null, end_date date not null, start_time text, end_time text, team_ids uuid[] not null default '{}', user_ids uuid[] not null default '{}', lowers_hours boolean not null default true, check (end_date >= start_date));
select std('time_blocks'); create index on time_blocks (org_id, start_date, end_date);
create function blocks(b time_blocks, u uuid) returns boolean language sql stable as $$
  select cardinality(b.team_ids) = 0 and cardinality(b.user_ids) = 0 or u = any(b.user_ids) or exists (select 1 from team_members m where m.user_id = u and m.team_id = any(b.team_ids)) $$;

-- A person's own calendars, else their teams', else the ones for everybody.
create function holiday_calendars_of(u uuid) returns setof uuid language sql stable as $$
  with own as (select p.calendar_id from holiday_calendar_people p join holiday_calendars c on c.id = p.calendar_id and c.deleted_at is null where p.user_id = u),
  team as (select p.calendar_id from holiday_calendar_people p join holiday_calendars c on c.id = p.calendar_id and c.deleted_at is null join team_members m on m.team_id = p.team_id and m.user_id = u)
  select calendar_id from own union select calendar_id from team where not exists (select 1 from own)
  union select id from holiday_calendars where is_default and deleted_at is null and not exists (select 1 from own) and not exists (select 1 from team) $$;

-- One row per person and day. contract = agreed hours while they work here; capacity = contract less holidays, blocked time and approved time off.
create function people_days(d1 date, d2 date) returns table (user_id uuid, day date, contract numeric, holiday numeric, blocked numeric, off numeric, capacity numeric, holiday_name text) language sql stable as $$
  with who as (select m.user_id from memberships m where m.org_id = cur_org() and m.active and m.role <> 'guest'
      union select p.user_id from people_profiles p where p.end_date is not null and p.deleted_at is null and not exists (select 1 from memberships m where m.org_id = cur_org() and m.user_id = p.user_id and (m.active or m.role = 'guest'))),
  mine as materialized (select w.user_id, c as calendar_id from who w cross join lateral holiday_calendars_of(w.user_id) c)
  select w.user_id, g.d::date, a.c, round(a.c * h.share, 4), b.taken, (a.c - round(a.c * h.share, 4) - b.taken) * t.share, (a.c - round(a.c * h.share, 4) - b.taken) * (1 - t.share), h.name
  from who w join orgs o on o.id = cur_org()
  left join people_profiles p on p.org_id = o.id and p.user_id = w.user_id and p.deleted_at is null
  cross join generate_series(d1::timestamp, d2::timestamp, interval '1 day') g(d)
  left join lateral (select s.hours from work_schedules s where s.user_id = w.user_id and s.starts_on <= g.d::date and s.deleted_at is null order by s.starts_on desc limit 1) s on true
  cross join lateral (select case when g.d::date < p.start_date or g.d::date > p.end_date then 0
      when s.hours is not null then coalesce((s.hours->>(extract(isodow from g.d)::int - 1))::numeric, 0)
      when extract(isodow from g.d)::int = any(o.workdays) then coalesce(p.weekly_hours, 40) / greatest(cardinality(o.workdays), 1) else 0 end c) a
  cross join lateral (select coalesce(max(case when x.half_day then 0.5 else 1 end), 0) share, min(x.name) name from holidays x where x.date = g.d::date and x.deleted_at is null
      and case when x.calendar_id is null then coalesce(x.region, '') = '' or x.region = p.location else exists (select 1 from mine where mine.user_id = w.user_id and mine.calendar_id = x.calendar_id) end) h
  cross join lateral (select least(a.c - round(a.c * h.share, 4), coalesce(sum(case when x.start_time is null or x.end_time is null then a.c else round(extract(epoch from x.end_time::time - x.start_time::time) / 3600, 4) end), 0)) taken
      from time_blocks x where x.deleted_at is null and x.lowers_hours and g.d::date between x.start_date and x.end_date and blocks(x, w.user_id)) b
  cross join lateral (select coalesce(max(case when x.half_day then 0.5 else 1 end), 0) share from time_off x
    where x.user_id = w.user_id and x.status = 'approved' and x.deleted_at is null and g.d::date between x.start_date and x.end_date) t $$;
create or replace function people_capacity(d1 date, d2 date) returns table (user_id uuid, day date, base numeric, off numeric, capacity numeric) language sql stable as $$
  select user_id, day, contract - holiday - blocked, off, capacity from people_days(d1, d2) $$;

-- ───────────── meetings with colleagues ─────────────
alter table activities add column attendee_ids uuid[] not null default '{}';
create index on activities using gin (attendee_ids);
-- Whoever is asked to a meeting sees it, also when its client isn't one of theirs.
drop policy reach on activities;
create policy reach on activities as restrictive using (not (select limited()) or company_id = any((select ids('app.clients'))::uuid[]) or created_by = cur_user() or owner_id = cur_user() or cur_user() = any(attendee_ids) or (deal_id is not null and exists (select 1 from deals d where d.id = deal_id)));

-- ───────────── connected calendars ─────────────
-- `address` is sealed: whoever has it can read the calendar. The other kinds are for sign-in connections.
create table calendar_sources (user_id uuid not null references users on delete cascade default cur_user(), provider text not null default 'address' check (provider in ('address','google','microsoft')), name text not null, color text not null default '#2f7de1',
  address text, host text, share text not null default 'busy' check (share in ('busy','details')), emails text[] not null default '{}', enabled boolean not null default true,
  etag text, modified text, read_at timestamptz, synced_at timestamptz, next_sync_at timestamptz not null default now(), failures int not null default 0, last_error text);
select std('calendar_sources'); create index on calendar_sources (org_id, user_id); create index calendar_sources_due on calendar_sources (next_sync_at) where enabled and deleted_at is null;
-- One row per occurrence. `key` is the calendar's own id and the original start, so it stays the same across refreshes and calendars.
create table calendar_events (source_id uuid not null references calendar_sources on delete cascade, user_id uuid not null references users on delete cascade, key text not null, title text not null default '', starts_at timestamptz not null, ends_at timestamptz not null,
  all_day boolean not null default false, start_date date, end_date date, location text, url text, organizer text, attendees jsonb not null default '[]', answer text not null default 'accepted' check (answer in ('accepted','tentative','waiting','declined')),
  free boolean not null default false, private boolean not null default false);
select std('calendar_events'); create unique index on calendar_events (source_id, key); create index on calendar_events (org_id, user_id, starts_at);

-- ───────────── time from the calendar ─────────────
-- What an entry was made from: a meeting, an event, a day of a booking. The index is what keeps anything from being logged twice.
alter table time_entries add column origin text, add column review_note text;
create unique index time_entries_origin on time_entries (org_id, user_id, origin) where origin is not null and deleted_at is null;
-- A person's own rules for what a meeting is about.
create table time_rules (user_id uuid not null references users on delete cascade default cur_user(), name text not null default '', position int not null default 0, enabled boolean not null default true, match jsonb not null default '{}',
  skip boolean not null default false, project_id uuid references projects on delete cascade, item_id uuid references items on delete set null, work_type_id uuid references work_types on delete set null, billable boolean, note text);
select std('time_rules'); create index on time_rules (org_id, user_id, position);
-- What somebody decided about a conflict or a suggestion. `key` names it.
create table time_answers (user_id uuid not null references users on delete cascade default cur_user(), key text not null, date date not null, action text not null, reason text);
select std('time_answers'); create unique index on time_answers (org_id, user_id, key);

-- ───────────── rules for timesheets ─────────────
create table time_policies (team_id uuid references teams on delete cascade, project_id uuid references projects on delete cascade, settings jsonb not null default '{}', check (num_nonnulls(team_id, project_id) <= 1));
select std('time_policies'); create unique index on time_policies (org_id, team_id, project_id) nulls not distinct;
alter table timesheets add column period_end date, add column issues jsonb not null default '[]', add column reason text;
update timesheets set period_end = week_start + 6;
create function timesheet_end() returns trigger language plpgsql as $$ begin new.period_end := coalesce(new.period_end, new.week_start + 6); return new; end $$;
create trigger timesheet_end before insert on timesheets for each row execute function timesheet_end();
-- Who has to agree, in order. `project_id` null: the person's manager.
create table timesheet_steps (timesheet_id uuid not null references timesheets on delete cascade, step int not null, project_id uuid references projects on delete cascade, reviewer_id uuid references users on delete set null, status text not null default 'pending' check (status in ('pending','approved')), decided_by uuid references users on delete set null, decided_at timestamptz);
select std('timesheet_steps'); create index on timesheet_steps (timesheet_id); create index on timesheet_steps (reviewer_id) where status = 'pending';

create table timesheet_reminders (name text not null, enabled boolean not null default true, about text not null default 'unsubmitted' check (about in ('unsubmitted','incomplete')), recipients jsonb not null default '[]', settings jsonb not null default '{}', ran jsonb not null default '{}');
select std('timesheet_reminders');
-- What was sent for which period. Without a reminder: somebody asked by hand.
create table timesheet_nudges (reminder_id uuid references timesheet_reminders on delete cascade, user_id uuid not null references users on delete cascade, period_start date not null, sent int not null default 0, last_at timestamptz, escalated_at timestamptz);
select std('timesheet_nudges'); create unique index on timesheet_nudges (reminder_id, user_id, period_start) nulls not distinct;
