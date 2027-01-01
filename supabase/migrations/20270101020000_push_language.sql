-- Notifications in the language of the device: the server words those that show
-- while the app does not run. One with an older app gets Vietnamese, as before.

alter table private.push_devices
  add column language text not null default 'vi' check (language in ('vi', 'en'));

-- As before, with `language`. One the server has no words for is taken as
-- Vietnamese.
drop function public.register_device(text, boolean, boolean, boolean);
drop function private.register_device(text, boolean, boolean, boolean);
create function private.register_device(
  p_token text, p_rings boolean, p_shows boolean, p_hides boolean, p_language text
) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_session uuid := private.my_session();
begin
  if v_session is null then
    raise exception 'the session has ended' using errcode = '42501';
  end if;
  insert into private.push_devices (token, user_id, session_id, rings, shows, hides, language)
    values (
      p_token, v_me, v_session, coalesce(p_rings, false), coalesce(p_shows, false), coalesce(p_hides, false),
      case when p_language = 'en' then 'en' else 'vi' end
    )
    on conflict (token) do update
      set user_id = excluded.user_id, session_id = excluded.session_id, rings = excluded.rings,
          shows = excluded.shows, hides = excluded.hides, language = excluded.language, updated_at = now();
  delete from private.push_devices where token in (
    select token from private.push_devices
    where user_id = v_me order by updated_at desc, token = p_token desc offset 10
  );
end;
$$;
create function public.register_device(
  p_token text, p_rings boolean default false, p_shows boolean default false, p_hides boolean default false,
  p_language text default 'vi'
) returns void
language sql security invoker set search_path = ''
as $$ select private.register_device(p_token, p_rings, p_shows, p_hides, p_language) $$;

-- A message in one line, where its words are the database's and not its
-- writer's. The app has the same in `src/language/server.rs`.
create function private.worded(p_line text, p_language text) returns text
language sql immutable set search_path = ''
as $$
  select case
    when p_language <> 'en' then p_line
    when p_line = '📷 Ảnh' then '📷 Photo'
    when p_line = '🎤 Tin thoại' then '🎤 Voice message'
    when p_line = '🎬 Video tròn' then '🎬 Round video'
    when p_line ~ '^(🎥 Cuộc gọi video|📞 Cuộc gọi thoại)( nhóm)?( nhỡ| bị từ chối| · [0-9:]+)?$' then
      case when p_line like '🎥%' then '🎥 ' else '📞 ' end
      || case when p_line ~ '(video|thoại) nhóm' then 'Group ' else '' end
      || case when p_line like '🎥%' then case when p_line ~ ' nhóm' then 'video call' else 'Video call' end
              else case when p_line ~ ' nhóm' then 'voice call' else 'Voice call' end end
      || case when p_line like '% nhỡ' then ', missed'
              when p_line like '% bị từ chối' then ', declined'
              else coalesce(substring(p_line from ' · [0-9:]+$'), '') end
    else p_line
  end
$$;

-- The four below: as before, in the language of each device.
create or replace function private.push_targets(p_message_id uuid)
returns table (
  token text, conversation_id uuid, title text, body text, user_id uuid, shows boolean, hides boolean
)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         case when m.reminder then case when d.language = 'en' then '⏰ Reminder' else '⏰ Nhắc hẹn' end
              when h.yes then 'Wave'
              else coalesce(c.title, n.name, p.display_name) end,
         case when h.yes and m.reminder then case when d.language = 'en' then 'It is the time you chose' else 'Đến giờ bạn đã hẹn' end
              when h.yes then case when d.language = 'en' then 'You have a new message' else 'Bạn có tin nhắn mới' end
              else case when r.user_id = any (m.mentions) then coalesce(n.name, p.display_name) || case when d.language = 'en' then ' mentioned you: ' else ' đã nhắc đến bạn: ' end
                        when c.is_group then coalesce(n.name, p.display_name) || ': '
                        else '' end
                || left(private.worded(private.line(private.unseal(m.sealed), m.attachment, m.poll), d.language), 300) end,
         d.user_id, d.shows, h.yes
  from public.messages m
  join public.conversations c on c.id = m.conversation_id
  join public.profiles p on p.id = m.sender_id
  join public.conversation_members r
    on r.conversation_id = c.id and (r.user_id <> m.sender_id or m.reminder)
      and m.seq > r.joined_seq and m.seq > r.last_read_seq
  join private.push_devices d on d.user_id = r.user_id
  cross join lateral (
    select d.hides or c.secret_keys is not null or private.is_hidden(r.user_id, c.id) as yes
  ) h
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

create or replace function private.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text, user_id uuid, rings boolean)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.conversation_id,
         case when private.is_hidden(c.callee_id, c.conversation_id) then 'Wave' else p.display_name end,
         case when c.video then case when d.language = 'en' then '🎥 Incoming video call' else '🎥 Đang gọi video cho bạn' end
              else case when d.language = 'en' then '📞 Incoming call' else '📞 Đang gọi cho bạn' end end,
         d.user_id, d.rings
  from private.calls c
  join public.profiles p on p.id = c.caller_id
  join private.push_devices d on d.user_id = c.callee_id
  where c.id = p_call_id and c.state = 'ringing' and private.is_live(c)
    and not private.is_quiet(c.callee_id, c.conversation_id)
  union all
  select d.token, c.conversation_id,
         case when h.yes then 'Wave' else g.title end,
         case when h.yes and c.video then case when d.language = 'en' then '🎥 Group video call' else '🎥 Đang gọi video nhóm' end
              when h.yes then case when d.language = 'en' then '📞 Group call' else '📞 Đang gọi nhóm' end
              when c.video then '🎥 ' || p.display_name || case when d.language = 'en' then ' is starting a group video call' else ' đang gọi video nhóm' end
              else '📞 ' || p.display_name || case when d.language = 'en' then ' is starting a group call' else ' đang gọi nhóm' end end,
         d.user_id, d.rings
  from private.group_calls c
  join public.conversations g on g.id = c.conversation_id
  join public.profiles p on p.id = c.starter_id
  join public.conversation_members m on m.conversation_id = c.conversation_id
  join private.push_devices d on d.user_id = m.user_id
  cross join lateral (select private.is_hidden(m.user_id, c.conversation_id) as yes) h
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

create or replace function private.request_push_targets(p_asker_id uuid, p_user_id uuid)
returns table (token text, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token,
         case when d.hides then 'Wave' else case when d.language = 'en' then 'Friend request' else 'Lời mời kết bạn' end end,
         case when d.hides then case when d.language = 'en' then 'You have a new friend request' else 'Bạn có lời mời kết bạn mới' end
              else coalesce(n.name, p.display_name) || case when d.language = 'en' then ' wants to be your friend' else ' muốn kết bạn với bạn' end end
  from public.friendships f
  join public.profiles p on p.id = p_asker_id
  join private.push_devices d on d.user_id = p_user_id
  left join public.nicknames n on n.user_id = p_user_id and n.other_id = p_asker_id
  where f.low_id = least(p_asker_id, p_user_id) and f.high_id = greatest(p_asker_id, p_user_id)
    and f.requested_by = p_asker_id and not f.accepted
    and not private.is_quiet(p_user_id, null);
$$;

create or replace function private.snap_reaction_push_targets(p_snap_id uuid, p_user_id uuid)
returns table (token text, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token,
         case when d.hides then 'Wave' else coalesce(n.name, r.display_name) end,
         case when d.hides then case when d.language = 'en' then 'Somebody reacted to your quick picture' else 'Có người thả cảm xúc vào ảnh nhanh của bạn' end
              when d.language = 'en' then 'Reacted ' || p.reaction || ' to your quick picture'
                || case others.count when 0 then '' when 1 then ', with 1 other' else ', with ' || others.count || ' others' end
              else 'Đã thả ' || p.reaction || ' vào ảnh nhanh của bạn'
                || case when others.count > 0 then ', cùng ' || others.count || ' người khác' else '' end end
  from private.snap_people p
  join private.snaps s on s.id = p.snap_id
  join public.profiles r on r.id = p.user_id
  join private.push_devices d on d.user_id = s.author_id
  left join public.nicknames n on n.user_id = s.author_id and n.other_id = p.user_id
  cross join lateral (
    select count(*) as count from private.snap_people o
    where o.snap_id = s.id and o.user_id <> p.user_id and o.reaction is not null
  ) others
  where p.snap_id = p_snap_id and p.user_id = p_user_id and p.reaction is not null
    and private.are_friends(s.author_id, p.user_id)
    and not private.is_quiet(s.author_id, null);
$$;

revoke all on function
  private.register_device(text, boolean, boolean, boolean, text),
  public.register_device(text, boolean, boolean, boolean, text),
  private.worded(text, text)
from public, anon, authenticated, service_role;
grant execute on function
  private.register_device(text, boolean, boolean, boolean, text),
  public.register_device(text, boolean, boolean, boolean, text)
to authenticated;
