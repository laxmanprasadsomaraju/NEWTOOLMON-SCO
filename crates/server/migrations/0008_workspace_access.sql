-- May the caller open a workspace? Closed ones are for the people in them, and what they hold is as closed as they are.
create function sees_workspace(w uuid) returns boolean language sql stable as $$
  select w is null or coalesce((
    select ws.visibility <> 'closed' or ws.created_by = cur_user()
        or exists (select 1 from workspace_members m where m.workspace_id = ws.id and m.user_id = cur_user())
    from workspaces ws where ws.id = w), false)
$$;
