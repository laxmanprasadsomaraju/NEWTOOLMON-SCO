-- Privacy: requests, restriction, suppression, retention, legal holds, the processing register and breaches.
-- Existing rows are touched below, and row security applies to the migration too.
select set_config('app.system', 'on', true);

-- ───────────── secrets and stored bytes ─────────────
-- The address of an inbound automation is a credential: it is shown once and only recognised afterwards.
alter table automations add column hook_hash text unique;
update automations set hook_hash = encode(sha256(convert_to(hook_token, 'UTF8')), 'hex') where hook_token is not null;
alter table automations drop column hook_token;
-- Bytes on disk that no row refers to, and since when. Shared by all organisations, because equal files are stored once.
create table file_orphans (storage_key text primary key, seen_at timestamptz not null default now());

-- ───────────── who an address belongs to, without the address ─────────────
-- Recognises an address again after it was erased. Bound to the organisation, so lists can't be compared.
create function person_hash(e text, org uuid default null) returns text language sql stable as
$$ select encode(sha256(convert_to(coalesce(org, cur_org())::text || ':' || lower(trim(e)), 'UTF8')), 'hex') $$;
create function keep_person_hash() returns trigger language plpgsql as $$
begin
  if new.email is not null then
    new.email = lower(trim(new.email));
    new.email_hash = encode(sha256(convert_to(new.org_id::text || ':' || new.email, 'UTF8')), 'hex');
  end if;
  return new; end $$;

-- ───────────── records ─────────────
create table privacy_requests (kind text not null check (kind in ('access','export','rectify','erase','restrict','object','portability','withdraw')),
  subject_email text, subject_name text, place text, message text, received_on date not null default current_date, due_date date not null,
  status text not null default 'open' check (status in ('unconfirmed','open','done','refused')), source text not null default 'staff' check (source in ('form','staff')),
  decision text, confirmed_at timestamptz, completed_at timestamptz, copy_until timestamptz); -- copy_until: the person may download their data until then
select std('privacy_requests'); create index on privacy_requests (org_id, status, due_date);
create table privacy_codes (request_id uuid primary key references privacy_requests on delete cascade, org_id uuid not null default cur_org() references orgs on delete cascade,
  email text, email_hash text not null, code_hash text, code_expires_at timestamptz, attempts int not null default 0,
  tokens text[] not null default '{}'); select secure('privacy_codes');  -- sha-256 of the status links handed out
create index on privacy_codes using gin (tokens);

create table suppressions (email text, email_hash text not null, reason text not null default 'manual' check (reason in ('objected','withdrawn','unsubscribed','bounced','manual')), note text);
select std('suppressions'); create unique index on suppressions (org_id, email_hash) where deleted_at is null;

create table restrictions (org_id uuid not null default cur_org() references orgs on delete cascade, id uuid primary key default gen_random_uuid(),
  email text, email_hash text not null, request_id uuid references privacy_requests on delete set null, reason text,
  created_by uuid default cur_user() references users on delete set null, created_at timestamptz not null default now(), unique (org_id, email_hash));
select secure('restrictions');
create table restricted_records (org_id uuid not null default cur_org() references orgs on delete cascade, restriction_id uuid not null references restrictions on delete cascade,
  object_type text not null, object_id uuid not null, primary key (restriction_id, object_id));
select secure('restricted_records'); create index on restricted_records (object_id);
create trigger person before insert or update on suppressions for each row execute function keep_person_hash();
create trigger person before insert or update on restrictions for each row execute function keep_person_hash();
create trigger person before insert or update on privacy_codes for each row execute function keep_person_hash();

create table legal_holds (name text not null, reason text, person_email text, object_type text, object_id uuid, ends_on date); select std('legal_holds');
create table retention_rules (name text not null, object_type text not null, counts_from text not null, months int not null check (months between 1 and 1200),
  action text not null default 'anonymise' check (action in ('erase','anonymise')), reason text, active boolean not null default false,
  previewed_at timestamptz, last_run_at timestamptz, last_count int); select std('retention_rules');
create table processing_activities (key text, name text not null, purpose text, people text, data text, recipients text, kept_where text, keep_for text, legal_basis text, security text);
select std('processing_activities'); create unique index on processing_activities (org_id, key) where key is not null;
create table breaches (title text not null, description text, discovered_at timestamptz not null, assessed_at timestamptz, places text[] not null default '{}', people_affected int check (people_affected >= 0),
  data_kinds text, high_risk boolean not null default false, status text not null default 'open' check (status in ('open','closed')),
  authority_told_at timestamptz, people_told_at timestamptz, actions text); select std('breaches');

-- ───────────── mail ─────────────
-- essential: codes and security. transactional: something the person is part of. other: everything else.
alter table email_outbox add column purpose text not null default 'other' check (purpose in ('essential','transactional','other')),
  add column forget boolean not null default false;                              -- the row goes once the mail has left
-- Whether mail to this address must stay unsent, and why.
create function mail_blocked(e text, purpose text, org uuid default null) returns text language sql stable as $$
  select case when purpose = 'essential' then null
    when exists (select 1 from restrictions where org_id = coalesce(org, cur_org()) and email_hash = person_hash(e, org)) then 'This person''s data is restricted'
    when purpose = 'other' and exists (select 1 from suppressions where org_id = coalesce(org, cur_org()) and email_hash = person_hash(e, org) and deleted_at is null) then 'On the do-not-contact list' end $$;

-- A document that has to be kept still names whoever it was addressed to after their contact was erased.
alter table documents add column kept_contact text;

-- ───────────── restriction ─────────────
-- A trigger rather than handler code, so imports, automations and every later path are covered too.
create function refuse_restricted() returns trigger language plpgsql as $$
begin
  if coalesce(current_setting('app.privacy', true), '') <> 'on' and exists (select 1 from restricted_records where object_id = old.id) then
    raise exception 'restricted' using errcode = 'KS001';
  end if;
  if tg_op = 'DELETE' then return old; end if;
  return new; end $$;
do $$ declare t text; begin
  foreach t in array array['contacts','companies','items','activities','files','updates'] loop
    execute format('create trigger restricted before update or delete on %I for each row execute function refuse_restricted()', t);
  end loop; end $$;

-- ───────────── erasing ─────────────
create function scrub_text(t text, pattern text, word text default 'Removed person') returns text language sql immutable as
$$ select case when pattern is null then t else regexp_replace(t, pattern, word, 'gi') end $$;
-- Replaces the pattern in every string, and the label beside every reference to one of `ids`: {"id": …, "label": "Ann"}.
create function scrub_json(j jsonb, pattern text, ids text[], word text default 'Removed person') returns jsonb language plpgsql immutable as $$
declare k text; v jsonb; mine boolean; out jsonb;
begin
  case jsonb_typeof(j)
  when 'string' then return to_jsonb(scrub_text(j #>> '{}', pattern, word));
  when 'array' then return coalesce((select jsonb_agg(scrub_json(e, pattern, ids, word) order by n) from jsonb_array_elements(j) with ordinality a(e, n)), '[]');
  when 'object' then
    out = '{}'; mine = coalesce(j->>'id' = any(ids), false);
    for k, v in select * from jsonb_each(j) loop
      if mine and k in ('label','name','text','title') and jsonb_typeof(v) = 'string' then v = to_jsonb(word);
      elsif k = '_labels' and jsonb_typeof(v) = 'object' then
        select coalesce(jsonb_object_agg(e.key, case when j->>e.key = any(ids) then to_jsonb(word) else scrub_json(e.value, pattern, ids, word) end), '{}') into v from jsonb_each(v) e;
      else v = scrub_json(v, pattern, ids, word); end if;
      out = out || jsonb_build_object(k, v);
    end loop;
    return out;
  else return j; end case; end $$;

-- Points every mention of one of `ids` at `target` instead. Ids are unique, so replacing them in the text is exact.
create function swap_ids(j jsonb, ids text[], target text) returns jsonb language plpgsql immutable as $$
declare t text = j::text; i text; begin
  foreach i in array ids loop t = replace(t, i, target); end loop;
  return t::jsonb; end $$;

-- ───────────── what every organisation starts with ─────────────
create function privacy_seed() returns void language sql as $$
  insert into processing_activities (key, name, purpose, people, data, recipients, kept_where, keep_for, security) values
    ('accounts', 'Accounts and sign-in', 'Letting members sign in and keeping accounts safe', 'Members', 'Name, email, password hash, two-factor key (encrypted), sessions with device and IP address', null, 'This server''s database', 'While the account exists; a session ends after 30 days', 'Passwords are hashed, secrets encrypted, sign-in attempts limited'),
    ('contacts', 'Companies and contacts', 'Working with clients, suppliers and leads', 'Contacts at clients, suppliers and leads', 'Name, job title, email, phone, birthday, notes, calls and meetings', null, 'This server''s database', 'Set a retention rule', 'Access by role; each change is logged'),
    ('work', 'Boards, docs and comments', 'Planning and carrying out work', 'Members, and anyone named in items, docs, forms and files', 'Names, assignments, text and files people add', null, 'This server''s database and file storage', 'Until deleted', 'Access per board; each change is logged'),
    ('staff', 'Time, leave and capacity', 'Planning work, billing and approving leave', 'Members', 'Hours, leave with its kind, working hours, cost rate, skills', null, 'This server''s database', 'Until deleted', 'Only managers see cost rates and the reason for leave'),
    ('money', 'Quotes, invoices and payments', 'Selling, billing and bookkeeping', 'People named on financial documents', 'Name, company, address, amounts, payments', null, 'This server''s database', 'As long as your bookkeeping rules say', 'Only people with finance access'),
    ('signing', 'Agreements and signatures', 'Agreeing contracts and proving who signed what', 'Signers, approvers and visitors of rooms', 'Name, email, phone, signature, answers, IP address and device, times', 'A signing provider, timestamp or text message service, if you switched one on', 'This server''s database and file storage', 'Set a retention rule', 'Links are long random codes; evidence can''t be edited and shows changes'),
    ('email', 'Email', 'Invitations, notifications, documents and automated messages', 'Members and contacts', 'Address, subject, text, whether it was sent', 'Your mail server', 'This server''s database', 'Set a retention rule', 'Messages with sign-in links are erased once sent'),
    ('log', 'Activity log', 'Showing who changed what, and security', 'Members, and people whose records changed', 'Who, when, what changed from and to', null, 'This server''s database', 'Set a retention rule', 'Can''t be edited in the product'),
    ('privacy', 'Privacy requests', 'Answering requests and showing how they were handled', 'Anyone who sends a request', 'Name, email, the request, dates and decision', null, 'This server''s database', 'Set a retention rule', 'Only admins')
  on conflict do nothing;
  insert into retention_rules (name, object_type, counts_from, months, action, reason)
    select 'Invoices and other issued documents', 'documents', 'issued', 120, 'anonymise', 'A starting point. Check how long your country asks you to keep bookkeeping records.'
    where not exists (select 1 from retention_rules where object_type = 'documents');
  insert into retention_rules (name, object_type, counts_from, months, action, reason)
    select 'Signed agreements', 'agreements', 'completed', 120, 'erase', 'A starting point. Counts from the end of the agreement. Check how long you may need to prove what was signed.'
    where not exists (select 1 from retention_rules where object_type = 'agreements');
$$;
do $$ declare o uuid; begin
  for o in select id from orgs loop perform set_config('app.org_id', o::text, true); perform privacy_seed(); end loop;
  perform set_config('app.org_id', '', true); end $$;
select set_config('app.system', '', true);
