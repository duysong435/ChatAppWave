-- Chats hidden behind a PIN, which is the same on all of the user's devices.
-- The app leaves them out of its lists; the server leaves their names and words
-- out of notifications. Whoever holds the user's session can still read them:
-- this keeps out who holds the unlocked phone.
--
-- Errors the app explains: CW029 too many wrong PINs, CW030 no PIN yet.

create table private.hidden_pins (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  hash text not null,
  -- Wrong ones in a row, and when the last one was.
  wrong integer not null default 0,
  wrong_at timestamptz
);

create table private.hidden_chats (
  conversation_id uuid not null,
  user_id uuid not null,
  primary key (conversation_id, user_id),
  foreign key (conversation_id, user_id)
    references public.conversation_members (conversation_id, user_id) on delete cascade
);
create index hidden_chats_user_idx on private.hidden_chats (user_id);

alter table private.hidden_pins enable row level security;
alter table private.hidden_chats enable row level security;
revoke all on private.hidden_pins, private.hidden_chats from public, anon, authenticated, service_role;

create function private.is_hidden(p_user_id uuid, p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.hidden_chats
    where user_id = p_user_id and conversation_id = p_conversation_id
  );
$$;

create function private.my_hidden_chats() returns jsonb
language sql stable security definer set search_path = ''
as $$
  select jsonb_build_object(
    'pin', exists (select 1 from private.hidden_pins where user_id = auth.uid()),
    'chats', coalesce((
      select jsonb_agg(conversation_id) from private.hidden_chats where user_id = auth.uid()
    ), '[]'::jsonb)
  );
$$;

-- Whether this is the PIN. After five wrong ones in a row each takes ten
-- minutes of waiting. Without a PIN nothing is right.
create function private.open_hidden(p_pin text) returns boolean
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_known private.hidden_pins;
begin
  select * into v_known from private.hidden_pins where user_id = v_me for update;
  if not found then
    raise exception 'no PIN' using errcode = 'CW030';
  end if;
  if v_known.wrong >= 5 and v_known.wrong_at > now() - interval '10 minutes' then
    raise exception 'too many wrong PINs' using errcode = 'CW029';
  end if;
  if extensions.crypt(p_pin, v_known.hash) = v_known.hash then
    update private.hidden_pins set wrong = 0, wrong_at = null where user_id = v_me and wrong > 0;
    return true;
  end if;
  update private.hidden_pins set wrong = wrong + 1, wrong_at = now() where user_id = v_me;
  return false;
end;
$$;

-- Sets the first PIN. To replace one, the caller must have proven a moment ago
-- who they are, with the password or Google.
create function private.set_hidden_pin(p_pin text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if p_pin is null or p_pin !~ '^[0-9]{6}$' then
    raise exception 'a PIN has six digits' using errcode = '23514';
  end if;
  if exists (select 1 from private.hidden_pins where user_id = v_me) and not exists (
    select 1 from jsonb_array_elements(coalesce(auth.jwt() -> 'amr', '[]'::jsonb)) a
    where a ->> 'method' in ('password', 'oauth')
      and (a ->> 'timestamp')::bigint > extract(epoch from now()) - 600
  ) then
    raise exception 'enter the password again' using errcode = 'CW007';
  end if;
  insert into private.hidden_pins (user_id, hash)
    values (v_me, extensions.crypt(p_pin, extensions.gen_salt('bf', 8)))
    on conflict (user_id) do update set hash = excluded.hash, wrong = 0, wrong_at = null;
  perform private.bump(array[v_me]);
end;
$$;

create function private.hide_chat(p_conversation_id uuid, p_hidden boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.is_member(p_conversation_id) then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  if not p_hidden then
    delete from private.hidden_chats where conversation_id = p_conversation_id and user_id = v_me;
  elsif not exists (select 1 from private.hidden_pins where user_id = v_me) then
    raise exception 'no PIN' using errcode = 'CW030';
  else
    insert into private.hidden_chats (conversation_id, user_id)
      values (p_conversation_id, v_me) on conflict do nothing;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

-- Notifications --------------------------------------------------------------

-- As before, but a hidden chat shows as on a device that hides what is said.
create or replace function private.push_targets(p_message_id uuid)
returns table (
  token text, conversation_id uuid, title text, body text, user_id uuid, shows boolean, hides boolean
)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         case when m.reminder then '⏰ Nhắc hẹn'
              when h.yes then 'Wave'
              else coalesce(c.title, n.name, p.display_name) end,
         case when h.yes then case when m.reminder then 'Đến giờ bạn đã hẹn' else 'Bạn có tin nhắn mới' end
              else case when r.user_id = any (m.mentions) then coalesce(n.name, p.display_name) || ' đã nhắc đến bạn: '
                        when c.is_group then coalesce(n.name, p.display_name) || ': '
                        else '' end
                || left(private.line(private.unseal(m.sealed), m.attachment, m.poll), 300) end,
         d.user_id, d.shows, h.yes
  from public.messages m
  join public.conversations c on c.id = m.conversation_id
  join public.profiles p on p.id = m.sender_id
  join public.conversation_members r
    on r.conversation_id = c.id and (r.user_id <> m.sender_id or m.reminder)
      and m.seq > r.joined_seq and m.seq > r.last_read_seq
  join private.push_devices d on d.user_id = r.user_id
  cross join lateral (
    select d.hides or private.is_hidden(r.user_id, c.id) as yes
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

-- As before, but without the names of a hidden chat.
create or replace function private.call_push_targets(p_call_id uuid)
returns table (token text, conversation_id uuid, title text, body text, user_id uuid, rings boolean)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.conversation_id,
         case when private.is_hidden(c.callee_id, c.conversation_id) then 'Wave' else p.display_name end,
         case when c.video then '🎥 Đang gọi video cho bạn' else '📞 Đang gọi cho bạn' end,
         d.user_id, d.rings
  from private.calls c
  join public.profiles p on p.id = c.caller_id
  join private.push_devices d on d.user_id = c.callee_id
  where c.id = p_call_id and c.state = 'ringing' and private.is_live(c)
    and not private.is_quiet(c.callee_id, c.conversation_id)
  union all
  select d.token, c.conversation_id,
         case when h.yes then 'Wave' else g.title end,
         case when h.yes then case when c.video then '🎥 Đang gọi video nhóm' else '📞 Đang gọi nhóm' end
              when c.video then '🎥 ' || p.display_name || ' đang gọi video nhóm'
              else '📞 ' || p.display_name || ' đang gọi nhóm' end,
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

-- The API --------------------------------------------------------------------

create function public.my_hidden_chats() returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.my_hidden_chats() $$;

create function public.open_hidden(p_pin text) returns boolean
language sql security invoker set search_path = ''
as $$ select private.open_hidden(p_pin) $$;

create function public.set_hidden_pin(p_pin text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_hidden_pin(p_pin) $$;

create function public.hide_chat(p_conversation_id uuid, p_hidden boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.hide_chat(p_conversation_id, p_hidden) $$;

revoke all on function
  private.is_hidden(uuid, uuid), private.my_hidden_chats(), private.open_hidden(text),
  private.set_hidden_pin(text), private.hide_chat(uuid, boolean),
  public.my_hidden_chats(), public.open_hidden(text), public.set_hidden_pin(text),
  public.hide_chat(uuid, boolean)
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_hidden_chats(), private.open_hidden(text), private.set_hidden_pin(text),
  private.hide_chat(uuid, boolean),
  public.my_hidden_chats(), public.open_hidden(text), public.set_hidden_pin(text),
  public.hide_chat(uuid, boolean)
  to authenticated;
