-- Business module: base-currency figures, credit allocation and the calculations several features share.

-- *_base columns are in the organisation's currency and signed (credit notes negative), so they can be summed.
alter table documents add column fx_manual boolean not null default false,
  add column subtotal_base numeric(14,2) not null default 0, add column balance_base numeric(14,2) not null default 0;
alter table expenses add column amount_base numeric(14,2) not null default 0;
alter table deals add column value_base numeric(14,2) not null default 0;
-- A credit note settles its invoice through a pair of payments that both point back at it.
alter table payments add column credit_note_id uuid references documents on delete restrict;
alter table retainer_periods add column overage_invoice_id uuid references documents on delete set null;
-- required: this person must approve. Otherwise any one of the listed people is enough.
alter table approvals add column required boolean not null default true;

create index on approvals (object_type, object_id);
create index on documents (source_id);
create index on document_lines (source_line_id) where source_line_id is not null;
create index on time_entries (document_line_id) where document_line_id is not null;
create index on expenses (document_line_id) where document_line_id is not null;
create index on expenses (project_id);
create index on bookings (org_id, start_date, end_date);
create index on time_off (org_id, start_date, end_date);

-- The calendar date of a moment where the organisation is. An unusable time zone name falls back to UTC instead of failing every request.
create function org_date(t timestamptz) returns date language plpgsql stable as $$
declare z text;
begin
  select timezone into z from orgs where id = cur_org();
  return (t at time zone coalesce(z, 'UTC'))::date;
exception when others then return (t at time zone 'UTC')::date;
end $$;
create function org_today() returns date language sql stable as $$ select org_date(now()) $$;

-- Value of one unit of `cur` in the organisation's currency: the latest rate on or before `d`, else the earliest known one. Null when unknown.
create function fx_rate(cur text, d date) returns numeric language sql stable as $$
  select case when cur is null or cur = (select base_currency from orgs where id = cur_org()) then 1 else coalesce(
    (select rate from exchange_rates where currency = cur and date <= d and deleted_at is null order by date desc limit 1),
    (select rate from exchange_rates where currency = cur and deleted_at is null order by date limit 1)) end $$;

-- Hours each person can work on each day: contracted hours spread over workdays, less holidays and approved time off.
create function people_capacity(d1 date, d2 date) returns table (user_id uuid, day date, base numeric, off numeric, capacity numeric) language sql stable as $$
  select m.user_id, g.d::date, b.base, b.base * t.share, b.base * (1 - t.share)
  from memberships m join orgs o on o.id = m.org_id
  left join people_profiles p on p.org_id = m.org_id and p.user_id = m.user_id and p.deleted_at is null
  cross join generate_series(d1::timestamp, d2::timestamp, interval '1 day') g(d)
  cross join lateral (select case when extract(isodow from g.d)::int = any(o.workdays) and (p.start_date is null or g.d::date >= p.start_date)
      and not exists (select 1 from holidays h where h.date = g.d::date and h.deleted_at is null and (coalesce(h.region, '') = '' or h.region = p.location))
    then coalesce(p.weekly_hours, 40) / greatest(cardinality(o.workdays), 1) else 0 end base) b
  cross join lateral (select coalesce(max(case when x.half_day then 0.5 else 1 end), 0) share from time_off x
    where x.user_id = m.user_id and x.status = 'approved' and x.deleted_at is null and g.d::date between x.start_date and x.end_date) t
  where m.org_id = cur_org() and m.active and m.role <> 'guest' $$;

-- Lines of documents that have actually been issued, net of all discounts, signed and in the organisation's currency.
create view ledger_lines with (security_invoker = true) as
  select l.id, l.org_id, l.document_id, d.kind, d.number, d.status, d.issue_date, d.company_id, d.project_id, d.owner_id, d.created_at,
    l.phase_id, l.ledger_account_id, l.name, l.hours, l.source_line_id,
    round((case when d.kind = 'credit_note' then -1 else 1 end) * (case when l.amount > 0 then round(l.amount * (100 - d.discount_pct) / 100, 2) else l.amount end) * d.fx_rate, 2) as net,
    -- Subtracts an earlier prepayment, so it is billing but not revenue.
    exists (select 1 from document_lines s join documents sd on sd.id = s.document_id where s.id = l.source_line_id and sd.kind = 'prepayment_invoice') as deduction
  from document_lines l join documents d on d.id = l.document_id
  where l.deleted_at is null and d.deleted_at is null and d.status not in ('draft','pending_approval','approved','void','declined') and (not l.optional or l.selected);

-- What tracked work is worth to the client and what it cost, one row per entry or expense.
create view work_ledger with (security_invoker = true) as
  select 'time' as source, t.id, t.org_id, t.project_id, t.phase_id, t.company_id, t.user_id, t.work_type_id, t.item_id, t.date, t.minutes, case when t.billable then t.minutes else 0 end as billable_minutes,
    case when t.billable then round(t.minutes * t.bill_rate / 60, 2) else 0 end as value, round(t.minutes * t.cost_rate / 60, 2) as cost, t.document_line_id
  from time_entries t where t.deleted_at is null and t.status <> 'planned'
  union all
  select 'expense', e.id, e.org_id, e.project_id, null, (select p.company_id from projects p where p.id = e.project_id), e.user_id, null, null, e.date, 0, 0,
    case when e.billable and e.status in ('approved','reimbursed') then round(e.amount_base * (100 + e.markup_pct) / 100, 2) else 0 end, e.amount_base, e.document_line_id
  from expenses e where e.deleted_at is null and e.status in ('submitted','approved','reimbursed');

-- The one definition of project revenue, cost and margin. Null filters mean "all"; dates bound when things happened.
-- Revenue: time & materials = value of billable work, plus anything invoiced beyond it. Fixed price = contract value × progress
-- (hours used of budgeted hours, or done). Otherwise = what was invoiced. Prepayments count only when the final invoice is issued.
create function project_financials(p uuid, c uuid, d1 date, d2 date) returns table (
  project_id uuid, invoiced numeric, paid numeric, revenue numeric, labor_cost numeric, expenses numeric, bills numeric, minutes bigint, billable_minutes bigint, work_value numeric, uninvoiced numeric, contract_value numeric, quoted numeric, quoted_hours numeric, progress numeric
) language sql stable as $$
  with span as (select coalesce(d1, '0001-01-01'::date) a, coalesce(d2, '9999-12-31'::date) z),
  pr as (select x.* from projects x where x.deleted_at is null and (p is null or x.id = p) and (c is null or x.company_id = c)),
  issued as (select id from documents where deleted_at is null and status not in ('draft','pending_approval','approved','void','declined')),
  work as (select w.project_id,
      coalesce(sum(w.minutes) filter (where w.date >= a), 0) minutes, coalesce(sum(w.billable_minutes) filter (where w.date >= a), 0) billable, coalesce(sum(w.value) filter (where w.date >= a), 0) value,
      coalesce(sum(w.cost) filter (where w.date >= a and w.source = 'time'), 0) labor, coalesce(sum(w.cost) filter (where w.date >= a and w.source = 'expense'), 0) expenses,
      coalesce(sum(w.value) filter (where w.date >= a and not exists (select 1 from document_lines l join issued i on i.id = l.document_id where l.id = w.document_line_id)), 0) open_value,
      sum(w.minutes) minutes_to, coalesce(sum(w.minutes) filter (where w.date < a), 0) minutes_before
    from work_ledger w, span where w.project_id in (select id from pr) and w.date <= z group by 1),
  linked as (select w.document_line_id, sum(w.value) value from work_ledger w where w.document_line_id is not null and w.project_id in (select id from pr) group by 1),
  lines as (select l.project_id,
      coalesce(sum(l.net) filter (where l.kind = 'bill'), 0) bills,
      coalesce(sum(l.net) filter (where l.kind in ('invoice','credit_note') and not l.deduction), 0) billed,
      coalesce(sum(k.value) filter (where l.kind = 'invoice'), 0) linked
    from ledger_lines l cross join span left join linked k on k.document_line_id = l.id where l.project_id in (select id from pr) and l.issue_date between a and z group by 1),
  docs as (select d.project_id,
      coalesce(sum(d.subtotal_base) filter (where d.kind in ('invoice','prepayment_invoice','credit_note') and d.issue_date between a and z), 0) invoiced,
      sum(d.subtotal_base) filter (where root) quoted, sum(d.hours_total) filter (where root) hours
    from documents d cross join span cross join lateral (select d.kind in ('quote','order','contract') and d.status in ('accepted','closed') and not exists (select 1 from documents s where s.id = d.source_id and s.kind in ('quote','order') and s.status in ('accepted','closed') and s.deleted_at is null) root) r
    where d.project_id in (select id from pr) and d.id in (select id from issued) group by 1),
  cash as (select d.project_id, sum(round(y.amount * d.fx_rate, 2) * case when d.kind = 'credit_note' then -1 else 1 end) paid
    from payments y join documents d on d.id = y.document_id, span where y.deleted_at is null and y.credit_note_id is null and d.deleted_at is null and d.kind in ('invoice','prepayment_invoice','credit_note') and d.project_id in (select id from pr) and y.date between a and z group by 1),
  f as (select pr.id, pr.billing, coalesce(round(pr.budget_amount * coalesce(fx_rate(pr.currency, org_today()), 1), 2), docs.quoted) contract, docs.quoted, docs.hours,
      case when pr.completed_at is not null and org_date(pr.completed_at) <= z then 1 when pr.budget_hours > 0 then least(1, coalesce(work.minutes_to, 0) / 60.0 / pr.budget_hours) end at_end,
      case when pr.completed_at is not null and org_date(pr.completed_at) < a then 1 when pr.budget_hours > 0 then least(1, coalesce(work.minutes_before, 0) / 60.0 / pr.budget_hours) else 0 end at_start
    from pr cross join span left join work on work.project_id = pr.id left join docs on docs.project_id = pr.id)
  select f.id, coalesce(docs.invoiced, 0), coalesce(cash.paid, 0),
    case when f.billing = 'time_materials' then coalesce(work.value, 0) + coalesce(lines.billed, 0) - coalesce(lines.linked, 0)
         when f.billing = 'fixed' and f.contract is not null and f.at_end is not null then round(f.contract * f.at_end, 2) - round(f.contract * f.at_start, 2)
         else coalesce(lines.billed, 0) end,
    coalesce(work.labor, 0), coalesce(work.expenses, 0), coalesce(lines.bills, 0), coalesce(work.minutes, 0)::bigint, coalesce(work.billable, 0)::bigint, coalesce(work.value, 0),
    case f.billing when 'time_materials' then coalesce(work.open_value, 0) when 'fixed' then greatest(coalesce(f.contract, 0) - coalesce(docs.invoiced, 0), 0) else 0 end,
    f.contract, coalesce(f.quoted, 0), coalesce(f.hours, 0), round(f.at_end * 100, 2)
  from f left join work on work.project_id = f.id left join lines on lines.project_id = f.id left join docs on docs.project_id = f.id left join cash on cash.project_id = f.id $$;

-- Whether something owned by `u` counts toward a target.
create function mine(t budget_targets, u uuid) returns boolean language sql stable as $$
  select case t.scope when 'user' then u = t.user_id when 'team' then exists (select 1 from team_members m where m.team_id = t.team_id and m.user_id = u) else true end $$;
