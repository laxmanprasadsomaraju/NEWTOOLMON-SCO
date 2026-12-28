-- Somebody covers for a colleague who is away for some days, or takes over for good. A plan is about one person and one period; a piece is one thing of theirs.
create table cover_plans (user_id uuid not null references users on delete cascade, for_good boolean not null default false, start_date date not null, end_date date, half_day boolean not null default false,
  time_off_id uuid references time_off on delete set null, status text not null default 'proposed' check (status in ('proposed','planned','active','ended','undone','declined')), note text,
  said_yes uuid[] not null default '{}', decided_by uuid references users on delete set null, applied_at timestamptz, started_at timestamptz, ended_at timestamptz,
  -- What was opened for the people who cover, so that it is closed again: [{type, id, user_id}].
  opened jsonb not null default '[]', check (for_good = (end_date is null)), check (end_date >= start_date));
select std('cover_plans'); create index on cover_plans (user_id); create index on cover_plans (time_off_id) where time_off_id is not null; create index on cover_plans (org_id, status, start_date) where deleted_at is null;

create table cover_pieces (plan_id uuid not null references cover_plans on delete cascade, kind text not null, object_type text not null, object_id uuid not null,
  choice text not null check (choice in ('give','later','open')), to_ids uuid[] not null default '{}', hours numeric(10,2)[], job_role_id uuid references job_roles on delete set null, new_date date,
  -- Hours that needed somebody when the plan was made; shares are kept when the period changes.
  need numeric(10,2), state text not null default 'waiting' check (state in ('waiting','given','back','finished','left','gone')), why text,
  -- Values before, and as the plan left them. What differs from the second was changed by somebody since and is theirs.
  before jsonb not null default '{}', after jsonb not null default '{}');
select std('cover_pieces'); create index on cover_pieces (plan_id); create index on cover_pieces (object_id); create index on cover_pieces using gin (to_ids);
-- One thing is covered once at a time, whoever asks first.
create unique index cover_once on cover_pieces (org_id, plan_id, object_id) where deleted_at is null;

-- The hours a person's bookings ask for on each day, as if nobody were away: that is what needs cover. For somebody who has left already the usual working days count.
create function cover_hours(u uuid, d1 date, d2 date) returns table (id uuid, day date, hours numeric) language sql stable as $$
  with b as materialized (select x.* from bookings x where x.user_id = u and x.deleted_at is null and x.start_date <= d2 and x.end_date >= d1),
  s as (select least(d1, min(b.start_date)) a, greatest(d2, max(b.end_date)) z from b),
  here as (select exists (select 1 from memberships m where m.org_id = cur_org() and m.user_id = u and m.active) yes),
  p as materialized (select x.day, x.contract - x.holiday - x.blocked base from s cross join lateral people_days(s.a, s.z) x where x.user_id = u and (select yes from here) and exists (select 1 from b)
    union all select x.day, x.base from s cross join lateral usual_days(s.a, s.z) x where not (select yes from here) and exists (select 1 from b)),
  d as (select b.id, b.measure, b.hours_per_day, b.share, b.total_hours, p.day, p.base, sum(p.base) over (partition by b.id) whole from b join p on p.day between b.start_date and b.end_date where p.base > 0)
  select d.id, d.day, booked_hours(d.measure, d.hours_per_day, d.share, d.total_hours, d.base, d.base, d.whole) from d where d.day between d1 and d2 $$;
