-- The colors of a conversation, which everyone in it sees. The app knows what
-- each name looks like; null: the app's own.

alter table public.conversations add column theme text
  check (theme in ('ocean', 'lavender', 'rose', 'sunset', 'forest', 'coffee', 'graphite'));

-- In a group: those who may change its name and picture.
create function private.set_theme(p_conversation_id uuid, p_theme text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_group boolean;
begin
  perform private.me();
  if not private.can_take_part(p_conversation_id) then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  select is_group into v_group from public.conversations where id = p_conversation_id for update;
  if v_group and not private.can_edit_group(p_conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  update public.conversations set theme = p_theme
    where id = p_conversation_id and theme is distinct from p_theme;
  if found then
    perform private.log_event(p_conversation_id, case p_theme
      when 'ocean' then 'đã đổi chủ đề thành Đại dương'
      when 'lavender' then 'đã đổi chủ đề thành Oải hương'
      when 'rose' then 'đã đổi chủ đề thành Hoa hồng'
      when 'sunset' then 'đã đổi chủ đề thành Hoàng hôn'
      when 'forest' then 'đã đổi chủ đề thành Rừng xanh'
      when 'coffee' then 'đã đổi chủ đề thành Cà phê'
      when 'graphite' then 'đã đổi chủ đề thành Than chì'
      else 'đã bỏ chủ đề' end);
    perform private.bump_members(p_conversation_id);
  end if;
end;
$$;

create function public.set_theme(p_conversation_id uuid, p_theme text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_theme(p_conversation_id, p_theme) $$;

-- As before, with the theme.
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
  mentioned boolean, theme text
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
         c.theme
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
  private.set_theme(uuid, text), public.set_theme(uuid, text), public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.set_theme(uuid, text), public.set_theme(uuid, text), public.list_conversations()
  to authenticated;
