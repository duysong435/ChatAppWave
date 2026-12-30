-- Messages the user keeps ready, each under a short name typed after a "/".
-- Sealed as messages are; nobody else sees them.
--
-- New error the app explains: CW035 too many quick messages.

create table private.quick_messages (
  user_id uuid not null references public.profiles (id) on delete cascade,
  name text not null check (name ~ '^[^\s/]{1,20}$' and name = lower(name)),
  sealed bytea not null,
  primary key (user_id, name)
);
alter table private.quick_messages enable row level security;
revoke all on private.quick_messages from public, anon, authenticated, service_role;

create function private.my_quick_messages() returns table (name text, body text)
language sql stable security definer set search_path = ''
as $$
  select q.name, private.unseal(q.sealed) from private.quick_messages q
  where q.user_id = auth.uid() order by q.name;
$$;

-- `p_was`: the name it had, of one that is changed.
create function private.save_quick_message(p_name text, p_body text, p_was text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if coalesce(p_body, '') !~ '\S' or char_length(p_body) > 2000 then
    raise exception 'not a message' using errcode = '23514';
  end if;
  -- One at a time for each user, so that the count holds.
  perform pg_advisory_xact_lock(hashtextextended('quick:' || v_me::text, 0));
  delete from private.quick_messages where user_id = v_me and name = p_was;
  if not exists (select 1 from private.quick_messages where user_id = v_me and name = p_name)
    and (select count(*) from private.quick_messages where user_id = v_me) >= 50 then
    raise exception 'too many' using errcode = 'CW035';
  end if;
  insert into private.quick_messages values (v_me, p_name, private.seal(p_body))
    on conflict (user_id, name) do update set sealed = excluded.sealed;
end;
$$;

create function private.delete_quick_message(p_name text) returns void
language sql security definer set search_path = ''
as $$
  delete from private.quick_messages where user_id = private.me() and name = p_name;
$$;

create function public.my_quick_messages() returns table (name text, body text)
language sql stable security invoker set search_path = ''
as $$ select * from private.my_quick_messages() $$;
create function public.save_quick_message(p_name text, p_body text, p_was text default null) returns void
language sql security invoker set search_path = ''
as $$ select private.save_quick_message(p_name, p_body, p_was) $$;
create function public.delete_quick_message(p_name text) returns void
language sql security invoker set search_path = ''
as $$ select private.delete_quick_message(p_name) $$;

revoke all on function
  private.my_quick_messages(), private.save_quick_message(text, text, text), private.delete_quick_message(text),
  public.my_quick_messages(), public.save_quick_message(text, text, text), public.delete_quick_message(text)
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_quick_messages(), private.save_quick_message(text, text, text), private.delete_quick_message(text),
  public.my_quick_messages(), public.save_quick_message(text, text, text), public.delete_quick_message(text)
  to authenticated;
