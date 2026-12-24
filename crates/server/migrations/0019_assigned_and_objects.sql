-- Whose project is it: who runs it, who was put on it, and who has open work on its board.
create function mine(p projects) returns boolean language sql stable as $$
  select p.manager_id is not distinct from cur_user()
    or exists (select 1 from project_members m where m.project_id = p.id and m.user_id = cur_user() and m.deleted_at is null)
    or exists (select 1 from columns c join items i on i.board_id = c.board_id and i.deleted_at is null and i.archived_at is null
        where c.board_id = p.board_id and c.type = 'people' and c.deleted_at is null and i.cells->c.key @> jsonb_build_array(jsonb_build_object('id', cur_user()))) $$;
create function people_on(p projects) returns jsonb language sql stable as $$
  select coalesce(jsonb_agg(distinct u), '[]') from (select m.user_id::text as u from project_members m where m.project_id = p.id and m.deleted_at is null union select p.manager_id::text where p.manager_id is not null) x $$;
-- The roles on a project: all of them, and the ones the reader holds.
create function roles_on(p projects) returns jsonb language sql stable as $$
  select coalesce(jsonb_agg(distinct m.job_role_id::text), '[]') from project_members m where m.project_id = p.id and m.deleted_at is null and m.job_role_id is not null $$;
create function my_roles_on(p projects) returns jsonb language sql stable as $$
  select coalesce(jsonb_agg(distinct m.job_role_id::text), '[]') from project_members m where m.project_id = p.id and m.user_id = cur_user() and m.deleted_at is null and m.job_role_id is not null $$;
create index on project_members (user_id, project_id) where deleted_at is null;

-- A person's private address that calendar programs read. Only a hash is kept; a new address replaces the old one.
create table calendar_feeds (user_id uuid not null references users on delete cascade, token_hash text not null unique, read_at timestamptz);
select std('calendar_feeds'); create unique index on calendar_feeds (org_id, user_id);

-- A token that can download the full export and do nothing else, for backups that run by themselves.
alter table api_tokens drop constraint api_tokens_scope_check, add constraint api_tokens_scope_check check (scope in ('read','write','backup'));
