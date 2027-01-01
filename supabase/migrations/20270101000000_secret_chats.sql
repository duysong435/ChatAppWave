-- Secret chats: between two friends, with messages and files that only their
-- devices can open. Each has a key pair, whose private half never comes here
-- (`src/secret.rs`); a secret chat is bound to the two public keys it began
-- with. What is stored of a message is "wave1:" and bytes without a meaning to
-- the server, in the place of its text. Who writes to whom, when and how much is
-- still known here.
--
-- What needs the words on the server is refused in them: search, messages for
-- later, polls, stickers, reactions, pins, stars. Apps from before them do not
-- see them at all.
--
-- Errors the app explains: CW042 the other one has no key yet, CW043 not a
-- friend, CW044 the account has another key than this device, CW045 not
-- encrypted, or not for a secret chat.

-- The public halves. They go to others only with a chat they are in.
create table private.secret_keys (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  public_key text not null check (public_key ~ '^[A-Za-z0-9+/]{43}=$'),
  created_at timestamptz not null default now()
);
alter table private.secret_keys enable row level security;
revoke all on private.secret_keys from public, anon, authenticated, service_role;

-- {"<user>": "<public key>"} of both, in a secret chat; they never change.
alter table public.conversations add column secret_keys jsonb
  check (secret_keys is null or (jsonb_typeof(secret_keys) = 'object' and not is_group));

create function private.is_secret(p_conversation_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.conversations where id = p_conversation_id and secret_keys is not null
  );
$$;

create function private.my_secret_key() returns text
language sql stable security definer set search_path = ''
as $$ select public_key from private.secret_keys where user_id = private.me() $$;

-- `p_old`: the one it takes the place of, as far as the app knows; null: none.
-- Chats that began with the old one keep it.
create function private.set_secret_key(p_key text, p_old text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if p_key is null or p_key !~ '^[A-Za-z0-9+/]{43}=$' then
    raise exception 'not a key' using errcode = '22023';
  end if;
  -- One device at a time.
  perform 1 from public.profiles where id = v_me for update;
  if (select public_key from private.secret_keys where user_id = v_me) is distinct from p_old then
    raise exception 'another key' using errcode = 'CW044';
  end if;
  insert into private.secret_keys (user_id, public_key) values (v_me, p_key)
    on conflict (user_id) do update set public_key = excluded.public_key, created_at = now();
end;
$$;

-- The secret chat of the caller and a friend under the keys both have now.
-- `p_key`: the one on the caller's device.
create function private.start_secret_chat(p_user_id uuid, p_key text) returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_mine text := (select public_key from private.secret_keys where user_id = v_me);
  v_theirs text := (select public_key from private.secret_keys where user_id = p_user_id);
  v_keys jsonb;
  v_key text;
  v_id uuid;
begin
  if p_user_id is null or p_user_id = v_me or not private.are_friends(v_me, p_user_id) then
    raise exception 'only with friends' using errcode = 'CW043';
  end if;
  if v_mine is null or v_mine is distinct from p_key then
    raise exception 'another key' using errcode = 'CW044';
  end if;
  if v_theirs is null then
    raise exception 'no key yet' using errcode = 'CW042';
  end if;
  v_keys := jsonb_build_object(v_me::text, v_mine, p_user_id::text, v_theirs);
  -- Another one than their ordinary chat, and than one under other keys.
  v_key := 'secret:' || least(v_me, p_user_id)::text || ':' || greatest(v_me, p_user_id)::text
    || ':' || md5(v_keys::text);
  insert into public.conversations (is_group, direct_key, secret_keys) values (false, v_key, v_keys)
    on conflict (direct_key) do nothing
    returning id into v_id;
  if v_id is null then
    select id into strict v_id from public.conversations where direct_key = v_key;
  end if;
  insert into public.conversation_members (conversation_id, user_id)
    values (v_id, v_me), (v_id, p_user_id)
    on conflict do nothing;
  return v_id;
end;
$$;

-- Messages -------------------------------------------------------------------

-- As before, and in a secret chat only what is encrypted.
create or replace function private.seal_message() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_lines text[];
  v_quiz boolean;
  v_answer integer;
  v_secret boolean;
begin
  if new.deleted_at is not null then
    new.sealed := null;
    new.poll := null;
    new.votes := '{}';
    new.mentions := '{}';
    delete from private.hidden_votes where message_id = new.id;
    delete from private.quiz_answers where message_id = new.id;
    return new;
  end if;
  if tg_op = 'INSERT' and new.poll is not null then
    v_lines := string_to_array(new.body, E'\n');
    if new.attachment is not null or coalesce(cardinality(v_lines), 0) not between 3 and 11
      or exists (select 1 from unnest(v_lines) l where l !~ '\S' or char_length(l) > 300) then
      raise exception 'not a poll' using errcode = '23514';
    end if;
    v_quiz := coalesce(new.poll -> 'quiz' = 'true'::jsonb, false);
    if v_quiz then
      v_answer := case when jsonb_typeof(new.poll -> 'answer') = 'number' then (new.poll ->> 'answer')::numeric::integer end;
      if v_answer is null or v_answer not between 0 and cardinality(v_lines) - 2 then
        raise exception 'no right option' using errcode = '23514';
      end if;
      -- There already when a message is sent twice.
      insert into private.quiz_answers values (new.id, v_answer) on conflict (message_id) do nothing;
    end if;
    new.poll := jsonb_build_object(
      'multiple', not v_quiz and coalesce(new.poll -> 'multiple' = 'true'::jsonb, false),
      'options', cardinality(v_lines) - 1, 'closed', false,
      'hidden', coalesce(new.poll -> 'hidden' = 'true'::jsonb, false), 'quiz', v_quiz,
      'until', case when jsonb_typeof(new.poll -> 'until') = 'number' then least(
        (new.poll ->> 'until')::numeric, extract(epoch from now() + interval '1 year')
      )::bigint end
    );
  end if;
  v_secret := not new.is_event and private.is_secret(new.conversation_id);
  -- Whatever app it comes from: nothing that can be read here is taken.
  if v_secret and (tg_op = 'INSERT' or new.body <> '') and not (
    new.body ~ '^wave1:[A-Za-z0-9_-]+$' and char_length(new.body) between 100 and 48000
    and new.poll is null and new.sticker is null and new.mentions = '{}' and new.reply_to is null
    and not new.forwarded and not new.once
    and (new.attachment is null or new.attachment = jsonb_build_object(
      'kind', 'file', 'name', 'secret', 'mime', 'application/octet-stream',
      'path', new.attachment -> 'path', 'size', new.attachment -> 'size'
    ))
  ) then
    raise exception 'not encrypted' using errcode = 'CW045';
  end if;
  if new.body <> '' then
    if (char_length(new.body) > 4000 and not v_secret) or (new.attachment is null and new.body !~ '\S') then
      raise exception 'not a message' using errcode = '23514';
    end if;
    new.sealed := private.seal(new.body);
    new.body := '';
  end if;
  return new;
end;
$$;

-- A reaction, a pin, a star and a message for later say something in the open.
create function private.keep_secret_chats_shut() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if private.is_secret(case when tg_table_name = 'starred_messages'
    then (select conversation_id from public.messages where id = (to_jsonb(new) ->> 'message_id')::uuid)
    else (to_jsonb(new) ->> 'conversation_id')::uuid end) then
    raise exception 'not in a secret chat' using errcode = 'CW045';
  end if;
  return new;
end;
$$;
create trigger no_reactions_in_secret before update of reactions on public.messages
  for each row when (new.reactions is distinct from old.reactions and new.reactions <> '{}')
  execute function private.keep_secret_chats_shut();
create trigger no_pins_in_secret before insert on private.pinned_messages
  for each row execute function private.keep_secret_chats_shut();
create trigger no_stars_in_secret before insert on private.starred_messages
  for each row execute function private.keep_secret_chats_shut();
create trigger nothing_later_in_secret before insert on private.scheduled_messages
  for each row execute function private.keep_secret_chats_shut();

-- As before, without secret chats: there are no words to find in them.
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
  v_key text := private.message_key();
begin
  if char_length(v_query) not between 2 and 100 then
    return;
  end if;
  return query
    select m.id, m.seq, m.conversation_id, m.sender_id, p.display_name, t.body, m.created_at
    from public.messages m
    cross join lateral (
      select extensions.pgp_sym_decrypt(m.sealed, v_key) as body offset 0
    ) t
    join public.conversation_members mine
      on mine.conversation_id = m.conversation_id and mine.user_id = v_me
    join public.profiles p on p.id = m.sender_id
    where m.sealed is not null and m.deleted_at is null and not m.is_event
      and not private.is_secret(m.conversation_id)
      and (p_conversation_id is null or m.conversation_id = p_conversation_id)
      and not exists (
        select 1 from private.cleared_chats x
        where x.conversation_id = m.conversation_id and x.user_id = v_me and x.seq >= m.seq
      )
      and private.fold(t.body) like
        '%' || replace(replace(replace(v_query, '\', '\\'), '%', '\%'), '_', '\_') || '%'
    order by m.seq desc
    limit 50;
end;
$$;

-- As before; a secret chat is told of as one the user hides: that there is a
-- message, not whose, and without a way to answer from the notification.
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

-- The list -------------------------------------------------------------------

drop function public.list_conversations();
create function public.list_conversations(p_secret boolean default false)
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, is_admin boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  avatar_path text, description text, members_add boolean, members_write boolean,
  members_edit boolean, pinned_id uuid,
  last_body text, last_deleted boolean, last_event boolean, last_sender_id uuid,
  last_sender_name text, last_at timestamptz, unread bigint, muted boolean,
  muted_until timestamptz, is_saved boolean, pinned boolean, archived boolean, expire_after integer,
  mentioned boolean, theme text, join_requests bigint,
  may_add boolean, may_edit boolean, request text,
  cleared_seq bigint, can_restore boolean, my_ask text, my_ask_declined boolean, their_ask text,
  secret_keys jsonb, last_id uuid
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.name,
                  case when saved.yes then 'Tin nhắn đã lưu' else 'Tài khoản đã xóa' end),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, case when asked.state in ('sent', 'closed') then 0 else peer.last_read_seq end, peer.avatar_path,
         c.avatar_path, c.description, c.members_add, c.members_write, c.members_edit, c.pinned_id,
         -- Of a secret chat as it is stored: only the app can open it.
         case when c.secret_keys is not null and not last.is_event then private.message_text(last.id)
              else private.line(private.message_text(last.id), last.attachment, last.poll) end,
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
         mine.may_add, mine.may_edit, asked.state,
         coalesce(cleared.cleared_seq, 0), coalesce(cleared.can_restore, false),
         cleared.my_ask, coalesce(cleared.my_ask_declined, false), cleared.their_ask,
         c.secret_keys, last.id
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  cross join lateral (
    select coalesce(c.direct_key = mine.user_id::text || ':' || mine.user_id::text, false) as yes
  ) saved
  cross join lateral (select private.request_state(c.id) as state) asked
  left join lateral private.clearing(c.id) cleared on not c.is_group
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
    -- An app that does not ask for them does not know how to open them.
    and (c.secret_keys is null or coalesce(p_secret, false))
    -- Somebody opened a chat and wrote nothing yet.
    and (asked.state is distinct from 'received' or last.id is not null)
  order by on_top desc, at desc;
$$;

-- Access ---------------------------------------------------------------------

create function public.my_secret_key() returns text
language sql stable security invoker set search_path = ''
as $$ select private.my_secret_key() $$;
create function public.set_secret_key(p_key text, p_old text default null) returns void
language sql security invoker set search_path = ''
as $$ select private.set_secret_key(p_key, p_old) $$;
create function public.start_secret_chat(p_user_id uuid, p_key text) returns uuid
language sql security invoker set search_path = ''
as $$ select private.start_secret_chat(p_user_id, p_key) $$;

revoke all on function
  private.is_secret(uuid), private.keep_secret_chats_shut(),
  private.my_secret_key(), private.set_secret_key(text, text), private.start_secret_chat(uuid, text),
  public.my_secret_key(), public.set_secret_key(text, text), public.start_secret_chat(uuid, text),
  public.list_conversations(boolean)
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_secret_key(), private.set_secret_key(text, text), private.start_secret_chat(uuid, text),
  public.my_secret_key(), public.set_secret_key(text, text), public.start_secret_chat(uuid, text),
  public.list_conversations(boolean)
  to authenticated;
