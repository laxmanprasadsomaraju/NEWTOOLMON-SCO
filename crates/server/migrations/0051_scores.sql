-- Points for deals, contacts and companies. The score is kept on the record, so lists, filters, reports and alerts have it.
create table score_rules (resource text not null check (resource in ('deals','contacts','companies')), about text not null default 'self' check (about in ('self','company','contact')), name text not null, points int not null check (points between -100 and 100 and points <> 0),
  filter jsonb, signal text check (signal in ('any','call','meeting','email','answered')), days int check (days between 1 and 730), absent boolean not null default false, active boolean not null default true, position double precision not null default 0, matched int not null default 0, problem text, checked_at timestamptz,
  check ((filter is null) <> (signal is null)), check (signal is null or days is not null)); select std('score_rules');
do $$ declare t text; begin foreach t in array array['deals','contacts','companies'] loop
  execute format('alter table %I add column score int, add column score_rules uuid[] not null default ''{}''', t);
  -- Working out points again isn't a change somebody made.
  execute format('drop trigger touch on %I', t);
  execute format('create trigger touch before update on %I for each row when (old.score is not distinct from new.score and old.score_rules is not distinct from new.score_rules) execute function touch()', t);
end loop; end $$;
create index on activities (contact_id, starts_at) where contact_id is not null; create index on activities (deal_id, starts_at) where deal_id is not null; create index on activities (company_id, starts_at) where company_id is not null;
