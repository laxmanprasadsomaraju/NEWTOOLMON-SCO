-- Pages on which somebody without an account picks a free time. The token is the page's address and is meant to be passed on.
create table booking_links (user_id uuid not null references users on delete cascade default cur_user(), token text not null unique, name text not null, about text, place text, enabled boolean not null default true,
  minutes int not null default 30 check (minutes between 5 and 480), before_minutes int not null default 0 check (before_minutes between 0 and 240), after_minutes int not null default 0 check (after_minutes between 0 and 240),
  notice_minutes int not null default 240 check (notice_minutes between 0 and 86400), days_ahead int not null default 30 check (days_ahead between 1 and 365), hours jsonb);
select std('booking_links'); create index on booking_links (org_id, user_id);
-- Who booked. When it is stands on the meeting itself, so there is only one truth when it moves. The token changes this one meeting.
create table booked_meetings (link_id uuid references booking_links on delete set null, activity_id uuid not null unique references activities on delete cascade, user_id uuid not null references users on delete cascade, token text not null unique,
  title text not null, place text, name text not null, email text, note text, timezone text not null default 'UTC', cancelled_at timestamptz);
select std('booked_meetings'); create index on booked_meetings (org_id, link_id); create index on booked_meetings (org_id, user_id);
