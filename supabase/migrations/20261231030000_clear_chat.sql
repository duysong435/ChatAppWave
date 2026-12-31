-- Deleting a chat of two.
--
-- Alone, somebody deletes it for themselves only: the messages stay, hidden from
-- them. For both of them it takes the consent of the other one, and then the
-- messages are gone for good. Who deleted it for themselves can ask the other
-- one to bring it back.
--
-- That somebody deleted their side is not told to the other one: it is in a
-- table of its own, since members read all of public.conversation_members.
--
-- Errors the app explains: CW026 nobody to ask, CW027 they said no a moment ago.

create table private.cleared_chats (
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  -- Messages up to this number are hidden from the user.
  seq bigint not null,
  -- Up to this one they were deleted for both: nothing brings them back.
  erased_seq bigint not null default 0,
  primary key (conversation_id, user_id)
);
create index cleared_chats_user_idx on private.cleared_chats (user_id);

-- What one of the two asks of the other. One thing at a time.
create table private.chat_asks (
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  asker_id uuid not null references public.profiles (id) on delete cascade,
  kind text not null check (kind in ('erase', 'restore')),
  declined_at timestamptz,
  created_at timestamptz not null default now(),
  primary key (conversation_id, asker_id)
);
create index chat_asks_asker_idx on private.chat_asks (asker_id);

alter table private.cleared_chats enable row level security;
alter table private.chat_asks enable row level security;
revoke all on private.cleared_chats, private.chat_asks from public, anon, authenticated, service_role;

-- As before, and not what the caller deleted for themselves.
create or replace function private.can_read(p_conversation_id uuid, p_seq bigint) returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.is_member(p_conversation_id) and not exists (
    select 1 from private.cleared_chats x
    where x.conversation_id = p_conversation_id and x.user_id = auth.uid() and x.seq >= p_seq
  );
$$;

-- As before, and not what the caller deleted for themselves.
create or replace function private.search_messages(p_query text, p_conversation_id uuid)
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_query text := private.fold(trim(p_query));
  v_key text := private.message_key();
begin
  if char_length(v_query) not between 2 and 100 then
    return;
  end if;
  return query
    select m.id, m.seq, m.conversation_id, m.sender_id, p.display_name, t.body, m.created_at
    from public.messages m
    cross join lateral (
      select extensions.pgp_sym_decrypt(m.sealed, v_key) as body offset 0
    ) t
    join public.conversation_members mine
      on mine.conversation_id = m.conversation_id and mine.user_id = v_me
    join public.profiles p on p.id = m.sender_id
    where m.sealed is not null and m.deleted_at is null and not m.is_event
      and (p_conversation_id is null or m.conversation_id = p_conversation_id)
      and not exists (
        select 1 from private.cleared_chats x
        where x.conversation_id = m.conversation_id and x.user_id = v_me and x.seq >= m.seq
      )
      and private.fold(t.body) like
        '%' || replace(replace(replace(v_query, '\', '\\'), '%', '\%'), '_', '\_') || '%'
    order by m.seq desc
    limit 50;
end;
$$;

-- Helpers --------------------------------------------------------------------

-- The other one in a chat of two that the caller is in; null when their account
-- is gone. Whoever changes what is deleted there waits here for their turn.
create function private.other_in_chat(p_conversation_id uuid) returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_other uuid;
begin
  perform 1 from public.conversations c
    where c.id = p_conversation_id and not c.is_group
      and c.direct_key <> v_me::text || ':' || v_me::text
      and private.is_member(c.id)
    for update;
  if not found then
    raise exception 'no such chat' using errcode = 'CW005';
  end if;
  select user_id into v_other from public.conversation_members
    where conversation_id = p_conversation_id and user_id <> v_me;
  return v_other;
end;
$$;

-- Asks the other one, in place of what the caller asked before. After a no, the
-- same is not asked again for a day.
create function private.ask_in_chat(p_conversation_id uuid, p_other uuid, p_kind text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  -- A stranger who has not answered is not to be asked for anything.
  if p_other is null or private.blocked_between(v_me, p_other)
    or private.request_state(p_conversation_id) is not null then
    raise exception 'nobody to ask' using errcode = 'CW026';
  end if;
  if exists (
    select 1 from private.chat_asks
    where conversation_id = p_conversation_id and asker_id = v_me and kind = p_kind
      and declined_at > now() - interval '1 day'
  ) then
    raise exception 'they said no' using errcode = 'CW027';
  end if;
  insert into private.chat_asks (conversation_id, asker_id, kind)
    values (p_conversation_id, v_me, p_kind)
    on conflict (conversation_id, asker_id)
    do update set kind = excluded.kind, declined_at = null, created_at = now();
end;
$$;

-- Deletes every message for both. Files go as those of other deleted messages:
-- the app of who sent them removes them.
create function private.erase_chat(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_last bigint;
begin
  select coalesce(max(seq), 0) into v_last from public.messages
    where conversation_id = p_conversation_id;
  -- Their devices learn from this number which copies to drop.
  insert into private.cleared_chats as x (conversation_id, user_id, seq, erased_seq)
    select p_conversation_id, user_id, v_last, v_last from public.conversation_members
    where conversation_id = p_conversation_id
    on conflict (conversation_id, user_id) do update
    set seq = greatest(x.seq, excluded.seq), erased_seq = greatest(x.erased_seq, excluded.erased_seq);
  delete from public.messages where conversation_id = p_conversation_id and seq <= v_last;
  delete from private.chat_asks where conversation_id = p_conversation_id;
  perform private.bump_members(p_conversation_id);
end;
$$;

-- What the app calls ---------------------------------------------------------

-- Deletes the chat for the caller. With `p_both` the other one is asked to
-- delete it for both; if they asked for that already, this is the yes.
create function private.clear_chat(p_conversation_id uuid, p_both boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_other uuid := private.other_in_chat(p_conversation_id);
begin
  if p_both and exists (
    select 1 from private.chat_asks
    where conversation_id = p_conversation_id and asker_id = v_other
      and kind = 'erase' and declined_at is null
  ) then
    perform private.erase_chat(p_conversation_id);
    return;
  end if;
  if p_both then
    perform private.ask_in_chat(p_conversation_id, v_other, 'erase');
  else
    -- Wanting it back is over.
    delete from private.chat_asks
      where conversation_id = p_conversation_id and asker_id = v_me
        and kind = 'restore' and declined_at is null;
  end if;
  insert into private.cleared_chats as x (conversation_id, user_id, seq)
    select p_conversation_id, v_me, coalesce(max(seq), 0) from public.messages
    where conversation_id = p_conversation_id
    on conflict (conversation_id, user_id) do update set seq = greatest(x.seq, excluded.seq);
  -- The other one is told only of what is asked of them.
  if p_both then
    perform private.bump_members(p_conversation_id);
  else
    perform private.bump(array[v_me]);
  end if;
end;
$$;

-- Whether anything the caller deleted for themselves is still there.
create function private.can_restore(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.cleared_chats x
    join public.messages m
      on m.conversation_id = x.conversation_id and m.seq > x.erased_seq and m.seq <= x.seq
    where x.conversation_id = p_conversation_id and x.user_id = auth.uid()
      and (m.expires_at is null or m.expires_at > now())
  ) and exists (
    select 1 from public.conversation_members o
    where o.conversation_id = p_conversation_id and o.user_id <> auth.uid()
  );
$$;

-- Asks the other one to bring back what the caller deleted for themselves.
create function private.ask_restore(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_other uuid := private.other_in_chat(p_conversation_id);
begin
  if not private.can_restore(p_conversation_id) then
    raise exception 'nothing to bring back' using errcode = 'CW005';
  end if;
  perform private.ask_in_chat(p_conversation_id, v_other, 'restore');
  perform private.bump_members(p_conversation_id);
end;
$$;

create function private.withdraw_chat_ask(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.other_in_chat(p_conversation_id);
  delete from private.chat_asks
    where conversation_id = p_conversation_id and asker_id = private.me() and declined_at is null;
  if found then
    perform private.bump_members(p_conversation_id);
  end if;
end;
$$;

-- `p_kind` is what the caller was shown: the other one may ask for something
-- else by now, and a yes to that would be somebody else's.
create function private.answer_chat_ask(p_conversation_id uuid, p_kind text, p_accept boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_other uuid := private.other_in_chat(p_conversation_id);
begin
  if not exists (
    select 1 from private.chat_asks
    where conversation_id = p_conversation_id and asker_id = v_other
      and kind = p_kind and declined_at is null
  ) then
    raise exception 'not asked any more' using errcode = 'CW005';
  end if;
  if p_accept is not true then
    update private.chat_asks set declined_at = now()
      where conversation_id = p_conversation_id and asker_id = v_other;
  elsif p_kind = 'erase' then
    perform private.erase_chat(p_conversation_id);
    return;
  else
    update private.cleared_chats set seq = erased_seq
      where conversation_id = p_conversation_id and user_id = v_other;
    delete from private.chat_asks
      where conversation_id = p_conversation_id and asker_id = v_other;
  end if;
  perform private.bump_members(p_conversation_id);
end;
$$;

-- What is deleted and asked in a conversation, for the caller's list.
create function private.clearing(p_conversation_id uuid)
returns table (
  cleared_seq bigint, can_restore boolean, my_ask text, my_ask_declined boolean, their_ask text
)
language sql stable security definer set search_path = ''
as $$
  select coalesce(x.seq, 0), x.seq is not null and private.can_restore(p_conversation_id),
         mine.kind, mine.declined_at is not null, theirs.kind
  from (select 1) one
  left join private.cleared_chats x
    on x.conversation_id = p_conversation_id and x.user_id = auth.uid()
  left join private.chat_asks mine
    on mine.conversation_id = p_conversation_id and mine.asker_id = auth.uid()
  left join private.chat_asks theirs
    on theirs.conversation_id = p_conversation_id and theirs.asker_id <> auth.uid()
      and theirs.declined_at is null and not private.blocked_between(auth.uid(), theirs.asker_id)
  where private.is_member(p_conversation_id);
$$;

-- Lists ----------------------------------------------------------------------

-- As before, with what is deleted and asked.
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
  may_add boolean, may_edit boolean, request text,
  cleared_seq bigint, can_restore boolean, my_ask text, my_ask_declined boolean, their_ask text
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
         mine.may_add, mine.may_edit, asked.state,
         coalesce(cleared.cleared_seq, 0), coalesce(cleared.can_restore, false),
         cleared.my_ask, coalesce(cleared.my_ask_declined, false), cleared.their_ask
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  cross join lateral (
    select coalesce(c.direct_key = mine.user_id::text || ':' || mine.user_id::text, false) as yes
  ) saved
  cross join lateral (select private.request_state(c.id) as state) asked
  left join lateral private.clearing(c.id) cleared on not c.is_group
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

-- The API --------------------------------------------------------------------

create function public.clear_chat(p_conversation_id uuid, p_both boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.clear_chat(p_conversation_id, p_both) $$;

create function public.ask_restore(p_conversation_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.ask_restore(p_conversation_id) $$;

create function public.withdraw_chat_ask(p_conversation_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.withdraw_chat_ask(p_conversation_id) $$;

create function public.answer_chat_ask(p_conversation_id uuid, p_kind text, p_accept boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.answer_chat_ask(p_conversation_id, p_kind, p_accept) $$;

revoke all on function
  private.other_in_chat(uuid), private.ask_in_chat(uuid, uuid, text), private.erase_chat(uuid),
  private.can_restore(uuid), private.clearing(uuid),
  private.clear_chat(uuid, boolean), private.ask_restore(uuid),
  private.withdraw_chat_ask(uuid), private.answer_chat_ask(uuid, text, boolean),
  public.clear_chat(uuid, boolean), public.ask_restore(uuid),
  public.withdraw_chat_ask(uuid), public.answer_chat_ask(uuid, text, boolean),
  public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.clearing(uuid),
  private.clear_chat(uuid, boolean), private.ask_restore(uuid),
  private.withdraw_chat_ask(uuid), private.answer_chat_ask(uuid, text, boolean),
  public.clear_chat(uuid, boolean), public.ask_restore(uuid),
  public.withdraw_chat_ask(uuid), public.answer_chat_ask(uuid, text, boolean),
  public.list_conversations()
  to authenticated;
