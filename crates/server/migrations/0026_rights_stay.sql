-- Joining by invitation runs before anyone is signed in to the organisation, where row security hides its bundles.
-- Working rights out there emptied them for everyone, limits included. The function now always looks from inside the organisation it is given.
alter function refresh_access(uuid) rename to work_out_access;
create function refresh_access(o uuid) returns void language plpgsql as $$
declare before text := coalesce(current_setting('app.org_id', true), '');
begin
  perform set_config('app.org_id', o::text, true);
  perform work_out_access(o);
  perform set_config('app.org_id', before, true);
end $$;
-- Puts right what the fault had already emptied.
do $$ declare o uuid; begin
  perform set_config('app.system', 'on', true);
  for o in select id from orgs loop perform refresh_access(o); end loop;
  perform set_config('app.system', '', true);
end $$;
