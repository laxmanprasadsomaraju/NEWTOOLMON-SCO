-- Sign-in through an organisation's own provider, provisioning, passkeys, policy and the security log.
select set_config('app.system', 'on', true);

-- ───────────── accounts ─────────────
alter table users
  -- Somebody read mail sent to this address. Registration alone proves nothing, so an unproven account is never handed to a provider's word.
  add column email_verified_at timestamptz,
  -- A reset link was opened. With a second step on, that alone isn't proof: see `auth::login`.
  add column email_read_at timestamptz,
  add column has_passkey boolean not null default false,
  add column mfa boolean generated always as (totp_enabled or has_passkey) stored;
-- A session that came from an organisation's provider is good for that organisation only: its admins decide who the provider says you are.
alter table sessions add column method text not null default 'password' check (method in ('password','passkey','sso')),
  add column sso_org uuid references orgs on delete cascade,
  add constraint sessions_sso_stays check ((method = 'sso') = (sso_org is not null) and (sso_org is null or sso_org is not distinct from org_id));
create index on sessions (org_id);

-- Global like the account they belong to, and closed to every request that hasn't opened system access.
create function secure_signin(t text) returns void language plpgsql as $$
begin
  execute format('alter table %I enable row level security', t);
  execute format('alter table %I force row level security', t);
  execute format('create policy sign_in on %I using (current_setting(''app.system'', true) = ''on'')', t);
end $$;
create table passkeys (id uuid primary key default gen_random_uuid(), user_id uuid not null references users on delete cascade,
  credential_id text not null unique, data jsonb not null, name text not null, last_used_at timestamptz, created_at timestamptz not null default now());
select secure_signin('passkeys'); create index on passkeys (user_id);
-- Something started here that has to come back: a visit to a provider, a passkey challenge. Taken once.
create table auth_ceremonies (token_hash text primary key, kind text not null, org_id uuid references orgs on delete cascade, user_id uuid references users on delete cascade,
  data text not null, expires_at timestamptz not null);
select secure_signin('auth_ceremonies'); create index on auth_ceremonies (expires_at);

-- ───────────── policy ─────────────
create table org_security (org_id uuid primary key default cur_org() references orgs on delete cascade,
  password_min int not null default 10 check (password_min between 10 and 64),
  session_hours int check (session_hours between 1 and 8760), idle_minutes int check (idle_minutes between 15 and 43200),
  ip_ranges text[] not null default '{}',
  tokens text not null default 'anyone' check (tokens in ('anyone','admins','nobody')), token_max_days int check (token_max_days between 1 and 3650),
  links text not null default 'anyone' check (links in ('anyone','admins','nobody')),
  guests text not null default 'anyone' check (guests in ('anyone','admins','nobody')),
  exports text not null default 'anyone' check (exports in ('anyone','admins','nobody')),
  log_keep_days int check (log_keep_days between 90 and 3650),
  log_url text, log_secret text, log_sent bigint not null default 0, log_next_at timestamptz not null default now(), log_failures int not null default 0, log_error text,
  scim_hash text unique, scim_prefix text, scim_made_at timestamptz, scim_used_at timestamptz, scim_old_hash text unique, scim_old_until timestamptz);
select secure('org_security');

-- ───────────── single sign-on ─────────────
create table org_domains (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade,
  domain text not null check (domain = lower(domain)), token text not null, verified_at timestamptz, checked_at timestamptz, created_at timestamptz not null default now(), unique (org_id, domain));
select secure('org_domains'); create unique index org_domains_claimed on org_domains (domain) where verified_at is not null;
create table sso_connections (org_id uuid primary key default cur_org() references orgs on delete cascade,
  name text not null, issuer text not null, client_id text not null, client_secret text not null, scopes text not null default 'openid email profile', groups_claim text not null default 'groups',
  enabled boolean not null default false, required text not null default 'off' check (required in ('off','domains','everyone')),
  -- For providers that never say whether an address was checked. The owner vouches for the provider instead.
  trust_email boolean not null default false,
  join_new boolean not null default true, default_role text not null default 'member' check (default_role in ('manager','member','viewer','custom')), default_bundles uuid[] not null default '{}',
  tested_at timestamptz, test jsonb, created_at timestamptz not null default now(), updated_at timestamptz not null default now());
select secure('sso_connections');
create table sso_identities (org_id uuid not null default cur_org() references orgs on delete cascade, issuer text not null, subject text not null,
  user_id uuid not null references users on delete cascade, email text, created_at timestamptz not null default now(), last_used_at timestamptz not null default now(),
  primary key (org_id, issuer, subject), unique (org_id, issuer, user_id));
select secure('sso_identities'); create index on sso_identities (user_id);

-- ───────────── directory: people and groups the provider manages ─────────────
create table directory_groups (id uuid primary key default gen_random_uuid(), org_id uuid not null default cur_org() references orgs on delete cascade,
  source text not null check (source in ('sso','scim')), name text not null, external_id text,
  team_id uuid references teams on delete set null, bundle_id uuid references access_bundles on delete set null,
  created_at timestamptz not null default now(), updated_at timestamptz not null default now());
select secure('directory_groups'); create unique index on directory_groups (org_id, source, lower(name));
create table directory_members (org_id uuid not null default cur_org() references orgs on delete cascade, group_id uuid not null references directory_groups on delete cascade,
  user_id uuid not null references users on delete cascade, primary key (group_id, user_id));
select secure('directory_members'); create index on directory_members (user_id);
create table directory_people (org_id uuid not null default cur_org() references orgs on delete cascade, user_id uuid not null references users on delete cascade,
  external_id text, removed_at timestamptz, created_at timestamptz not null default now(), updated_at timestamptz not null default now(), primary key (org_id, user_id));
select secure('directory_people');

-- ───────────── security log ─────────────
-- Append-only. Each entry's keyed hash covers the one before it, so a missing or altered entry shows. `detail` holds whatever is about people;
-- the chain covers its hash, so erasing someone doesn't break it.
create table security_log (org_id uuid not null default cur_org() references orgs on delete cascade, seq bigint not null, at timestamptz not null,
  actor_id uuid, source text not null, action text not null, object_type text not null, object_id uuid, ok boolean not null,
  detail text, detail_hash text not null, prev_hash text not null, hash text not null, primary key (org_id, seq));
select secure('security_log'); create index on security_log (org_id, at); create index on security_log (org_id, actor_id);
create table security_log_heads (org_id uuid primary key default cur_org() references orgs on delete cascade, seq bigint not null default 0, hash text not null default '',
  -- Where the chain begins once old entries were removed.
  first_seq bigint not null default 0, first_hash text not null default '');
select secure('security_log_heads');
create function log_guard() returns trigger language plpgsql as $$
begin
  if current_setting('app.erase', true) = 'on' then
    if tg_op = 'DELETE' then return old; end if;
    if tg_op = 'UPDATE' and new.detail is null and (new.actor_id is null or new.actor_id = old.actor_id) and (new.object_id is null or new.object_id = old.object_id)
      and to_jsonb(new) - '{detail,actor_id,object_id}'::text[] = to_jsonb(old) - '{detail,actor_id,object_id}'::text[] then return new; end if;
  end if;
  raise exception 'The security log is append-only'; end $$;
create trigger log_guard before update or delete on security_log for each row execute function log_guard();
create trigger log_keep before truncate on security_log for each statement execute function log_guard();

-- Everything about an organisation's rules that has to be known before a request may go on. Runs for callers who have no organisation yet, so it looks
-- across all of them for a moment and answers for one.
create function org_gate(o uuid, u uuid) returns jsonb language plpgsql as $$
declare was text := current_setting('app.system', true); r jsonb; begin
  perform set_config('app.system', 'on', true);
  select jsonb_build_object('ip_ranges', coalesce(s.ip_ranges, '{}'), 'session_hours', s.session_hours, 'idle_minutes', s.idle_minutes, 'token_max_days', s.token_max_days,
    'tokens', coalesce(s.tokens, 'anyone'), 'links', coalesce(s.links, 'anyone'), 'guests', coalesce(s.guests, 'anyone'), 'exports', coalesce(s.exports, 'anyone'),
    'sso', c.enabled is true, 'must_sso', c.enabled is true and m.role <> 'guest' and (c.required = 'everyone' or (c.required = 'domains' and exists (
      select 1 from org_domains d join users p on p.id = u where d.org_id = o and d.verified_at is not null and d.domain = lower(split_part(p.email, '@', 2))))))
  into r from (select 1) one left join org_security s on s.org_id = o left join sso_connections c on c.org_id = o left join memberships m on m.org_id = o and m.user_id = u;
  perform set_config('app.system', coalesce(was, ''), true); return r; end $$;
-- Passwords are shared by all of a person's organisations, so the strictest rule counts.
create function password_floor(u uuid) returns int language plpgsql as $$
declare was text := current_setting('app.system', true); r int; begin
  perform set_config('app.system', 'on', true);
  select coalesce(max(s.password_min), 10) into r from memberships m join org_security s on s.org_id = m.org_id where m.user_id = u and m.active;
  perform set_config('app.system', coalesce(was, ''), true); return r; end $$;
