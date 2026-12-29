-- Naming people in a group, messages sent later, reminders, and own names for
-- others.
--
-- New error the app explains: CW014 too many messages waiting to be sent.

alter table public.messages
  -- Who it names, for their notifications and lists. The names themselves are
  -- in its text.
  add column mentions uuid[] not null default '{}',
  -- Words the user left for themselves, to be told of now.
  add column reminder boolean not null default false;
grant insert (mentions) on public.messages to authenticated;
create index messages_mentions_idx on public.messages (conversation_id, seq) where mentions <> '{}';

-- Others in the group only, each once.
create function private.check_mentions() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  new.mentions := array(
    select m.user_id from public.conversation_members m
    join public.conversations c on c.id = m.conversation_id and c.is_group
    where m.conversation_id = new.conversation_id and m.user_id <> new.sender_id
      and m.user_id = any (new.mentions)
    order by m.user_id
  );
  return new;
end;
$$;
create trigger check_mentions before insert on public.messages
  for each row when (new.mentions <> '{}') execute function private.check_mentions();

-- As before; a message taken back names nobody.
create or replace function private.seal_message() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_lines text[];
begin
  if new.deleted_at is not null then
    new.sealed := null;
    new.poll := null;
    new.votes := '{}';
    new.mentions := '{}';
    return new;
  end if;
  if tg_op = 'INSERT' and new.poll is not null then
    v_lines := string_to_array(new.body, E'\n');
    if new.attachment is not null or coalesce(cardinality(v_lines), 0) not between 3 and 11
      or exists (select 1 from unnest(v_lines) l where l !~ '\S' or char_length(l) > 300) then
      raise exception 'not a poll' using errcode = '23514';
    end if;
    new.poll := jsonb_build_object(
      'multiple', coalesce(new.poll -> 'multiple' = 'true'::jsonb, false),
      'options', cardinality(v_lines) - 1, 'closed', false
    );
  end if;
  if new.body <> '' then
    if char_length(new.body) > 4000 or (new.attachment is null and new.body !~ '\S') then
      raise exception 'not a message' using errcode = '23514';
    end if;
    new.sealed := private.seal(new.body);
    new.body := '';
  end if;
  return new;
end;
$$;

-- As before, with who it names.
drop function public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null,
  p_attachment jsonb default null, p_forwarded boolean default false, p_poll jsonb default null,
  p_mentions uuid[] default '{}'
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages (id, conversation_id, body, reply_to, attachment, forwarded, poll, mentions)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ), p_attachment, coalesce(p_forwarded, false), p_poll, coalesce(p_mentions, '{}'))
    on conflict (id) do nothing;
  select * into v_message from public.messages
    where id = p_id
      and sender_id = (select auth.uid())
      and conversation_id = p_conversation_id;
  if v_message.id is null then
    raise exception 'message id already used' using errcode = '23505';
  end if;
  v_message.body := private.message_text(v_message.id);
  v_message.sealed := null;
  return v_message;
end;
$$;

-- Sent later -----------------------------------------------------------------

-- Sealed as messages are, and gone when their writer leaves the conversation.
-- In the user's chat with themselves they are reminders.
create table private.scheduled_messages (
  -- The message's own, once it is sent.
  id uuid primary key,
  conversation_id uuid not null,
  sender_id uuid not null,
  sealed bytea not null,
  mentions uuid[] not null default '{}',
  send_at timestamptz not null,
  -- Could not be sent; kept for its writer to see.
  failed boolean not null default false,
  foreign key (conversation_id, sender_id)
    references public.conversation_members (conversation_id, user_id) on delete cascade
);
create index scheduled_messages_member_idx on private.scheduled_messages (conversation_id, sender_id);
create index scheduled_messages_sender_idx on private.scheduled_messages (sender_id);
create index scheduled_messages_due_idx on private.scheduled_messages (send_at) where not failed;
alter table private.scheduled_messages enable row level security;
revoke all on private.scheduled_messages from public, anon, authenticated, service_role;

create function private.schedule_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_send_at timestamptz, p_mentions uuid[]
) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_send(p_conversation_id) then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  if coalesce(p_body, '') !~ '\S' or char_length(p_body) > 4000 then
    raise exception 'not a message' using errcode = '23514';
  end if;
  if p_send_at is null or p_send_at < now() - interval '5 minutes' or p_send_at > now() + interval '1 year' then
    raise exception 'not a time to send at' using errcode = '22023';
  end if;
  -- One at a time for each user, so that the count holds.
  perform pg_advisory_xact_lock(hashtextextended('schedule:' || v_me::text, 0));
  if (select count(*) from private.scheduled_messages where sender_id = v_me) >= 100 then
    raise exception 'too many' using errcode = 'CW014';
  end if;
  insert into private.scheduled_messages (id, conversation_id, sender_id, sealed, mentions, send_at)
    values (p_id, p_conversation_id, v_me, private.seal(p_body), coalesce(p_mentions, '{}'), p_send_at)
    on conflict (id) do nothing;
end;
$$;

create function private.my_scheduled(p_conversation_id uuid)
returns table (id uuid, body text, send_at timestamptz, failed boolean)
language sql stable security definer set search_path = ''
as $$
  select s.id, private.unseal(s.sealed), s.send_at, s.failed
  from private.scheduled_messages s
  where s.conversation_id = p_conversation_id and s.sender_id = private.me()
  order by s.send_at, s.id
$$;

create function private.cancel_scheduled(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.scheduled_messages where id = p_id and sender_id = private.me();
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

-- Sends what is due, each as its writer: what they may not do now is not done.
create function private.send_scheduled() returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v private.scheduled_messages;
begin
  for v in
    select * from private.scheduled_messages
    where not failed and send_at <= now()
    order by send_at, id limit 500
    for update skip locked
  loop
    begin
      perform set_config('request.jwt.claims',
        jsonb_build_object('sub', v.sender_id, 'role', 'authenticated')::text, true);
      if not private.can_send(v.conversation_id) then
        raise exception 'not allowed any more';
      end if;
      insert into public.messages (id, conversation_id, sender_id, body, mentions, reminder)
        values (v.id, v.conversation_id, v.sender_id, private.unseal(v.sealed), v.mentions, exists (
          select 1 from public.conversations c
          where c.id = v.conversation_id and c.direct_key = v.sender_id::text || ':' || v.sender_id::text
        ));
      delete from private.scheduled_messages where id = v.id;
    exception when others then
      raise warning 'scheduled message: %', sqlerrm;
      update private.scheduled_messages set failed = true where id = v.id;
      perform private.bump(array[v.sender_id]);
    end;
  end loop;
  perform set_config('request.jwt.claims', '', true);
end;
$$;
select cron.schedule('send-scheduled-messages', '* * * * *', 'select private.send_scheduled()');

-- Own names for others -------------------------------------------------------

-- Nobody but who gives a name sees it.
create table public.nicknames (
  user_id uuid not null references public.profiles (id) on delete cascade,
  other_id uuid not null references public.profiles (id) on delete cascade,
  name text not null check (name ~ '\S' and char_length(name) <= 50),
  primary key (user_id, other_id),
  check (user_id <> other_id)
);
create index nicknames_other_idx on public.nicknames (other_id);
alter table public.nicknames enable row level security;
revoke all on public.nicknames from public, anon, authenticated;
grant select on public.nicknames to authenticated;
create policy "users see the names they gave" on public.nicknames
  for select to authenticated using (user_id = (select auth.uid()));

-- Null or blank: their own name again.
create function private.set_nickname(p_user_id uuid, p_name text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_name text := nullif(trim(p_name), '');
begin
  if v_name is null then
    delete from public.nicknames where user_id = v_me and other_id = p_user_id;
  else
    insert into public.nicknames (user_id, other_id, name) values (v_me, p_user_id, v_name)
      on conflict (user_id, other_id) do update set name = excluded.name;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

-- Notifications ---------------------------------------------------------------

-- As before; a reminder is for who wrote it.
create or replace function private.message_push() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_url text;
  v_secret text;
begin
  if not exists (
    select 1 from public.conversation_members r
    join private.push_devices d on d.user_id = r.user_id
    where r.conversation_id = new.conversation_id and (r.user_id <> new.sender_id or new.reminder)
  ) then
    return null;
  end if;
  select decrypted_secret into v_url from vault.decrypted_secrets where name = 'push_hook_url';
  select decrypted_secret into v_secret from vault.decrypted_secrets where name = 'push_hook_secret';
  if v_url is not null and v_secret is not null then
    perform net.http_post(
      url := v_url,
      body := jsonb_build_object('message_id', new.id),
      headers := jsonb_build_object('Content-Type', 'application/json', 'x-push-secret', v_secret),
      timeout_milliseconds := 10000
    );
  end if;
  return null;
exception when others then
  raise warning 'push: %', sqlerrm;
  return null;
end;
$$;

-- As before, with reminders and the reader's own names. Whoever is named is
-- told even with this conversation muted, but not with all notifications off.
create or replace function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         case when m.reminder then '⏰ Nhắc hẹn' else coalesce(c.title, n.name, p.display_name) end,
         case when r.user_id = any (m.mentions) then coalesce(n.name, p.display_name) || ' đã nhắc đến bạn: '
              when c.is_group then coalesce(n.name, p.display_name) || ': '
              else '' end
           || left(private.line(private.unseal(m.sealed), m.attachment, m.poll), 300)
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

-- As before, with the caller's own names, reminders among the unread, and
-- whether an unread message names the caller.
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
  mentioned boolean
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
         )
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

-- What the app calls ---------------------------------------------------------

create function public.schedule_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_send_at timestamptz, p_mentions uuid[] default '{}'
) returns void
language sql security invoker set search_path = ''
as $$ select private.schedule_message(p_id, p_conversation_id, p_body, p_send_at, p_mentions) $$;
create function public.my_scheduled(p_conversation_id uuid)
returns table (id uuid, body text, send_at timestamptz, failed boolean)
language sql stable security invoker set search_path = ''
as $$ select * from private.my_scheduled(p_conversation_id) $$;
create function public.cancel_scheduled(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.cancel_scheduled(p_id) $$;
create function public.set_nickname(p_user_id uuid, p_name text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_nickname(p_user_id, p_name) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.check_mentions(), private.send_scheduled(),
  private.schedule_message(uuid, uuid, text, timestamptz, uuid[]), private.my_scheduled(uuid),
  private.cancel_scheduled(uuid), private.set_nickname(uuid, text),
  public.schedule_message(uuid, uuid, text, timestamptz, uuid[]), public.my_scheduled(uuid),
  public.cancel_scheduled(uuid), public.set_nickname(uuid, text),
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[]), public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.schedule_message(uuid, uuid, text, timestamptz, uuid[]), private.my_scheduled(uuid),
  private.cancel_scheduled(uuid), private.set_nickname(uuid, text),
  public.schedule_message(uuid, uuid, text, timestamptz, uuid[]), public.my_scheduled(uuid),
  public.cancel_scheduled(uuid), public.set_nickname(uuid, text),
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[]), public.list_conversations()
  to authenticated;
