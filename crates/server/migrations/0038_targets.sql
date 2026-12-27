-- ───────────── utilisation targets ─────────────
-- How much of their available time people are meant to spend on billable work, from a day on. For one person, a job role, or with neither for everybody:
-- the person's counts before the role's, the role's before everybody's. 'none' says somebody has no target, which is not the same as 0 %; 'wider' goes back to the next one.
-- Without a day it has always counted.
create table utilisation_targets (user_id uuid references users on delete cascade, job_role_id uuid references job_roles on delete cascade, kind text not null default 'target' check (kind in ('target','none','wider')),
  pct numeric(5,2) check (pct between 0 and 100), starts_on date, note text, check (num_nonnulls(user_id, job_role_id) <= 1), check ((kind = 'target') = (pct is not null)));
select std('utilisation_targets');
create unique index utilisation_targets_once on utilisation_targets (org_id, coalesce(user_id, job_role_id, '00000000-0000-0000-0000-000000000000'), coalesce(starts_on, '-infinity')) where deleted_at is null;

-- Which job role somebody had from which day on, so that old weeks keep the target of the role held then.
create table job_role_history (user_id uuid not null references users on delete cascade, job_role_id uuid references job_roles on delete cascade, since date not null, org_id uuid not null default cur_org() references orgs on delete cascade, primary key (org_id, user_id, since));
select secure('job_role_history');

-- 75 was filled in for everybody, so where it is still there and nobody ever set it, it is no target anybody chose. Every other number was chosen and goes on counting for all time.
alter table people_profiles alter column billable_target drop default, alter column billable_target drop not null;
select set_config('app.system', 'on', true);
update people_profiles p set billable_target = null where billable_target = 75
  and not exists (select 1 from events e where e.org_id = p.org_id and e.object_type = 'people_profile' and e.object_id = p.id and e.data->'changes' ? 'billable_target');
insert into utilisation_targets (org_id, created_by, user_id, pct) select org_id, null, user_id, least(greatest(billable_target, 0), 100) from people_profiles where billable_target is not null and deleted_at is null;
insert into job_role_history (org_id, user_id, job_role_id, since)
  with e as (select p.org_id, p.user_id, (e.created_at at time zone o.timezone)::date d, e.id, e.data->'changes'->'job_role_id'->>'from' was, e.data->'changes'->'job_role_id'->>'to' now
      from people_profiles p join orgs o on o.id = p.org_id join events e on e.org_id = p.org_id and e.object_type = 'people_profile' and e.object_id = p.id and e.data->'changes' ? 'job_role_id' where p.deleted_at is null),
  first as (select p.org_id, p.user_id, coalesce(p.start_date, (p.created_at at time zone o.timezone)::date) d, coalesce((select e.was from e where e.user_id = p.user_id and e.org_id = p.org_id order by e.id limit 1), case when not exists (select 1 from e where e.user_id = p.user_id and e.org_id = p.org_id) then p.job_role_id::text end) role
      from people_profiles p join orgs o on o.id = p.org_id where p.deleted_at is null),
  l as (select org_id, user_id, d, role, 0 n from first union all select org_id, user_id, d, now, id from e)
  select distinct on (l.org_id, l.user_id, l.d) l.org_id, l.user_id, r.id, l.d from l left join job_roles r on r.id::text = l.role and r.org_id = l.org_id order by l.org_id, l.user_id, l.d, l.n desc;
select set_config('app.system', '', true);

-- The target of one person on one day: `via` says whose it is. `sure` is false for days before their role was recorded; the first one known stands in for those.
create function target_on(u uuid, d date) returns table (pct numeric, via text, job_role_id uuid, sure boolean) language sql stable as $$
  with r as (select h.job_role_id, h.since <= d sure from job_role_history h where h.org_id = cur_org() and h.user_id = u order by h.since <= d desc, case when h.since <= d then h.since end desc, h.since limit 1),
  t as (select x.kind, x.pct, case when x.user_id is not null then 1 when x.job_role_id is not null then 2 else 3 end lvl, coalesce(x.starts_on, '-infinity') s from utilisation_targets x
      where x.org_id = cur_org() and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= d and (x.user_id = u or x.user_id is null and (x.job_role_id is null or x.job_role_id = (select r.job_role_id from r)))),
  best as (select * from (select distinct on (lvl) lvl, kind, pct from t order by lvl, s desc) b where kind <> 'wider' order by lvl limit 1)
  select b.pct, case when b.pct is not null then (array['person','role','company'])[b.lvl] end, (select r.job_role_id from r), coalesce((select r.sure from r), false) from (select 1) one left join best b on true $$;
-- The same for everybody, as stretches of days on which nothing changes.
create function target_spans(d1 date, d2 date) returns table (user_id uuid, first_day date, last_day date, pct numeric, via text, sure boolean) language sql stable rows 200 as $$
  with who as (select m.user_id from memberships m where m.org_id = cur_org() and m.role <> 'guest' union select p.user_id from people_profiles p where p.org_id = cur_org() and p.deleted_at is null),
  marks as (select d1 d union select starts_on from utilisation_targets where deleted_at is null and starts_on > d1 and starts_on <= d2 union select since from job_role_history where since > d1 and since <= d2),
  spans as (select d a, coalesce(lead(d) over (order by d) - 1, d2) z from marks)
  select w.user_id, s.a, s.z, t.pct, t.via, t.sure from who w cross join spans s cross join lateral target_on(w.user_id, s.a) t $$;

-- `billable_target` on the profile stays a short way to set a person's own target from today on, and shows the one that counts today.
create function profile_kept() returns trigger language plpgsql as $$
declare today date := org_today();
begin
  if tg_op = 'INSERT' or new.job_role_id is distinct from old.job_role_id then
    insert into job_role_history (org_id, user_id, job_role_id, since) values (new.org_id, new.user_id, new.job_role_id, case when tg_op = 'INSERT' then least(new.start_date, today) else today end)
      on conflict (org_id, user_id, since) do update set job_role_id = excluded.job_role_id;
  end if;
  if pg_trigger_depth() = 1 and (tg_op = 'INSERT' and new.billable_target is not null or tg_op = 'UPDATE' and new.billable_target is distinct from old.billable_target) then
    update utilisation_targets set kind = case when new.billable_target is null then 'wider' else 'target' end, pct = new.billable_target where org_id = new.org_id and user_id = new.user_id and starts_on = today and deleted_at is null;
    if not found then insert into utilisation_targets (org_id, user_id, kind, pct, starts_on) values (new.org_id, new.user_id, case when new.billable_target is null then 'wider' else 'target' end, new.billable_target, today); end if;
  end if;
  return null;
end $$;
create trigger kept after insert or update of job_role_id, billable_target on people_profiles for each row execute function profile_kept();
create function own_target(o uuid, u uuid, d date) returns numeric language sql stable as $$
  select x.pct from utilisation_targets x where x.org_id = o and x.user_id = u and x.deleted_at is null and coalesce(x.starts_on, '-infinity') <= d order by coalesce(x.starts_on, '-infinity') desc limit 1 $$;
create function target_shown() returns trigger language plpgsql as $$
begin
  if pg_trigger_depth() = 1 and new.user_id is not null then update people_profiles p set billable_target = own_target(p.org_id, p.user_id, org_today()) where p.org_id = new.org_id and p.user_id = new.user_id and p.billable_target is distinct from own_target(p.org_id, p.user_id, org_today()); end if;
  return null;
end $$;
create trigger shown after insert or update on utilisation_targets for each row execute function target_shown();
