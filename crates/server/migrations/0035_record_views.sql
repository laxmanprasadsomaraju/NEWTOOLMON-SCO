-- How people laid out the records behind a figure, per table: the last way a person kept, and one for everybody (without a person).
-- New reports and widgets start with it; what a report keeps is in its own settings.
create table record_views (user_id uuid references users on delete cascade, source text not null check (length(source) <= 120), view jsonb not null);
select std('record_views'); create unique index on record_views (org_id, source, coalesce(user_id, '00000000-0000-0000-0000-000000000000'));
-- Whoever reaches only some clients reads the approval rules of those, and the rules for all.
create policy reach on approval_rules as restrictive using (not (select limited()) or company_id is null or company_id = any((select ids('app.clients'))::uuid[]));
alter policy agent on approval_rules using (not (select agent_scoped()) or company_id is null or company_id = any((select ids('app.agent_clients'))::uuid[]));
-- What a document needs before it goes out doesn't depend on what the person sending it may see: a rule out of their sight counts too.
-- Only the rules that could hold for this document, and only for a document the caller can see.
create function document_rules(doc uuid) returns table (id uuid, name text, kinds text[], company_id uuid, discount_over numeric, margin_under numeric, total_over numeric, steps jsonb) language plpgsql stable as $$
#variable_conflict use_column
declare reach text := coalesce(current_setting('app.reach', true), ''); scope text := coalesce(current_setting('app.agent_scope', true), ''); begin
  if not exists (select 1 from documents d where d.id = doc and d.org_id = cur_org()) then raise exception 'document % is out of reach', doc; end if;
  perform set_config('app.reach', '', true), set_config('app.agent_scope', '', true); return query
  select r.id, r.name, r.kinds, r.company_id, r.discount_over, r.margin_under, r.total_over, r.steps from documents d join approval_rules r on r.org_id = d.org_id and (r.company_id is null or r.company_id = d.company_id)
  where d.id = doc and d.org_id = cur_org() and r.active and r.deleted_at is null order by r.created_at; perform set_config('app.reach', reach, true), set_config('app.agent_scope', scope, true); end $$;
-- The names of the rules a document was or is approved for, for its page.
create function document_rule_names(doc uuid) returns table (id uuid, name text) language plpgsql stable as $$
#variable_conflict use_column
declare reach text := coalesce(current_setting('app.reach', true), ''); scope text := coalesce(current_setting('app.agent_scope', true), ''); begin
  if not exists (select 1 from documents d where d.id = doc and d.org_id = cur_org()) then return; end if;
  perform set_config('app.reach', '', true), set_config('app.agent_scope', '', true); return query
  select r.id, r.name from approval_rules r where r.org_id = cur_org() and r.id in (select a.rule_id from approvals a where a.object_type = 'document' and a.object_id = doc and a.deleted_at is null);
  perform set_config('app.reach', reach, true), set_config('app.agent_scope', scope, true); end $$;
