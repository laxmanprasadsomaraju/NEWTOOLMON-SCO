-- An organisation's own project statuses. Each one counts as a built-in status, so reports, alerts and capacity keep working.
create table project_statuses (name text not null check (length(btrim(name)) between 1 and 60), color text not null default '#2f7de1' check (color ~* '^#[0-9a-f]{6}$'),
  counts_as text not null default 'active' check (counts_as in ('planned','active','on_hold','completed','cancelled')), position double precision not null default 0);
select std('project_statuses');
create unique index on project_statuses (org_id, lower(btrim(name))) where deleted_at is null;
alter table projects add column status_id uuid references project_statuses on delete set null;
create index on projects (status_id) where status_id is not null;

create function project_status_agrees() returns trigger language plpgsql as $$
declare base text;
begin
  if new.status_id is null then return new; end if;
  select counts_as into base from project_statuses where id = new.status_id and deleted_at is null;
  -- Naming one of your own statuses sets the built-in one. Setting a built-in one leaves your own behind when they disagree.
  if tg_op = 'INSERT' or new.status_id is distinct from old.status_id then new.status := coalesce(base, new.status);
  elsif new.status is distinct from old.status and new.status is distinct from base then new.status_id := null; end if;
  return new;
end $$;
-- Runs before anything else that looks at the status.
create trigger a_status_agrees before insert or update of status, status_id on projects for each row execute function project_status_agrees();

create function project_status_moved() returns trigger language plpgsql as $$
begin
  if new.deleted_at is not null and old.deleted_at is null then update projects set status_id = null where status_id = new.id;
  elsif new.counts_as <> old.counts_as then update projects set status = new.counts_as where status_id = new.id; end if;
  return null;
end $$;
create trigger moved after update on project_statuses for each row execute function project_status_moved();
