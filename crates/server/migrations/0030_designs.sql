-- How invoices, quotes and other documents look on paper, and what the mail around them says.
create table document_designs (name text not null check (length(btrim(name)) between 1 and 80), description text, kinds text[] not null default '{}', is_default boolean not null default false,
  settings jsonb not null default '{}', before jsonb, after jsonb, email_subject text, email_message text, reminder_subject text, reminder_message text);
select std('document_designs');
alter table documents add column design_id uuid references document_designs on delete set null;
-- The design as it was when the document was issued: changing a design later never changes what a client already has.
alter table documents add column kept_design jsonb;
create index on documents (design_id) where design_id is not null;

alter table email_outbox add column cc text[] not null default '{}', add column bcc text[] not null default '{}', add column file_ids uuid[] not null default '{}';

create function starter_designs(o uuid) returns void language sql as $$
  insert into document_designs (org_id, name, description, is_default, settings, email_subject, email_message, reminder_subject, reminder_message)
  select o, x.name, x.description, x.is_default, x.settings::jsonb, '{{kind}} {{document.number}} from {{org.name}}',
    E'Hello {{contact.first_name}},\n\nplease find attached {{kind}} {{document.number}} over {{document.total}}.\n\nKind regards\n{{me.name}}\n{{org.name}}',
    'Reminder: {{kind}} {{document.number}}',
    E'Hello {{contact.first_name}},\n\n{{kind}} {{document.number}} was due on {{document.due_date}} and {{document.balance}} is still open. Perhaps it slipped through, so here it is again.\n\nIf you have already paid, please ignore this message.\n\nKind regards\n{{me.name}}\n{{org.name}}'
  from (values
    (1, 'Classic', 'Your details on the left, the number on the right. Suits every kind of document.', true, '{"layout":"classic"}'),
    (2, 'Modern', 'A band in your colour across the top.', false, '{"layout":"modern"}'),
    (3, 'Compact', 'Small type and tight rows, for long lists.', false, '{"layout":"compact","size":8.5}'),
    (4, 'Letter', 'Plain and formal, with the address where a window envelope shows it.', false, '{"layout":"letter"}'),
    (5, 'Hours in detail', 'The invoice, then a page listing every hour behind it.', false, '{"layout":"classic","columns":["quantity","unit_price","tax","amount"],"hours":"entries","show":{"hours_total":true,"project":true}}'),
    (6, 'Fixed price', 'Only what was delivered and its price, without hours or rates.', false, '{"layout":"modern","columns":["amount"],"show":{"project":true}}')
  ) x (n, name, description, is_default, settings) order by x.n $$;
select set_config('app.system', 'on', true);
select starter_designs(id) from orgs;
select set_config('app.system', '', true);
