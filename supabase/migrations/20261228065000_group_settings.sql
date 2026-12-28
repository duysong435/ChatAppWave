-- Groups: a picture and a description, admins beside the owner, what members
-- may do, a pinned message, lines about what happened, and ending a group.
--
--   owner    everything below, and names admins, sets the rules, hands the
--            group over or ends it
--   admin    adds, takes out members, writes and edits whatever the rules
--   member   what the rules allow

alter table public.conversations
  add column description text not null default '' check (char_length(description) <= 300),
  add column avatar_path text
    check (avatar_path is null or coalesce(is_group and private.path_id(avatar_path, 1) = id, false)),
  add column members_add boolean not null default true,
  add column members_write boolean not null default true,
  -- Name, picture, description and pinned message.
  add column members_edit boolean not null default false,
  add column pinned_id uuid references public.messages (id) on delete set null;
create index conversations_pinned_idx on public.conversations (pinned_id)
  where pinned_id is not null;

alter table public.conversation_members
  add column is_admin boolean not null default false;

-- "<sender> <body>": what somebody did to the group. Only the functions here
-- write them: `is_event` is not among the columns a client may set.
alter table public.messages add column is_event boolean not null default false;

-- The files of a conversation, newest first.
create index messages_files_idx on public.messages (conversation_id, seq desc)
  where attachment is not null;

-- Who may what ---------------------------------------------------------------

create function private.is_group_admin(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversation_members m
    where m.conversation_id = p_conversation_id and m.user_id = auth.uid()
      and (m.is_owner or m.is_admin)
  );
$$;

create function private.can_edit_group(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversations c
    join public.conversation_members m on m.conversation_id = c.id and m.user_id = auth.uid()
    where c.id = p_conversation_id and c.is_group and (c.members_edit or m.is_owner or m.is_admin)
  );
$$;

-- In the conversation, and in a chat of two without a block.
create function private.can_take_part(p_conversation_id uuid) returns boolean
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

-- As before, and as the group's rules have it.
create or replace function private.can_send(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.can_take_part(p_conversation_id) and exists (
    select 1 from public.conversations c
    where c.id = p_conversation_id
      and (not c.is_group or c.members_write or private.is_group_admin(c.id))
  );
$$;

-- Changing a group -----------------------------------------------------------

create function private.log_event(p_conversation_id uuid, p_body text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  insert into public.messages (id, conversation_id, sender_id, body, is_event)
    values (gen_random_uuid(), p_conversation_id, private.me(), left(p_body, 4000), true);
end;
$$;

create function private.bump_members(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array(
    select user_id from public.conversation_members where conversation_id = p_conversation_id
  ));
end;
$$;

-- Locks a group for a change by its owner.
create function private.own_group(p_conversation_id uuid) returns void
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
  if not exists (
    select 1 from public.conversation_members
    where conversation_id = p_conversation_id and user_id = v_me and is_owner
  ) then
    raise exception 'owner only' using errcode = 'CW003';
  end if;
end;
$$;

-- Null leaves a value as it is.
create function private.update_group(p_conversation_id uuid, p_title text, p_description text)
returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_was public.conversations;
  v_title text := trim(p_title);
  v_description text := trim(p_description);
begin
  if not private.can_edit_group(p_conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  select * into v_was from public.conversations where id = p_conversation_id for update;
  update public.conversations
    set title = coalesce(v_title, title), description = coalesce(v_description, description)
    where id = p_conversation_id;
  if v_title <> v_was.title then
    perform private.log_event(p_conversation_id, 'đã đổi tên nhóm thành “' || v_title || '”');
  end if;
  if v_description <> v_was.description then
    perform private.log_event(p_conversation_id, 'đã đổi mô tả nhóm');
  end if;
end;
$$;

create or replace function private.rename_group(p_conversation_id uuid, p_title text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.update_group(p_conversation_id, p_title, null);
end;
$$;

create function private.set_group_picture(p_conversation_id uuid, p_path text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  if not private.can_edit_group(p_conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  update public.conversations set avatar_path = p_path
    where id = p_conversation_id and avatar_path is distinct from p_path;
  if found then
    perform private.log_event(p_conversation_id,
      case when p_path is null then 'đã gỡ ảnh nhóm' else 'đã đổi ảnh nhóm' end);
  end if;
end;
$$;

create function private.set_group_rules(
  p_conversation_id uuid, p_members_add boolean, p_members_write boolean, p_members_edit boolean
) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_was public.conversations;
begin
  perform private.own_group(p_conversation_id);
  select * into v_was from public.conversations where id = p_conversation_id;
  update public.conversations
    set members_add = p_members_add, members_write = p_members_write, members_edit = p_members_edit
    where id = p_conversation_id;
  -- The one rule that members run into.
  if v_was.members_write <> p_members_write then
    perform private.log_event(p_conversation_id, case when p_members_write
      then 'đã cho mọi người nhắn tin' else 'đã đặt chỉ trưởng nhóm và phó nhóm được nhắn tin' end);
  end if;
end;
$$;

create function private.set_group_admin(p_conversation_id uuid, p_user_id uuid, p_admin boolean)
returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.own_group(p_conversation_id);
  update public.conversation_members set is_admin = p_admin
    where conversation_id = p_conversation_id and user_id = p_user_id
      and not is_owner and is_admin <> p_admin;
  if found then
    perform private.log_event(p_conversation_id, (
      select case when p_admin then 'đã chọn ' || display_name || ' làm phó nhóm'
                  else 'đã bỏ quyền phó nhóm của ' || display_name end
      from public.profiles where id = p_user_id
    ));
    perform private.bump_members(p_conversation_id);
  end if;
end;
$$;

-- The owner before stays as an admin.
create function private.transfer_group(p_conversation_id uuid, p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  perform private.own_group(p_conversation_id);
  update public.conversation_members set is_owner = true, is_admin = false
    where conversation_id = p_conversation_id and user_id = p_user_id and user_id <> v_me;
  if not found then
    raise exception 'no such member' using errcode = 'CW005';
  end if;
  update public.conversation_members set is_owner = false, is_admin = true
    where conversation_id = p_conversation_id and user_id = v_me;
  perform private.log_event(p_conversation_id, (
    select 'đã chuyển quyền trưởng nhóm cho ' || display_name
    from public.profiles where id = p_user_id
  ));
  perform private.bump_members(p_conversation_id);
end;
$$;

-- Ends a group with all its messages. (Its members leaving tells them.)
create function private.dissolve_group(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.own_group(p_conversation_id);
  delete from public.conversations where id = p_conversation_id;
end;
$$;

-- Pins a message over its conversation, in place of the one before, or takes
-- it down. In a chat of two both may.
create function private.pin_message(p_id uuid, p_pinned boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_message public.messages;
  v_group boolean;
begin
  perform private.me();
  select * into v_message from public.messages
    where id = p_id and deleted_at is null and not is_event
      and private.can_read(conversation_id, seq) and private.can_take_part(conversation_id);
  if v_message.id is null then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
  select is_group into v_group from public.conversations where id = v_message.conversation_id;
  if v_group and not private.can_edit_group(v_message.conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  update public.conversations set pinned_id = case when p_pinned then p_id end
    where id = v_message.conversation_id
      and case when p_pinned then pinned_id is distinct from p_id else pinned_id = p_id end;
  if found then
    perform private.log_event(v_message.conversation_id,
      case when p_pinned then 'đã ghim một tin nhắn' else 'đã bỏ ghim tin nhắn' end);
  end if;
end;
$$;

-- As before, by the group's rules and with a line about it.
create or replace function private.add_group_members(p_conversation_id uuid, p_user_ids uuid[])
returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_last bigint;
  v_names text;
begin
  -- The lock makes two adds count one after the other.
  perform 1 from public.conversations
    where id = p_conversation_id and is_group and private.is_member(id) for update;
  if not found then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  if not private.is_group_admin(p_conversation_id) and not exists (
    select 1 from public.conversations where id = p_conversation_id and members_add
  ) then
    raise exception 'not allowed' using errcode = 'CW009';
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
  with added as (
    insert into public.conversation_members (conversation_id, user_id, joined_seq, last_read_seq)
      select distinct p_conversation_id, u, v_last, v_last from unnest(p_user_ids) u
      on conflict do nothing
      returning user_id
  )
  select string_agg(p.display_name, ', ' order by p.display_name) into v_names
    from added join public.profiles p on p.id = added.user_id;
  if (select count(*) from public.conversation_members
      where conversation_id = p_conversation_id) > 200 then
    raise exception 'group full' using errcode = 'CW004';
  end if;
  if v_names is not null then
    perform private.log_event(p_conversation_id, 'đã thêm ' || v_names);
  end if;
end;
$$;

-- Leaves a group, or takes somebody out: the owner anybody, an admin those
-- who are neither.
create or replace function private.remove_group_member(p_conversation_id uuid, p_user_id uuid)
returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_mine public.conversation_members;
  v_theirs public.conversation_members;
begin
  perform 1 from public.conversations
    where id = p_conversation_id and is_group and private.is_member(id) for update;
  if not found then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  select * into v_mine from public.conversation_members
    where conversation_id = p_conversation_id and user_id = v_me;
  select * into v_theirs from public.conversation_members
    where conversation_id = p_conversation_id and user_id = p_user_id;
  if p_user_id is distinct from v_me and not v_mine.is_owner
    and (not v_mine.is_admin or v_theirs.is_owner or v_theirs.is_admin) then
    raise exception 'owner only' using errcode = 'CW003';
  end if;
  if v_theirs.user_id is null then
    return;
  end if;
  perform private.log_event(p_conversation_id, case when p_user_id = v_me then 'đã rời nhóm'
    else 'đã xóa ' || (select display_name from public.profiles where id = p_user_id)
      || ' khỏi nhóm' end);
  delete from public.conversation_members
    where conversation_id = p_conversation_id and user_id = p_user_id;
end;
$$;

-- As before, but admins come first when an owner leaves.
create or replace function private.members_left() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  update public.conversation_members m set is_owner = true, is_admin = false
  from (
    select distinct on (r.conversation_id) r.conversation_id, r.user_id
    from public.conversation_members r
    join public.conversations c on c.id = r.conversation_id and c.is_group
    where r.conversation_id in (select conversation_id from changed where is_owner)
      and not exists (
        select 1 from public.conversation_members o
        where o.conversation_id = r.conversation_id and o.is_owner
      )
    order by r.conversation_id, r.is_admin desc, r.joined_at, r.user_id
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

drop trigger conversation_renamed on public.conversations;
create trigger conversation_changed
  after update of title, description, avatar_path, members_add, members_write, members_edit, pinned_id
  on public.conversations
  for each row execute function private.conversation_renamed();

-- Messages -------------------------------------------------------------------

-- Nobody's phone rings for a line about the group.
drop trigger message_push on public.messages;
create trigger message_push after insert on public.messages
  for each row when (not new.is_event) execute function private.message_push();

-- As before; a message taken back is not pinned any more, and lines about the
-- group stay.
create or replace function private.recall_message(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages
    set body = '', attachment = null, reactions = '{}', deleted_at = now(), changed_at = now()
    where id = p_id and sender_id = private.me() and deleted_at is null and not is_event
      and private.is_member(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
  update public.conversations set pinned_id = null where pinned_id = p_id;
end;
$$;

-- As before; also where only admins write.
create or replace function private.react(p_id uuid, p_emoji text) returns void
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
    where id = p_id and deleted_at is null and not is_event
      and private.can_read(conversation_id, seq) and private.can_take_part(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

-- As before, without the lines about the group.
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
    where m.deleted_at is null and not m.is_event
      and (p_conversation_id is null or m.conversation_id = p_conversation_id)
      and private.fold(m.body) like
        '%' || replace(replace(replace(v_query, '\', '\\'), '%', '\%'), '_', '\_') || '%'
    order by m.seq desc
    limit 50;
end;
$$;

-- As before, with the group's picture and settings.
drop function public.list_conversations();
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, is_admin boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  avatar_path text, description text, members_add boolean, members_write boolean,
  members_edit boolean, pinned_id uuid,
  last_body text, last_deleted boolean, last_event boolean, last_sender_id uuid,
  last_sender_name text, last_at timestamptz, unread bigint, muted boolean
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.display_name, 'Tài khoản đã xóa'),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq, peer.avatar_path,
         c.avatar_path, c.description, c.members_add, c.members_write, c.members_edit, c.pinned_id,
         private.summary(last.body, last.attachment),
         last.deleted_at is not null, coalesce(last.is_event, false),
         last.sender_id, last.display_name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)) as at,
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.sender_id <> mine.user_id and m.deleted_at is null and not m.is_event
           limit 100
         ) unread),
         exists (
           select 1 from public.muted_conversations u
           where u.conversation_id = c.id and u.user_id = mine.user_id
         )
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  left join lateral (
    select o.user_id, o.last_read_seq, p.display_name, p.avatar_path
    from public.conversation_members o join public.profiles p on p.id = o.user_id
    where o.conversation_id = c.id and o.user_id <> mine.user_id
    limit 1
  ) peer on not c.is_group
  left join lateral (
    select m.body, m.attachment, m.deleted_at, m.is_event, m.sender_id, m.created_at, p.display_name
    from public.messages m join public.profiles p on p.id = m.sender_id
    where m.conversation_id = c.id
    order by m.seq desc limit 1
  ) last on true
  where mine.user_id = (select auth.uid())
  order by at desc;
$$;

-- Pictures of groups: in `avatars`, at "<conversation>/<any id>". ---------------

create policy "editors add pictures of their groups" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'avatars' and private.can_edit_group(private.path_id(name, 1)));
create policy "editors see pictures of their groups" on storage.objects
  for select to authenticated
  using (bucket_id = 'avatars' and private.can_edit_group(private.path_id(name, 1)));
create policy "editors delete pictures of their groups" on storage.objects
  for delete to authenticated
  using (bucket_id = 'avatars' and private.can_edit_group(private.path_id(name, 1)));

-- As before, but the picture of a group stays when who chose it is gone.
create or replace function public.my_files() returns table (bucket text, path text)
language sql stable security invoker set search_path = ''
as $$
  select o.bucket_id, o.name from storage.objects o
  where o.owner_id = (select auth.uid())::text
    and (o.bucket_id = 'chat-media'
      or (o.bucket_id = 'avatars' and private.path_id(o.name, 1) = (select auth.uid())))
  order by 1, 2 limit 500
$$;

-- What the app calls ---------------------------------------------------------

create function public.update_group(p_conversation_id uuid, p_title text, p_description text)
returns void
language sql security invoker set search_path = ''
as $$ select private.update_group(p_conversation_id, p_title, p_description) $$;
create function public.set_group_picture(p_conversation_id uuid, p_path text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_group_picture(p_conversation_id, p_path) $$;
create function public.set_group_rules(
  p_conversation_id uuid, p_members_add boolean, p_members_write boolean, p_members_edit boolean
) returns void
language sql security invoker set search_path = ''
as $$ select private.set_group_rules(p_conversation_id, p_members_add, p_members_write, p_members_edit) $$;
create function public.set_group_admin(p_conversation_id uuid, p_user_id uuid, p_admin boolean)
returns void
language sql security invoker set search_path = ''
as $$ select private.set_group_admin(p_conversation_id, p_user_id, p_admin) $$;
create function public.transfer_group(p_conversation_id uuid, p_user_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.transfer_group(p_conversation_id, p_user_id) $$;
create function public.dissolve_group(p_conversation_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.dissolve_group(p_conversation_id) $$;
create function public.pin_message(p_id uuid, p_pinned boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.pin_message(p_id, p_pinned) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.is_group_admin(uuid), private.can_edit_group(uuid), private.can_take_part(uuid),
  private.log_event(uuid, text), private.bump_members(uuid), private.own_group(uuid),
  private.update_group(uuid, text, text), private.set_group_picture(uuid, text),
  private.set_group_rules(uuid, boolean, boolean, boolean),
  private.set_group_admin(uuid, uuid, boolean), private.transfer_group(uuid, uuid),
  private.dissolve_group(uuid), private.pin_message(uuid, boolean),
  public.update_group(uuid, text, text), public.set_group_picture(uuid, text),
  public.set_group_rules(uuid, boolean, boolean, boolean),
  public.set_group_admin(uuid, uuid, boolean), public.transfer_group(uuid, uuid),
  public.dissolve_group(uuid), public.pin_message(uuid, boolean), public.list_conversations()
  from public, anon, authenticated, service_role;
-- `can_edit_group` too: a policy asks it as the user.
grant execute on function
  private.can_edit_group(uuid),
  private.update_group(uuid, text, text), private.set_group_picture(uuid, text),
  private.set_group_rules(uuid, boolean, boolean, boolean),
  private.set_group_admin(uuid, uuid, boolean), private.transfer_group(uuid, uuid),
  private.dissolve_group(uuid), private.pin_message(uuid, boolean),
  public.update_group(uuid, text, text), public.set_group_picture(uuid, text),
  public.set_group_rules(uuid, boolean, boolean, boolean),
  public.set_group_admin(uuid, uuid, boolean), public.transfer_group(uuid, uuid),
  public.dissolve_group(uuid), public.pin_message(uuid, boolean), public.list_conversations()
  to authenticated;
