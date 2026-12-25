-- When a client said they would pay.
alter table documents add column promised_on date;

-- How many days of each kind of leave a full working year gives. The newest rule that has begun counts, so past years keep theirs.
create table leave_policies (kind text not null check (kind in ('vacation','sick','parental','public_holiday','other')), from_year int not null check (from_year between 2000 and 2200),
  days numeric(6,2) not null check (days between 0 and 366), carry_max numeric(6,2) not null default 0 check (carry_max between 0 and 366),
  carry_until text check (carry_until ~ '^(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])$'), over text not null default 'block' check (over in ('block','warn')), note text);
select std('leave_policies'); create unique index on leave_policies (org_id, kind, from_year) where deleted_at is null;
-- What differs for one person in one year: another number of days, or days brought from before this was kept here.
create table leave_allowances (user_id uuid not null references users on delete cascade, kind text not null check (kind in ('vacation','sick','parental','public_holiday','other')), year int not null check (year between 2000 and 2200),
  days numeric(6,2) check (days between 0 and 366), carried numeric(6,2) check (carried between -366 and 366), note text);
select std('leave_allowances'); create unique index on leave_allowances (org_id, user_id, kind, year) where deleted_at is null; create index on leave_allowances (user_id);
create index on time_off (org_id, user_id, start_date);
