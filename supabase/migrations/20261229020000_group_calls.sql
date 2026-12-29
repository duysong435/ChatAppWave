-- Voice and video calls in groups. Every two devices in one talk to each
-- other (WebRTC), as in a call between two people: the server rings, says who
-- is there, and carries what they need to find each other.
--
-- A group has one call at a time, which lives while somebody is in it. The
-- rows go when it ends; the conversation keeps a line.
--
-- New errors the app explains: CW011 the caller is in another call, CW012 the
-- call is full.

-- Tables: only the functions below reach them --------------------------------

create table private.group_calls (
  -- Made by the device that started it.
  id uuid primary key,
  conversation_id uuid not null unique references public.conversations (id) on delete cascade,
  starter_id uuid not null references public.profiles (id) on delete cascade,
  video boolean not null,
  created_at timestamptz not null default now(),
  -- When a second person came.
  answered_at timestamptz
);
create index group_calls_starter_idx on private.group_calls (starter_id);

-- Who is in a call. Whoever comes again, or on another device, gets a new
-- seat, so that nothing meant for the old one reaches it.
create table private.group_call_people (
  seat bigint generated always as identity primary key,
  call_id uuid not null references private.group_calls (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  -- When the device last asked about the call.
  seen_at timestamptz not null default now(),
  unique (call_id, user_id)
);
create index group_call_people_user_idx on private.group_call_people (user_id);

-- For whom a call rings no more: they came, or declined.
create table private.group_call_answers (
  call_id uuid not null references private.group_calls (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  primary key (call_id, user_id)
);
create index group_call_answers_user_idx on private.group_call_answers (user_id);

create table private.group_call_signals (
  id bigint generated always as identity primary key,
  sender_seat bigint not null references private.group_call_people (seat) on delete cascade,
  receiver_seat bigint not null references private.group_call_people (seat) on delete cascade,
  kind text not null check (kind in ('offer', 'answer', 'candidate')),
  data text not null check (char_length(data) between 1 and 60000)
);
create index group_call_signals_receiver_idx on private.group_call_signals (receiver_seat, id);
create index group_call_signals_sender_idx on private.group_call_signals (sender_seat);

alter table private.group_calls enable row level security;
alter table private.group_call_people enable row level security;
alter table private.group_call_answers enable row level security;
alter table private.group_call_signals enable row level security;
revoke all on private.group_calls, private.group_call_people, private.group_call_answers,
  private.group_call_signals from public, anon, authenticated, service_role;

-- Work -----------------------------------------------------------------------
--
-- Locks are taken in one order: the call, then the person, then the rows of
-- people.

-- Each device sends its voice and picture to every other: phones and their
-- networks carry no more.
create function private.group_call_limit(p_video boolean) returns integer
language sql immutable set search_path = ''
as $$ select case when p_video then 4 else 8 end $$;

-- Whether a device that last asked then still counts as there.
create function private.is_there(p_seen_at timestamptz) returns boolean
language sql stable set search_path = ''
as $$ select p_seen_at > now() - interval '45 seconds' $$;

-- Whether a person is in a call, or rings or is rung in a call of two; the
-- group call `p_but` does not count.
create function private.in_call(p_user_id uuid, p_but uuid default null) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.calls c
    where p_user_id in (c.caller_id, c.callee_id)
      and c.created_at > now() - interval '1 day' and private.is_live(c)
  ) or exists (
    select 1 from private.group_call_people p
    where p.user_id = p_user_id and p.call_id is distinct from p_but and private.is_there(p.seen_at)
  )
$$;

-- Tells the devices of these people to ask about a group call.
create function private.tell_group_call(p_id uuid, p_users uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform realtime.send(jsonb_build_object('call_id', p_id), 'call', 'user:' || u, true)
  from unnest(p_users) u;
end;
$$;

create function private.group_call_users(p_id uuid) returns uuid[]
language sql stable security definer set search_path = ''
as $$ select array(select user_id from private.group_call_people where call_id = p_id) $$;

-- Lets go of `p_leaving`, of those not heard from, and of those no longer in
-- the group. Ends the call when nobody is left; whether it is still on.
create function private.settle_group_call(p_id uuid, p_leaving uuid default null) returns boolean
language plpgsql security definer set search_path = ''
as $$
declare
  v_call private.group_calls;
  v_last timestamptz;
  v_seconds integer;
begin
  select * into v_call from private.group_calls where id = p_id for update;
  if v_call.id is null then
    return false;
  end if;
  select case when bool_or(user_id = p_leaving) then now() else max(seen_at) end into v_last
    from private.group_call_people where call_id = p_id;
  delete from private.group_call_people p
    where p.call_id = p_id and (
      p.user_id = p_leaving or not private.is_there(p.seen_at)
      or not exists (
        select 1 from public.conversation_members m
        where m.conversation_id = v_call.conversation_id and m.user_id = p.user_id
      )
    );
  if exists (select 1 from private.group_call_people where call_id = p_id) then
    if found then
      perform private.tell_group_call(p_id, private.group_call_users(p_id));
    end if;
    return true;
  end if;
  delete from private.group_calls where id = p_id;
  v_seconds := greatest(extract(epoch from coalesce(v_last, now()) - v_call.answered_at), 0)::integer;
  insert into public.messages (id, conversation_id, sender_id, body)
    values (gen_random_uuid(), v_call.conversation_id, v_call.starter_id,
      case when v_call.video then '🎥 Cuộc gọi video nhóm' else '📞 Cuộc gọi thoại nhóm' end
      || case
           when v_call.answered_at is null then ' nhỡ'
           else ' · ' || v_seconds / 60 || ':' || lpad((v_seconds % 60)::text, 2, '0') end);
  perform private.tell_group_call(p_id, array(
    select user_id from public.conversation_members where conversation_id = v_call.conversation_id
  ));
  return false;
end;
$$;

-- Gives the caller of this function a seat in a call.
create function private.join_group_call(p_id uuid) returns bigint
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_call private.group_calls;
  v_seat bigint;
begin
  select * into v_call from private.group_calls c
    where c.id = p_id and private.is_member(c.conversation_id) for update;
  if v_call.id is null or not private.settle_group_call(p_id) then
    raise exception 'no such call' using errcode = 'CW005';
  end if;
  perform pg_advisory_xact_lock(hashtextextended('call:' || v_me, 0));
  if private.in_call(v_me, p_id) then
    raise exception 'in another call' using errcode = 'CW011';
  end if;
  if (select count(*) from private.group_call_people where call_id = p_id and user_id <> v_me)
    >= private.group_call_limit(v_call.video) then
    raise exception 'full' using errcode = 'CW012';
  end if;
  delete from private.group_call_people where call_id = p_id and user_id = v_me;
  insert into private.group_call_people (call_id, user_id) values (p_id, v_me) returning seat into v_seat;
  insert into private.group_call_answers (call_id, user_id) values (p_id, v_me) on conflict do nothing;
  if v_call.answered_at is null
    and exists (select 1 from private.group_call_people where call_id = p_id and user_id <> v_me) then
    update private.group_calls set answered_at = now() where id = p_id;
  end if;
  perform private.tell_group_call(p_id, private.group_call_users(p_id));
  return v_seat;
end;
$$;

-- Rings the group, or joins the call it has.
create function private.start_group_call(p_id uuid, p_conversation_id uuid, p_video boolean) returns bigint
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_there uuid;
  v_seat bigint;
begin
  if not exists (
    select 1 from public.conversations c
    where c.id = p_conversation_id and c.is_group and private.can_send(c.id)
  ) then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  perform pg_advisory_xact_lock(hashtextextended('group call:' || p_conversation_id, 0));
  select id into v_there from private.group_calls where conversation_id = p_conversation_id;
  if private.settle_group_call(v_there) then
    return private.join_group_call(v_there);
  end if;
  perform pg_advisory_xact_lock(hashtextextended('call:' || v_me, 0));
  if private.in_call(v_me) then
    raise exception 'in another call' using errcode = 'CW011';
  end if;
  insert into private.group_calls (id, conversation_id, starter_id, video)
    values (p_id, p_conversation_id, v_me, p_video);
  insert into private.group_call_people (call_id, user_id) values (p_id, v_me) returning seat into v_seat;
  insert into private.group_call_answers (call_id, user_id) values (p_id, v_me);
  perform private.tell_group_call(p_id, array(
    select user_id from public.conversation_members where conversation_id = p_conversation_id
  ));
  return v_seat;
end;
$$;

-- By seat: a device whose user went on with another leaves nothing.
create function private.leave_group_call(p_seat bigint) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_id uuid;
begin
  select call_id into v_id from private.group_call_people where seat = p_seat and user_id = v_me;
  perform 1 from private.group_calls where id = v_id for update;
  if exists (select 1 from private.group_call_people where seat = p_seat) then
    perform private.settle_group_call(v_id, v_me);
  end if;
end;
$$;

-- It rings no more on the devices of the caller of this function.
create function private.decline_group_call(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  insert into private.group_call_answers (call_id, user_id)
    select c.id, v_me from private.group_calls c
    where c.id = p_id and private.is_member(c.conversation_id)
    on conflict do nothing;
  if found then
    perform private.tell_group_call(p_id, array[v_me]);
  end if;
end;
$$;

create function private.send_group_signal(p_seat bigint, p_to bigint, p_kind text, p_data text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_id uuid;
  v_to uuid;
begin
  select mine.call_id, other.user_id into v_id, v_to
    from private.group_call_people mine
    join private.group_calls c on c.id = mine.call_id and private.is_member(c.conversation_id)
    join private.group_call_people other on other.call_id = mine.call_id and other.seat = p_to
    where mine.seat = p_seat and mine.user_id = v_me and other.seat <> mine.seat;
  -- What was not fetched yet: `follow_group_call` deletes the rest.
  if v_id is null or (
    select count(*) from private.group_call_signals where sender_seat = p_seat and receiver_seat = p_to
  ) >= 500 then
    raise exception 'no such call' using errcode = 'CW005';
  end if;
  insert into private.group_call_signals (sender_seat, receiver_seat, kind, data)
    values (p_seat, p_to, p_kind, p_data);
  perform private.tell_group_call(v_id, array[v_to]);
end;
$$;

-- Who else is in the call, and their signals after number `p_after`, which
-- were all fetched up to there; no signals while it is null. Asking also
-- keeps the seat.
create function private.follow_group_call(p_seat bigint, p_after bigint) returns jsonb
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

-- The calls in the groups of the caller of this function, and whether they
-- ring for them: for a minute, unless they turned the notifications off.
create function private.my_group_calls()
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
  return query
    select c.id, c.conversation_id, g.title, p.display_name, c.video,
           c.created_at > now() - interval '60 seconds'
             and not exists (
               select 1 from private.group_call_answers a where a.call_id = c.id and a.user_id = v_me
             )
             and not exists (
               select 1 from public.blocks b where b.blocker_id = v_me and b.blocked_id = c.starter_id
             )
             and not private.is_quiet(v_me, c.conversation_id)
             and not private.in_call(v_me)
    from private.group_calls c
    join public.conversation_members m on m.conversation_id = c.conversation_id and m.user_id = v_me
    join public.conversations g on g.id = c.conversation_id
    join public.profiles p on p.id = c.starter_id
    order by c.created_at desc;
end;
$$;

-- As before, but a person in a group call is busy too.
create or replace function private.start_call(p_id uuid, p_conversation_id uuid, p_video boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_peer uuid;
  v_call private.calls;
begin
  select m.user_id into v_peer
    from public.conversations c
    join public.conversation_members m on m.conversation_id = c.id and m.user_id <> v_me
    where c.id = p_conversation_id and not c.is_group and private.can_send(c.id);
  if v_peer is null then
    raise exception 'no such person' using errcode = 'CW005';
  end if;
  -- One call at a time for each: in the order of ids, so that two people who
  -- call each other do not wait for each other.
  perform pg_advisory_xact_lock(hashtextextended('call:' || u, 0))
    from (select unnest(array[least(v_me, v_peer), greatest(v_me, v_peer)]) u) people;
  if private.in_call(v_peer) or private.in_call(v_me) then
    raise exception 'busy' using errcode = 'CW008';
  end if;
  insert into private.calls (id, conversation_id, caller_id, callee_id, video)
    values (p_id, p_conversation_id, v_me, v_peer, p_video)
    returning * into v_call;
  perform private.tell_call(v_call, array[v_peer]);
end;
$$;

-- What the app calls ---------------------------------------------------------

create function public.start_group_call(p_id uuid, p_conversation_id uuid, p_video boolean) returns bigint
language sql security invoker set search_path = ''
as $$ select private.start_group_call(p_id, p_conversation_id, p_video) $$;
create function public.join_group_call(p_id uuid) returns bigint
language sql security invoker set search_path = ''
as $$ select private.join_group_call(p_id) $$;
create function public.leave_group_call(p_seat bigint) returns void
language sql security invoker set search_path = ''
as $$ select private.leave_group_call(p_seat) $$;
create function public.decline_group_call(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.decline_group_call(p_id) $$;
create function public.send_group_signal(p_seat bigint, p_to bigint, p_kind text, p_data text) returns void
language sql security invoker set search_path = ''
as $$ select private.send_group_signal(p_seat, p_to, p_kind, p_data) $$;
create function public.follow_group_call(p_seat bigint, p_after bigint) returns jsonb
language sql security invoker set search_path = ''
as $$ select private.follow_group_call(p_seat, p_after) $$;
create function public.my_group_calls()
returns table (
  id uuid, conversation_id uuid, title text, starter_name text, video boolean, ringing boolean
)
language sql security invoker set search_path = ''
as $$ select * from private.my_group_calls() $$;

-- Notifications --------------------------------------------------------------

create function private.group_call_push() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if exists (
    select 1 from public.conversation_members m join private.push_devices d on d.user_id = m.user_id
    where m.conversation_id = new.conversation_id and m.user_id <> new.starter_id
  ) then
    perform private.push(jsonb_build_object('call_id', new.id));
  end if;
  return null;
exception when others then
  raise warning 'push: %', sqlerrm;
  return null;
end;
$$;
create trigger group_call_push after insert on private.group_calls
  for each row execute function private.group_call_push();

-- As before, and those a group call rings for.
create or replace function private.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.conversation_id, p.display_name,
         case when c.video then '🎥 Đang gọi video cho bạn' else '📞 Đang gọi cho bạn' end
  from private.calls c
  join public.profiles p on p.id = c.caller_id
  join private.push_devices d on d.user_id = c.callee_id
  where c.id = p_call_id and c.state = 'ringing' and private.is_live(c)
    and not private.is_quiet(c.callee_id, c.conversation_id)
  union all
  select d.token, c.conversation_id, g.title,
         case when c.video then '🎥 ' || p.display_name || ' đang gọi video nhóm'
           else '📞 ' || p.display_name || ' đang gọi nhóm' end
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

-- Access ---------------------------------------------------------------------

revoke all on function
  private.group_call_limit(boolean), private.is_there(timestamptz), private.in_call(uuid, uuid),
  private.tell_group_call(uuid, uuid[]), private.group_call_users(uuid),
  private.settle_group_call(uuid, uuid), private.group_call_push(),
  private.start_group_call(uuid, uuid, boolean), private.join_group_call(uuid),
  private.leave_group_call(bigint), private.decline_group_call(uuid),
  private.send_group_signal(bigint, bigint, text, text), private.follow_group_call(bigint, bigint),
  private.my_group_calls(),
  public.start_group_call(uuid, uuid, boolean), public.join_group_call(uuid),
  public.leave_group_call(bigint), public.decline_group_call(uuid),
  public.send_group_signal(bigint, bigint, text, text), public.follow_group_call(bigint, bigint),
  public.my_group_calls()
  from public, anon, authenticated, service_role;
grant execute on function
  private.start_group_call(uuid, uuid, boolean), private.join_group_call(uuid),
  private.leave_group_call(bigint), private.decline_group_call(uuid),
  private.send_group_signal(bigint, bigint, text, text), private.follow_group_call(bigint, bigint),
  private.my_group_calls(),
  public.start_group_call(uuid, uuid, boolean), public.join_group_call(uuid),
  public.leave_group_call(bigint), public.decline_group_call(uuid),
  public.send_group_signal(bigint, bigint, text, text), public.follow_group_call(bigint, bigint),
  public.my_group_calls()
  to authenticated;
