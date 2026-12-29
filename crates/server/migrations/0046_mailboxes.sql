-- People connect their own mailbox at Google or Microsoft. Mail is read when somebody looks and is never kept here;
-- what they add to a client's history becomes an activity.

-- The company's own app at the provider, set up once.
create table mail_apps (provider text not null check (provider in ('google','microsoft')), client_id text not null, client_secret text not null, tenant text not null default 'common');
select std('mail_apps'); create unique index on mail_apps (org_id, provider);
-- `secret` is sealed: whoever has it can read the mailbox.
create table mailboxes (user_id uuid not null references users on delete cascade default cur_user(), provider text not null check (provider in ('google','microsoft')), email text not null, name text not null default '', secret text not null,
  scopes text[] not null default '{}', used_at timestamptz, last_error text);
select std('mailboxes'); create unique index on mailboxes (org_id, user_id, provider, email);
-- Which mails are in the history already, by a fingerprint of the id every mail carries.
create table logged_mails (activity_id uuid not null references activities on delete cascade, fingerprint text not null);
select std('logged_mails'); create unique index on logged_mails (org_id, fingerprint); create index on logged_mails (activity_id);
