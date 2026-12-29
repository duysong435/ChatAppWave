-- The app is called Wave: what a notification without its content is titled.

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
      select 1 from public.blocks b
      where b.blocker_id = r.user_id and b.blocked_id = m.sender_id
    )
    and not private.is_quiet(
      r.user_id, case when m.reminder or r.user_id = any (m.mentions) then null else c.id end
    );
$$;
