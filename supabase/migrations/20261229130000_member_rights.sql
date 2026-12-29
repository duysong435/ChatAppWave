-- What one member of a group may do, set by its owner: add people, and edit the
-- group (its name, picture, description, pinned message, timer and theme).
-- Null: as the group's rule says. The owner and the admins always may.

alter table public.conversation_members
  add column may_add boolean,
  add column may_edit boolean;

create function private.can_add_members(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversations c
    join public.conversation_members m on m.conversation_id = c.id and m.user_id = auth.uid()
    where c.id = p_conversation_id and c.is_group
      and (m.is_owner or m.is_admin or coalesce(m.may_add, c.members_add))
  );
$$;

-- As before, and as the member's own right has it.
create or replace function private.can_edit_group(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversations c
    join public.conversation_members m on m.conversation_id = c.id and m.user_id = auth.uid()
    where c.id = p_conversation_id and c.is_group and (m.is_owner or m.is_admin or coalesce(m.may_edit, c.members_edit))
  );
$$;

-- As before, and as the member's own right has it.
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
  if not private.can_add_members(p_conversation_id) then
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

-- As before, and as the member's own right has it.
create or replace function private.group_invite(p_conversation_id uuid) returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_invite private.group_invites;
begin
  if not private.can_add_members(p_conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  select * into v_invite from private.group_invites where conversation_id = p_conversation_id;
  return case when private.is_good(v_invite) then private.invite_line(v_invite) end;
end;
$$;

-- Null leaves a right as it is. One that is the group's rule anyway is not
-- kept, so that it follows the rule from then on.
create function private.set_member_rights(
  p_conversation_id uuid, p_user_id uuid, p_add boolean, p_edit boolean
) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.own_group(p_conversation_id);
  update public.conversation_members m
    set may_add = case when p_add is null then m.may_add else nullif(p_add, c.members_add) end,
        may_edit = case when p_edit is null then m.may_edit else nullif(p_edit, c.members_edit) end
    from public.conversations c
    where c.id = p_conversation_id and m.conversation_id = c.id and m.user_id = p_user_id
      and not m.is_owner and not m.is_admin;
  if not found then
    raise exception 'no such member' using errcode = 'CW005';
  end if;
  perform private.bump_members(p_conversation_id);
end;
$$;

create function public.set_member_rights(
  p_conversation_id uuid, p_user_id uuid, p_add boolean, p_edit boolean
) returns void
language sql security invoker set search_path = ''
as $$ select private.set_member_rights(p_conversation_id, p_user_id, p_add, p_edit) $$;

-- As before, with the caller's own rights.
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
  may_add boolean, may_edit boolean
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.name,
                  case when saved.yes then 'Tin nhắn đã lưu' else 'Tài khoản đã xóa' end),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq, peer.avatar_path,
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
         mine.may_add, mine.may_edit
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  cross join lateral (
    select coalesce(c.direct_key = mine.user_id::text || ':' || mine.user_id::text, false) as yes
  ) saved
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
  order by on_top desc, at desc;
$$;

revoke all on function
  private.can_add_members(uuid), private.set_member_rights(uuid, uuid, boolean, boolean),
  public.set_member_rights(uuid, uuid, boolean, boolean), public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.set_member_rights(uuid, uuid, boolean, boolean),
  public.set_member_rights(uuid, uuid, boolean, boolean), public.list_conversations()
  to authenticated;
