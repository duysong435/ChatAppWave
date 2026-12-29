-- Notifications off for a while or until turned on again: of one conversation,
-- or all of them. The server's clock counts, and it ends by itself.

-- Null: until turned on again.
alter table public.muted_conversations add column muted_until timestamptz;

-- Those who turned off all notifications.
create table private.quiet_users (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  muted_until timestamptz
);
alter table private.quiet_users enable row level security;
revoke all on private.quiet_users from public, anon, authenticated, service_role;

create function private.is_quiet(p_user_id uuid, p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.quiet_users q
    where q.user_id = p_user_id and (q.muted_until is null or q.muted_until > now())
  ) or exists (
    select 1 from public.muted_conversations u
    where u.conversation_id = p_conversation_id and u.user_id = p_user_id
      and (u.muted_until is null or u.muted_until > now())
  )
$$;

-- `p_conversation_id` null: all notifications. `p_minutes` null: until turned
-- on again; 0: on again.
create function private.mute_for(p_conversation_id uuid, p_minutes integer) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_until timestamptz := now() + make_interval(mins => p_minutes);
begin
  if p_minutes not between 0 and 10080 then
    raise exception 'too long' using errcode = '22023';
  end if;
  if p_conversation_id is null then
    if p_minutes = 0 then
      delete from private.quiet_users where user_id = v_me;
    else
      insert into private.quiet_users (user_id, muted_until) values (v_me, v_until)
        on conflict (user_id) do update set muted_until = excluded.muted_until;
    end if;
  else
    if not private.is_member(p_conversation_id) then
      raise exception 'no such conversation' using errcode = 'CW005';
    end if;
    if p_minutes = 0 then
      delete from public.muted_conversations
        where conversation_id = p_conversation_id and user_id = v_me;
    else
      insert into public.muted_conversations (conversation_id, user_id, muted_until)
        values (p_conversation_id, v_me, v_until)
        on conflict (conversation_id, user_id) do update set muted_until = excluded.muted_until;
    end if;
  end if;
  -- The user's other devices fetch again.
  perform private.bump(array[v_me]);
end;
$$;

-- As before, for apps that know on and off only.
create or replace function private.set_muted(p_conversation_id uuid, p_muted boolean) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  if p_conversation_id is null then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  perform private.mute_for(p_conversation_id, case when p_muted then null else 0 end);
end;
$$;

-- A row while all notifications of the caller are off.
create function private.my_quiet() returns table (muted_until timestamptz)
language sql stable security definer set search_path = ''
as $$
  select q.muted_until from private.quiet_users q
  where q.user_id = private.me() and (q.muted_until is null or q.muted_until > now())
$$;

create function public.mute_for(p_conversation_id uuid, p_minutes integer) returns void
language sql security invoker set search_path = ''
as $$ select private.mute_for(p_conversation_id, p_minutes) $$;
create function public.my_quiet() returns table (muted_until timestamptz)
language sql stable security invoker set search_path = ''
as $$ select * from private.my_quiet() $$;

-- As before, without those who want quiet now.
create or replace function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         coalesce(c.title, p.display_name),
         case when c.is_group then p.display_name || ': ' else '' end
           || left(private.summary(private.unseal(m.sealed), m.attachment), 300)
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
    and not private.is_quiet(r.user_id, c.id);
$$;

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
$$;

-- As before, with `muted_until`.
drop function public.list_conversations();
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, is_admin boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  avatar_path text, description text, members_add boolean, members_write boolean,
  members_edit boolean, pinned_id uuid,
  last_body text, last_deleted boolean, last_event boolean, last_sender_id uuid,
  last_sender_name text, last_at timestamptz, unread bigint, muted boolean,
  muted_until timestamptz
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.display_name, 'Tài khoản đã xóa'),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq, peer.avatar_path,
         c.avatar_path, c.description, c.members_add, c.members_write, c.members_edit, c.pinned_id,
         private.summary(private.message_text(last.id), last.attachment),
         last.deleted_at is not null, coalesce(last.is_event, false),
         last.sender_id, last.display_name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)) as at,
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.sender_id <> mine.user_id and m.deleted_at is null and not m.is_event
           limit 100
         ) unread),
         mute.user_id is not null, mute.muted_until
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  left join lateral (
    select o.user_id, o.last_read_seq, p.display_name, p.avatar_path
    from public.conversation_members o join public.profiles p on p.id = o.user_id
    where o.conversation_id = c.id and o.user_id <> mine.user_id
    limit 1
  ) peer on not c.is_group
  left join lateral (
    select m.id, m.attachment, m.deleted_at, m.is_event, m.sender_id, m.created_at, p.display_name
    from public.messages m join public.profiles p on p.id = m.sender_id
    where m.conversation_id = c.id
    order by m.seq desc limit 1
  ) last on true
  left join public.muted_conversations mute
    on mute.conversation_id = c.id and mute.user_id = mine.user_id
      and (mute.muted_until is null or mute.muted_until > now())
  where mine.user_id = (select auth.uid())
  order by at desc;
$$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.is_quiet(uuid, uuid), private.mute_for(uuid, integer), private.my_quiet(),
  public.mute_for(uuid, integer), public.my_quiet(), public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.mute_for(uuid, integer), private.my_quiet(),
  public.mute_for(uuid, integer), public.my_quiet(), public.list_conversations()
  to authenticated;
