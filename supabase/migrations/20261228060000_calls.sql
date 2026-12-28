-- Voice and video calls between two people. The devices talk to each other
-- (WebRTC); the server rings, says who answered, and carries what they need
-- to find each other.
--
-- New error the app explains: CW008 the other person is in a call.

-- A reader parses these numbers, and one out of range breaks the whole page
-- of messages: nothing but the known keys, and sizes that can be.
alter table public.messages add constraint messages_attachment_limits check (
  attachment is null or coalesce(
    attachment - array['kind', 'path', 'name', 'mime', 'size', 'width', 'height', 'duration'] = '{}'
    and (attachment ->> 'size')::numeric between 0 and 1e9
    and coalesce((attachment ->> 'width')::numeric, 0) between 0 and 1e6
    and coalesce((attachment ->> 'height')::numeric, 0) between 0 and 1e6
    and coalesce((attachment ->> 'duration')::numeric, 0) between 0 and 1e6,
    false)
);

-- Tables: only the functions below reach them --------------------------------

create table private.calls (
  -- Made by the caller's device.
  id uuid primary key,
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  caller_id uuid not null references public.profiles (id) on delete cascade,
  callee_id uuid not null references public.profiles (id) on delete cascade,
  video boolean not null,
  state text not null default 'ringing' check (state in ('ringing', 'accepted', 'ended')),
  created_at timestamptz not null default now(),
  accepted_at timestamptz,
  -- When one of the two last asked about it: a call both left is over.
  seen_at timestamptz not null default now()
);
create index calls_conversation_idx on private.calls (conversation_id);
create index calls_caller_idx on private.calls (caller_id, created_at desc);
create index calls_callee_idx on private.calls (callee_id, created_at desc);

create table private.call_signals (
  id bigint generated always as identity primary key,
  call_id uuid not null references private.calls (id) on delete cascade,
  sender_id uuid not null,
  kind text not null check (kind in ('offer', 'answer', 'candidate')),
  data text not null check (char_length(data) between 1 and 60000)
);
create index call_signals_call_idx on private.call_signals (call_id, id);

alter table private.calls enable row level security;
alter table private.call_signals enable row level security;
revoke all on private.calls, private.call_signals from public, anon, authenticated, service_role;

-- Work -----------------------------------------------------------------------

-- Ringing ends after 60 seconds; a call nobody asks about, after 60 too.
create function private.is_live(p_call private.calls) returns boolean
language sql stable set search_path = ''
as $$
  select case p_call.state
    when 'ringing' then p_call.created_at > now() - interval '60 seconds'
    when 'accepted' then p_call.seen_at > now() - interval '60 seconds'
    else false end
$$;

-- Tells both devices to ask about a call.
create function private.tell_call(p_call private.calls, p_users uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform realtime.send(jsonb_build_object('call_id', p_call.id), 'call', 'user:' || u, true)
  from unnest(p_users) u;
end;
$$;

create function private.start_call(p_id uuid, p_conversation_id uuid, p_video boolean) returns void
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
  if exists (
    select 1 from private.calls c
    where (v_peer in (c.caller_id, c.callee_id) or v_me in (c.caller_id, c.callee_id))
      and c.created_at > now() - interval '1 day' and private.is_live(c)
  ) then
    raise exception 'busy' using errcode = 'CW008';
  end if;
  insert into private.calls (id, conversation_id, caller_id, callee_id, video)
    values (p_id, p_conversation_id, v_me, v_peer, p_video)
    returning * into v_call;
  perform private.tell_call(v_call, array[v_peer]);
end;
$$;

-- The first device to answer has the call.
create function private.answer_call(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_call private.calls;
begin
  update private.calls c
    set state = 'accepted', accepted_at = now(), seen_at = now()
    where c.id = p_id and c.callee_id = private.me() and c.state = 'ringing' and private.is_live(c)
    returning * into v_call;
  if v_call.id is null then
    raise exception 'no such call' using errcode = 'CW005';
  end if;
  perform private.tell_call(v_call, array[v_call.caller_id, v_call.callee_id]);
end;
$$;

-- Hangs up, declines, or gives up ringing. The conversation keeps a line.
create function private.end_call(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_was private.calls;
  v_seconds integer;
begin
  select * into v_was from private.calls
    where id = p_id and v_me in (caller_id, callee_id) and state <> 'ended' for update;
  if v_was.id is null then
    return;
  end if;
  update private.calls set state = 'ended' where id = p_id;
  delete from private.call_signals where call_id = p_id;
  v_seconds := extract(epoch from now() - v_was.accepted_at)::integer;
  insert into public.messages (id, conversation_id, sender_id, body)
    values (gen_random_uuid(), v_was.conversation_id, v_was.caller_id,
      case when v_was.video then '🎥 Cuộc gọi video' else '📞 Cuộc gọi thoại' end
      || case
           when v_seconds is not null
             then ' · ' || v_seconds / 60 || ':' || lpad((v_seconds % 60)::text, 2, '0')
           when v_me = v_was.callee_id then ' bị từ chối'
           else ' nhỡ' end);
  perform private.tell_call(v_was, array[v_was.caller_id, v_was.callee_id]);
end;
$$;

create function private.send_call_signal(p_id uuid, p_kind text, p_data text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_call private.calls;
begin
  select * into v_call from private.calls c
    where c.id = p_id and v_me in (c.caller_id, c.callee_id) and private.is_live(c);
  if v_call.id is null
    or (select count(*) from private.call_signals where call_id = p_id and sender_id = v_me) >= 500 then
    raise exception 'no such call' using errcode = 'CW005';
  end if;
  insert into private.call_signals (call_id, sender_id, kind, data)
    values (p_id, v_me, p_kind, p_data);
  perform private.tell_call(v_call, array[
    case when v_me = v_call.caller_id then v_call.callee_id else v_call.caller_id end]);
end;
$$;

-- How a call is, and the other side's signals after number `p_after`.
create function private.follow_call(p_id uuid, p_after bigint) returns jsonb
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_call private.calls;
begin
  update private.calls c set seen_at = now()
    where c.id = p_id and v_me in (c.caller_id, c.callee_id) and private.is_live(c)
    returning * into v_call;
  if v_call.id is null then
    return jsonb_build_object('state', 'ended', 'signals', '[]'::jsonb);
  end if;
  return jsonb_build_object('state', v_call.state, 'signals', (
    select coalesce(jsonb_agg(jsonb_build_object('id', s.id, 'kind', s.kind, 'data', s.data) order by s.id), '[]')
    from private.call_signals s
    where s.call_id = p_id and s.sender_id <> v_me and s.id > p_after
  ));
end;
$$;

-- The call ringing for the caller of this function, if any.
create function private.incoming_call()
returns table (id uuid, conversation_id uuid, caller_id uuid, caller_name text, video boolean)
language sql stable security definer set search_path = ''
as $$
  select c.id, c.conversation_id, c.caller_id, p.display_name, c.video
  from private.calls c join public.profiles p on p.id = c.caller_id
  where c.callee_id = private.me() and c.state = 'ringing' and private.is_live(c)
  order by c.created_at desc limit 1
$$;

-- What the app calls ---------------------------------------------------------

create function public.start_call(p_id uuid, p_conversation_id uuid, p_video boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.start_call(p_id, p_conversation_id, p_video) $$;
create function public.answer_call(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.answer_call(p_id) $$;
create function public.end_call(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.end_call(p_id) $$;
create function public.send_call_signal(p_id uuid, p_kind text, p_data text) returns void
language sql security invoker set search_path = ''
as $$ select private.send_call_signal(p_id, p_kind, p_data) $$;
create function public.follow_call(p_id uuid, p_after bigint) returns jsonb
language sql security invoker set search_path = ''
as $$ select private.follow_call(p_id, p_after) $$;
create function public.incoming_call()
returns table (id uuid, conversation_id uuid, caller_id uuid, caller_name text, video boolean)
language sql stable security invoker set search_path = ''
as $$ select * from private.incoming_call() $$;

-- Notifications --------------------------------------------------------------

-- The call to the Edge Function `push`, for messages and calls.
create function private.push(p_body jsonb) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_url text;
  v_secret text;
begin
  select decrypted_secret into v_url from vault.decrypted_secrets where name = 'push_hook_url';
  select decrypted_secret into v_secret from vault.decrypted_secrets where name = 'push_hook_secret';
  if v_url is not null and v_secret is not null then
    perform net.http_post(
      url := v_url,
      body := p_body,
      headers := jsonb_build_object('Content-Type', 'application/json', 'x-push-secret', v_secret),
      timeout_milliseconds := 10000
    );
  end if;
end;
$$;

create function private.call_push() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if exists (select 1 from private.push_devices where user_id = new.callee_id) then
    perform private.push(jsonb_build_object('call_id', new.id));
  end if;
  return null;
exception when others then
  raise warning 'push: %', sqlerrm;
  return null;
end;
$$;
create trigger call_push after insert on private.calls
  for each row execute function private.call_push();

-- The devices to ring; none for a conversation the person muted.
create function private.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.conversation_id, p.display_name,
         case when c.video then '🎥 Đang gọi video cho bạn' else '📞 Đang gọi cho bạn' end
  from private.calls c
  join public.profiles p on p.id = c.caller_id
  join private.push_devices d on d.user_id = c.callee_id
  where c.id = p_call_id and c.state = 'ringing' and private.is_live(c)
    and not exists (
      select 1 from public.muted_conversations u
      where u.conversation_id = c.conversation_id and u.user_id = c.callee_id
    )
$$;
create function public.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security invoker set search_path = ''
as $$ select * from private.call_push_targets(p_call_id) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.is_live(private.calls), private.tell_call(private.calls, uuid[]),
  private.start_call(uuid, uuid, boolean), private.answer_call(uuid), private.end_call(uuid),
  private.send_call_signal(uuid, text, text), private.follow_call(uuid, bigint),
  private.incoming_call(), private.push(jsonb), private.call_push(), private.call_push_targets(uuid),
  public.start_call(uuid, uuid, boolean), public.answer_call(uuid), public.end_call(uuid),
  public.send_call_signal(uuid, text, text), public.follow_call(uuid, bigint),
  public.incoming_call(), public.call_push_targets(uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.start_call(uuid, uuid, boolean), private.answer_call(uuid), private.end_call(uuid),
  private.send_call_signal(uuid, text, text), private.follow_call(uuid, bigint),
  private.incoming_call(),
  public.start_call(uuid, uuid, boolean), public.answer_call(uuid), public.end_call(uuid),
  public.send_call_signal(uuid, text, text), public.follow_call(uuid, bigint), public.incoming_call()
  to authenticated;
grant execute on function private.call_push_targets(uuid), public.call_push_targets(uuid) to service_role;
