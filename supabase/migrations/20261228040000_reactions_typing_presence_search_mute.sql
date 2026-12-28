-- Reactions, "is typing", last seen, search, and muted conversations.

-- Reactions ------------------------------------------------------------------

-- {"<user id>": "<emoji>"}: one per person. `changed_at` is of the last change
-- after sending (a reaction, taking back): a device that was away asks for it.
alter table public.messages
  add column reactions jsonb not null default '{}',
  add column changed_at timestamptz;
update public.messages set changed_at = deleted_at where deleted_at is not null;
drop index public.messages_deleted_idx;
create index messages_changed_idx on public.messages (conversation_id, changed_at desc)
  where changed_at is not null;
create index messages_reactions_idx on public.messages using gin (reactions)
  where reactions <> '{}';

-- Sets the caller's reaction; null takes it back.
create function private.react(p_id uuid, p_emoji text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me text := private.me()::text;
begin
  if p_emoji not in ('👍', '❤️', '😂', '😮', '😢', '😡') then
    raise exception 'no such reaction' using errcode = '22023';
  end if;
  update public.messages
    set reactions = case when p_emoji is null then reactions - v_me
                         else reactions || jsonb_build_object(v_me, p_emoji) end,
        changed_at = now()
    where id = p_id and deleted_at is null
      and private.can_read(conversation_id, seq) and private.can_send(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

create or replace function private.recall_message(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages
    set body = '', reactions = '{}', deleted_at = now(), changed_at = now()
    where id = p_id and sender_id = private.me() and deleted_at is null
      and private.is_member(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

-- Reactions hold no foreign key: they go with the account here.
create function private.forget_reactions() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages set reactions = reactions - old.id::text, changed_at = now()
    where reactions <> '{}' and reactions ? old.id::text;
  return old;
end;
$$;
create trigger forget_reactions before delete on public.profiles
  for each row execute function private.forget_reactions();

-- Typing ---------------------------------------------------------------------

-- Told over Realtime on each reader's own topic, "user:<id>", and not stored.
-- Large groups go without: it would be a message per member every few seconds.
create function private.typing(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_send(p_conversation_id) or (
    select count(*) from public.conversation_members where conversation_id = p_conversation_id
  ) > 30 then
    return;
  end if;
  perform realtime.send(
    jsonb_build_object('conversation_id', p_conversation_id, 'user_id', v_me),
    'typing', 'user:' || m.user_id, true
  )
  from public.conversation_members m
  where m.conversation_id = p_conversation_id and m.user_id <> v_me
    and not private.blocked_between(v_me, m.user_id);
end;
$$;

create policy "users hear their own topic" on realtime.messages
  for select to authenticated
  using (extension = 'broadcast'
         and (select realtime.topic()) = 'user:' || (select auth.uid())::text);

-- Last seen ------------------------------------------------------------------

create table private.presence (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  seen_at timestamptz not null default now()
);
alter table private.presence enable row level security;
revoke all on private.presence from public, anon, authenticated, service_role;

-- "I am here": answers how many seconds ago each friend was.
create function private.check_in() returns table (user_id uuid, seconds bigint)
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  insert into private.presence as p (user_id) values (v_me)
    on conflict on constraint presence_pkey do update set seen_at = now();
  return query
    select p.user_id, greatest(extract(epoch from now() - p.seen_at), 0)::bigint
    from public.friendships f
    join private.presence p
      on p.user_id = case when f.low_id = v_me then f.high_id else f.low_id end
    where v_me in (f.low_id, f.high_id) and f.accepted;
end;
$$;

-- Search ---------------------------------------------------------------------

create extension if not exists unaccent with schema extensions;
create extension if not exists pg_trgm with schema extensions;

-- Text as search compares it: "Đà Nẵng" is "da nang". Named as immutable for
-- the index; the dictionary it uses does not change.
create function private.fold(p_text text) returns text
language sql immutable strict parallel safe set search_path = ''
as $$ select lower(extensions.unaccent('extensions.unaccent'::regdictionary, p_text)) $$;
create index messages_search_idx on public.messages
  using gin (private.fold(body) extensions.gin_trgm_ops);

-- The newest messages holding `p_query`, of one conversation or all. Security
-- definer, because a policy would be checked before the index could be used;
-- so it checks itself what the caller may read.
create function private.search_messages(p_query text, p_conversation_id uuid)
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_query text := private.fold(trim(p_query));
begin
  if char_length(v_query) not between 2 and 100 then
    return;
  end if;
  return query
    select m.id, m.seq, m.conversation_id, m.sender_id, p.display_name, m.body, m.created_at
    from public.messages m
    join public.conversation_members mine
      on mine.conversation_id = m.conversation_id and mine.user_id = v_me
        and m.seq > mine.joined_seq
    join public.profiles p on p.id = m.sender_id
    where m.deleted_at is null
      and (p_conversation_id is null or m.conversation_id = p_conversation_id)
      and private.fold(m.body) like
        '%' || replace(replace(replace(v_query, '\', '\\'), '%', '\%'), '_', '\_') || '%'
    order by m.seq desc
    limit 50;
end;
$$;

-- Muted conversations --------------------------------------------------------

-- A table of its own: members see each other's rows in conversation_members,
-- and who muted whom is nobody's business.
create table public.muted_conversations (
  conversation_id uuid not null,
  user_id uuid not null,
  primary key (conversation_id, user_id),
  foreign key (conversation_id, user_id)
    references public.conversation_members (conversation_id, user_id) on delete cascade
);
create index muted_conversations_user_idx on public.muted_conversations (user_id);
alter table public.muted_conversations enable row level security;
revoke all on public.muted_conversations from anon, authenticated;
grant select on public.muted_conversations to authenticated;
create policy "users see what they muted" on public.muted_conversations
  for select to authenticated using (user_id = (select auth.uid()));

create function private.set_muted(p_conversation_id uuid, p_muted boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.is_member(p_conversation_id) then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  if p_muted then
    insert into public.muted_conversations (conversation_id, user_id)
      values (p_conversation_id, v_me) on conflict do nothing;
  else
    delete from public.muted_conversations
      where conversation_id = p_conversation_id and user_id = v_me;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

-- As before, without those who muted the conversation.
create or replace function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         coalesce(c.title, p.display_name),
         case when c.is_group then p.display_name || ': ' else '' end || left(m.body, 300)
  from public.messages m
  join public.conversations c on c.id = m.conversation_id
  join public.profiles p on p.id = m.sender_id
  join public.conversation_members r
    on r.conversation_id = c.id and r.user_id <> m.sender_id
      and m.seq > r.joined_seq and m.seq > r.last_read_seq
  join private.push_devices d on d.user_id = r.user_id
  where m.id = p_message_id and m.deleted_at is null
    and not exists (
      select 1 from public.blocks b
      where b.blocker_id = r.user_id and b.blocked_id = m.sender_id
    )
    and not exists (
      select 1 from public.muted_conversations u
      where u.conversation_id = c.id and u.user_id = r.user_id
    );
$$;

-- As before, with `muted`.
drop function public.list_conversations();
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint,
  last_body text, last_deleted boolean, last_sender_id uuid, last_sender_name text,
  last_at timestamptz, unread bigint, muted boolean
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.display_name, 'Tài khoản đã xóa'),
         mine.is_owner,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq,
         last.body, last.deleted_at is not null, last.sender_id, last.display_name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)),
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.sender_id <> mine.user_id and m.deleted_at is null
           limit 100
         ) unread),
         exists (
           select 1 from public.muted_conversations u
           where u.conversation_id = c.id and u.user_id = mine.user_id
         )
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  left join lateral (
    select o.user_id, o.last_read_seq, p.display_name
    from public.conversation_members o join public.profiles p on p.id = o.user_id
    where o.conversation_id = c.id and o.user_id <> mine.user_id
    limit 1
  ) peer on not c.is_group
  left join lateral (
    select m.body, m.deleted_at, m.sender_id, m.created_at, p.display_name
    from public.messages m join public.profiles p on p.id = m.sender_id
    where m.conversation_id = c.id
    order by m.seq desc limit 1
  ) last on true
  where mine.user_id = (select auth.uid())
  order by 12 desc;
$$;

-- What the app calls ---------------------------------------------------------

create function public.react(p_id uuid, p_emoji text) returns void
language sql security invoker set search_path = ''
as $$ select private.react(p_id, p_emoji) $$;
create function public.typing(p_conversation_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.typing(p_conversation_id) $$;
create function public.check_in() returns table (user_id uuid, seconds bigint)
language sql security invoker set search_path = ''
as $$ select * from private.check_in() $$;
create function public.search_messages(p_query text, p_conversation_id uuid default null)
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language sql stable security invoker set search_path = ''
as $$ select * from private.search_messages(p_query, p_conversation_id) $$;
create function public.set_muted(p_conversation_id uuid, p_muted boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.set_muted(p_conversation_id, p_muted) $$;

revoke all on function
  private.react(uuid, text), private.forget_reactions(), private.typing(uuid), private.check_in(),
  private.fold(text), private.search_messages(text, uuid), private.set_muted(uuid, boolean),
  public.react(uuid, text), public.typing(uuid), public.check_in(),
  public.search_messages(text, uuid), public.set_muted(uuid, boolean), public.list_conversations()
  from public, anon, authenticated;
-- `fold` too: storing a message computes the index as its sender.
grant execute on function
  private.react(uuid, text), private.typing(uuid), private.check_in(), private.fold(text),
  private.search_messages(text, uuid), private.set_muted(uuid, boolean),
  public.react(uuid, text), public.typing(uuid), public.check_in(),
  public.search_messages(text, uuid), public.set_muted(uuid, boolean), public.list_conversations()
  to authenticated;
