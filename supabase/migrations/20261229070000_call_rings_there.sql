-- The one who calls hears whether it rings there: whether a device of the
-- other person has the call, or none could be reached yet. The device says so
-- by asking about the call, as it does while it rings; a notification alone
-- says nothing.

alter table private.calls add column rung_at timestamptz;
-- In a group: when it first rang for anybody.
alter table private.group_calls add column rung_at timestamptz;

-- As before, and notes that it rings at the callee's; `rings` says so.
create or replace function private.follow_call(p_id uuid, p_after bigint) returns jsonb
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_call private.calls;
begin
  update private.calls c set rung_at = now()
    where c.id = p_id and c.callee_id = v_me and c.rung_at is null
      and c.state = 'ringing' and private.is_live(c)
    returning * into v_call;
  if found then
    perform private.tell_call(v_call, array[v_call.caller_id]);
  end if;
  update private.calls c set seen_at = now()
    where c.id = p_id and v_me in (c.caller_id, c.callee_id) and private.is_live(c)
    returning * into v_call;
  if v_call.id is null then
    return jsonb_build_object('state', 'ended', 'signals', '[]'::jsonb);
  end if;
  return jsonb_build_object('state', v_call.state, 'rings', v_call.rung_at is not null, 'signals', (
    select coalesce(jsonb_agg(jsonb_build_object('id', s.id, 'kind', s.kind, 'data', s.data) order by s.id), '[]')
    from private.call_signals s
    where s.call_id = p_id and s.sender_id <> v_me and s.id > p_after
  ));
end;
$$;

-- Whether a group call rings for a person: for a minute, unless they turned
-- the notifications off.
create function private.group_call_rings(p_call private.group_calls, p_user_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select p_call.created_at > now() - interval '60 seconds'
    and not exists (
      select 1 from private.group_call_answers a where a.call_id = p_call.id and a.user_id = p_user_id
    )
    and not exists (
      select 1 from public.blocks b where b.blocker_id = p_user_id and b.blocked_id = p_call.starter_id
    )
    and not private.is_quiet(p_user_id, p_call.conversation_id)
    and not private.in_call(p_user_id)
$$;

-- As before, and notes the calls that ring here.
create or replace function private.my_group_calls()
returns table (
  id uuid, conversation_id uuid, title text, starter_name text, video boolean, ringing boolean
)
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_id uuid;
begin
  -- Those everybody left without a word are over.
  for v_id in
    select c.id from private.group_calls c
    join public.conversation_members m on m.conversation_id = c.conversation_id and m.user_id = v_me
    where not exists (
      select 1 from private.group_call_people p where p.call_id = c.id and private.is_there(p.seen_at)
    )
    order by c.id
    for update of c skip locked
  loop
    perform private.settle_group_call(v_id);
  end loop;
  -- One that is locked now is noted when the device asks again.
  for v_id in
    select c.id from private.group_calls c
    join public.conversation_members m on m.conversation_id = c.conversation_id and m.user_id = v_me
    where c.rung_at is null and private.group_call_rings(c, v_me)
    order by c.id
    for update of c skip locked
  loop
    update private.group_calls c set rung_at = now() where c.id = v_id;
    perform private.tell_group_call(v_id, private.group_call_users(v_id));
  end loop;
  return query
    select c.id, c.conversation_id, g.title, p.display_name, c.video, private.group_call_rings(c, v_me)
    from private.group_calls c
    join public.conversation_members m on m.conversation_id = c.conversation_id and m.user_id = v_me
    join public.conversations g on g.id = c.conversation_id
    join public.profiles p on p.id = c.starter_id
    order by c.created_at desc;
end;
$$;

-- As before, and `rings`.
create or replace function private.follow_group_call(p_seat bigint, p_after bigint) returns jsonb
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_id uuid;
begin
  select p.call_id into v_id
    from private.group_call_people p join private.group_calls c on c.id = p.call_id
    where p.seat = p_seat and p.user_id = v_me and private.is_member(c.conversation_id);
  if exists (
    select 1 from private.group_call_people where call_id = v_id and not private.is_there(seen_at)
  ) then
    perform 1 from private.group_calls where id = v_id for update;
    update private.group_call_people set seen_at = now() where seat = p_seat;
    perform private.settle_group_call(v_id);
  else
    update private.group_call_people set seen_at = now() where seat = p_seat and call_id = v_id;
  end if;
  if not exists (select 1 from private.group_call_people where seat = p_seat and call_id = v_id) then
    return jsonb_build_object('state', 'ended', 'people', '[]'::jsonb, 'signals', '[]'::jsonb);
  end if;
  delete from private.group_call_signals where receiver_seat = p_seat and id <= p_after;
  return jsonb_build_object(
    'state', 'on',
    'rings', (select rung_at is not null from private.group_calls where id = v_id),
    'people', (
      select coalesce(jsonb_agg(jsonb_build_object('seat', p.seat, 'name', f.display_name) order by p.seat), '[]')
      from private.group_call_people p
      join private.group_calls c on c.id = p.call_id
      join public.conversation_members m on m.conversation_id = c.conversation_id and m.user_id = p.user_id
      join public.profiles f on f.id = p.user_id
      where p.call_id = v_id and p.seat <> p_seat
    ),
    'signals', (
      select coalesce(jsonb_agg(jsonb_build_object(
        'id', s.id, 'seat', s.sender_seat, 'kind', s.kind, 'data', s.data) order by s.id), '[]')
      from private.group_call_signals s
      where s.receiver_seat = p_seat and s.id > p_after
    )
  );
end;
$$;

revoke all on function private.group_call_rings(private.group_calls, uuid)
  from public, anon, authenticated, service_role;
