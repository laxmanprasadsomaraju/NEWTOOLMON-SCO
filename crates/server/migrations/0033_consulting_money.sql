-- ───────────── a maximum on work billed by time ─────────────
alter table projects add column cap_amount numeric(14,2) check (cap_amount >= 0), add column cap_then text not null default 'warn' check (cap_then in ('warn','approval','not_billable')), add column cap_expenses boolean not null default false,
  add column cap_levels jsonb not null default '[75, 90, 100]', add column cap_told int not null default 0, add column cap_checked_at timestamptz;
alter table project_phases add column cap_amount numeric(14,2) check (cap_amount >= 0);
-- Somebody decided that this invoice may go over a maximum or a client's order.
alter table documents add column allow_over boolean not null default false;
-- On an invoice for several projects each line says which one it bills.
alter table document_lines add column project_id uuid references projects on delete set null; create index on document_lines (project_id) where project_id is not null; create index on document_lines (source_line_id) where source_line_id is not null;
update document_lines l set project_id = e.project_id from (select distinct on (document_line_id) document_line_id, project_id from (select document_line_id, project_id from time_entries where document_line_id is not null union all select document_line_id, project_id from expenses where document_line_id is not null) x order by document_line_id) e
  where e.document_line_id = l.id and exists (select 1 from documents d where d.id = l.document_id and d.project_id is null);

-- Everything billed to a client for one project: a row per line on a live invoice, prepayment or issued credit note, net of all discounts and signed, in the project's currency.
create function project_billed(p uuid) returns table (line_id uuid, document_id uuid, kind text, source_line_id uuid, source_id uuid, phase_id uuid, issued boolean, expense boolean, net numeric) language sql stable as $$
  select l.id, d.id, d.kind, l.source_line_id, d.source_id, l.phase_id, d.status not in ('draft','pending_approval'),
    exists (select 1 from expenses e where e.document_line_id = case when d.kind = 'credit_note' then coalesce(l.source_line_id, l.id) else l.id end),
    round((case when d.kind = 'credit_note' then -1 else 1 end) * (case when l.amount > 0 then round(l.amount * (100 - d.discount_pct) / 100, 2) else l.amount end) * case when d.currency = coalesce(x.currency, o.base_currency) then 1 else d.fx_rate / coalesce(fx_rate(x.currency, org_today()), 1) end, 2)
  from projects x join orgs o on o.id = x.org_id
    join documents d on (d.project_id = x.id or d.project_id is null and d.id in (select document_id from document_lines where project_id = p)) and d.deleted_at is null
      and (d.kind in ('invoice','prepayment_invoice') and d.status not in ('void','declined') or d.kind = 'credit_note' and d.status not in ('draft','pending_approval','approved','void','declined'))
    join document_lines l on l.document_id = d.id and l.deleted_at is null and (not l.optional or l.selected) and coalesce(l.project_id, d.project_id) = x.id
  where x.id = p $$;
-- How much of a project's revenue lies past a maximum that is never billed, in the organisation's currency.
create function over_cap(p uuid, revenue numeric) returns numeric language sql stable as $$
  select coalesce((select greatest(revenue - case when x.cap_expenses then 0 else coalesce((select sum(value) from work_ledger w where w.project_id = p and w.source = 'expense'), 0) end - round(x.cap_amount * coalesce(fx_rate(x.currency, org_today()), 1), 2), 0)
    from projects x where x.id = p and x.billing = 'time_materials' and x.cap_amount is not null and x.cap_then = 'not_billable'), 0) $$;
