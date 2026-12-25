-- People from outside on a board: all of it, or only what they are on. And asking for access.
alter table board_members add column scope text not null default 'all' check (scope in ('all','assigned'));
alter table invites add column boards jsonb not null default '[]';
-- Items somebody was shown by name: tagged there, or let in after asking.
create table item_guests (org_id uuid not null default cur_org() references orgs on delete cascade, item_id uuid not null references items on delete cascade, user_id uuid not null references users on delete cascade,
  created_at timestamptz not null default now(), primary key (item_id, user_id)); select secure('item_guests');
create index on item_guests (user_id);
create table access_requests (user_id uuid not null references users on delete cascade, object_type text not null check (object_type in ('board','item','project')), object_id uuid not null, board_id uuid references boards on delete cascade,
  note text, status text not null default 'open' check (status in ('open','granted','declined')), deciders uuid[] not null default '{}', decided_by uuid references users on delete set null, decided_at timestamptz);
select std('access_requests');
create unique index on access_requests (org_id, user_id, object_type, object_id) where status = 'open' and deleted_at is null;

-- Worked out once per transaction, for guests only. `app.partial`: boards they see part of. `app.sight`: the items they see there.
create function enter_outside() returns void language plpgsql as $$
declare parts uuid[]; probes jsonb[]; mine uuid[];
begin
  parts := array(select board_id from board_members where user_id = cur_user() and scope = 'assigned');
  if parts = '{}' then return; end if;
  probes := array(select distinct jsonb_build_object(key, jsonb_build_array(jsonb_build_object('id', cur_user()))) from columns where board_id = any(parts) and type = 'people' and deleted_at is null);
  mine := array(select id from items where board_id = any(parts) and (created_by = cur_user() or cells @> any(probes)) union select g.item_id from item_guests g where g.user_id = cur_user());
  mine := array(select unnest(mine) union select parent_id from items where id = any(mine) and parent_id is not null union select id from items where parent_id = any(mine));
  perform set_config('app.sight', mine::text, true), set_config('app.partial', parts::text, true);
end $$;
create function partial() returns boolean language sql stable as $$ select coalesce(current_setting('app.partial', true), '') <> '' $$;
create policy sight on items as restrictive using (not (select partial()) or not board_id = any((select ids('app.partial'))::uuid[]) or id = any((select ids('app.sight'))::uuid[]) or created_by = cur_user());
-- What hangs on an item is seen with it. What is said about a whole board isn't for those who see part of it.
create policy sight on updates as restrictive using (not (select partial()) or created_by = cur_user() or case object_type when 'item' then exists (select 1 from items i where i.id = object_id) when 'board' then not object_id = any((select ids('app.partial'))::uuid[]) else true end);
create policy sight on files as restrictive using (not (select partial()) or created_by = cur_user() or case object_type when 'item' then exists (select 1 from items i where i.id = object_id) when 'board' then not object_id = any((select ids('app.partial'))::uuid[]) else true end);
create policy sight on events as restrictive using (not (select partial()) or board_id is null or not board_id = any((select ids('app.partial'))::uuid[]) or actor_id = cur_user() or object_type = 'item' and object_id = any((select ids('app.sight'))::uuid[]));
