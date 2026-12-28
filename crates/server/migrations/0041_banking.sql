-- Bank statements, paying suppliers and staff, and rates for driving and days away.
-- The organisation's accounts belong to all of it, so nobody whose reach is limited and no agent that is kept to some clients sees them.

create table bank_accounts (name text not null, iban text, bic text, holder text, currency text not null check (currency ~ '^[A-Z]{3}$'), is_default boolean not null default false, active boolean not null default true, note text);
select std('bank_accounts'); create unique index bank_accounts_iban on bank_accounts (org_id, iban, currency) where iban is not null and deleted_at is null;

create table bank_imports (account_id uuid not null references bank_accounts on delete cascade, file_name text not null, format text not null, first_on date, last_on date, closing numeric(16,2), closing_on date, taken int not null default 0, known int not null default 0, columns jsonb);
select std('bank_imports'); create index on bank_imports (account_id, created_at desc);

-- `print` is a hash of all the bank said about a line and `nth` counts lines that say the same, so two genuine payments of one
-- day stay two and a file that overlaps an earlier one adds nothing. The other side's account number is only kept as a hash and its end.
create table bank_lines (account_id uuid not null references bank_accounts on delete cascade, import_id uuid references bank_imports on delete set null,
  booked_on date not null, value_on date, amount numeric(14,2) not null check (amount <> 0), currency text not null, name text not null default '', text text not null default '', reference text not null default '', other_hint text, other_hash text,
  format text not null, print text not null, nth int not null, status text not null default 'open' check (status in ('open','matched','ignored')), settled numeric(14,2) not null default 0, reason text, done_by uuid references users on delete set null, done_at timestamptz);
select std('bank_lines'); create unique index bank_lines_once on bank_lines (account_id, print, nth); create index on bank_lines (account_id, booked_on desc); create index bank_lines_open on bank_lines (org_id, account_id) where status = 'open'; create index on bank_lines (import_id);

-- What a line was booked as. `made`: confirming created the payment or expense, so undoing takes it away again.
-- `amount` counts towards the line and carries its sign.
create table bank_matches (line_id uuid not null references bank_lines on delete cascade, kind text not null check (kind in ('payment','expense')), payment_id uuid references payments on delete cascade, expense_id uuid references expenses on delete cascade, amount numeric(14,2) not null, made boolean not null, was text,
  check ((kind = 'payment') = (payment_id is not null) and (kind = 'expense') = (expense_id is not null)));
select std('bank_matches'); create index on bank_matches (line_id); create unique index bank_matches_payment on bank_matches (payment_id) where deleted_at is null; create unique index bank_matches_expense on bank_matches (expense_id) where deleted_at is null and kind = 'expense';

-- Written only when a person asks for it.
create table bank_rules (contains text not null check (length(btrim(contains)) >= 3), direction text not null default 'any' check (direction in ('any','in','out')), company_id uuid references companies on delete cascade, category text, project_id uuid references projects on delete set null, name text,
  check (company_id is not null or nullif(btrim(category), '') is not null));
select std('bank_rules');

-- Where suppliers and staff are paid. `secret` is the encrypted number, which no export carries; the hash tells whether two are the same account, the hint is what people see.
create table bank_details (company_id uuid references companies on delete cascade, user_id uuid references users on delete cascade, holder text, secret text not null, hint text not null, hash text not null, bic text, changed_by uuid references users on delete set null, changed_at timestamptz not null default now(), check ((company_id is null) <> (user_id is null)));
select std('bank_details'); create unique index bank_details_company on bank_details (org_id, company_id) where deleted_at is null; create unique index bank_details_user on bank_details (org_id, user_id) where deleted_at is null; create index on bank_details (org_id, hash);
create table bank_detail_changes (company_id uuid references companies on delete cascade, user_id uuid references users on delete cascade, before_hint text, after_hint text, note text);
select std('bank_detail_changes'); create index on bank_detail_changes (org_id, company_id); create index on bank_detail_changes (org_id, user_id);

-- `changed_by` chose what is in it; neither they nor whoever asked can be the second person.
create table payment_runs (number text not null, account_id uuid not null references bank_accounts on delete restrict, pay_on date not null, currency text not null, total numeric(14,2) not null default 0, status text not null default 'draft' check (status in ('draft','waiting','approved','done','cancelled')),
  note text, changed_by uuid references users on delete set null, asked_by uuid references users on delete set null, asked_at timestamptz, approved_by uuid references users on delete set null, approved_at timestamptz, exported_at timestamptz, exported_by uuid references users on delete set null, sent_back text);
select std('payment_runs'); create unique index payment_runs_number on payment_runs (org_id, number);
create table payment_run_items (run_id uuid not null references payment_runs on delete cascade, position int not null, document_id uuid references documents on delete restrict, expense_id uuid references expenses on delete restrict, amount numeric(14,2) not null check (amount > 0), code text not null, text text not null,
  payee text not null, secret text not null, hint text not null, hash text not null, bic text, warning text check (warning in ('changed','first')), paid_on date, payment_id uuid references payments on delete set null, check ((document_id is null) <> (expense_id is null)));
select std('payment_run_items'); create index on payment_run_items (run_id); create index on payment_run_items (document_id) where document_id is not null; create index on payment_run_items (expense_id) where expense_id is not null; create index on payment_run_items (org_id, hash);

do $$ declare t text; begin
  foreach t in array array['bank_accounts','bank_imports','bank_lines','bank_matches','bank_rules','bank_details','bank_detail_changes','payment_runs','payment_run_items'] loop
    execute format('create policy agent on %I as restrictive using (not (select agent_scoped()))', t);
  end loop;
  foreach t in array array['bank_accounts','bank_imports','bank_lines','bank_matches','bank_rules','payment_runs','payment_run_items'] loop
    execute format('create policy reach on %I as restrictive using (not (select limited()))', t);
  end loop;
  -- Everybody may keep their own account number.
  foreach t in array array['bank_details','bank_detail_changes'] loop
    execute format('create policy reach on %I as restrictive using (not (select limited()) or user_id = cur_user())', t);
  end loop;
end $$;

-- Rates for a kilometre or a day. What an organisation pays is its own decision: none come with the product.
create table expense_rates (name text not null, kind text not null check (kind in ('mileage','allowance')), country text, unit text not null default 'km' check (unit in ('km','mi','day')), rate numeric(12,4) not null check (rate > 0), currency text not null check (currency ~ '^[A-Z]{3}$'), starts_on date not null default current_date, ends_on date, note text, check (ends_on is null or ends_on >= starts_on));
select std('expense_rates');
-- `paid_by` tells what a colleague is owed from what the organisation's own account already paid.
alter table expenses add column kind text not null default 'receipt' check (kind in ('receipt','mileage','allowance')), add column rate_id uuid references expense_rates on delete restrict, add column quantity numeric(12,2) check (quantity > 0), add column unit_rate numeric(12,4), add column route text, add column paid_by text not null default 'person' check (paid_by in ('person','company'));
-- Off: a payment run needs a second person.
alter table orgs add column pay_alone boolean not null default false;
-- The amount of an expense is what was paid, with the tax in it; the figure for reports is without it, as they always said.
select set_config('app.system', 'on', true);
update expenses set amount_base = round((amount - tax_amount) * fx_rate, 2) where tax_amount <> 0 and document_line_id is null and abs(tax_amount) < abs(amount);
select set_config('app.system', '', true);
