-- Boards engine additions.
alter table items add column updated_by uuid references users on delete set null;
-- A trigger rather than handler code, so every path that touches an item records who did.
create function items_actor() returns trigger language plpgsql as $$
begin new.updated_by = coalesce(cur_user(), new.updated_by); return new; end $$;
create trigger actor before update on items for each row execute function items_actor();
create unique index items_seq on items (board_id, seq) where seq > 0;
create index on sprint_items (item_id);
