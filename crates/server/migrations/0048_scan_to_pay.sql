-- The account clients pay into stands on every invoice. Whoever may send or see an invoice gets that one account,
-- also people and agents who can't look at the bank. The money on it and the other accounts stay closed.
create function pay_into(cur text) returns table (iban text, bic text, holder text) language plpgsql as $$
declare r text := coalesce(current_setting('app.reach', true), ''); a text := coalesce(current_setting('app.agent_scope', true), '');
begin
  perform set_config('app.reach', '', true), set_config('app.agent_scope', '', true);
  return query select b.iban, b.bic, b.holder from bank_accounts b where b.org_id = cur_org() and b.iban is not null and b.active and b.deleted_at is null and b.currency = cur order by b.is_default desc, b.created_at limit 1;
  perform set_config('app.reach', r, true), set_config('app.agent_scope', a, true);
end $$;
