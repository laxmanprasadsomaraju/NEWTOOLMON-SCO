-- Who changed a metric is kept beside who changed a formula: links and mails to people outside stand on both. Written here, so that no way of changing one is missed.
-- A metric nobody has changed since this came has no row, which reads as version 0.
create function metric_changed() returns trigger language plpgsql as $$ declare v int; begin
  select coalesce(max(n), 0) + 1 into v from formula_authors where formula_id = new.id;
  update formula_authors set n = v where formula_id = new.id and user_id is not distinct from cur_user() and agent_id is not distinct from cur_agent();
  if not found then insert into formula_authors (formula_id, user_id, agent_id, n, org_id) values (new.id, cur_user(), cur_agent(), v, new.org_id); end if;
  return null;
end $$;
create trigger made after insert on metrics for each row execute function metric_changed();
create trigger changed after update on metrics for each row when ((old.key, old.name, old.source, old.measure, old.dimensions, old.filter, old.format, old.deleted_at) is distinct from (new.key, new.name, new.source, new.measure, new.dimensions, new.filter, new.format, new.deleted_at)) execute function metric_changed();
