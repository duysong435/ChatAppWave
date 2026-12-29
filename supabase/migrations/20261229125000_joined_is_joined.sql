-- However somebody comes into a group, they no longer ask to be let in, and
-- were not taken out.

create function private.member_came() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.group_join_requests r using came
    where r.conversation_id = came.conversation_id and r.user_id = came.user_id;
  delete from private.group_removals r using came
    where r.conversation_id = came.conversation_id and r.user_id = came.user_id;
  return null;
end;
$$;
revoke all on function private.member_came() from public, anon, authenticated, service_role;
create trigger member_came after insert on public.conversation_members
  referencing new table as came
  for each statement execute function private.member_came();
