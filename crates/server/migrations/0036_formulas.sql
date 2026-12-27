-- Formulas kept for a table: every report on it can use them as `formula.<key>`.
create table formulas (source text not null check (length(source) between 1 and 120), key text not null check (key ~ '^[a-z][a-z0-9_]{0,59}$'), name text not null check (length(name) between 1 and 120), description text check (length(description) <= 4000),
  formula text not null check (length(formula) between 1 and 4000), kind text check (kind in ('text', 'number', 'percent', 'money', 'time', 'date', 'yes_no')),
  -- Who may change it besides the person who made it and administrators. Null: everybody who can make reports.
  editors uuid[],
  -- Counts whatever changes an answer or its heading, deleting included.
  version int not null default 1);
select std('formulas'); create unique index on formulas (org_id, source, key) where deleted_at is null;
-- Who changed a formula, and the last version that is theirs. Pages people outside can see depend on it like on the page itself. Somebody who is gone stays without a name.
create table formula_authors (formula_id uuid not null, user_id uuid references users on delete set null, agent_id uuid, n int not null,
  org_id uuid not null default cur_org() references orgs on delete cascade, id uuid primary key default gen_random_uuid());
select secure('formula_authors'); create index on formula_authors (formula_id);

-- What formulas need in SQL. Each gives null where the same function on a board gives an error, so one odd record never fails a report.
create function f_int(n numeric) returns int language sql immutable parallel safe as $$ select least(greatest(trunc(n), -2000000000), 2000000000)::int $$;
create function f_num(n numeric) returns numeric language sql immutable parallel safe as $$ select case when abs(n) < 1e28 then trim_scale(round(n, 10)) end $$;
-- One side of a product or a division: beyond what a board can hold it is empty. In plpgsql, so a long formula in it is worked out once.
create function f_held(n numeric) returns numeric language plpgsql immutable parallel safe as $$ begin return case when abs(n) < 1e28 then round(n, 60) end; end $$;
create function f_float(n numeric) returns float8 language sql immutable parallel safe as $$ select case when abs(n) < 1e-60 then 0 when abs(n) < 1e300 then n::float8 end $$;
create function f_days(d date, n numeric) returns date language sql immutable parallel safe as $$ select case when trunc(n) between '0001-01-01'::date - d and '9999-12-31'::date - d then d + f_int(n) end $$;
create function f_months(d date, n numeric) returns date language sql immutable parallel safe as $$ select case when extract(year from d) * 12 + extract(month from d) - 1 + trunc(n) between 12 and 119999 then (d + make_interval(months => f_int(n)))::date end $$;
create function f_months_between(a date, z date) returns numeric language sql immutable parallel safe as $$
  select m - (m > 0 and extract(day from z) < extract(day from a))::int + (m < 0 and extract(day from z) > extract(day from a))::int from (select (extract(year from z) - extract(year from a)) * 12 + extract(month from z) - extract(month from a) as m) x $$;
create function f_minutes(a timestamp, z timestamp) returns numeric language sql immutable parallel safe as $$ select trunc(extract(epoch from (z - a)) / 60) $$;
create function f_first(d date, months int) returns date language sql immutable parallel safe as $$ select make_date(extract(year from d)::int, (extract(month from d)::int - 1) / months * months + 1, 1) $$;
create function f_week_day(d date, week_start int) returns int language sql immutable parallel safe as $$ select ((extract(isodow from d)::int - week_start) % 7 + 7) % 7 $$;
create function f_date(y numeric, m numeric, d numeric) returns date language sql immutable parallel safe as $$
  select case when trunc(y) between 1 and 9999 and trunc(m) between 1 and 12 and trunc(d) between 1 and 31 then case when d < 29 or trunc(d) <= extract(day from make_date(f_int(y), f_int(m), 1) + interval '1 month' - interval '1 day') then make_date(f_int(y), f_int(m), f_int(d)) end end $$;
-- Working days before `d`, counted from the first Monday there is.
-- `days` is sorted. Without a query inside, so it is quick for every record.
create function f_ordinal(d date, days int[]) returns int language sql immutable parallel safe as $$ select (d - '0001-01-01'::date) / 7 * cardinality(days) + width_bucket((d - '0001-01-01'::date) % 7, days) $$;
create function f_workdays(z date, a date, days int[]) returns numeric language sql immutable parallel safe as $$
  select (case when z >= a then f_ordinal(z, days) + (extract(isodow from z)::int = any(days))::int - f_ordinal(a, days) else f_ordinal(z, days) - f_ordinal(a, days) - (extract(isodow from a)::int = any(days))::int end)::numeric $$;
create function f_add_workdays(d date, n numeric, days int[]) returns date language plpgsql immutable parallel safe as $$
declare c int := cardinality(days); o int; r int; begin
  if trunc(n) = 0 then return d; elsif abs(n) > 4000000 or c = 0 then return null; end if;
  o := f_ordinal(d, days) + f_int(n) - (n > 0 and not extract(isodow from d)::int = any(days))::int; r := mod(mod(o, c) + c, c);
  return f_days('0001-01-01'::date, (o - r) / c * 7 + days[r + 1] - 1); end $$;
create function f_power(a numeric, b numeric) returns numeric language sql immutable parallel safe as $$
  select case when a = 0 then case when b < 0 then null when b = 0 then 1 else 0 end when a < 0 and b <> trunc(b) then null when abs(b) > 1000 then null when abs(b * ln(abs(a))) > 64 then null else power(a, b) end $$;
create function f_ln(n numeric) returns numeric language sql immutable parallel safe as $$ select case when n > 0 then ln(n) end $$;
create function f_exp(n numeric) returns numeric language sql immutable parallel safe as $$ select case when abs(n) <= 60 then exp(n) end $$;
create function f_sqrt(n numeric) returns numeric language sql immutable parallel safe as $$ select case when n >= 0 then sqrt(n) end $$;
create function f_mod(a numeric, b numeric) returns numeric language sql immutable parallel safe as $$ select case when b = 0 then null else mod(mod(a, b) + b, b) end $$;
create function f_places(n numeric) returns int language sql immutable parallel safe as $$ select least(greatest(f_int(n), -27), 28) $$;
create function f_round_up(n numeric, p numeric) returns numeric language sql immutable parallel safe as $$ select trunc(n, f_places(p)) + case when trunc(n, f_places(p)) <> n then sign(n) * power(10::numeric, -f_places(p)) else 0 end $$;
create function f_step(n numeric, m numeric, up boolean) returns numeric language sql immutable parallel safe as $$ select case when m = 0 then 0 when up then ceil(n / m) * m else floor(n / m) * m end $$;
create function f_avg(v numeric[]) returns numeric language sql immutable parallel safe as $$ select round(avg(x), 6) from unnest(v) x $$;
create function f_median(v numeric[]) returns numeric language sql immutable parallel safe as $$ select percentile_cont(0.5) within group (order by f_float(x))::numeric from unnest(v) x $$;
create function f_distinct(v text[]) returns numeric language sql immutable parallel safe as $$ select count(distinct x)::numeric from unnest(v) x where x <> '' $$;
create function f_short(t text) returns text language sql immutable parallel safe as $$ select case when octet_length(t) <= 50000 then t end $$;
create function f_repeat(t text, n numeric) returns text language sql immutable parallel safe as $$ select case when octet_length(t) * greatest(n, 0) <= 50000 then repeat(t, f_int(n)) end $$;
create function f_swap(t text, a text, b text) returns text language sql immutable parallel safe as $$ select case when a = '' then t when (length(t) - length(replace(t, a, ''))) / length(a)::numeric * octet_length(b) <= 50000 then replace(t, a, b) end $$;
create function f_right(t text, n numeric) returns text language sql immutable parallel safe as $$ select case when n < 1 then '' else right(t, f_int(n)) end $$;
create function f_middle(t text, a numeric, n numeric) returns text language sql immutable parallel safe as $$ select case when n < 1 then '' else substr(t, greatest(least(f_int(a), 1000000000), 1), least(f_int(n), 1000000000)) end $$;
create function f_splice(t text, a numeric, n numeric, b text) returns text language sql immutable parallel safe as $$ select left(t, greatest(f_int(a) - 1, 0)) || b || substr(t, least(greatest(f_int(a) - 1, 0), 1000000000) + least(greatest(f_int(n), 0), 1000000000) + 1) $$;
create function f_position(needle text, hay text, a numeric) returns numeric language sql immutable parallel safe as $$ select case when p = 0 then 0 else p + s - 1 end::numeric from (select strpos(substr(hay, s), needle) as p, s from (select greatest(least(f_int(a), 1000000000), 1) as s) x) y $$;
create function f_number(t text) returns numeric language sql immutable parallel safe as $$ select case when length(x) <= 40 and x ~ '^[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)$' then x::numeric end from (select regexp_replace(rtrim(t, '%'), '[, \u00a0]', '', 'g') as x) y $$;
create function f_words(t text) returns text language sql immutable parallel safe as $$ select upper(left(t, 1)) || replace(substr(t, 2), '_', ' ') $$;
create function f_format(n numeric, places int, thousands boolean, share boolean, before text, after text) returns text language sql immutable parallel safe as $$
  select case when x < 0 and round(x, places) <> 0 then '-' else '' end || before || to_char(round(abs(x), places), 'FM' || case when thousands then '999,999,999,999,999,999,999,999,999,990' else '999999999999999999999999999990' end || case when places > 0 then '.' || repeat('0', places) else '' end) || after from (select case when share then n * 100 else n end as x) y $$;
