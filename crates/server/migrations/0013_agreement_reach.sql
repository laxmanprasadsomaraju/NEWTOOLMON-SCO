-- Someone limited to their own clients and projects sees the agreements and rooms of those, and the ones they are named on.
create policy reach on agreements as restrictive using (not (select limited()) or project_id = any((select ids('app.projects'))::uuid[]) or company_id = any((select ids('app.clients'))::uuid[])
  or (company_id is null and project_id is null and deal_id is null) or (deal_id is not null and exists (select 1 from deals d where d.id = deal_id))
  or owner_id = cur_user() or created_by = cur_user() or cur_user() = any(collaborator_ids) or cur_user() = any(reader_ids));
create policy reach on rooms as restrictive using (not (select limited()) or company_id = any((select ids('app.clients'))::uuid[]) or (deal_id is not null and exists (select 1 from deals d where d.id = deal_id)) or owner_id = cur_user() or created_by = cur_user());
create policy reach on room_entries as restrictive using (not (select limited()) or exists (select 1 from rooms r where r.id = room_id));
create policy reach on room_events as restrictive using (not (select limited()) or exists (select 1 from rooms r where r.id = room_id));
