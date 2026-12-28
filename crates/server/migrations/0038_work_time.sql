-- ───────────── utilisation targets ─────────────
-- How much of their available time people are meant to spend on billable work, from a day on. For one person, a job role, or with neither for everybody:
-- the person's counts before the role's, the role's before everybody's. 'none' says somebody has no target, which is not the same as 0 %; 'wider' goes back to the next one.
-- Without a day it has always counted.
create table utilisation_targets (user_id uuid references users on delete cascade, job_role_id uuid references job_roles on delete cascade, kind text not null default 'target' check (kind in ('target','none','wider')),
  pct numeric(5,2) check (pct between 0 and 100), starts_on date, note text, check (num_nonnulls(user_id, job_role_id) <= 1), check ((kind = 'target') = (pct is not null)));
select std('utilisation_targets');
create unique index utilisation_targets_once on utilisation_targets (org_id, coalesce(user_id, job_role_id, '00000000-0000-0000-0000-000000000000'), coalesce(starts_on, '-infinity')) where deleted_at is null;

-- Which job role somebody had from which day on, so that old weeks keep the target of the role held then.
create table job_role_history (user_id uuid not null references users on delete cascade, job_role_id uuid references job_roles on delete cascade, since date not null, org_id uuid not null default cur_org() references orgs on delete cascade, primary key (org_id, user_id, since));
select secure('job_role_history');

-- 75 was filled in for everybody, so where it is still there and nobody ever set it, it is no target anybody chose. Every other number was chosen and goes on counting for all time.
alter table people_profiles alter column billable_target drop default, alter column billable_target drop not null;
select set_config('app.system', 'on', true);
update people_profiles p set billable_target = null where billable_target = 75
  and not exists (select 1 from events e where e.org_id = p.org_id and e.object_type = 'people_profile' and e.object_id = p.id and e.data->'changes' ? 'billable_target');
insert into utilisation_targets (org_id, created_by, user_id, pct) select org_id, null, user_id, least(greatest(billable_target, 0), 100) from people_profiles where billable_target is not null and deleted_at is null;
insert into job_role_history (org_id, user_id, job_role_id, since)
  with e as (select p.org_id, p.user_id, (e.created_at at time zone o.timezone)::date d, e.id, e.data->'changes'->'job_role_id'->>'from' was, e.data->'changes'->'job_role_id'->>'to' now
      from people_profiles p join orgs o on o.id = p.org_id join events e on e.org_id = p.org_id and e.object_type = 'people_profile' and e.object_id = p.id and e.data->'changes' ? 'job_role_id' where p.deleted_at is null),
  first as (select p.org_id, p.user_id, coalesce(p.start_date, (p.created_at at time zone o.timezone)::date) d, coalesce((select e.was from e where e.user_id = p.user_id and e.org_id = p.org_id order by e.id limit 1), case when not exists (select 1 from e where e.user_id = p.user_id and e.org_id = p.org_id) then p.job_role_id::text end) role
      from people_profiles p join orgs o on o.id = p.org_id where p.deleted_at is null),
  l as (select org_id, user_id, d, role, 0 n from first union all select org_id, user_id, d, now, id from e)
  select distinct on (l.org_id, l.user_id, l.d) l.org_id, l.user_id, r.id, l.d from l left join job_roles r on r.id::text = l.role and r.org_id = l.org_id order by l.org_id, l.user_id, l.d, l.n desc;
select set_config('app.system', '', true);

-- The target of one person on one day: `via` says whose it is. `sure` is false for days before their role was recorded; the first one known stands in for those.
create function target_on(u uuid, d date) returns table (pct numeric, via text, job_role_id uuid, sure boolean) language sql stable as $$
  with r as (select h.job_role_id, h.since <= d sure from job_role_history h where h.org_id = cur_org() and h.user_id = u order by h.since <= d desc, case when h.since <= d then h.since end desc, h.since limit 1),
  t as (select x.kind, x.pct, case when x.user_id is not null then 1 when x.job_role_id is not null then 2 else 3 end lvl, coalesce(x.starts_on, '-infinity') s from utilisation_targets x
      where x.org_id = cur_org() and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= d and (x.user_id = u or x.user_id is null and (x.job_role_id is null or x.job_role_id = (select r.job_role_id from r)))),
  best as (select * from (select distinct on (lvl) lvl, kind, pct from t order by lvl, s desc) b where kind <> 'wider' order by lvl limit 1)
  select b.pct, case when b.pct is not null then (array['person','role','company'])[b.lvl] end, (select r.job_role_id from r), coalesce((select r.sure from r), false) from (select 1) one left join best b on true $$;
-- The same for everybody, as stretches of days on which nothing changes.
create function target_spans(d1 date, d2 date) returns table (user_id uuid, first_day date, last_day date, pct numeric, via text, sure boolean) language sql stable rows 200 as $$
  with who as (select m.user_id from memberships m where m.org_id = cur_org() and m.role <> 'guest' union select p.user_id from people_profiles p where p.org_id = cur_org() and p.deleted_at is null),
  marks as (select d1 d union select starts_on from utilisation_targets where deleted_at is null and starts_on > d1 and starts_on <= d2 union select since from job_role_history where since > d1 and since <= d2),
  spans as (select d a, coalesce(lead(d) over (order by d) - 1, d2) z from marks)
  select w.user_id, s.a, s.z, t.pct, t.via, t.sure from who w cross join spans s cross join lateral target_on(w.user_id, s.a) t $$;

-- `billable_target` on the profile stays a short way to set a person's own target from today on, and shows the one that counts today.
create function profile_kept() returns trigger language plpgsql as $$
declare today date := org_today();
begin
  if tg_op = 'INSERT' or new.job_role_id is distinct from old.job_role_id then
    insert into job_role_history (org_id, user_id, job_role_id, since) values (new.org_id, new.user_id, new.job_role_id, case when tg_op = 'INSERT' then least(new.start_date, today) else today end)
      on conflict (org_id, user_id, since) do update set job_role_id = excluded.job_role_id;
  end if;
  if pg_trigger_depth() = 1 and (tg_op = 'INSERT' and new.billable_target is not null or tg_op = 'UPDATE' and new.billable_target is distinct from old.billable_target) then
    update utilisation_targets set kind = case when new.billable_target is null then 'wider' else 'target' end, pct = new.billable_target where org_id = new.org_id and user_id = new.user_id and starts_on = today and deleted_at is null;
    if not found then insert into utilisation_targets (org_id, user_id, kind, pct, starts_on) values (new.org_id, new.user_id, case when new.billable_target is null then 'wider' else 'target' end, new.billable_target, today); end if;
  end if;
  return null;
end $$;
create trigger kept after insert or update of job_role_id, billable_target on people_profiles for each row execute function profile_kept();
create function own_target(o uuid, u uuid, d date) returns numeric language sql stable as $$
  select x.pct from utilisation_targets x where x.org_id = o and x.user_id = u and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= d order by coalesce(x.starts_on, '-infinity') desc limit 1 $$;
create function target_shown() returns trigger language plpgsql as $$
begin
  if pg_trigger_depth() = 1 and new.user_id is not null then update people_profiles p set billable_target = own_target(p.org_id, p.user_id, org_today()) where p.org_id = new.org_id and p.user_id = new.user_id and p.billable_target is distinct from own_target(p.org_id, p.user_id, org_today()); end if;
  return null;
end $$;
create trigger shown after insert or update on utilisation_targets for each row execute function target_shown();

-- ───────────── what a booking takes ─────────────
-- Somebody books hours a day, a share of the day, or hours in all. What they said is kept, and the hours of each day are worked out from it when asked for,
-- so other dates, a holiday or another working week change the days and not what was meant. `hours_per_day` then holds the average when it was saved.
alter table bookings add column measure text not null default 'hours' check (measure in ('hours','share','total')), add column share numeric(5,2) check (share > 0 and share <= 100), add column total_hours numeric(8,2) check (total_hours > 0),
  add check (measure <> 'share' or share is not null), add check (measure <> 'total' or total_hours is not null);
-- One day of it: `base` is the working day without holidays, `cap` that without time off, `sum_cap` the latter over the whole booking.
create function booked_hours(measure text, hpd numeric, share numeric, total numeric, base numeric, cap numeric, sum_cap numeric) returns numeric language sql immutable as $$
  select case measure when 'share' then base * share / 100 when 'total' then coalesce(total * cap / nullif(sum_cap, 0), 0) else hpd end $$;
-- The usual working days, for work nobody is chosen for yet.
create function usual_days(d1 date, d2 date) returns table (day date, base numeric) language sql stable as $$
  select g.d::date, o.hours_per_day * (1 - h.share) from orgs o cross join generate_series(d1::timestamp, d2::timestamp, interval '1 day') g(d)
    cross join lateral (select coalesce(max(case when x.half_day then 0.5 else 1 end), 0) share from holidays x left join holiday_calendars c on c.id = x.calendar_id where x.date = g.d::date and x.deleted_at is null and case when x.calendar_id is null then coalesce(x.region, '') = '' else c.is_default and c.deleted_at is null end) h
    where o.id = cur_org() and extract(isodow from g.d)::int = any(o.workdays) and h.share < 1 $$;
-- Every working day of every booking. `hours` is what is booked, `net` what is left of it after time off.
create function booking_days(d1 date, d2 date) returns table (id uuid, user_id uuid, job_role_id uuid, project_id uuid, item_id uuid, tentative boolean, day date, hours numeric, net numeric) language sql stable as $$
  with b as materialized (select x.* from bookings x where x.deleted_at is null and x.start_date <= d2 and x.end_date >= d1),
  s as (select least(d1, min(b.start_date) filter (where b.measure = 'total')) a, greatest(d2, max(b.end_date) filter (where b.measure = 'total')) z from b),
  p as materialized (select x.user_id, x.day, x.contract - x.holiday - x.blocked base, x.capacity cap from s cross join lateral people_days(s.a, s.z) x where exists (select 1 from b) and x.user_id in (select b.user_id from b)),
  u as materialized (select x.day, x.base from s cross join lateral usual_days(s.a, s.z) x where exists (select 1 from b where b.user_id is null)),
  d as (select b.id, p.day, p.base, p.cap from b join p on p.user_id = b.user_id and p.day between b.start_date and b.end_date where p.base > 0 union all select b.id, u.day, u.base, u.base from b join u on b.user_id is null and u.day between b.start_date and b.end_date),
  t as (select d.id, sum(d.cap) cap from d group by 1)
  select b.id, b.user_id, b.job_role_id, b.project_id, b.item_id, b.tentative, d.day, h.h, case when b.measure = 'total' then h.h else h.h * d.cap / d.base end
    from d join b on b.id = d.id join t on t.id = d.id cross join lateral (select booked_hours(b.measure, b.hours_per_day, b.share, b.total_hours, d.base, d.cap, t.cap) h) h where d.day between d1 and d2 $$;
-- As in 0031, from the days above.
create or replace function project_ahead(p uuid, c uuid) returns table (kind text, id uuid, project_id uuid, user_id uuid, date date, tentative boolean, hours numeric, value numeric, cost numeric, unpriced boolean) language sql stable as $$
  with pr as (select x.id, x.company_id, x.billing from projects x where x.deleted_at is null and x.status not in ('completed','cancelled') and (p is null or x.id = p) and (c is null or x.company_id = c)),
  b as (select x.id, x.user_id, x.job_role_id, x.project_id, x.start_date, x.end_date, x.tentative, pr.company_id, pr.billing from bookings x join pr on pr.id = x.project_id where x.deleted_at is null and x.end_date >= org_today()),
  e as (select x.id, x.user_id, x.project_id, x.work_type_id, x.date, x.minutes / 60.0 h, x.billable, pr.company_id, pr.billing from time_entries x join pr on pr.id = x.project_id where x.deleted_at is null and x.status = 'planned' and x.date >= org_today()),
  days as (select d.id, d.user_id, d.project_id, d.tentative, d.day, d.net h from booking_days(org_today(), least((select max(end_date) from b), org_today() + 1095)) d where d.id in (select b.id from b)),
  done as (select x.user_id, x.project_id, sum(x.minutes) / 60.0 h from time_entries x where x.deleted_at is null and x.status <> 'planned' and x.date = org_today() and x.project_id in (select pr.id from pr) group by 1, 2),
  firm as (select days.user_id, days.project_id, days.day, sum(days.h) h from days where not days.tentative and days.user_id is not null group by 1, 2, 3),
  booked as (select days.id, sum(case when done.h is null or days.day <> org_today() or days.tentative then days.h else days.h * greatest(firm.h - done.h, 0) / nullif(firm.h, 0) end) h
    from days left join firm on firm.user_id = days.user_id and firm.project_id = days.project_id and firm.day = days.day left join done on done.user_id = days.user_id and done.project_id = days.project_id group by 1),
  plan as (select e.user_id, e.project_id, e.date, sum(e.h) h from e group by 1, 2, 3),
  extra as (select e.id, e.h * greatest(plan.h - greatest(coalesce(firm.h, 0), case when e.date = org_today() then coalesce(done.h, 0) else 0 end), 0) / nullif(plan.h, 0) h
    from e join plan on plan.user_id = e.user_id and plan.project_id = e.project_id and plan.date = e.date left join firm on firm.user_id = e.user_id and firm.project_id = e.project_id and firm.day = e.date left join done on done.user_id = e.user_id and done.project_id = e.project_id)
  select 'bookings', b.id, b.project_id, b.user_id, greatest(b.start_date, org_today()), b.tentative, booked.h, case when b.billing = 'time_materials' then round(booked.h * r.bill, 2) else 0 end, round(booked.h * r.cost, 2), r.cost = 0
    from b join booked on booked.id = b.id cross join lateral work_rates(b.user_id, b.job_role_id, b.project_id, b.company_id, null, org_today()) r where booked.h > 0
  union all select 'time_entries', e.id, e.project_id, e.user_id, e.date, false, extra.h, case when e.billing = 'time_materials' and e.billable then round(extra.h * r.bill, 2) else 0 end, round(extra.h * r.cost, 2), r.cost = 0
    from e join extra on extra.id = e.id cross join lateral work_rates(e.user_id, null, e.project_id, e.company_id, e.work_type_id, org_today()) r where extra.h > 0
  union all select 'documents', o.id, o.project_id, null, coalesce(o.due_date, o.issue_date), false, 0, 0, o.subtotal_base - o.billed, false
    from (select d.*, coalesce((select sum(l.net) from ledger_lines l join documents s on s.id = l.document_id where s.source_id = d.id and l.kind = 'bill'), 0) billed from documents d join pr on pr.id = d.project_id
      where d.kind = 'purchase_order' and d.status in ('sent','viewed','accepted','received') and d.deleted_at is null) o where o.subtotal_base > o.billed $$;

-- ───────────── meetings ─────────────
-- What a meeting is about, so that the time spent in it goes to the right place afterwards; how it repeats; who else is asked; what it uses.
alter table activities add column project_id uuid references projects on delete set null, add column phase_id uuid references project_phases on delete set null, add column item_id uuid references items on delete set null, add column work_type_id uuid references work_types on delete set null,
  add column billable boolean, add column place text, add column video_url text check (video_url ~* '^https?://'), add column all_day boolean not null default false, add column private boolean not null default false, add column shows_as text not null default 'busy' check (shows_as in ('busy','free')),
  add column repeats jsonb, add column series_id uuid references activities on delete set null, add column reminders jsonb not null default '[]', add column reminded text[] not null default '{}', add column guests jsonb not null default '[]', add column resource_ids uuid[] not null default '{}';
create index on activities (project_id); create index on activities (item_id) where item_id is not null; create index on activities (series_id, starts_at) where series_id is not null; create index on activities (starts_at) where deleted_at is null and reminders <> '[]';
-- Only those who are in a private meeting know what it is about, whatever their role.
create policy private on activities as restrictive using (not private or created_by = cur_user() or owner_id = cur_user() or cur_user() = any(attendee_ids) or current_setting('app.trusted', true) = 'on');
-- To everybody else it is a time that is taken, nothing more.
create function private_meetings(users uuid[], a timestamptz, z timestamptz) returns table (id uuid, user_id uuid, starts_at timestamptz, ends_at timestamptz) language plpgsql as $$
declare was text := current_setting('app.trusted', true);
begin
  perform set_config('app.trusted', 'on', true);
  return query select x.id, u.id, x.starts_at, case when x.ends_at > x.starts_at then x.ends_at else x.starts_at + interval '30 minutes' end from activities x join unnest(users) u(id) on x.owner_id = u.id or u.id = any(x.attendee_ids)
    where x.org_id = cur_org() and x.deleted_at is null and x.private and x.shows_as = 'busy' and x.kind in ('call','meeting') and x.starts_at < z and greatest(x.ends_at, x.starts_at + interval '1 minute') > a
      and x.owner_id is distinct from cur_user() and x.created_by is distinct from cur_user() and not coalesce(cur_user() = any(x.attendee_ids), false);
  perform set_config('app.trusted', coalesce(was, ''), true);
end $$;

-- Rooms, cars and equipment that people share.
create extension if not exists btree_gist;
create table bookable_resources (name text not null, kind text not null default 'room' check (kind in ('room','equipment','vehicle','other')), place text, seats int check (seats between 1 and 100000), note text, active boolean not null default true);
select std('bookable_resources');
-- When each is in use. Kept by the trigger below on every way a meeting can change; the constraint is what makes using one twice impossible, also when two people press the button at once.
create table resource_uses (resource_id uuid not null references bookable_resources on delete cascade, activity_id uuid not null references activities on delete cascade, during tstzrange not null, org_id uuid not null default cur_org() references orgs on delete cascade, primary key (resource_id, activity_id),
  constraint resource_uses_once exclude using gist (resource_id with =, during with &&) deferrable initially immediate);
select secure('resource_uses'); create index on resource_uses (activity_id);
create function resources_kept() returns trigger language plpgsql as $$
begin
  delete from resource_uses where activity_id = new.id;
  if new.deleted_at is null and new.starts_at is not null and cardinality(new.resource_ids) > 0 then
    insert into resource_uses (org_id, resource_id, activity_id, during) select distinct new.org_id, r, new.id, tstzrange(new.starts_at, greatest(new.ends_at, new.starts_at + interval '15 minutes')) from unnest(new.resource_ids) r;
  end if;
  return null;
end $$;
create trigger resources after insert or update of resource_ids, starts_at, ends_at, deleted_at on activities for each row execute function resources_kept();
