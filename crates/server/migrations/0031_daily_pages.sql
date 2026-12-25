-- When a client said they would pay.
alter table documents add column promised_on date;

-- How many days of each kind of leave a full working year gives. The newest rule that has begun counts, so past years keep theirs.
create table leave_policies (kind text not null check (kind in ('vacation','sick','parental','public_holiday','other')), from_year int not null check (from_year between 2000 and 2200),
  days numeric(6,2) not null check (days between 0 and 366), carry_max numeric(6,2) not null default 0 check (carry_max between 0 and 366),
  carry_until text check (carry_until ~ '^(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$'), over text not null default 'block' check (over in ('block','warn')), note text);
select std('leave_policies'); create unique index on leave_policies (org_id, kind, from_year) where deleted_at is null;
-- What differs for one person in one year: another number of days, or days brought from before this was kept here.
create table leave_allowances (user_id uuid not null references users on delete cascade, kind text not null check (kind in ('vacation','sick','parental','public_holiday','other')), year int not null check (year between 2000 and 2200),
  days numeric(6,2) check (days between 0 and 366), carried numeric(6,2) check (carried between -366 and 366), note text);
select std('leave_allowances'); create unique index on leave_allowances (org_id, user_id, kind, year) where deleted_at is null; create index on leave_allowances (user_id);
create index on time_off (org_id, user_id, start_date);

-- What an hour is sold for and what it costs, in the organisation's currency. Billing: the project's rate for this person, the client's rate card, the default card,
-- the person's own rate, their role's. Within a card the most specific row wins: person, then role, then type of work. `r` is the role asked for when nobody is chosen yet.
create function work_rates(u uuid, r uuid, p uuid, c uuid, w uuid, d date) returns table (bill numeric, cost numeric) language sql stable as $$
  with me as (select coalesce(x.job_role_id, case when u is null then r end) job_role_id, x.bill_rate, x.cost_rate from (select 1) one left join people_profiles x on x.user_id = u and x.deleted_at is null),
  pm as (select m.job_role_id, m.bill_rate * coalesce(fx_rate(x.currency, d), 1) as bill_rate from (select 1) one left join project_members m on m.project_id = p and m.user_id = u and m.deleted_at is null left join projects x on x.id = m.project_id order by m.bill_rate is null, m.created_at limit 1),
  cards as (select x.hourly * coalesce(fx_rate(k.currency, d), 1) as rate, k.company_id is not null as own, x.user_id, x.job_role_id, x.work_type_id, x.created_at
      from rates x join rate_cards k on k.id = x.rate_card_id, me, pm
      where x.deleted_at is null and k.deleted_at is null and (k.company_id = c or (k.company_id is null and k.is_default))
        and (x.user_id is null or x.user_id = u) and (x.job_role_id is null or x.job_role_id = coalesce(pm.job_role_id, me.job_role_id)) and (x.work_type_id is null or x.work_type_id = w))
  select round(coalesce(pm.bill_rate, (select rate from cards order by own desc, user_id is null, job_role_id is null, work_type_id is null, created_at desc limit 1), nullif(me.bill_rate, 0),
           (select bill_rate from job_roles where id = coalesce(pm.job_role_id, me.job_role_id)), 0), 8),
         round(coalesce(nullif(me.cost_rate, 0), (select cost_rate from job_roles where id = coalesce(me.job_role_id, pm.job_role_id)), 0), 2)
  from me, pm $$;

-- Work and orders still to come on running projects, one row per booking, planned entry and supplier order. A booked day counts in step with what is left of it after holidays and
-- time off, today less what is logged already. Planned entries count only beyond the booking of that day, so nothing is counted twice. Looks three years ahead at most.
create function project_ahead(p uuid, c uuid) returns table (kind text, id uuid, project_id uuid, user_id uuid, date date, tentative boolean, hours numeric, value numeric, cost numeric, unpriced boolean) language sql stable as $$
  with pr as (select x.id, x.company_id, x.billing from projects x where x.deleted_at is null and x.status not in ('completed','cancelled') and (p is null or x.id = p) and (c is null or x.company_id = c)),
  b as (select x.id, x.user_id, x.job_role_id, x.project_id, x.start_date, x.end_date, x.hours_per_day, x.tentative, pr.company_id, pr.billing from bookings x join pr on pr.id = x.project_id where x.deleted_at is null and x.end_date >= org_today()),
  e as (select x.id, x.user_id, x.project_id, x.work_type_id, x.date, x.minutes / 60.0 h, x.billable, pr.company_id, pr.billing from time_entries x join pr on pr.id = x.project_id where x.deleted_at is null and x.status = 'planned' and x.date >= org_today()),
  cap as materialized (select d.user_id, d.day, d.capacity / d.contract share from people_days(org_today(), least((select max(end_date) from b), org_today() + 1095)) d where d.contract > 0 and d.user_id in (select b.user_id from b)),
  days as (select b.id, b.user_id, b.project_id, b.tentative, cap.day, b.hours_per_day * cap.share h from b join cap on cap.user_id = b.user_id and cap.day between b.start_date and b.end_date
    union all select b.id, null, b.project_id, b.tentative, g.d::date, b.hours_per_day from b cross join generate_series(greatest(b.start_date, org_today())::timestamp, least(b.end_date, org_today() + 1095)::timestamp, interval '1 day') g(d)
      where b.user_id is null and extract(isodow from g.d)::int = any((select workdays from orgs where id = cur_org())::int[])),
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
