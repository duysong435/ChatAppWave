-- Devices whose app shows a call over the whole screen: they are sent the call
-- itself instead of a notification, hear when it rings no more, and can decline
-- it without the app running. Devices with an older app get what they got.

alter table private.push_devices add column rings boolean not null default false;

-- As before, with `rings`.
drop function public.register_device(text);
drop function private.register_device(text);
create function private.register_device(p_token text, p_rings boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_session uuid := private.my_session();
begin
  if v_session is null then
    raise exception 'the session has ended' using errcode = '42501';
  end if;
  insert into private.push_devices (token, user_id, session_id, rings)
    values (p_token, v_me, v_session, coalesce(p_rings, false))
    on conflict (token) do update
      set user_id = excluded.user_id, session_id = excluded.session_id, rings = excluded.rings, updated_at = now();
  delete from private.push_devices where token in (
    select token from private.push_devices
    where user_id = v_me order by updated_at desc, token = p_token desc offset 10
  );
end;
$$;
create function public.register_device(p_token text, p_rings boolean default false) returns void
language sql security invoker set search_path = ''
as $$ select private.register_device(p_token, p_rings) $$;

-- As before, and whose device it is, and whether it rings by itself.
drop function public.call_push_targets(uuid);
drop function private.call_push_targets(uuid);
create function private.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text, user_id uuid, rings boolean)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.conversation_id, p.display_name,
         case when c.video then '🎥 Đang gọi video cho bạn' else '📞 Đang gọi cho bạn' end,
         d.user_id, d.rings
  from private.calls c
  join public.profiles p on p.id = c.caller_id
  join private.push_devices d on d.user_id = c.callee_id
  where c.id = p_call_id and c.state = 'ringing' and private.is_live(c)
    and not private.is_quiet(c.callee_id, c.conversation_id)
  union all
  select d.token, c.conversation_id, g.title,
         case when c.video then '🎥 ' || p.display_name || ' đang gọi video nhóm'
           else '📞 ' || p.display_name || ' đang gọi nhóm' end,
         d.user_id, d.rings
  from private.group_calls c
  join public.conversations g on g.id = c.conversation_id
  join public.profiles p on p.id = c.starter_id
  join public.conversation_members m on m.conversation_id = c.conversation_id
  join private.push_devices d on d.user_id = m.user_id
  where c.id = p_call_id and c.created_at > now() - interval '60 seconds'
    and not exists (
      select 1 from private.group_call_answers a where a.call_id = c.id and a.user_id = m.user_id
    )
    and not exists (
      select 1 from public.blocks b where b.blocker_id = m.user_id and b.blocked_id = c.starter_id
    )
    and not private.is_quiet(m.user_id, c.conversation_id)
    and not private.in_call(m.user_id)
$$;
create function public.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text, user_id uuid, rings boolean)
language sql stable security invoker set search_path = ''
as $$ select * from private.call_push_targets(p_call_id) $$;

-- When a call rings no more ---------------------------------------------------

-- The devices of these people that ring by themselves.
create function private.ringing_devices(p_users uuid[]) returns text[]
language sql stable security definer set search_path = ''
as $$ select array(select token from private.push_devices where user_id = any (p_users) and rings) $$;

-- A push that fails must not undo what ended the call.
create function private.call_over_push(p_call_id uuid, p_users uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_tokens text[] := private.ringing_devices(p_users);
begin
  if cardinality(v_tokens) > 0 then
    perform private.push(jsonb_build_object('over', p_call_id, 'tokens', v_tokens));
  end if;
exception when others then
  raise warning 'push: %', sqlerrm;
end;
$$;

create function private.call_rang() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.call_over_push(new.id, array[new.callee_id]);
  return null;
end;
$$;
create trigger call_rang after update of state on private.calls
  for each row when (old.state = 'ringing' and new.state <> 'ringing') execute function private.call_rang();

-- A person came to a group call, or declined it.
create function private.group_call_rang() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if exists (select 1 from private.group_calls c where c.id = new.call_id and c.starter_id <> new.user_id) then
    perform private.call_over_push(new.call_id, array[new.user_id]);
  end if;
  return null;
end;
$$;
create trigger group_call_rang after insert on private.group_call_answers
  for each row execute function private.group_call_rang();

create function private.group_call_gone() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.call_over_push(old.id, array(
    select user_id from public.conversation_members
    where conversation_id = old.conversation_id and user_id <> old.starter_id
  ));
  return null;
end;
$$;
-- One that is older rings nowhere.
create trigger group_call_gone after delete on private.group_calls
  for each row when (old.created_at > now() - interval '75 seconds') execute function private.group_call_gone();

-- Declining without the app ---------------------------------------------------

-- For the Edge Function `push`, which knows whom it told of the call. Only
-- while it rings: what came with a call cannot end it later.
create function private.decline_pushed_call(p_call_id uuid, p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform set_config('request.jwt.claims', jsonb_build_object('sub', p_user_id)::text, true);
  if exists (
    select 1 from private.calls c where c.id = p_call_id and c.callee_id = p_user_id and c.state = 'ringing'
  ) then
    perform private.end_call(p_call_id);
  elsif exists (select 1 from private.group_calls c where c.id = p_call_id) then
    perform private.decline_group_call(p_call_id);
  end if;
end;
$$;
create function public.decline_pushed_call(p_call_id uuid, p_user_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.decline_pushed_call(p_call_id, p_user_id) $$;

-- For the same: it rings on a device of theirs, which the caller hears.
create function private.ring_pushed_call(p_call_id uuid, p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_call private.calls;
  v_group uuid;
begin
  update private.calls c set rung_at = now()
    where c.id = p_call_id and c.callee_id = p_user_id and c.rung_at is null
      and c.state = 'ringing' and private.is_live(c)
    returning * into v_call;
  if found then
    perform private.tell_call(v_call, array[v_call.caller_id]);
    return;
  end if;
  update private.group_calls c set rung_at = now()
    where c.id = p_call_id and c.rung_at is null and private.group_call_rings(c, p_user_id)
      and exists (
        select 1 from public.conversation_members m
        where m.conversation_id = c.conversation_id and m.user_id = p_user_id
      )
    returning c.id into v_group;
  if found then
    perform private.tell_group_call(v_group, private.group_call_users(v_group));
  end if;
end;
$$;
create function public.ring_pushed_call(p_call_id uuid, p_user_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.ring_pushed_call(p_call_id, p_user_id) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.register_device(text, boolean), public.register_device(text, boolean),
  private.call_push_targets(uuid), public.call_push_targets(uuid),
  private.ringing_devices(uuid[]), private.call_over_push(uuid, uuid[]),
  private.call_rang(), private.group_call_rang(), private.group_call_gone(),
  private.decline_pushed_call(uuid, uuid), public.decline_pushed_call(uuid, uuid),
  private.ring_pushed_call(uuid, uuid), public.ring_pushed_call(uuid, uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.register_device(text, boolean), public.register_device(text, boolean)
  to authenticated;
grant execute on function
  private.call_push_targets(uuid), public.call_push_targets(uuid),
  private.decline_pushed_call(uuid, uuid), public.decline_pushed_call(uuid, uuid),
  private.ring_pushed_call(uuid, uuid), public.ring_pushed_call(uuid, uuid)
  to service_role;
