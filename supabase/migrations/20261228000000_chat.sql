-- ChatWave: profiles, friends, blocks, one-to-one and group conversations.
--
-- Every table has row level security, and clients hold no write privilege but
-- inserting messages and changing their display name. Other changes go through
-- functions: the work, security definer, in schema `private`, which the API
-- does not expose; a security invoker function of the same name in `public`.
--
-- Errors the app explains: CW001 not friends, CW002 not allowed with this
-- person, CW003 only the group's owner, CW004 group full, CW005 not found,
-- CW006 too many pending requests.

create schema if not exists private;
revoke all on schema private from public;
grant usage on schema private to authenticated;

-- Tables ---------------------------------------------------------------------

create table public.profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  username text not null unique check (username ~ '^[a-z0-9_]{3,20}$'),
  display_name text not null
    check (char_length(display_name) between 1 and 50 and display_name ~ '\S'),
  created_at timestamptz not null default now()
);

-- One row per pair, whoever asked.
create table public.friendships (
  low_id uuid not null references public.profiles (id) on delete cascade,
  high_id uuid not null references public.profiles (id) on delete cascade,
  requested_by uuid not null,
  accepted boolean not null default false,
  created_at timestamptz not null default now(),
  primary key (low_id, high_id),
  check (low_id < high_id),
  check (requested_by in (low_id, high_id))
);
create index friendships_high_idx on public.friendships (high_id);

create table public.blocks (
  blocker_id uuid not null references public.profiles (id) on delete cascade,
  blocked_id uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (blocker_id, blocked_id),
  check (blocker_id <> blocked_id)
);
create index blocks_blocked_idx on public.blocks (blocked_id);

create table public.conversations (
  id uuid primary key default gen_random_uuid(),
  is_group boolean not null,
  -- "<smaller user id>:<larger user id>": one conversation per pair.
  direct_key text unique,
  title text check (char_length(title) between 1 and 60 and title ~ '\S'),
  created_at timestamptz not null default now(),
  check (is_group = (direct_key is null) and is_group = (title is not null))
);

create table public.conversation_members (
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  is_owner boolean not null default false,
  joined_at timestamptz not null default now(),
  -- Messages up to this number were sent before the member came.
  joined_seq bigint not null default 0,
  last_read_seq bigint not null default 0,
  primary key (conversation_id, user_id)
);
create index conversation_members_user_idx on public.conversation_members (user_id);

create table public.messages (
  -- Made by the client, so that a retried send is not stored twice.
  id uuid primary key,
  seq bigint generated always as identity unique,
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  sender_id uuid not null default auth.uid() references public.profiles (id) on delete cascade,
  body text not null,
  created_at timestamptz not null default now(),
  -- Taken back by its sender: the row stays, the text goes.
  deleted_at timestamptz,
  check (
    case when deleted_at is null
      then char_length(body) between 1 and 4000 and body ~ '\S'
      else body = '' end
  )
);
create index messages_conversation_seq_idx on public.messages (conversation_id, seq desc);
create index messages_sender_idx on public.messages (sender_id);
create index messages_deleted_idx on public.messages (conversation_id, deleted_at desc)
  where deleted_at is not null;

-- Goes up when a user's friends or conversations change. The app listens to
-- its own row and fetches again. (Realtime does not apply policies to deleted
-- rows, so leaving a group could not be told through the tables themselves.)
create table public.user_sync (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  version bigint not null default 0
);

-- Helpers --------------------------------------------------------------------

create function private.me() returns uuid
language plpgsql stable security invoker set search_path = ''
as $$
begin
  if auth.uid() is null then
    raise exception 'not signed in' using errcode = '42501';
  end if;
  return auth.uid();
end;
$$;

-- Security definer: a policy on conversation_members that queried the table
-- itself would recurse.
create function private.is_member(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversation_members m
    where m.conversation_id = p_conversation_id and m.user_id = auth.uid()
  );
$$;

create function private.can_read(p_conversation_id uuid, p_seq bigint) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversation_members m
    where m.conversation_id = p_conversation_id and m.user_id = auth.uid()
      and p_seq > m.joined_seq
  );
$$;

create function private.blocked_between(p_a uuid, p_b uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.blocks
    where (blocker_id, blocked_id) in ((p_a, p_b), (p_b, p_a))
  );
$$;

create function private.are_friends(p_a uuid, p_b uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.friendships
    where low_id = least(p_a, p_b) and high_id = greatest(p_a, p_b) and accepted
  );
$$;

-- A member may send, but not to somebody who blocked them or whom they blocked.
create function private.can_send(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.is_member(p_conversation_id) and not exists (
    select 1 from public.conversations c
    join public.conversation_members other
      on other.conversation_id = c.id and other.user_id <> auth.uid()
    where c.id = p_conversation_id and not c.is_group
      and private.blocked_between(auth.uid(), other.user_id)
  );
$$;

-- In the order of ids, so that two of these cannot wait for each other.
create function private.bump(p_users uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform 1 from public.user_sync where user_id = any (p_users) order by user_id for update;
  update public.user_sync set version = version + 1 where user_id = any (p_users);
end;
$$;

-- Triggers -------------------------------------------------------------------

-- A profile for each new account, from the sign-up's metadata.
create function private.create_profile() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_username text := lower(new.raw_user_meta_data ->> 'username');
begin
  insert into public.profiles (id, username, display_name) values (
    new.id, v_username,
    coalesce(nullif(trim(new.raw_user_meta_data ->> 'display_name'), ''), v_username)
  );
  insert into public.user_sync (user_id) values (new.id);
  return new;
end;
$$;
create trigger create_profile_after_signup after insert on auth.users
  for each row execute function private.create_profile();

create function private.friendship_changed() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(case when tg_op = 'DELETE'
    then array[old.low_id, old.high_id] else array[new.low_id, new.high_id] end);
  return null;
end;
$$;
create trigger friendship_changed after insert or update or delete on public.friendships
  for each row execute function private.friendship_changed();

-- Only the one who blocks is told.
create function private.block_changed() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array[case when tg_op = 'DELETE' then old.blocker_id else new.blocker_id end]);
  return null;
end;
$$;
create trigger block_changed after insert or delete on public.blocks
  for each row execute function private.block_changed();

create function private.members_joined() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array(
    select distinct m.user_id from public.conversation_members m
    where m.conversation_id in (select conversation_id from changed)
  ));
  return null;
end;
$$;
create trigger members_joined after insert on public.conversation_members
  referencing new table as changed
  for each statement execute function private.members_joined();

-- An owner who leaves is followed by the member who has been in longest; a
-- conversation nobody is in goes away.
create function private.members_left() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  update public.conversation_members m set is_owner = true
  from (
    select distinct on (r.conversation_id) r.conversation_id, r.user_id
    from public.conversation_members r
    join public.conversations c on c.id = r.conversation_id and c.is_group
    where r.conversation_id in (select conversation_id from changed where is_owner)
      and not exists (
        select 1 from public.conversation_members o
        where o.conversation_id = r.conversation_id and o.is_owner
      )
    order by r.conversation_id, r.joined_at, r.user_id
  ) heir
  where m.conversation_id = heir.conversation_id and m.user_id = heir.user_id;

  delete from public.conversations c
  where c.id in (select conversation_id from changed)
    and not exists (select 1 from public.conversation_members m where m.conversation_id = c.id);

  perform private.bump(array(
    select user_id from changed
    union
    select m.user_id from public.conversation_members m
    where m.conversation_id in (select conversation_id from changed)
  ));
  return null;
end;
$$;
create trigger members_left after delete on public.conversation_members
  referencing old table as changed
  for each statement execute function private.members_left();

-- Reading: the reader's other devices, and in a chat of two the other person,
-- who sees "read".
create function private.member_read() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array(
    select m.user_id from public.conversation_members m
    join public.conversations c on c.id = m.conversation_id
    where c.id = new.conversation_id and (m.user_id = new.user_id or not c.is_group)
  ));
  return null;
end;
$$;
create trigger member_read after update of last_read_seq on public.conversation_members
  for each row when (old.last_read_seq is distinct from new.last_read_seq)
  execute function private.member_read();

create function private.conversation_renamed() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array(
    select user_id from public.conversation_members where conversation_id = new.id
  ));
  return null;
end;
$$;
create trigger conversation_renamed after update of title on public.conversations
  for each row execute function private.conversation_renamed();

-- Access ---------------------------------------------------------------------

alter table public.profiles enable row level security;
alter table public.friendships enable row level security;
alter table public.blocks enable row level security;
alter table public.conversations enable row level security;
alter table public.conversation_members enable row level security;
alter table public.messages enable row level security;
alter table public.user_sync enable row level security;

revoke all on public.profiles, public.friendships, public.blocks, public.conversations,
  public.conversation_members, public.messages, public.user_sync from anon, authenticated;
grant select on public.profiles, public.friendships, public.blocks, public.conversations,
  public.conversation_members, public.messages, public.user_sync to authenticated;
grant update (display_name) on public.profiles to authenticated;
-- sender_id, seq and created_at are the server's: a client cannot set them.
grant insert (id, conversation_id, body) on public.messages to authenticated;

create policy "signed-in users find each other" on public.profiles
  for select to authenticated using (true);
create policy "users rename themselves" on public.profiles
  for update to authenticated
  using (id = (select auth.uid())) with check (id = (select auth.uid()));
create policy "both sides see a friendship" on public.friendships
  for select to authenticated using ((select auth.uid()) in (low_id, high_id));
create policy "only the blocker sees a block" on public.blocks
  for select to authenticated using (blocker_id = (select auth.uid()));
create policy "members read their conversations" on public.conversations
  for select to authenticated using (private.is_member(id));
create policy "members see who is in" on public.conversation_members
  for select to authenticated using (private.is_member(conversation_id));
create policy "members read messages since they joined" on public.messages
  for select to authenticated using (private.can_read(conversation_id, seq));
create policy "members send as themselves" on public.messages
  for insert to authenticated
  with check (sender_id = (select auth.uid()) and private.can_send(conversation_id));
create policy "users follow their own changes" on public.user_sync
  for select to authenticated using (user_id = (select auth.uid()));

-- Friends --------------------------------------------------------------------

-- Asks, or accepts when the other one asked first.
create function private.add_friend(p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if p_user_id is null or p_user_id = v_me
    or not exists (select 1 from public.profiles where id = p_user_id) then
    raise exception 'no such user' using errcode = 'CW005';
  end if;
  if private.blocked_between(v_me, p_user_id) then
    raise exception 'not allowed' using errcode = 'CW002';
  end if;
  if (select count(*) from public.friendships
      where v_me in (low_id, high_id) and requested_by = v_me and not accepted) >= 100 then
    raise exception 'too many requests' using errcode = 'CW006';
  end if;
  insert into public.friendships as f (low_id, high_id, requested_by)
    values (least(v_me, p_user_id), greatest(v_me, p_user_id), v_me)
    on conflict (low_id, high_id) do update set accepted = true
      where f.requested_by <> v_me and not f.accepted;
end;
$$;

-- Ends a friendship, declines a request or takes one back.
create function private.remove_friend(p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  delete from public.friendships
    where low_id = least(v_me, p_user_id) and high_id = greatest(v_me, p_user_id);
end;
$$;

create function private.set_blocked(p_user_id uuid, p_blocked boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not p_blocked then
    delete from public.blocks where blocker_id = v_me and blocked_id = p_user_id;
    return;
  end if;
  if p_user_id is null or p_user_id = v_me
    or not exists (select 1 from public.profiles where id = p_user_id) then
    raise exception 'no such user' using errcode = 'CW005';
  end if;
  insert into public.blocks (blocker_id, blocked_id) values (v_me, p_user_id)
    on conflict do nothing;
  perform private.remove_friend(p_user_id);
end;
$$;

-- Conversations --------------------------------------------------------------

-- Opens the conversation with a friend, making it the first time. One that
-- exists stays open after the friendship ended.
create function private.start_direct_chat(p_user_id uuid) returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_key text := least(v_me, p_user_id)::text || ':' || greatest(v_me, p_user_id)::text;
  v_id uuid;
begin
  select id into v_id from public.conversations where direct_key = v_key;
  if v_id is not null then
    return v_id;
  end if;
  if p_user_id is null or not private.are_friends(v_me, p_user_id) then
    raise exception 'not friends' using errcode = 'CW001';
  end if;
  insert into public.conversations (is_group, direct_key) values (false, v_key)
    on conflict (direct_key) do nothing;
  select id into strict v_id from public.conversations where direct_key = v_key;
  insert into public.conversation_members (conversation_id, user_id)
    values (v_id, v_me), (v_id, p_user_id)
    on conflict do nothing;
  return v_id;
end;
$$;

-- Adds the caller's friends to a group the caller is in.
create function private.add_group_members(p_conversation_id uuid, p_user_ids uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_last bigint;
begin
  -- The lock makes two adds count one after the other.
  perform 1 from public.conversations
    where id = p_conversation_id and is_group and private.is_member(id) for update;
  if not found then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  if coalesce(cardinality(p_user_ids), 0) > 200 then
    raise exception 'group full' using errcode = 'CW004';
  end if;
  if exists (select 1 from unnest(p_user_ids) u
             where u is null or not private.are_friends(v_me, u)) then
    raise exception 'not friends' using errcode = 'CW001';
  end if;
  select coalesce(max(seq), 0) into v_last from public.messages
    where conversation_id = p_conversation_id;
  insert into public.conversation_members (conversation_id, user_id, joined_seq, last_read_seq)
    select distinct p_conversation_id, u, v_last, v_last from unnest(p_user_ids) u
    on conflict do nothing;
  if (select count(*) from public.conversation_members
      where conversation_id = p_conversation_id) > 200 then
    raise exception 'group full' using errcode = 'CW004';
  end if;
end;
$$;

create function private.create_group(p_title text, p_user_ids uuid[]) returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_id uuid;
begin
  insert into public.conversations (is_group, title) values (true, trim(p_title))
    returning id into v_id;
  insert into public.conversation_members (conversation_id, user_id, is_owner)
    values (v_id, v_me, true);
  perform private.add_group_members(v_id, p_user_ids);
  return v_id;
end;
$$;

-- Leaves a group, or as its owner takes somebody out.
create function private.remove_group_member(p_conversation_id uuid, p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  perform 1 from public.conversations
    where id = p_conversation_id and is_group and private.is_member(id) for update;
  if not found then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  if p_user_id is distinct from v_me and not exists (
    select 1 from public.conversation_members
    where conversation_id = p_conversation_id and user_id = v_me and is_owner
  ) then
    raise exception 'owner only' using errcode = 'CW003';
  end if;
  delete from public.conversation_members
    where conversation_id = p_conversation_id and user_id = p_user_id;
end;
$$;

create function private.rename_group(p_conversation_id uuid, p_title text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  if not exists (
    select 1 from public.conversation_members
    where conversation_id = p_conversation_id and user_id = private.me() and is_owner
  ) then
    raise exception 'owner only' using errcode = 'CW003';
  end if;
  update public.conversations set title = trim(p_title)
    where id = p_conversation_id and is_group;
end;
$$;

create function private.mark_read(p_conversation_id uuid, p_seq bigint) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.conversation_members m
    set last_read_seq = least(p_seq, (
      select coalesce(max(seq), 0) from public.messages where conversation_id = p_conversation_id
    ))
    where m.conversation_id = p_conversation_id and m.user_id = private.me()
      and m.last_read_seq < p_seq;
end;
$$;

create function private.recall_message(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages set body = '', deleted_at = now()
    where id = p_id and sender_id = private.me() and deleted_at is null
      and private.is_member(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

-- What the app calls ---------------------------------------------------------

create function public.add_friend(p_user_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.add_friend(p_user_id) $$;
create function public.remove_friend(p_user_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.remove_friend(p_user_id) $$;
create function public.set_blocked(p_user_id uuid, p_blocked boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.set_blocked(p_user_id, p_blocked) $$;
create function public.start_direct_chat(p_user_id uuid) returns uuid
language sql security invoker set search_path = ''
as $$ select private.start_direct_chat(p_user_id) $$;
create function public.create_group(p_title text, p_user_ids uuid[]) returns uuid
language sql security invoker set search_path = ''
as $$ select private.create_group(p_title, p_user_ids) $$;
create function public.add_group_members(p_conversation_id uuid, p_user_ids uuid[]) returns void
language sql security invoker set search_path = ''
as $$ select private.add_group_members(p_conversation_id, p_user_ids) $$;
create function public.remove_group_member(p_conversation_id uuid, p_user_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.remove_group_member(p_conversation_id, p_user_id) $$;
create function public.rename_group(p_conversation_id uuid, p_title text) returns void
language sql security invoker set search_path = ''
as $$ select private.rename_group(p_conversation_id, p_title) $$;
create function public.mark_read(p_conversation_id uuid, p_seq bigint) returns void
language sql security invoker set search_path = ''
as $$ select private.mark_read(p_conversation_id, p_seq) $$;
create function public.recall_message(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.recall_message(p_id) $$;

-- Stores a message once per id and returns the stored row, also on a retry.
create function public.send_message(p_id uuid, p_conversation_id uuid, p_body text)
returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages (id, conversation_id, body)
    values (p_id, p_conversation_id, p_body)
    on conflict (id) do nothing;
  select * into v_message from public.messages
    where id = p_id
      and sender_id = (select auth.uid())
      and conversation_id = p_conversation_id;
  if v_message.id is null then
    raise exception 'message id already used' using errcode = '23505';
  end if;
  return v_message;
end;
$$;

-- Friends, requests and blocked people: `state` is friend, incoming, outgoing
-- or blocked.
create function public.list_people()
returns table (id uuid, username text, display_name text, state text)
language sql stable security invoker set search_path = ''
as $$
  select p.id, p.username, p.display_name,
         case when f.accepted then 'friend'
              when f.requested_by = p.id then 'incoming'
              else 'outgoing' end
  from public.friendships f
  join public.profiles p
    on p.id = case when f.low_id = (select auth.uid()) then f.high_id else f.low_id end
  where (select auth.uid()) in (f.low_id, f.high_id)
  union all
  select p.id, p.username, p.display_name, 'blocked'
  from public.blocks b join public.profiles p on p.id = b.blocked_id
  where b.blocker_id = (select auth.uid())
  order by 3, 2;
$$;

-- The caller's conversations, latest first. `peer_*` are of chats of two;
-- `unread` stops counting at 100.
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint,
  last_body text, last_deleted boolean, last_sender_id uuid, last_sender_name text,
  last_at timestamptz, unread bigint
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
         ) unread)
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

-- Postgres lets everybody run a new function: name who may instead.
revoke all on all functions in schema private from public, anon, authenticated;
grant execute on function
  private.me(), private.is_member(uuid), private.can_read(uuid, bigint), private.can_send(uuid),
  private.add_friend(uuid), private.remove_friend(uuid), private.set_blocked(uuid, boolean),
  private.start_direct_chat(uuid), private.create_group(text, uuid[]),
  private.add_group_members(uuid, uuid[]), private.remove_group_member(uuid, uuid),
  private.rename_group(uuid, text), private.mark_read(uuid, bigint), private.recall_message(uuid)
  to authenticated;

revoke all on function
  public.add_friend(uuid), public.remove_friend(uuid), public.set_blocked(uuid, boolean),
  public.start_direct_chat(uuid), public.create_group(text, uuid[]),
  public.add_group_members(uuid, uuid[]), public.remove_group_member(uuid, uuid),
  public.rename_group(uuid, text), public.mark_read(uuid, bigint), public.recall_message(uuid),
  public.send_message(uuid, uuid, text), public.list_people(), public.list_conversations()
  from public, anon;
grant execute on function
  public.add_friend(uuid), public.remove_friend(uuid), public.set_blocked(uuid, boolean),
  public.start_direct_chat(uuid), public.create_group(text, uuid[]),
  public.add_group_members(uuid, uuid[]), public.remove_group_member(uuid, uuid),
  public.rename_group(uuid, text), public.mark_read(uuid, bigint), public.recall_message(uuid),
  public.send_message(uuid, uuid, text), public.list_people(), public.list_conversations()
  to authenticated;

-- Realtime checks the select policies for each listener.
alter publication supabase_realtime add table public.messages, public.user_sync;
