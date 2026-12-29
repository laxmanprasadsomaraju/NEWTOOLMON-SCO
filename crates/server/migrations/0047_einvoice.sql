-- Invoices a client's program can read. Where a client receives them, what they want to see on them, and whether they get one
-- with every invoice; on a document, why there is no tax on it.
alter table companies add column e_address text, add column buyer_reference text, add column e_invoice boolean not null default false;
alter table documents add column zero_tax text check (zero_tax in ('reverse_charge','exempt','export','zero_rate','outside')), add column zero_tax_text text;
-- A bill carries its supplier's number, and two suppliers may well use the same one.
drop index documents_org_id_kind_number_idx;
create unique index documents_org_id_kind_number_idx on documents (org_id, kind, number) where number is not null and kind <> 'bill';
create index on documents (company_id, lower(btrim(number))) where kind = 'bill';
