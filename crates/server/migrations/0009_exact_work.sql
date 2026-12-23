-- Ten minutes is a sixth of an hour, and a rate agreed in another currency is rarely a round number in ours.
-- Both have to survive the round trip to an invoice, so they keep more decimals than people see.
-- The view is unchanged; it only has to step aside while the column it reads changes type.
drop view work_ledger;
alter table time_entries alter column bill_rate type numeric(20,8);
alter table document_lines alter column quantity type numeric(20,8);
create view work_ledger with (security_invoker = true) as
  select 'time' as source, t.id, t.org_id, t.project_id, t.phase_id, t.company_id, t.user_id, t.work_type_id, t.item_id, t.date, t.minutes, case when t.billable then t.minutes else 0 end as billable_minutes,
    case when t.billable then round(t.minutes * t.bill_rate / 60, 2) else 0 end as value, round(t.minutes * t.cost_rate / 60, 2) as cost, t.document_line_id
  from time_entries t where t.deleted_at is null and t.status <> 'planned'
  union all
  select 'expense', e.id, e.org_id, e.project_id, null, (select p.company_id from projects p where p.id = e.project_id), e.user_id, null, null, e.date, 0, 0,
    case when e.billable and e.status in ('approved','reimbursed') then round(e.amount_base * (100 + e.markup_pct) / 100, 2) else 0 end, e.amount_base, e.document_line_id
  from expenses e where e.deleted_at is null and e.status in ('submitted','approved','reimbursed');
