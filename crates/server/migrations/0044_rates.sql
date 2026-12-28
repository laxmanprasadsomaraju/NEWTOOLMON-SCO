-- ───────────── levels ─────────────
-- How far along somebody is: Analyst, Consultant, Senior, Partner. The organisation's own list, lowest first. A level can have a price and a cost of its own, used when nothing nearer says one.
create table job_levels (name text not null, position double precision not null default 0, color text, bill_rate numeric(14,2) not null default 0 check (bill_rate >= 0), cost_rate numeric(14,2) not null default 0 check (cost_rate >= 0));
select std('job_levels');
alter table rates add column job_level_id uuid references job_levels on delete cascade; create index on rates (rate_card_id);

-- ───────────── one change for many ─────────────
-- What was asked for, what it changed, and what stood there before, so that it can be taken back until its day comes.
create table rate_changes (name text not null, kind text not null check (kind in ('raise','reprice')), starts_on date not null, settings jsonb not null default '{}', result jsonb not null default '{}', undone_at timestamptz, undone_by uuid references users on delete set null);
select std('rate_changes');
alter table rate_cards add column change_id uuid references rate_changes on delete set null;

-- ───────────── what a person costs and is sold for, from a day on ─────────────
-- Each row counts from its day until the next one. Without a day it has always counted. 0 means: nothing of their own, so the role or level decides.
create table person_rates (user_id uuid not null references users on delete cascade, starts_on date, job_level_id uuid references job_levels on delete set null, cost_rate numeric(14,2) not null default 0 check (cost_rate >= 0), bill_rate numeric(14,2) not null default 0 check (bill_rate >= 0),
  note text, change_id uuid references rate_changes on delete set null);
select std('person_rates');
create unique index person_rates_once on person_rates (org_id, user_id, coalesce(starts_on, '-infinity')) where deleted_at is null;
create index on person_rates (user_id, starts_on desc nulls last) where deleted_at is null;
alter table people_profiles add column job_level_id uuid references job_levels on delete set null, add column employment text not null default 'employee' check (employment in ('employee','freelancer'));

-- ───────────── different in each project ─────────────
-- Several lines for one person are periods: the one that began last counts. The dates are about role, level and price; being on the project isn't.
alter table project_members add column job_level_id uuid references job_levels on delete set null, add column cost_rate numeric(14,2) check (cost_rate >= 0), add column bill_per text not null default 'hour' check (bill_per in ('hour','day')),
  add column day_hours numeric(5,2) check (day_hours > 0 and day_hours <= 24), add column discount_pct numeric(7,4) check (discount_pct between 0 and 100), add column starts_on date, add column ends_on date, add column note text, add check (ends_on >= starts_on);
create index on project_members (project_id, user_id) where deleted_at is null;
-- Off the usual price for a whole project or client, and on top for a type of work such as weekends.
alter table projects add column rate_discount_pct numeric(7,4) check (rate_discount_pct between 0 and 100);
alter table companies add column rate_discount_pct numeric(7,4) check (rate_discount_pct between 0 and 100);
alter table work_types add column surcharge_pct numeric(7,4) check (surcharge_pct between 0 and 1000);

-- ───────────── a salary somebody chose to keep ─────────────
-- Sealed, and in a column called `secret`, which every export leaves out. Only people who look after finance open it, never an agent.
create table person_salaries (user_id uuid not null references users on delete cascade, secret text not null, changed_by uuid references users on delete set null default cur_user(), changed_at timestamptz not null default now());
select std('person_salaries'); create unique index on person_salaries (org_id, user_id) where deleted_at is null; create index on person_salaries (user_id);

-- ───────────── the profile shows what counts today ─────────────
-- What people have now has always counted; no figure moves.
select set_config('app.system', 'on', true);
insert into person_rates (org_id, created_by, user_id, cost_rate, bill_rate) select org_id, null, user_id, greatest(cost_rate, 0), greatest(bill_rate, 0) from people_profiles where deleted_at is null and (cost_rate > 0 or bill_rate > 0);
select set_config('app.system', '', true);

create function person_rate_on(o uuid, u uuid, d date) returns person_rates language sql stable as $$
  select x from person_rates x where x.org_id = o and x.user_id = u and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= d order by coalesce(x.starts_on, '-infinity') desc limit 1 $$;
-- Setting it on the profile is setting it from today on. The first cost or price somebody ever gets counts for the time before, too: until then there was none.
create function profile_rates_kept() returns trigger language plpgsql as $$
declare today date := org_today(); was person_rates;
begin
  if pg_trigger_depth() > 1 or new.deleted_at is not null then return null; end if;
  if tg_op = 'INSERT' then if new.cost_rate = 0 and new.bill_rate = 0 and new.job_level_id is null then return null; end if;
  elsif (new.cost_rate, new.bill_rate, new.job_level_id) is not distinct from (old.cost_rate, old.bill_rate, old.job_level_id) then return null; end if;
  if not exists (select 1 from person_rates where org_id = new.org_id and user_id = new.user_id and deleted_at is null and coalesce(starts_on, '-infinity') <= today) then
    insert into person_rates (org_id, user_id, cost_rate, bill_rate, job_level_id) values (new.org_id, new.user_id, new.cost_rate, new.bill_rate, new.job_level_id); return null;
  end if;
  update person_rates x set cost_rate = case when f.cost then new.cost_rate else x.cost_rate end, bill_rate = case when f.bill then new.bill_rate else x.bill_rate end, job_level_id = case when f.lvl then new.job_level_id else x.job_level_id end
    from (select bool_and(cost_rate = 0) cost, bool_and(bill_rate = 0) bill, bool_and(job_level_id is null) lvl from person_rates where org_id = new.org_id and user_id = new.user_id and deleted_at is null and coalesce(starts_on, '-infinity') <= today) f
    where x.org_id = new.org_id and x.user_id = new.user_id and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= today and (f.cost and new.cost_rate <> 0 or f.bill and new.bill_rate <> 0 or f.lvl and new.job_level_id is not null);
  was := person_rate_on(new.org_id, new.user_id, today);
  if (was.cost_rate, was.bill_rate, was.job_level_id) is distinct from (new.cost_rate, new.bill_rate, new.job_level_id) then
    insert into person_rates (org_id, user_id, starts_on, cost_rate, bill_rate, job_level_id) values (new.org_id, new.user_id, today, new.cost_rate, new.bill_rate, new.job_level_id)
      on conflict (org_id, user_id, coalesce(starts_on, '-infinity')) where deleted_at is null do update set cost_rate = excluded.cost_rate, bill_rate = excluded.bill_rate, job_level_id = excluded.job_level_id;
  end if;
  return null;
end $$;
create trigger rates_kept after insert or update of cost_rate, bill_rate, job_level_id on people_profiles for each row execute function profile_rates_kept();
create function show_rates(o uuid, u uuid) returns void language sql as $$
  update people_profiles p set cost_rate = coalesce(x.cost_rate, 0), bill_rate = coalesce(x.bill_rate, 0), job_level_id = x.job_level_id from (select (person_rate_on(o, u, org_today())).*) x
    where p.org_id = o and p.user_id = u and (p.cost_rate, p.bill_rate, p.job_level_id) is distinct from (coalesce(x.cost_rate, 0), coalesce(x.bill_rate, 0), x.job_level_id) $$;
create function person_rates_shown() returns trigger language plpgsql as $$
begin
  if pg_trigger_depth() > 1 then return null; end if;
  if tg_op = 'INSERT' then insert into people_profiles (org_id, user_id) values (new.org_id, new.user_id) on conflict do nothing; end if;
  perform show_rates(new.org_id, new.user_id); if tg_op = 'UPDATE' and old.user_id <> new.user_id then perform show_rates(new.org_id, old.user_id); end if;
  return null;
end $$;
create trigger shown after insert or update on person_rates for each row execute function person_rates_shown();

-- ───────────── what an hour is sold for and costs ─────────────
-- The role of a day comes from the roles over time; the first one known stands in for the days before it.
create function role_on(u uuid, d date) returns uuid language sql stable as $$
  select h.job_role_id from job_role_history h where h.org_id = cur_org() and h.user_id = u order by h.since <= d desc, case when h.since <= d then h.since end desc, h.since limit 1 $$;
-- The nearest answer wins. Price: agreed for the person on the project → the client's rate card → the default rate card → the person's own → their role's → their level's.
-- On a card: person before role before level before type of work. On a project, role and level are the ones held there.
-- One percentage comes off, unless the price was agreed for the project: the person's there, else the project's, else the client's (not off the client's own card).
-- A type of work can put a percentage on top, unless the card already has a price for that very type. Cost: on the project → the person's → their role's → their level's.
-- `rate_reasons` tells the same story step by step; the test `the_reasons_and_the_price_agree` holds the two together.
drop function work_rates(uuid, uuid, uuid, uuid, uuid, date);
create function work_rates(u uuid, r uuid, p uuid, c uuid, w uuid, d date, l uuid default null) returns table (bill numeric, cost numeric) language sql stable as $$
  select round(coalesce(b.agreed, b.base * (100 - coalesce(b.off, 0)) / 100) * (100 + case when b.card_type and b.agreed is null then 0 else coalesce((select t.surcharge_pct from work_types t where t.id = w), 0) end) / 100, 8),
         round(coalesce(b.m_cost, nullif(b.p_cost, 0), nullif((select x.cost_rate from job_roles x where x.id = coalesce(b.p_role, b.m_role)), 0), (select x.cost_rate from job_levels x where x.id = coalesce(b.p_level, b.m_level)), 0), 2)
  from (select a.*, k.card_type, case when a.agreed is null then coalesce(a.m_off, a.x_off, case when k.own then null else (select y.rate_discount_pct from companies y where y.id = c) end) end off,
        case when a.agreed is null then coalesce(k.rate, nullif(a.p_bill, 0), nullif((select x.bill_rate from job_roles x where x.id = coalesce(a.m_role, a.p_role)), 0), (select x.bill_rate from job_levels x where x.id = coalesce(a.m_level, a.p_level)), 0) end base
    from (select m.bill_rate / case when m.bill_per = 'day' then coalesce(m.day_hours, nullif((select o.hours_per_day from orgs o where o.id = cur_org()), 0), 8) else 1 end * case when m.bill_rate is not null then coalesce(fx_rate(x.currency, d), 1) end agreed,
          m.job_role_id m_role, m.job_level_id m_level, m.cost_rate m_cost, m.discount_pct m_off, x.rate_discount_pct x_off, q.cost_rate p_cost, q.bill_rate p_bill, case when u is null then r else role_on(u, d) end p_role, case when u is null then l else q.job_level_id end p_level
        from (select 1) one left join projects x on x.id = p
          left join lateral (select n.* from project_members n where n.project_id = p and n.user_id = u and n.deleted_at is null and d between coalesce(n.starts_on, '-infinity') and coalesce(n.ends_on, 'infinity') order by coalesce(n.starts_on, '-infinity') desc, n.bill_rate is null, n.created_at, n.id limit 1) m on true
          left join lateral (select v.cost_rate, v.bill_rate, v.job_level_id from person_rates v where v.user_id = u and v.deleted_at is null and coalesce(v.starts_on, '-infinity') <= d order by v.starts_on desc nulls last limit 1) q on true) a
      left join lateral (select t.hourly * coalesce(fx_rate(g.currency, d), 1) rate, g.company_id is not null own, t.work_type_id is not null card_type from rate_cards g join rates t on t.rate_card_id = g.id
          where a.agreed is null and t.deleted_at is null and g.deleted_at is null and (g.company_id = c or g.company_id is null and g.is_default) and d between coalesce(g.valid_from, '-infinity') and coalesce(g.valid_to, 'infinity')
            and (t.user_id is null or t.user_id = u) and (t.job_role_id is null or t.job_role_id = coalesce(a.m_role, a.p_role)) and (t.job_level_id is null or t.job_level_id = coalesce(a.m_level, a.p_level)) and (t.work_type_id is null or t.work_type_id = w)
          order by g.company_id is not null desc, t.user_id is null, t.job_role_id is null, t.job_level_id is null, t.work_type_id is null, t.created_at desc limit 1) k on true) b $$;

-- Everything that had a say, nearest first, for the same question: what each says, whether it counts on that day, and which one wins.
create function rate_reasons(u uuid, r uuid, p uuid, c uuid, w uuid, d date, l uuid default null) returns jsonb language sql stable as $$
  with a as (select x.id project_id, x.name project, x.currency, x.rate_discount_pct x_off, to_jsonb(m) m, to_jsonb(q) q, case when u is null then r else role_on(u, d) end p_role, case when u is null then l else q.job_level_id end p_level,
        coalesce(m.job_role_id, case when u is null then r else role_on(u, d) end) role_id, coalesce(m.job_level_id, case when u is null then l else q.job_level_id end) level_id, coalesce(m.day_hours, nullif(o.hours_per_day, 0), 8) day_hours, m.bill_per, m.bill_rate m_bill, fx_rate(x.currency, d) fx
      from orgs o left join projects x on x.id = p
        left join lateral (select n.* from project_members n where n.project_id = p and n.user_id = u and n.deleted_at is null and d between coalesce(n.starts_on, '-infinity') and coalesce(n.ends_on, 'infinity') order by coalesce(n.starts_on, '-infinity') desc, n.bill_rate is null, n.created_at, n.id limit 1) m on true
        left join lateral (select v.* from person_rates v where v.user_id = u and v.deleted_at is null and coalesce(v.starts_on, '-infinity') <= d order by v.starts_on desc nulls last limit 1) q on true where o.id = cur_org()),
  k as (select t.id, g.id card_id, g.name card, g.currency, g.company_id, t.hourly, t.user_id, t.job_role_id, t.job_level_id, t.work_type_id, t.hourly * coalesce(fx_rate(g.currency, d), 1) rate, row_number() over (order by g.company_id is not null desc, t.user_id is null, t.job_role_id is null, t.job_level_id is null, t.work_type_id is null, t.created_at desc) n
      from a, rate_cards g join rates t on t.rate_card_id = g.id where t.deleted_at is null and g.deleted_at is null and (g.company_id = c or g.company_id is null and g.is_default) and d between coalesce(g.valid_from, '-infinity') and coalesce(g.valid_to, 'infinity')
        and (t.user_id is null or t.user_id = u) and (t.job_role_id is null or t.job_role_id = a.role_id) and (t.job_level_id is null or t.job_level_id = a.level_id) and (t.work_type_id is null or t.work_type_id = w))
  select jsonb_build_object('project', case when a.project_id is not null then jsonb_build_object('id', a.project_id, 'name', a.project, 'currency', a.currency, 'fx', a.fx, 'off', a.x_off) end, 'member', a.m, 'day_hours', a.day_hours, 'person', a.q,
      'agreed', case when a.m_bill is not null then a.m_bill / case when a.bill_per = 'day' then a.day_hours else 1 end * coalesce(a.fx, 1) end,
      'role', (select jsonb_build_object('id', z.id, 'name', z.name, 'bill_rate', z.bill_rate) from job_roles z where z.id = a.role_id), 'cost_role', (select jsonb_build_object('id', z.id, 'name', z.name, 'cost_rate', z.cost_rate) from job_roles z where z.id = coalesce(a.p_role, a.role_id)),
      'level', (select jsonb_build_object('id', z.id, 'name', z.name, 'bill_rate', z.bill_rate) from job_levels z where z.id = a.level_id), 'cost_level', (select jsonb_build_object('id', z.id, 'name', z.name, 'cost_rate', z.cost_rate) from job_levels z where z.id = coalesce(a.p_level, a.level_id)),
      'company', (select jsonb_build_object('id', z.id, 'name', z.name, 'off', z.rate_discount_pct) from companies z where z.id = c), 'work_type', (select jsonb_build_object('id', z.id, 'name', z.name, 'surcharge', z.surcharge_pct) from work_types z where z.id = w),
      'cards', coalesce((select jsonb_agg(to_jsonb(k) order by k.n) from k), '[]')) from a $$;

-- As in 0038, with the price of each day: what somebody booked until summer costs may change in March.
create or replace function project_ahead(p uuid, c uuid) returns table (kind text, id uuid, project_id uuid, user_id uuid, date date, tentative boolean, hours numeric, value numeric, cost numeric, unpriced boolean) language sql stable as $$
  with pr as (select x.id, x.company_id, x.billing from projects x where x.deleted_at is null and x.status not in ('completed','cancelled') and (p is null or x.id = p) and (c is null or x.company_id = c)),
  b as (select x.id, x.user_id, x.job_role_id, x.project_id, x.start_date, x.end_date, x.tentative, pr.company_id, pr.billing from bookings x join pr on pr.id = x.project_id where x.deleted_at is null and x.end_date >= org_today()),
  e as (select x.id, x.user_id, x.project_id, x.work_type_id, x.date, x.minutes / 60.0 h, x.billable, pr.company_id, pr.billing from time_entries x join pr on pr.id = x.project_id where x.deleted_at is null and x.status = 'planned' and x.date >= org_today()),
  marks as (select d from (select org_today() union select starts_on from person_rates where deleted_at is null union select starts_on from project_members where deleted_at is null union select ends_on + 1 from project_members where deleted_at is null
    union select valid_from from rate_cards where deleted_at is null union select valid_to + 1 from rate_cards where deleted_at is null union select since from job_role_history) x(d) where d >= org_today()),
  spans as materialized (select d a, coalesce(lead(d) over (order by d) - 1, 'infinity'::date) z from marks),
  days as (select d.id, d.user_id, d.project_id, d.tentative, d.day, d.net h from booking_days(org_today(), least((select max(end_date) from b), org_today() + 1095)) d where d.id in (select b.id from b)),
  done as (select x.user_id, x.project_id, sum(x.minutes) / 60.0 h from time_entries x where x.deleted_at is null and x.status <> 'planned' and x.date = org_today() and x.project_id in (select pr.id from pr) group by 1, 2),
  firm as (select days.user_id, days.project_id, days.day, sum(days.h) h from days where not days.tentative and days.user_id is not null group by 1, 2, 3),
  booked as (select days.id, s.a, sum(case when done.h is null or days.day <> org_today() or days.tentative then days.h else days.h * greatest(firm.h - done.h, 0) / nullif(firm.h, 0) end) h
    from days join spans s on days.day between s.a and s.z left join firm on firm.user_id = days.user_id and firm.project_id = days.project_id and firm.day = days.day left join done on done.user_id = days.user_id and done.project_id = days.project_id group by 1, 2),
  plan as (select e.user_id, e.project_id, e.date, sum(e.h) h from e group by 1, 2, 3),
  extra as (select e.id, e.h * greatest(plan.h - greatest(coalesce(firm.h, 0), case when e.date = org_today() then coalesce(done.h, 0) else 0 end), 0) / nullif(plan.h, 0) h
    from e join plan on plan.user_id = e.user_id and plan.project_id = e.project_id and plan.date = e.date left join firm on firm.user_id = e.user_id and firm.project_id = e.project_id and firm.day = e.date left join done on done.user_id = e.user_id and done.project_id = e.project_id)
  select 'bookings', b.id, b.project_id, b.user_id, greatest(b.start_date, org_today()), b.tentative, sum(booked.h), case when b.billing = 'time_materials' then round(sum(booked.h * r.bill), 2) else 0 end, round(sum(booked.h * r.cost), 2), bool_or(r.cost = 0)
    from b join booked on booked.id = b.id cross join lateral work_rates(b.user_id, b.job_role_id, b.project_id, b.company_id, null, booked.a) r where booked.h > 0 group by b.id, b.project_id, b.user_id, b.start_date, b.tentative, b.billing
  union all select 'time_entries', e.id, e.project_id, e.user_id, e.date, false, extra.h, case when e.billing = 'time_materials' and e.billable then round(extra.h * r.bill, 2) else 0 end, round(extra.h * r.cost, 2), r.cost = 0
    from e join extra on extra.id = e.id cross join lateral work_rates(e.user_id, null, e.project_id, e.company_id, e.work_type_id, e.date) r where extra.h > 0
  union all select 'documents', o.id, o.project_id, null, coalesce(o.due_date, o.issue_date), false, 0, 0, o.subtotal_base - o.billed, false
    from (select d.*, coalesce((select sum(l.net) from ledger_lines l join documents s on s.id = l.document_id where s.source_id = d.id and l.kind = 'bill'), 0) billed from documents d join pr on pr.id = d.project_id
      where d.kind = 'purchase_order' and d.status in ('sent','viewed','accepted','received') and d.deleted_at is null) o where o.subtotal_base > o.billed $$;
