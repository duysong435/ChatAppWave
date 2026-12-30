-- Messages and calls from people who are not friends.
--
-- Anybody may write to anybody who lets strangers do so. What a stranger starts
-- is a request: a conversation the app shows apart from the others, without a
-- notification, until the person asked accepts it, answers, or becomes friends
-- with the one who asked. After that it is a chat like any other, and stays one
-- when a friendship ends, as before. Chats from before this are no requests.
--
-- Errors the app explains: CW020 takes no messages from strangers, CW021 takes
-- no calls from strangers, CW022 wrote to too many strangers.

-- Who has no row takes messages, and no calls: a phone that rings is harder to
-- overlook than a message in a list of its own.
create table private.stranger_rules (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  messages boolean not null default true,
  calls boolean not null default false
);

-- The people are not references: the request of an account that is gone must
-- not turn into a chat.
create table private.chat_requests (
  conversation_id uuid primary key references public.conversations (id) on delete cascade,
  asker_id uuid not null,
  asked_id uuid not null,
  created_at timestamptz not null default now()
);
create index chat_requests_asker_idx on private.chat_requests (asker_id, created_at);
create index chat_requests_asked_idx on private.chat_requests (asked_id);

alter table private.stranger_rules enable row level security;
alter table private.chat_requests enable row level security;
revoke all on private.stranger_rules, private.chat_requests from public, anon, authenticated, service_role;

-- Whether somebody takes messages, or calls, from strangers.
create function private.hears_strangers(p_user_id uuid, p_calls boolean) returns boolean
language sql stable security definer set search_path = ''
as $$
  select coalesce(
    (select case when p_calls then r.calls else r.messages end
     from private.stranger_rules r where r.user_id = p_user_id),
    not p_calls
  )
$$;

-- What the conversation is to the caller: null for a chat like any other,
-- 'received' from a stranger, 'sent' to one, or 'closed' when that one takes no
-- messages from strangers now.
create function private.request_state(p_conversation_id uuid) returns text
language sql stable security definer set search_path = ''
as $$
  select case when q.asked_id = auth.uid() then 'received'
              when private.hears_strangers(q.asked_id, false) then 'sent'
              else 'closed' end
  from private.chat_requests q
  where q.conversation_id = p_conversation_id and auth.uid() in (q.asker_id, q.asked_id)
$$;

-- As before, and to a stranger only while they take messages.
create or replace function private.can_send(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.can_take_part(p_conversation_id) and exists (
    select 1 from public.conversations c
    where c.id = p_conversation_id
      and (not c.is_group or c.members_write or private.is_group_admin(c.id))
  ) and private.request_state(p_conversation_id) is distinct from 'closed';
$$;

-- Starting -------------------------------------------------------------------

-- Opens the conversation with somebody, making it the first time: with a friend
-- a chat, with anybody else a request. At most 20 a day that nobody answers.
create or replace function private.start_direct_chat(p_user_id uuid) returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_key text := least(v_me, p_user_id)::text || ':' || greatest(v_me, p_user_id)::text;
  v_friends boolean;
  v_id uuid;
begin
  if p_user_id is null or p_user_id = v_me
    or not exists (select 1 from public.profiles where id = p_user_id) then
    raise exception 'no such user' using errcode = 'CW005';
  end if;
  select id into v_id from public.conversations where direct_key = v_key;
  if v_id is not null then
    -- The other one opened it and wrote nothing, so the caller does not see it
    -- yet. Now it is the caller who wants to write.
    delete from private.chat_requests q
      where q.conversation_id = v_id and q.asked_id = v_me
        and not exists (select 1 from public.messages m where m.conversation_id = v_id);
    if found then
      perform private.bump_members(v_id);
    end if;
    return v_id;
  end if;
  v_friends := private.are_friends(v_me, p_user_id);
  if not v_friends then
    -- Whoever is blocked is not told so.
    if private.blocked_between(v_me, p_user_id)
      or not (private.hears_strangers(p_user_id, false) or private.hears_strangers(p_user_id, true)) then
      raise exception 'takes nothing from strangers' using errcode = 'CW020';
    end if;
    -- One at a time for each user, so that the count holds.
    perform pg_advisory_xact_lock(hashtextextended('strangers:' || v_me, 0));
    if (select count(*) from private.chat_requests
        where asker_id = v_me and created_at > now() - interval '1 day') >= 20 then
      raise exception 'wrote to too many strangers' using errcode = 'CW022';
    end if;
  end if;
  insert into public.conversations (is_group, direct_key) values (false, v_key)
    on conflict (direct_key) do nothing
    returning id into v_id;
  if v_id is null then
    -- The other one was a moment earlier.
    select id into strict v_id from public.conversations where direct_key = v_key;
  elsif not v_friends then
    insert into private.chat_requests (conversation_id, asker_id, asked_id) values (v_id, v_me, p_user_id);
  end if;
  insert into public.conversation_members (conversation_id, user_id)
    values (v_id, v_me), (v_id, p_user_id)
    on conflict do nothing;
  return v_id;
end;
$$;

-- As before, but to a stranger only if they take calls from strangers.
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
    where c.id = p_conversation_id and not c.is_group and private.can_take_part(c.id);
  if v_peer is null then
    raise exception 'no such person' using errcode = 'CW005';
  end if;
  if exists (
    select 1 from private.chat_requests q
    where q.conversation_id = p_conversation_id and q.asker_id = v_me
      and not private.hears_strangers(q.asked_id, true)
  ) then
    raise exception 'takes no calls from strangers' using errcode = 'CW021';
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

-- Accepting ------------------------------------------------------------------

create function private.accept_chat(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.chat_requests
    where conversation_id = p_conversation_id and asked_id = private.me();
  if found then
    perform private.bump_members(p_conversation_id);
  end if;
end;
$$;

-- An answer accepts. A line such as "changed the colors" is none.
create function private.answer_accepts() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.chat_requests
    where conversation_id = new.conversation_id and asked_id = new.sender_id;
  if found then
    perform private.bump_members(new.conversation_id);
  end if;
  return null;
end;
$$;
create trigger answer_accepts after insert on public.messages
  for each row when (not new.is_event) execute function private.answer_accepts();

-- Friends are no strangers. Both are told by `friendship_changed`.
create function private.friends_accept() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.chat_requests q
    using public.conversations c
    where c.direct_key = new.low_id::text || ':' || new.high_id::text and q.conversation_id = c.id;
  return null;
end;
$$;
create trigger friends_accept after insert or update on public.friendships
  for each row when (new.accepted) execute function private.friends_accept();

-- The switches ---------------------------------------------------------------

create function private.my_stranger_rules() returns jsonb
language sql stable security definer set search_path = ''
as $$
  select jsonb_build_object(
    'messages', private.hears_strangers(private.me(), false),
    'calls', private.hears_strangers(private.me(), true)
  )
$$;

create function private.set_stranger_rules(p_messages boolean, p_calls boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  insert into private.stranger_rules (user_id, messages, calls) values (v_me, p_messages, p_calls)
    on conflict (user_id) do update set messages = excluded.messages, calls = excluded.calls;
  -- Those who wait for an answer see whether they may still write.
  perform private.bump(array(select asker_id from private.chat_requests where asked_id = v_me));
end;
$$;

-- Lists and notifications ----------------------------------------------------

-- As before, with requests. Who wrote to a stranger does not learn that these
-- read it before they accept.
drop function public.list_conversations();
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, is_admin boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  avatar_path text, description text, members_add boolean, members_write boolean,
  members_edit boolean, pinned_id uuid,
  last_body text, last_deleted boolean, last_event boolean, last_sender_id uuid,
  last_sender_name text, last_at timestamptz, unread bigint, muted boolean,
  muted_until timestamptz, is_saved boolean, pinned boolean, archived boolean, expire_after integer,
  mentioned boolean, theme text, join_requests bigint,
  may_add boolean, may_edit boolean, request text
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.name,
                  case when saved.yes then 'Tin nhắn đã lưu' else 'Tài khoản đã xóa' end),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, case when asked.state in ('sent', 'closed') then 0 else peer.last_read_seq end, peer.avatar_path,
         c.avatar_path, c.description, c.members_add, c.members_write, c.members_edit, c.pinned_id,
         private.line(private.message_text(last.id), last.attachment, last.poll),
         last.deleted_at is not null, coalesce(last.is_event, false),
         last.sender_id, last.name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)) as at,
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and (m.sender_id <> mine.user_id or m.reminder) and m.deleted_at is null and not m.is_event
           limit 100
         ) unread),
         mute.user_id is not null, mute.muted_until,
         saved.yes, coalesce(mark.pinned, false) as on_top, coalesce(mark.archived, false), c.expire_after,
         exists (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.mentions <> '{}' and mine.user_id = any (m.mentions)
         ),
         c.theme, private.join_request_count(c.id),
         mine.may_add, mine.may_edit, asked.state
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  cross join lateral (
    select coalesce(c.direct_key = mine.user_id::text || ':' || mine.user_id::text, false) as yes
  ) saved
  cross join lateral (select private.request_state(c.id) as state) asked
  left join lateral (
    select o.user_id, o.last_read_seq, coalesce(n.name, p.display_name) as name, p.avatar_path
    from public.conversation_members o
    join public.profiles p on p.id = o.user_id
    left join public.nicknames n on n.user_id = mine.user_id and n.other_id = o.user_id
    where o.conversation_id = c.id and o.user_id <> mine.user_id
    limit 1
  ) peer on not c.is_group
  left join lateral (
    select m.id, m.attachment, m.poll, m.deleted_at, m.is_event, m.sender_id, m.created_at,
           coalesce(n.name, p.display_name) as name
    from public.messages m
    join public.profiles p on p.id = m.sender_id
    left join public.nicknames n on n.user_id = mine.user_id and n.other_id = m.sender_id
    where m.conversation_id = c.id
    order by m.seq desc limit 1
  ) last on true
  left join public.muted_conversations mute
    on mute.conversation_id = c.id and mute.user_id = mine.user_id
      and (mute.muted_until is null or mute.muted_until > now())
  left join public.conversation_marks mark
    on mark.conversation_id = c.id and mark.user_id = mine.user_id
  where mine.user_id = (select auth.uid())
    -- Somebody opened a chat and wrote nothing yet.
    and (asked.state is distinct from 'received' or last.id is not null)
  order by on_top desc, at desc;
$$;

-- As before, but nothing of a request: it waits in the app.
create or replace function private.push_targets(p_message_id uuid)
returns table (
  token text, conversation_id uuid, title text, body text, user_id uuid, shows boolean, hides boolean
)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         case when m.reminder then '⏰ Nhắc hẹn'
              when d.hides then 'Wave'
              else coalesce(c.title, n.name, p.display_name) end,
         case when d.hides then case when m.reminder then 'Đến giờ bạn đã hẹn' else 'Bạn có tin nhắn mới' end
              else case when r.user_id = any (m.mentions) then coalesce(n.name, p.display_name) || ' đã nhắc đến bạn: '
                        when c.is_group then coalesce(n.name, p.display_name) || ': '
                        else '' end
                || left(private.line(private.unseal(m.sealed), m.attachment, m.poll), 300) end,
         d.user_id, d.shows, d.hides
  from public.messages m
  join public.conversations c on c.id = m.conversation_id
  join public.profiles p on p.id = m.sender_id
  join public.conversation_members r
    on r.conversation_id = c.id and (r.user_id <> m.sender_id or m.reminder)
      and m.seq > r.joined_seq and m.seq > r.last_read_seq
  join private.push_devices d on d.user_id = r.user_id
  left join public.nicknames n on n.user_id = r.user_id and n.other_id = m.sender_id
  where m.id = p_message_id and m.deleted_at is null
    and not exists (
      select 1 from private.chat_requests q
      where q.conversation_id = c.id and q.asker_id = m.sender_id
    )
    and not exists (
      select 1 from public.blocks b
      where b.blocker_id = r.user_id and b.blocked_id = m.sender_id
    )
    and not private.is_quiet(
      r.user_id, case when m.reminder or r.user_id = any (m.mentions) then null else c.id end
    );
$$;

-- The API --------------------------------------------------------------------

create function public.accept_chat(p_conversation_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.accept_chat(p_conversation_id) $$;

create function public.my_stranger_rules() returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.my_stranger_rules() $$;

create function public.set_stranger_rules(p_messages boolean, p_calls boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.set_stranger_rules(p_messages, p_calls) $$;

revoke all on function
  private.hears_strangers(uuid, boolean), private.request_state(uuid),
  private.answer_accepts(), private.friends_accept(),
  private.accept_chat(uuid), private.my_stranger_rules(), private.set_stranger_rules(boolean, boolean),
  public.accept_chat(uuid), public.my_stranger_rules(), public.set_stranger_rules(boolean, boolean),
  public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.request_state(uuid),
  private.accept_chat(uuid), private.my_stranger_rules(), private.set_stranger_rules(boolean, boolean),
  public.accept_chat(uuid), public.my_stranger_rules(), public.set_stranger_rules(boolean, boolean),
  public.list_conversations()
  to authenticated;
