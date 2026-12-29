-- What people earn on sales. Open amounts are always worked out from invoices and payments; a statement keeps what was settled.
create table commission_rules (name text not null, user_id uuid references users on delete cascade, who text not null default 'deal_owner' check (who in ('deal_owner','client_owner','invoice_owner')),
  earned text not null default 'paid' check (earned in ('paid','invoiced')), of text not null default 'net' check (of in ('net','margin')), rate numeric(7,4) not null check (rate > 0 and rate <= 100),
  starts_on date not null, ends_on date, note text, check (ends_on is null or ends_on >= starts_on)); select std('commission_rules');
create index on commission_rules (user_id) where user_id is not null;
create table commission_runs (user_id uuid not null references users on delete cascade, up_to date not null, currency text not null, total numeric(14,2) not null, paid_on date, note text); select std('commission_runs');
create index on commission_runs (user_id);
create table commission_lines (run_id uuid not null references commission_runs on delete cascade, user_id uuid not null references users on delete cascade, who text not null, source_id uuid not null, document_id uuid not null references documents on delete cascade,
  kind text not null, on_ date not null, number text, client text, rule text, of text not null, base numeric(14,2) not null, rate numeric(7,4) not null, amount numeric(14,2) not null, unique (run_id, who, source_id)); select std('commission_lines');
create index on commission_lines (source_id); create index on commission_lines (document_id); create index on commission_lines (user_id);
do $$ declare t text; begin
  foreach t in array array['commission_rules','commission_runs','commission_lines'] loop
    execute format('create policy agent on %I as restrictive using (not (select agent_scoped()))', t);
    execute format('create policy reach on %I as restrictive using (not (select limited()) or user_id = cur_user())', t);
  end loop;
end $$;
