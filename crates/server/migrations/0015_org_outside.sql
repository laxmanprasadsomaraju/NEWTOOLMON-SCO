-- What people outside learn about the organisation: enough to show its name and dates properly, never how it is set up.
create function org_outside(o orgs) returns jsonb language sql stable as $$
  select jsonb_build_object('id', o.id, 'name', o.name, 'slug', o.slug, 'base_currency', o.base_currency, 'timezone', o.timezone, 'week_start', o.week_start, 'workdays', o.workdays, 'hours_per_day', o.hours_per_day,
    'require_2fa', o.require_2fa, 'time_locked_until', null, 'settings', jsonb_strip_nulls(jsonb_build_object('branding', o.settings->'branding'))) $$;
