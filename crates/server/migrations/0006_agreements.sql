-- Agreements and e-signatures.

-- ───────────── who may see an agreement ─────────────
-- Enforced by the database rather than by each query, so lists, labels, search, the graph, files, realtime and anything
-- written later get the same answer. `reader_ids` holds the members who are recipients, kept by a trigger below.
create function agreements_unrestricted() returns boolean language sql stable as $$
  select coalesce(current_setting('app.system', true) = 'on' or current_setting('app.trusted', true) = 'on' or current_setting('app.role', true) in ('owner','admin','manager'), false) $$;

create table signing_providers (name text not null, kind text not null default 'csc' check (kind in ('csc')), base_url text not null, client_id text, levels text[] not null default '{}',
  country text, status text not null default 'untested' check (status in ('untested','ok','failed'))); select std('signing_providers');
create table agreement_templates (name text not null, description text, category text, format text not null default 'rich' check (format in ('rich','pdf')), content jsonb not null default '{}',
  file_id uuid references files on delete set null, roles jsonb not null default '[]', fields jsonb not null default '[]', settings jsonb not null default '{}', builtin boolean not null default false, archived boolean not null default false); select std('agreement_templates');

create table agreements (
  kind text not null default 'contract' check (kind in ('proposal','contract','nda','form','other')), title text not null, number text,
  status text not null default 'draft' check (status in ('draft','pending_approval','approved','sent','viewed','partially_signed','completed','declined','expired','voided')),
  visibility text not null default 'private' check (visibility in ('private','team')),
  format text not null default 'rich' check (format in ('rich','pdf')), content jsonb not null default '{}', variables jsonb not null default '{}',
  file_id uuid references files on delete set null, template_id uuid references agreement_templates on delete set null,
  company_id uuid references companies on delete set null, contact_id uuid references contacts on delete set null, deal_id uuid references deals on delete set null,
  project_id uuid references projects on delete set null, document_id uuid references documents on delete set null,
  owner_id uuid references users on delete set null, collaborator_ids uuid[] not null default '{}', reader_ids uuid[] not null default '{}',
  ordered boolean not null default true, expires_at timestamptz, reminders jsonb not null default '{"first_days":3,"every_days":3,"max":5}',
  subject text, message text, redirect_url text, kickoff jsonb not null default '{}',
  effective_date date, end_date date, auto_renew boolean not null default false, renewal_months int not null default 12 check (renewal_months between 1 and 120), notice_days int not null default 30 check (notice_days between 0 and 3650),
  document_type text not null default 'general' check (document_type in ('general','employment','nda','sales','consumer','lease','real_estate','guarantee','power_of_attorney','will','family','loan','government','health','other')),
  governing_law text, language text not null default 'en', signature_level text not null default 'simple' check (signature_level in ('simple','advanced','qualified')),
  provider_id uuid references signing_providers on delete set null, level_achieved text, level_declared_by text,
  sent_at timestamptz, completed_at timestamptz, version int not null default 0, content_hash text, approved_hash text,
  evidence_seq int not null default 0, evidence_head text,
  signed_file_id uuid references files on delete set null, certificate_file_id uuid references files on delete set null, renewal_told date, tags text[] not null default '{}');
select std('agreements');
create unique index on agreements (org_id, number);
create index on agreements (document_id) where document_id is not null; create index on agreements (company_id); create index on agreements (deal_id); create index on agreements (project_id);
create index agreements_expiring on agreements (expires_at) where status in ('sent','viewed','partially_signed');
-- A quote can be out for signature once.
create unique index agreements_one_quote on agreements (document_id) where status in ('sent','viewed','partially_signed') and deleted_at is null;
create policy readers on agreements as restrictive for select using (agreements_unrestricted() or visibility = 'team' or owner_id = cur_user() or cur_user() = any(collaborator_ids) or cur_user() = any(reader_ids));

-- Computed from today's date, so they are functions read as columns (`t.lifecycle`), never stored.
create function renewal_date(a agreements) returns date language sql stable as $$
  select case when a.auto_renew and a.end_date is not null then
    (select min(d) from (select (a.end_date + make_interval(months => a.renewal_months * n))::date d from generate_series(0, 1200) n) x where d >= org_today()) end $$;
create function lifecycle(a agreements) returns text language sql stable as $$
  select case when a.status <> 'completed' then null
    when a.auto_renew and a.end_date is not null then case when renewal_date(a) - greatest(a.notice_days, 30) <= org_today() then 'expiring' else 'active' end
    when a.end_date < org_today() then 'ended' when a.end_date - greatest(a.notice_days, 30) <= org_today() then 'expiring' else 'active' end $$;

create table agreement_recipients (
  agreement_id uuid not null references agreements on delete cascade, role text not null default 'signer' check (role in ('signer','approver','viewer','cc')), role_key text,
  name text not null default '', email text, phone text, contact_id uuid references contacts on delete set null, user_id uuid references users on delete set null, sign_order int not null default 1,
  auth text not null default 'link' check (auth in ('link','access_code','email_code','sms_code','account')), country text, language text,
  meaning text not null default 'signed' check (meaning in ('signed','approved','witnessed','reviewed','acknowledged')), consent jsonb, signature jsonb,
  status text not null default 'waiting' check (status in ('waiting','sent','viewed','signed','declined','withdrawn','copied')),
  sent_at timestamptz, viewed_at timestamptz, signed_at timestamptz, declined_at timestamptz, decline_reason text, reminded_at timestamptz, reminders_sent int not null default 0, position int not null default 0);
select std('agreement_recipients'); create index on agreement_recipients (agreement_id); create index on agreement_recipients (lower(email));
create table agreement_fields (
  agreement_id uuid not null references agreements on delete cascade, recipient_id uuid references agreement_recipients on delete set null,
  kind text not null check (kind in ('signature','initials','date','full_name','email','company','text','long_text','number','phone','checkbox','radio','select','multi_select','image','stamp','file')),
  label text not null default '', required boolean not null default true, options jsonb not null default '[]', default_value jsonb, value jsonb,
  page int, x double precision, y double precision, w double precision, h double precision, node_id text, condition jsonb, validation jsonb, position double precision not null default 0);
select std('agreement_fields'); create index on agreement_fields (agreement_id);

create function agreement_readers() returns trigger language plpgsql as $$
declare a uuid := coalesce(new.agreement_id, old.agreement_id);
begin
  update agreements set reader_ids = coalesce((select array_agg(distinct user_id) from agreement_recipients where agreement_id = a and user_id is not null and deleted_at is null), '{}')
    where id = a and reader_ids is distinct from coalesce((select array_agg(distinct user_id) from agreement_recipients where agreement_id = a and user_id is not null and deleted_at is null), '{}');
  return null; end $$;
create trigger readers after insert or delete or update of user_id, deleted_at on agreement_recipients for each row execute function agreement_readers();

-- ───────────── what was sent, and what happened to it ─────────────
-- `snapshot` is everything content_hash covers; it names recipients by id only.
create table agreement_versions (agreement_id uuid not null references agreements on delete cascade, version int not null, snapshot jsonb not null, content_hash text not null, pdf_file_id uuid references files on delete set null, pdf_sha256 text not null, sent_at timestamptz not null default now());
select std('agreement_versions'); create unique index on agreement_versions (agreement_id, version);
-- Append-only and hash-chained. `personal` = {"email":{"hash","salt","value"}}: the chain covers only the hashes, so a value can be erased.
create table agreement_events (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, agreement_id uuid not null references agreements on delete cascade,
  seq int not null, kind text not null, at timestamptz not null, recipient_id uuid, actor_id uuid, data jsonb not null default '{}', personal jsonb not null default '{}', prev_hash text not null, hash text not null, unique (agreement_id, seq));
select secure('agreement_events'); create index on agreement_events (recipient_id);
create function evidence_only_erased(o jsonb, n jsonb) returns boolean language sql immutable as $$
  select not exists (select 1 from jsonb_each(o) a full join jsonb_each(n) b using (key)
    where a.value is null or b.value is null or (a.value <> b.value and b.value <> jsonb_build_object('hash', a.value->'hash', 'salt', null, 'value', null))) $$;
create function evidence_guard() returns trigger language plpgsql as $$
begin
  if tg_op = 'UPDATE' and to_jsonb(new) - 'personal' = to_jsonb(old) - 'personal' and evidence_only_erased(old.personal, new.personal) then return new; end if;
  -- Retention removes an agreement as a whole, never single entries.
  if tg_op = 'DELETE' and current_setting('app.erase', true) = 'on' then return old; end if;
  raise exception 'Evidence is append-only'; end $$;
create trigger evidence_guard before update or delete on agreement_events for each row execute function evidence_guard();
create trigger evidence_keep before truncate on agreement_events for each statement execute function evidence_guard();
create table agreement_views (id bigserial primary key, org_id uuid not null default cur_org() references orgs on delete cascade, agreement_id uuid not null references agreements on delete cascade,
  recipient_id uuid not null references agreement_recipients on delete cascade, at timestamptz not null default now(), pages jsonb not null default '{}');
select secure('agreement_views'); create index on agreement_views (agreement_id);

-- ───────────── secrets: never part of a row anyone can read ─────────────
create table agreement_codes (recipient_id uuid primary key references agreement_recipients on delete cascade, org_id uuid not null default cur_org() references orgs on delete cascade, access_code_hash text not null);
select secure('agreement_codes');
create table agreement_links (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, agreement_id uuid not null references agreements on delete cascade,
  recipient_id uuid not null references agreement_recipients on delete cascade, token_hash text not null unique, kind text not null default 'sign' check (kind in ('sign','in_person')), host_id uuid,
  expires_at timestamptz, revoked_at timestamptz, code_hash text, code_expires_at timestamptz, attempts int not null default 0, grant_hash text, grant_expires_at timestamptz, grant_method text, created_at timestamptz not null default now());
select secure('agreement_links'); create index on agreement_links (recipient_id);
create table agreement_form_links (template_id uuid primary key references agreement_templates on delete cascade, org_id uuid not null default cur_org() references orgs on delete cascade,
  token_hash text not null unique, run_as uuid not null references users on delete cascade, submissions int not null default 0, created_at timestamptz not null default now()); select secure('agreement_form_links');
create table signing_secrets (org_id uuid not null default cur_org() references orgs on delete cascade, provider_id uuid primary key references signing_providers on delete cascade, client_secret text not null); select secure('signing_secrets');
create table signing_settings (org_id uuid primary key default cur_org() references orgs on delete cascade, identity text, certificate jsonb, timestamp_url text, keep_ip text not null default 'full' check (keep_ip in ('full','short','none')), sms_url text, sms_secret text); select secure('signing_settings');
create table signing_sessions (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, agreement_id uuid not null references agreements on delete cascade,
  recipient_id uuid not null references agreement_recipients on delete cascade, state_hash text not null unique, data text not null, expires_at timestamptz not null, used_at timestamptz); select secure('signing_sessions');

-- ───────────── work done after the answer to the signer ─────────────
create table agreement_jobs (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, agreement_id uuid not null references agreements on delete cascade,
  kind text not null check (kind in ('finalise','kickoff')), attempts int not null default 0, next_attempt_at timestamptz not null default now(), done_at timestamptz, error text, created_at timestamptz not null default now(), unique (agreement_id, kind));
select secure('agreement_jobs'); create index agreement_jobs_due on agreement_jobs (next_attempt_at) where done_at is null;

-- ───────────── wording, reusable blocks, follow-up ─────────────
create table disclosures (language text not null, version int not null default 1, text text not null, reviewed_by text, active boolean not null default true); select std('disclosures');
create unique index on disclosures (org_id, language, version); create unique index on disclosures (org_id, language) where active and deleted_at is null;
create table clauses (name text not null, category text, content jsonb not null default '{}', content_text text not null default '', locked boolean not null default false, tags text[] not null default '{}'); select std('clauses');
create table obligations (agreement_id uuid not null references agreements on delete cascade, title text not null, owner_id uuid references users on delete set null, due_date date,
  recurring text check (recurring in ('monthly','quarterly','yearly')), status text not null default 'open' check (status in ('open','done')), item_id uuid references items on delete set null); select std('obligations');

-- ───────────── rooms ─────────────
create table rooms (name text not null, company_id uuid references companies on delete set null, deal_id uuid references deals on delete set null, welcome text, owner_id uuid references users on delete set null,
  status text not null default 'open' check (status in ('open','won','lost','closed')), allow_download boolean not null default true, watermark boolean not null default false, expires_at timestamptz); select std('rooms');
create table room_entries (room_id uuid not null references rooms on delete cascade, kind text not null check (kind in ('agreement','document','file','link','note','milestone')), ref_id uuid, title text not null default '', url text, body text,
  due_date date, done boolean not null default false, position double precision not null default 0); select std('room_entries'); create index on room_entries (room_id);
create policy readers on room_entries as restrictive for select using (kind <> 'agreement' or ref_id is null or agreements_unrestricted() or exists (select 1 from agreements a where a.id = ref_id));
create table room_links (room_id uuid primary key references rooms on delete cascade, org_id uuid not null default cur_org() references orgs on delete cascade, token_hash text not null unique, password_hash text,
  expires_at timestamptz, attempts int not null default 0, grant_hash text, grant_expires_at timestamptz, created_at timestamptz not null default now()); select secure('room_links');
create table room_events (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade, room_id uuid not null references rooms on delete cascade, entry_id uuid references room_entries on delete set null,
  kind text not null check (kind in ('opened','viewed','downloaded','commented')), name text, email text, ip text, agent text, body text, ms int, at timestamptz not null default now()); select secure('room_events'); create index on room_events (room_id, at);

-- Everything hanging off an agreement is as visible as the agreement.
do $$ declare t text; begin
  foreach t in array array['agreement_recipients','agreement_fields','agreement_versions','agreement_events','agreement_views','obligations'] loop
    execute format('create policy readers on %I as restrictive for select using (agreements_unrestricted() or exists (select 1 from agreements a where a.id = agreement_id))', t);
  end loop; end $$;

-- What a signer has filled in so far. Kept apart from the fields so that nobody sees it before they finish.
create table agreement_progress (recipient_id uuid primary key references agreement_recipients on delete cascade, org_id uuid not null default cur_org() references orgs on delete cascade, field_values jsonb not null default '{}', updated_at timestamptz not null default now());
select secure('agreement_progress');

-- The number of the agreement a quote is out for signature with, if any. Looks past the readers policy (never past the
-- organisation): the quote is locked even for people who may not see that agreement.
create function quote_lock(d uuid) returns text language plpgsql volatile as $$
declare was text := current_setting('app.trusted', true); n text;
begin
  perform set_config('app.trusted', 'on', true);
  select coalesce(number, title) into n from agreements where document_id = d and status in ('sent','viewed','partially_signed') and deleted_at is null;
  perform set_config('app.trusted', coalesce(was, ''), true);
  return n; end $$;
