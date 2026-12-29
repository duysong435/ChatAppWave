-- Notifications of messages that a device shows by itself: with an answer and
-- "read" on them, without the app running. And notifications that do not say
-- who writes or what. Both are the device's; one with an older app gets what
-- it got.

alter table private.push_devices
  add column shows boolean not null default false,
  add column hides boolean not null default false;

-- As before, with `shows` and `hides`.
drop function public.register_device(text, boolean);
drop function private.register_device(text, boolean);
create function private.register_device(p_token text, p_rings boolean, p_shows boolean, p_hides boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_session uuid := private.my_session();
begin
  if v_session is null then
    raise exception 'the session has ended' using errcode = '42501';
  end if;
  insert into private.push_devices (token, user_id, session_id, rings, shows, hides)
    values (p_token, v_me, v_session, coalesce(p_rings, false), coalesce(p_shows, false), coalesce(p_hides, false))
    on conflict (token) do update
      set user_id = excluded.user_id, session_id = excluded.session_id, rings = excluded.rings,
          shows = excluded.shows, hides = excluded.hides, updated_at = now();
  delete from private.push_devices where token in (
    select token from private.push_devices
    where user_id = v_me order by updated_at desc, token = p_token desc offset 10
  );
end;
$$;
create function public.register_device(
  p_token text, p_rings boolean default false, p_shows boolean default false, p_hides boolean default false
) returns void
language sql security invoker set search_path = ''
as $$ select private.register_device(p_token, p_rings, p_shows, p_hides) $$;

-- As before, and whose device it is and what it does by itself.
drop function public.push_targets(uuid);
drop function private.push_targets(uuid);
create function private.push_targets(p_message_id uuid)
returns table (
  token text, conversation_id uuid, title text, body text, user_id uuid, shows boolean, hides boolean
)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         case when m.reminder then '⏰ Nhắc hẹn'
              when d.hides then 'ChatWave'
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
create function public.push_targets(p_message_id uuid)
returns table (
  token text, conversation_id uuid, title text, body text, user_id uuid, shows boolean, hides boolean
)
language sql stable security invoker set search_path = ''
as $$ select * from private.push_targets(p_message_id) $$;

-- Answers a message from its notification, or only says that it is read. For
-- the Edge Function `push`, which knows whom it told of the message. Not long
-- after, and not once they are signed out everywhere: a notification must not
-- be a key for ever. The message's id comes from the device, so that a retried
-- answer is not sent twice.
create function private.answer_pushed_message(p_message_id uuid, p_user_id uuid, p_id uuid, p_body text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_message public.messages;
begin
  perform set_config('request.jwt.claims',
    jsonb_build_object('sub', p_user_id, 'role', 'authenticated')::text, true);
  select * into v_message from public.messages m
    where m.id = p_message_id and m.created_at > now() - interval '7 days'
      and private.can_read(m.conversation_id, m.seq);
  if not found or not exists (select 1 from private.push_devices where user_id = p_user_id) then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
  if p_body is not null then
    if not private.can_send(v_message.conversation_id) then
      raise exception 'not allowed' using errcode = '42501';
    end if;
    insert into public.messages (id, conversation_id, sender_id, body)
      values (p_id, v_message.conversation_id, p_user_id, p_body)
      on conflict (id) do nothing;
  end if;
  perform private.mark_read(v_message.conversation_id, v_message.seq);
end;
$$;
create function public.answer_pushed_message(p_message_id uuid, p_user_id uuid, p_id uuid, p_body text) returns void
language sql security invoker set search_path = ''
as $$ select private.answer_pushed_message(p_message_id, p_user_id, p_id, p_body) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.register_device(text, boolean, boolean, boolean), public.register_device(text, boolean, boolean, boolean),
  private.push_targets(uuid), public.push_targets(uuid),
  private.answer_pushed_message(uuid, uuid, uuid, text), public.answer_pushed_message(uuid, uuid, uuid, text)
  from public, anon, authenticated, service_role;
grant execute on function
  private.register_device(text, boolean, boolean, boolean), public.register_device(text, boolean, boolean, boolean)
  to authenticated;
grant execute on function
  private.push_targets(uuid), public.push_targets(uuid),
  private.answer_pushed_message(uuid, uuid, uuid, text), public.answer_pushed_message(uuid, uuid, uuid, text)
  to service_role;
