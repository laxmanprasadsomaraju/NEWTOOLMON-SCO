-- ───────────── a maximum on work billed by time ─────────────
alter table projects add column cap_amount numeric(14,2) check (cap_amount >= 0), add column cap_then text not null default 'warn' check (cap_then in ('warn','approval','not_billable')), add column cap_expenses boolean not null default false,
  add column cap_levels jsonb not null default '[75, 90, 100]', add column cap_told int not null default 0, add column cap_checked_at timestamptz;
alter table project_phases add column cap_amount numeric(14,2) check (cap_amount >= 0);
-- Somebody decided that this invoice may go over a maximum or a client's order.
alter table documents add column allow_over boolean not null default false;
-- On an invoice for several projects each line says which one it bills.
alter table document_lines add column project_id uuid references projects on delete set null; create index on document_lines (project_id) where project_id is not null; create index on document_lines (source_line_id) where source_line_id is not null;
-- ───────────── a price paid in parts ─────────────
-- A part is an amount, or a percentage of the agreed price. It can be invoiced once its phase is done, its day has come, or somebody says so.
create table billing_parts (project_id uuid not null references projects on delete cascade, name text not null, position double precision not null default 0, amount numeric(14,2) check (amount > 0), percent numeric(7,4) check (percent > 0 and percent <= 100),
  phase_id uuid references project_phases on delete set null, due_on date, reached_on date, check (num_nonnulls(amount, percent) = 1), check (num_nonnulls(phase_id, due_on) <= 1));
select std('billing_parts'); create index on billing_parts (project_id); create index on billing_parts (phase_id) where phase_id is not null;
create policy reach on billing_parts as restrictive using (not (select limited()) or exists (select 1 from projects p where p.id = project_id));
alter table document_lines add column billing_part_id uuid references billing_parts on delete set null; create index on document_lines (billing_part_id) where billing_part_id is not null;

-- ───────────── orders clients send us ─────────────
create table client_orders (company_id uuid not null references companies on delete cascade, number text not null, title text, amount numeric(14,2) not null check (amount >= 0), currency text, start_date date, end_date date, status text not null default 'active' check (status in ('active','closed')),
  project_ids uuid[] not null default '{}', owner_id uuid references users on delete set null, levels jsonb not null default '[80, 100]', warn_days int not null default 30 check (warn_days between 0 and 365), note text, told int not null default 0, told_end date, checked_at timestamptz, check (end_date >= start_date));
select std('client_orders'); create index on client_orders (company_id); create index on client_orders (owner_id) where owner_id is not null;
create unique index on client_orders (org_id, company_id, lower(number)) where deleted_at is null;
create policy reach on client_orders as restrictive using (not (select limited()) or company_id = any((select ids('app.clients'))::uuid[]) or project_ids && ((select ids('app.projects'))::uuid[]) or created_by = cur_user());
-- The number stays on an invoice as it was when it went out.
alter table documents add column client_order_id uuid references client_orders on delete set null, add column kept_order text; create index on documents (client_order_id) where client_order_id is not null;
-- What was taken from an order: net and signed, in the order's currency. Everybody who may use the order gets the whole sum.
create function order_drawn(o uuid) returns table (document_id uuid, issued boolean, net numeric) language plpgsql stable as $$
#variable_conflict use_column
declare reach text := coalesce(current_setting('app.reach', true), ''); scope text := coalesce(current_setting('app.agent_scope', true), ''); begin perform set_config('app.reach', '', true), set_config('app.agent_scope', '', true); return query
  select d.id, d.status not in ('draft','pending_approval','approved'), round((case when d.kind = 'credit_note' then -1 else 1 end) * case when d.currency = coalesce(x.currency, g.base_currency) then d.subtotal else d.subtotal * d.fx_rate / coalesce(fx_rate(x.currency, d.issue_date), 1) end, 2)
  from client_orders x join orgs g on g.id = x.org_id join documents d on d.client_order_id = x.id and d.deleted_at is null and d.status not in ('void','declined') and (d.kind in ('invoice','prepayment_invoice') or d.kind = 'credit_note' and d.status not in ('draft','pending_approval','approved'))
  where x.id = o; perform set_config('app.reach', reach, true), set_config('app.agent_scope', scope, true); end $$;
update document_lines l set project_id = e.project_id from (select distinct on (document_line_id) document_line_id, project_id from (select document_line_id, project_id from time_entries where document_line_id is not null union all select document_line_id, project_id from expenses where document_line_id is not null) x order by document_line_id) e
  where e.document_line_id = l.id and exists (select 1 from documents d where d.id = l.document_id and d.project_id is null);

-- Everything billed to a client for one project: a row per line on a live invoice, prepayment or issued credit note, net of all discounts and signed, in the project's currency.
create function project_billed(p uuid) returns table (line_id uuid, document_id uuid, kind text, source_line_id uuid, source_id uuid, phase_id uuid, part_id uuid, issued boolean, expense boolean, net numeric) language plpgsql stable as $$
#variable_conflict use_column
declare reach text := coalesce(current_setting('app.reach', true), ''); scope text := coalesce(current_setting('app.agent_scope', true), ''); begin perform set_config('app.reach', '', true), set_config('app.agent_scope', '', true); return query
  select l.id, d.id, d.kind, l.source_line_id, d.source_id, l.phase_id, l.billing_part_id, d.status not in ('draft','pending_approval'),
    exists (select 1 from expenses e where e.document_line_id = case when d.kind = 'credit_note' then coalesce(l.source_line_id, l.id) else l.id end),
    round((case when d.kind = 'credit_note' then -1 else 1 end) * (case when l.amount > 0 then round(l.amount * (100 - d.discount_pct) / 100, 2) else l.amount end) * case when d.currency = coalesce(x.currency, o.base_currency) then 1 else d.fx_rate / coalesce(fx_rate(x.currency, org_today()), 1) end, 2)
  from projects x join orgs o on o.id = x.org_id
    join documents d on (d.project_id = x.id or d.project_id is null and d.id in (select document_id from document_lines where project_id = p)) and d.deleted_at is null
      and (d.kind in ('invoice','prepayment_invoice') and d.status not in ('void','declined') or d.kind = 'credit_note' and d.status not in ('draft','pending_approval','approved','void','declined'))
    join document_lines l on l.document_id = d.id and l.deleted_at is null and (not l.optional or l.selected) and coalesce(l.project_id, d.project_id) = x.id
  where x.id = p; perform set_config('app.reach', reach, true), set_config('app.agent_scope', scope, true); end $$;
-- How much of a project's revenue lies past a maximum that is never billed, in the organisation's currency.
create function over_cap(p uuid, revenue numeric) returns numeric language sql stable as $$
  select coalesce((select greatest(revenue - case when x.cap_expenses then 0 else coalesce((select sum(value) from work_ledger w where w.project_id = p and w.source = 'expense'), 0) end - round(x.cap_amount * coalesce(fx_rate(x.currency, org_today()), 1), 2), 0)
    from projects x where x.id = p and x.billing = 'time_materials' and x.cap_amount is not null and x.cap_then = 'not_billable'), 0) $$;

-- ───────────── who has to approve ─────────────
-- A rule holds when all of its conditions do; every rule that holds has to be satisfied. Steps: [{"approver_ids":[…],"need":"all"|"any"}], nobody named means any manager.
create table approval_rules (name text not null, active boolean not null default true, kinds text[] not null default '{}', company_id uuid references companies on delete cascade,
  discount_over numeric(7,4) check (discount_over between 0 and 100), margin_under numeric(7,2) check (margin_under between -1000 and 100), total_over numeric(14,2) check (total_over >= 0), steps jsonb not null default '[{"approver_ids": [], "need": "any"}]', remind_days int check (remind_days between 1 and 60));
select std('approval_rules'); create index on approval_rules (company_id) where company_id is not null;
alter table approvals add column step int not null default 1, add column rule_id uuid references approval_rules on delete set null, add column reason text, add column stand_in_for uuid references users on delete set null, add column told_at timestamptz;
alter table approvals drop constraint approvals_status_check; alter table approvals add constraint approvals_status_check check (status in ('waiting','pending','approved','rejected'));
create index on approvals (rule_id) where rule_id is not null; create index on approvals (stand_in_for) where stand_in_for is not null; create index on approvals (org_id, approver_id) where status = 'pending' and deleted_at is null;
-- Who decides for somebody who is away: between two days, or, without days, whenever approved time off says so.
create table stand_ins (user_id uuid not null references users on delete cascade, stand_in_id uuid not null references users on delete cascade, start_date date, end_date date, check (user_id <> stand_in_id), check (end_date >= start_date), check (start_date is not null or end_date is null));
select std('stand_ins'); create unique index on stand_ins (org_id, user_id) where deleted_at is null; create index on stand_ins (user_id); create index on stand_ins (stand_in_id);
create function stand_in_of(u uuid) returns uuid language sql stable as $$
  select s.stand_in_id from stand_ins s where s.user_id = u and s.deleted_at is null and case when s.start_date is null then exists (select 1 from time_off f where f.user_id = u and f.status = 'approved' and f.deleted_at is null and org_today() between f.start_date and f.end_date) else org_today() between s.start_date and coalesce(s.end_date, 'infinity') end limit 1 $$;

-- ───────────── quotes worked out in hours ─────────────
alter table documents add column grid jsonb; alter table document_lines add column grid_key text;
-- Prices change with the years: a rate card counts from one day to another. As in 0031, with the days.
alter table rate_cards add column valid_from date, add column valid_to date, add check (valid_to >= valid_from);
create or replace function work_rates(u uuid, r uuid, p uuid, c uuid, w uuid, d date) returns table (bill numeric, cost numeric) language sql stable as $$
  with me as (select coalesce(x.job_role_id, case when u is null then r end) job_role_id, x.bill_rate, x.cost_rate from (select 1) one left join people_profiles x on x.user_id = u and x.deleted_at is null),
  pm as (select m.job_role_id, m.bill_rate * coalesce(fx_rate(x.currency, d), 1) as bill_rate from (select 1) one left join project_members m on m.project_id = p and m.user_id = u and m.deleted_at is null left join projects x on x.id = m.project_id order by m.bill_rate is null, m.created_at limit 1),
  cards as (select x.hourly * coalesce(fx_rate(k.currency, d), 1) as rate, k.company_id is not null as own, x.user_id, x.job_role_id, x.work_type_id, x.created_at
      from rates x join rate_cards k on k.id = x.rate_card_id, me, pm
      where x.deleted_at is null and k.deleted_at is null and (k.company_id = c or (k.company_id is null and k.is_default)) and d between coalesce(k.valid_from, '-infinity') and coalesce(k.valid_to, 'infinity')
        and (x.user_id is null or x.user_id = u) and (x.job_role_id is null or x.job_role_id = coalesce(pm.job_role_id, me.job_role_id)) and (x.work_type_id is null or x.work_type_id = w))
  select round(coalesce(pm.bill_rate, (select rate from cards order by own desc, user_id is null, job_role_id is null, work_type_id is null, created_at desc limit 1), nullif(me.bill_rate, 0),
           (select bill_rate from job_roles where id = coalesce(pm.job_role_id, me.job_role_id)), 0), 8),
         round(coalesce(nullif(me.cost_rate, 0), (select cost_rate from job_roles where id = coalesce(me.job_role_id, pm.job_role_id)), 0), 2)
  from me, pm $$;

-- ───────────── an agent's own limits ─────────────
create policy agent on billing_parts as restrictive using (not (select agent_scoped()) or exists (select 1 from projects p where p.id = project_id));
create policy agent on client_orders as restrictive using (not (select agent_scoped()) or company_id = any((select ids('app.agent_clients'))::uuid[]) or project_ids && ((select ids('app.agent_projects'))::uuid[]));
create policy agent on approval_rules as restrictive using (not (select agent_scoped()) or company_id is null or company_id = any((select ids('app.agent_companies'))::uuid[]));
