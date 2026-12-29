-- Joining a group by a link: one link for a group at a time, which may end by
-- itself, after some time or some people, or only ask to be let in.
--
-- New error the app explains: CW015 the link is no longer good.

create table private.group_invites (
  conversation_id uuid primary key references public.conversations (id) on delete cascade,
  code text not null unique,
  expires_at timestamptz,
  max_uses integer check (max_uses between 1 and 200),
  uses integer not null default 0,
  approval boolean not null default false
);

create table private.group_join_requests (
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (conversation_id, user_id)
);
create index group_join_requests_user_idx on private.group_join_requests (user_id);

-- People taken out of a group: a link alone does not let them back in.
create table private.group_removals (
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  primary key (conversation_id, user_id)
);
create index group_removals_user_idx on private.group_removals (user_id);

alter table private.group_invites enable row level security;
alter table private.group_join_requests enable row level security;
alter table private.group_removals enable row level security;
revoke all on private.group_invites, private.group_join_requests, private.group_removals
  from public, anon, authenticated, service_role;

-- The link --------------------------------------------------------------------

create function private.invite_line(p_invite private.group_invites) returns jsonb
language sql stable set search_path = ''
as $$
  select jsonb_build_object(
    'code', p_invite.code, 'expires_at', p_invite.expires_at,
    'max_uses', p_invite.max_uses, 'uses', p_invite.uses, 'approval', p_invite.approval
  );
$$;

create function private.is_good(p_invite private.group_invites) returns boolean
language sql stable set search_path = ''
as $$
  select p_invite.code is not null
    and (p_invite.expires_at is null or p_invite.expires_at > now())
    and (p_invite.max_uses is null or p_invite.uses < p_invite.max_uses);
$$;

create function private.only_group_admin(p_conversation_id uuid) returns void
language plpgsql stable security definer set search_path = ''
as $$
begin
  perform private.me();
  if not exists (select 1 from public.conversations
                 where id = p_conversation_id and is_group and private.is_member(id)) then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  if not private.is_group_admin(p_conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
end;
$$;

-- For those who may add people; null when there is none that is good.
create function private.group_invite(p_conversation_id uuid) returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_invite private.group_invites;
begin
  if not exists (
    select 1 from public.conversations c
    where c.id = p_conversation_id and c.is_group and private.is_member(c.id)
      and (c.members_add or private.is_group_admin(c.id))
  ) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  select * into v_invite from private.group_invites where conversation_id = p_conversation_id;
  return case when private.is_good(v_invite) then private.invite_line(v_invite) end;
end;
$$;

-- The link before it stops working. Null: no end.
create function private.make_group_invite(
  p_conversation_id uuid, p_hours integer, p_max_uses integer, p_approval boolean
) returns jsonb
language plpgsql security definer set search_path = ''
as $$
declare
  v_invite private.group_invites;
begin
  perform private.only_group_admin(p_conversation_id);
  if p_hours not between 1 and 8760 then
    raise exception 'no such time' using errcode = '23514';
  end if;
  insert into private.group_invites as i (conversation_id, code, expires_at, max_uses, approval)
    values (
      p_conversation_id,
      -- 128 random bits, in letters an address may hold.
      translate(rtrim(encode(extensions.gen_random_bytes(16), 'base64'), '='), '+/', '-_'),
      now() + make_interval(hours => p_hours), p_max_uses, coalesce(p_approval, false)
    )
    on conflict (conversation_id) do update set code = excluded.code, expires_at = excluded.expires_at,
      max_uses = excluded.max_uses, uses = 0, approval = excluded.approval
    returning * into v_invite;
  return private.invite_line(v_invite);
end;
$$;

create function private.revoke_group_invite(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.only_group_admin(p_conversation_id);
  delete from private.group_invites where conversation_id = p_conversation_id;
end;
$$;

-- Joining ----------------------------------------------------------------------

-- What a group is, to somebody who has its link.
create function private.see_group_invite(p_code text) returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_invite private.group_invites;
  v_in boolean;
begin
  select * into v_invite from private.group_invites where code = p_code;
  v_in := private.is_member(v_invite.conversation_id);
  if v_invite.code is null or not (v_in or private.is_good(v_invite)) then
    raise exception 'link not good' using errcode = 'CW015';
  end if;
  return (
    select jsonb_build_object(
      'conversation_id', c.id, 'title', c.title, 'description', c.description,
      'avatar_path', c.avatar_path,
      'member_count', (select count(*) from public.conversation_members m where m.conversation_id = c.id),
      'joined', v_in,
      'approval', v_invite.approval or exists (
        select 1 from private.group_removals r where r.conversation_id = c.id and r.user_id = v_me
      ),
      'requested', exists (
        select 1 from private.group_join_requests r where r.conversation_id = c.id and r.user_id = v_me
      )
    ) from public.conversations c where c.id = v_invite.conversation_id
  );
end;
$$;

-- Lets somebody in who has a right to it. The group is locked by the caller.
create function private.let_in(p_conversation_id uuid, p_user_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_last bigint;
begin
  if (select count(*) from public.conversation_members
      where conversation_id = p_conversation_id) >= 200 then
    raise exception 'group full' using errcode = 'CW004';
  end if;
  select coalesce(max(seq), 0) into v_last from public.messages
    where conversation_id = p_conversation_id;
  insert into public.conversation_members (conversation_id, user_id, joined_seq, last_read_seq)
    values (p_conversation_id, p_user_id, v_last, v_last) on conflict do nothing;
  delete from private.group_join_requests
    where conversation_id = p_conversation_id and user_id = p_user_id;
  delete from private.group_removals
    where conversation_id = p_conversation_id and user_id = p_user_id;
end;
$$;

create function private.bump_admins(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.bump(array(
    select user_id from public.conversation_members
    where conversation_id = p_conversation_id and (is_owner or is_admin)
  ));
end;
$$;

-- Answers the group, and whether the caller is in it now or has to wait.
create function private.join_group(p_code text) returns jsonb
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_group uuid;
  v_invite private.group_invites;
begin
  select conversation_id into v_group from private.group_invites where code = p_code;
  -- The group first, as everywhere: two who join count one after the other.
  perform 1 from public.conversations where id = v_group for update;
  select * into v_invite from private.group_invites where code = p_code for update;
  if v_invite.code is not null and private.is_member(v_invite.conversation_id) then
    return jsonb_build_object('conversation_id', v_invite.conversation_id, 'joined', true);
  end if;
  if not private.is_good(v_invite) then
    raise exception 'link not good' using errcode = 'CW015';
  end if;
  if v_invite.approval or exists (
    select 1 from private.group_removals
    where conversation_id = v_invite.conversation_id and user_id = v_me
  ) then
    if (select count(*) from private.group_join_requests
        where conversation_id = v_invite.conversation_id) >= 200 then
      raise exception 'too many requests' using errcode = 'CW004';
    end if;
    insert into private.group_join_requests (conversation_id, user_id)
      values (v_invite.conversation_id, v_me) on conflict do nothing;
    if found then
      perform private.bump_admins(v_invite.conversation_id);
    end if;
    return jsonb_build_object('conversation_id', v_invite.conversation_id, 'joined', false);
  end if;
  perform private.let_in(v_invite.conversation_id, v_me);
  update private.group_invites set uses = uses + 1
    where conversation_id = v_invite.conversation_id;
  perform private.log_event(v_invite.conversation_id, 'đã vào nhóm bằng link mời');
  return jsonb_build_object('conversation_id', v_invite.conversation_id, 'joined', true);
end;
$$;

create function private.join_requests(p_conversation_id uuid) returns jsonb
language plpgsql stable security definer set search_path = ''
as $$
begin
  perform private.only_group_admin(p_conversation_id);
  return coalesce((
    select jsonb_agg(jsonb_build_object(
      'id', p.id, 'username', p.username, 'display_name', p.display_name, 'avatar_path', p.avatar_path
    ) order by r.created_at)
    from private.group_join_requests r join public.profiles p on p.id = r.user_id
    where r.conversation_id = p_conversation_id
  ), '[]');
end;
$$;

create function private.answer_join_request(p_conversation_id uuid, p_user_id uuid, p_accept boolean)
returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.only_group_admin(p_conversation_id);
  perform 1 from public.conversations where id = p_conversation_id for update;
  -- Another admin may have answered.
  delete from private.group_join_requests
    where conversation_id = p_conversation_id and user_id = p_user_id;
  if not found then
    return;
  end if;
  if p_accept and not exists (
    select 1 from public.conversation_members
    where conversation_id = p_conversation_id and user_id = p_user_id
  ) then
    perform private.let_in(p_conversation_id, p_user_id);
    update private.group_invites set uses = uses + 1 where conversation_id = p_conversation_id;
    perform private.log_event(p_conversation_id, 'đã duyệt '
      || (select display_name from public.profiles where id = p_user_id) || ' vào nhóm');
  end if;
  perform private.bump_admins(p_conversation_id);
end;
$$;

-- How many wait for the caller to let them in.
create function private.join_request_count(p_conversation_id uuid) returns bigint
language sql stable security definer set search_path = ''
as $$
  select case when private.is_group_admin(p_conversation_id) then (
    select count(*) from private.group_join_requests where conversation_id = p_conversation_id
  ) else 0 end;
$$;

-- As before, and remembers who was taken out.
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
  if p_user_id <> v_me then
    insert into private.group_removals (conversation_id, user_id)
      values (p_conversation_id, p_user_id) on conflict do nothing;
  end if;
end;
$$;

-- For the API -------------------------------------------------------------------

create function public.group_invite(p_conversation_id uuid) returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.group_invite(p_conversation_id) $$;
create function public.make_group_invite(p_conversation_id uuid, p_hours integer, p_max_uses integer, p_approval boolean) returns jsonb
language sql security invoker set search_path = ''
as $$ select private.make_group_invite(p_conversation_id, p_hours, p_max_uses, p_approval) $$;
create function public.revoke_group_invite(p_conversation_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.revoke_group_invite(p_conversation_id) $$;
create function public.see_group_invite(p_code text) returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.see_group_invite(p_code) $$;
create function public.join_group(p_code text) returns jsonb
language sql security invoker set search_path = ''
as $$ select private.join_group(p_code) $$;
create function public.join_requests(p_conversation_id uuid) returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.join_requests(p_conversation_id) $$;
create function public.answer_join_request(p_conversation_id uuid, p_user_id uuid, p_accept boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.answer_join_request(p_conversation_id, p_user_id, p_accept) $$;

-- As before, with how many ask to be let in.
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
  mentioned boolean, theme text, join_requests bigint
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
         c.theme, private.join_request_count(c.id)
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
  private.invite_line(private.group_invites), private.is_good(private.group_invites),
  private.only_group_admin(uuid), private.let_in(uuid, uuid), private.bump_admins(uuid),
  private.join_request_count(uuid),
  private.group_invite(uuid),
  private.make_group_invite(uuid, integer, integer, boolean),
  private.revoke_group_invite(uuid),
  private.see_group_invite(text),
  private.join_group(text),
  private.join_requests(uuid),
  private.answer_join_request(uuid, uuid, boolean),
  public.group_invite(uuid),
  public.make_group_invite(uuid, integer, integer, boolean),
  public.revoke_group_invite(uuid),
  public.see_group_invite(text),
  public.join_group(text),
  public.join_requests(uuid),
  public.answer_join_request(uuid, uuid, boolean),
  public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.join_request_count(uuid),
  private.group_invite(uuid),
  private.make_group_invite(uuid, integer, integer, boolean),
  private.revoke_group_invite(uuid),
  private.see_group_invite(text),
  private.join_group(text),
  private.join_requests(uuid),
  private.answer_join_request(uuid, uuid, boolean),
  public.group_invite(uuid),
  public.make_group_invite(uuid, integer, integer, boolean),
  public.revoke_group_invite(uuid),
  public.see_group_invite(text),
  public.join_group(text),
  public.join_requests(uuid),
  public.answer_join_request(uuid, uuid, boolean),
  public.list_conversations()
  to authenticated;
