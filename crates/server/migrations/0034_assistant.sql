-- The assistant: answers questions with the organisation's own key at a model provider, as an agent of whoever asks.

-- Whom it talks to. One for everybody (no user_id), and one per person where admins allow that. `secret` is sealed and never leaves the server.
create table ai_connections (user_id uuid references users on delete cascade, provider text not null check (provider in ('anthropic','openai','mistral','other')), address text not null, secret text,
  model text not null default '', limits jsonb not null default '{}',                             -- limits: what the model takes, as its provider says
  price_in numeric(14,6), price_out numeric(14,6), price_cached numeric(14,6),                    -- US dollars per million tokens
  tested_at timestamptz, test_error text);
select std('ai_connections');
create unique index ai_connections_org on ai_connections (org_id) where user_id is null and deleted_at is null;
create unique index ai_connections_user on ai_connections (org_id, user_id) where user_id is not null and deleted_at is null;

-- Off until an admin switches it on. Costs are US dollars, months are the organisation's.
create table ai_settings (org_id uuid primary key default cur_org() references orgs on delete cascade, enabled boolean not null default false, own_keys boolean not null default false,
  month_tokens bigint, month_cost numeric(14,6), person_tokens bigint, person_cost numeric(14,6),
  question_steps int not null default 12 check (question_steps between 1 and 40), question_seconds int not null default 180 check (question_seconds between 10 and 900), question_tokens bigint not null default 400000 check (question_tokens > 0), question_cost numeric(14,6),
  keep_questions boolean not null default false, log_days int not null default 180 check (log_days between 1 and 3650), chat_days int check (chat_days between 1 and 3650),
  updated_at timestamptz not null default now(), updated_by uuid references users on delete set null);
select secure('ai_settings');

create table assistant_chats (user_id uuid not null references users on delete cascade, title text not null, last_at timestamptz not null default now());
select std('assistant_chats');
create index on assistant_chats (org_id, user_id, last_at desc);

-- One question and its answer. Written while it is being answered, so any server can show it.
create table assistant_turns (chat_id uuid not null references assistant_chats on delete cascade, user_id uuid not null references users on delete cascade, question text not null, page jsonb,
  answer text not null default '', sources jsonb not null default '[]', cards jsonb not null default '[]', checks jsonb not null default '[]',  -- sources: which tool was asked what; never the records themselves
  status text not null default 'running' check (status in ('running','done','stopped','failed','limit')), doing text, error text, stop boolean not null default false, version int not null default 0,
  model text not null default '', beat timestamptz not null default now(), finished_at timestamptz);
select std('assistant_turns');
create index on assistant_turns (chat_id, created_at); create index on assistant_turns (beat) where status = 'running';

-- What was used, for admins. Outlives the conversation, without its words unless the organisation keeps them.
create table ai_uses (user_id uuid references users on delete cascade, turn_id uuid references assistant_turns on delete set null, own_key boolean not null default false, kind text not null default 'question' check (kind in ('question','test')), provider text not null, model text not null,
  tokens_in bigint not null default 0, tokens_cached bigint not null default 0, tokens_out bigint not null default 0, estimated boolean not null default false, cost numeric(16,6),   -- cost null: no price is known
  steps int not null default 0, tools jsonb not null default '[]', outcome text not null default 'running', question text, finished_at timestamptz);
select std('ai_uses');
create index on ai_uses (org_id, user_id, created_at);

-- The assistant is an agent like any other, one per person, with one difference: what goes beyond its limits it may ask for.
alter table agents add column assistant boolean not null default false;
create unique index agents_assistant on agents (org_id, user_id) where assistant and status <> 'ended' and deleted_at is null;
