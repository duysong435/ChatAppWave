-- Changing a message after it was sent, forwarding, polls, messages to
-- oneself, conversations kept on top or put away, and messages that delete
-- themselves.
--
-- New error the app explains: CW013 too late to change this message.

create extension if not exists pg_cron with schema pg_catalog;

alter table public.messages
  add column edited_at timestamptz,
  add column forwarded boolean not null default false,
  -- Null: stays. The server sets it, from the conversation's timer.
  add column expires_at timestamptz,
  -- {"multiple", "options", "closed"}: whether several may be chosen, how many
  -- options there are, and whether it is over. The words are in the message's
  -- text, encrypted as any other: the question, then an option on each line.
  add column poll jsonb,
  -- {"<user id>": [<option>, …]}, counted from 0.
  add column votes jsonb not null default '{}';
grant insert (forwarded, poll) on public.messages to authenticated;
create index messages_expires_idx on public.messages (expires_at) where expires_at is not null;
create index messages_votes_idx on public.messages using gin (votes) where votes <> '{}';

-- As before; a poll is checked, and what it is allowed to say is set here.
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

-- Sending --------------------------------------------------------------------

-- As before, with whether it was forwarded, and a poll.
drop function public.send_message(uuid, uuid, text, uuid, jsonb);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null,
  p_attachment jsonb default null, p_forwarded boolean default false, p_poll jsonb default null
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages (id, conversation_id, body, reply_to, attachment, forwarded, poll)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ), p_attachment, coalesce(p_forwarded, false), p_poll)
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

-- Changes the words of an own message, for two days after it was sent.
create function private.edit_message(p_id uuid, p_body text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_message public.messages;
begin
  select * into v_message from public.messages
    where id = p_id and sender_id = private.me() and deleted_at is null
      and not is_event and not forwarded and poll is null and attachment is null
      and (expires_at is null or expires_at > now())
      and private.can_send(conversation_id)
    for update;
  if v_message.id is null then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
  if v_message.created_at < now() - interval '48 hours' then
    raise exception 'too late' using errcode = 'CW013';
  end if;
  if coalesce(p_body, '') !~ '\S' then
    raise exception 'not a message' using errcode = '23514';
  end if;
  update public.messages set body = p_body, edited_at = now(), changed_at = now() where id = p_id;
end;
$$;

-- Polls ----------------------------------------------------------------------

-- Sets what the caller chose; nothing takes the vote back.
create function private.vote(p_id uuid, p_choices integer[]) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me text := private.me()::text;
  v_poll jsonb;
  v_choices integer[] := array(select distinct c from unnest(p_choices) c order by c);
begin
  select poll into v_poll from public.messages
    where id = p_id and poll is not null and deleted_at is null
      and (expires_at is null or expires_at > now())
      and private.can_read(conversation_id, seq) and private.can_take_part(conversation_id)
    for update;
  if v_poll is null or v_poll -> 'closed' = 'true'::jsonb then
    raise exception 'no such poll' using errcode = 'CW005';
  end if;
  if (cardinality(v_choices) > 1 and v_poll -> 'multiple' <> 'true'::jsonb)
    or exists (
      select 1 from unnest(v_choices) c
      where c is null or c < 0 or c >= (v_poll ->> 'options')::integer
    ) then
    raise exception 'no such choice' using errcode = '22023';
  end if;
  update public.messages
    set votes = case when cardinality(v_choices) = 0 then votes - v_me
                     else votes || jsonb_build_object(v_me, to_jsonb(v_choices)) end,
        changed_at = now()
    where id = p_id;
end;
$$;

-- Ends an own poll: the votes stay.
create function private.close_poll(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages set poll = poll || '{"closed": true}', changed_at = now()
    where id = p_id and sender_id = private.me() and poll is not null and deleted_at is null
      and private.is_member(conversation_id);
  if not found then
    raise exception 'no such poll' using errcode = 'CW005';
  end if;
end;
$$;

-- Neither reactions nor votes hold a foreign key: they go with the account.
create or replace function private.forget_reactions() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  update public.messages set reactions = reactions - old.id::text, changed_at = now()
    where reactions <> '{}' and reactions ? old.id::text;
  update public.messages set votes = votes - old.id::text, changed_at = now()
    where votes <> '{}' and votes ? old.id::text;
  return old;
end;
$$;

-- Messages to oneself --------------------------------------------------------

-- A chat of two whose key names the same person twice, with one member.
create function private.open_saved() returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_key text := v_me::text || ':' || v_me::text;
  v_id uuid;
begin
  insert into public.conversations (is_group, direct_key) values (false, v_key)
    on conflict (direct_key) do nothing;
  select id into strict v_id from public.conversations where direct_key = v_key;
  insert into public.conversation_members (conversation_id, user_id) values (v_id, v_me)
    on conflict do nothing;
  return v_id;
end;
$$;

-- On top, or put away --------------------------------------------------------

-- Each person's own, hence not in conversation_members, which all members see.
create table public.conversation_marks (
  conversation_id uuid not null,
  user_id uuid not null,
  pinned boolean not null default false,
  archived boolean not null default false,
  primary key (conversation_id, user_id),
  foreign key (conversation_id, user_id)
    references public.conversation_members (conversation_id, user_id) on delete cascade,
  check (not (pinned and archived))
);
create index conversation_marks_user_idx on public.conversation_marks (user_id);
alter table public.conversation_marks enable row level security;
revoke all on public.conversation_marks from public, anon, authenticated;
grant select on public.conversation_marks to authenticated;
create policy "users see their own marks" on public.conversation_marks
  for select to authenticated using (user_id = (select auth.uid()));

-- One of them at most: the other is taken off.
create function private.mark_conversation(p_conversation_id uuid, p_pinned boolean, p_archived boolean)
returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.is_member(p_conversation_id) then
    raise exception 'no such conversation' using errcode = 'CW005';
  end if;
  if p_pinned or p_archived then
    insert into public.conversation_marks (conversation_id, user_id, pinned, archived)
      values (p_conversation_id, v_me, p_pinned, p_archived)
      on conflict (conversation_id, user_id)
        do update set pinned = excluded.pinned, archived = excluded.archived;
  else
    delete from public.conversation_marks
      where conversation_id = p_conversation_id and user_id = v_me;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

-- Messages that delete themselves --------------------------------------------

alter table public.conversations add column expire_after integer
  check (expire_after in (3600, 86400, 604800, 2592000));

-- Of messages from now on; null: they stay. In a chat of two both may.
create function private.set_timer(p_conversation_id uuid, p_seconds integer) returns void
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
  update public.conversations set expire_after = p_seconds
    where id = p_conversation_id and expire_after is distinct from p_seconds;
  if found then
    perform private.log_event(p_conversation_id, case p_seconds
      when 3600 then 'đã đặt tin nhắn tự xóa sau 1 giờ'
      when 86400 then 'đã đặt tin nhắn tự xóa sau 1 ngày'
      when 604800 then 'đã đặt tin nhắn tự xóa sau 7 ngày'
      when 2592000 then 'đã đặt tin nhắn tự xóa sau 30 ngày'
      else 'đã tắt tin nhắn tự xóa' end);
    perform private.bump_members(p_conversation_id);
  end if;
end;
$$;

-- Lines about what happened stay.
create function private.set_expiry() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  new.expires_at := case when not new.is_event then (
    select now() + make_interval(secs => c.expire_after)
    from public.conversations c where c.id = new.conversation_id
  ) end;
  return new;
end;
$$;
create trigger set_expiry before insert on public.messages
  for each row execute function private.set_expiry();

-- Not for a moment longer, whenever the row itself goes.
drop policy "members read messages since they joined" on public.messages;
create policy "members read messages since they joined" on public.messages
  for select to authenticated using (
    private.can_read(conversation_id, seq) and (expires_at is null or expires_at > now())
  );

create function private.sweep_expired() returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_in uuid[];
begin
  with gone as (
    delete from public.messages where expires_at <= now() returning conversation_id
  )
  select array_agg(distinct conversation_id) into v_in from gone;
  if v_in is not null then
    perform private.bump(array(
      select distinct user_id from public.conversation_members where conversation_id = any (v_in)
    ));
  end if;
end;
$$;

select cron.schedule('sweep-expired-messages', '* * * * *', 'select private.sweep_expired()');
-- The scheduler keeps a line about every run.
select cron.schedule('trim-schedule-history', '17 3 * * *',
  $$delete from cron.job_run_details where end_time < now() - interval '3 days'$$);

-- The caller's files whose message is gone: SQL cannot delete a file, so the
-- app of who sent it does. Not those of today: their message may be under way.
create function private.lost_files() returns table (path text)
language sql stable security definer set search_path = ''
as $$
  select o.name from storage.objects o
  where o.bucket_id = 'chat-media' and o.owner_id = private.me()::text
    and o.created_at < now() - interval '1 day'
    and private.path_id(o.name, 2) is not null
    and not exists (
      select 1 from public.messages m
      where m.id = private.path_id(o.name, 2) and m.attachment is not null
    )
  limit 100
$$;

-- Lists ----------------------------------------------------------------------

-- A message in one line; of a poll, its question.
create function private.line(p_text text, p_attachment jsonb, p_poll jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case when p_poll is null then private.summary(p_text, p_attachment)
              else '📊 ' || split_part(p_text, E'\n', 1) end
$$;

-- As before, with polls.
create or replace function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         coalesce(c.title, p.display_name),
         case when c.is_group then p.display_name || ': ' else '' end
           || left(private.line(private.unseal(m.sealed), m.attachment, m.poll), 300)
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

-- As before, with polls, the chat with oneself, the caller's marks and the
-- timer. Those on top come first.
drop function public.list_conversations();
create function public.list_conversations()
returns table (
  id uuid, is_group boolean, title text, is_owner boolean, is_admin boolean, member_count bigint,
  peer_id uuid, peer_read_seq bigint, peer_avatar text,
  avatar_path text, description text, members_add boolean, members_write boolean,
  members_edit boolean, pinned_id uuid,
  last_body text, last_deleted boolean, last_event boolean, last_sender_id uuid,
  last_sender_name text, last_at timestamptz, unread bigint, muted boolean,
  muted_until timestamptz, is_saved boolean, pinned boolean, archived boolean, expire_after integer
)
language sql stable security invoker set search_path = ''
as $$
  select c.id, c.is_group,
         coalesce(c.title, peer.display_name,
                  case when saved.yes then 'Tin nhắn đã lưu' else 'Tài khoản đã xóa' end),
         mine.is_owner, mine.is_admin,
         (select count(*) from public.conversation_members m where m.conversation_id = c.id),
         peer.user_id, peer.last_read_seq, peer.avatar_path,
         c.avatar_path, c.description, c.members_add, c.members_write, c.members_edit, c.pinned_id,
         private.line(private.message_text(last.id), last.attachment, last.poll),
         last.deleted_at is not null, coalesce(last.is_event, false),
         last.sender_id, last.display_name,
         coalesce(last.created_at, greatest(c.created_at, mine.joined_at)) as at,
         (select count(*) from (
           select 1 from public.messages m
           where m.conversation_id = c.id and m.seq > mine.last_read_seq
             and m.sender_id <> mine.user_id and m.deleted_at is null and not m.is_event
           limit 100
         ) unread),
         mute.user_id is not null, mute.muted_until,
         saved.yes, coalesce(mark.pinned, false) as on_top, coalesce(mark.archived, false), c.expire_after
  from public.conversation_members mine
  join public.conversations c on c.id = mine.conversation_id
  cross join lateral (
    select coalesce(c.direct_key = mine.user_id::text || ':' || mine.user_id::text, false) as yes
  ) saved
  left join lateral (
    select o.user_id, o.last_read_seq, p.display_name, p.avatar_path
    from public.conversation_members o join public.profiles p on p.id = o.user_id
    where o.conversation_id = c.id and o.user_id <> mine.user_id
    limit 1
  ) peer on not c.is_group
  left join lateral (
    select m.id, m.attachment, m.poll, m.deleted_at, m.is_event, m.sender_id, m.created_at, p.display_name
    from public.messages m join public.profiles p on p.id = m.sender_id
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

create function public.edit_message(p_id uuid, p_body text) returns void
language sql security invoker set search_path = ''
as $$ select private.edit_message(p_id, p_body) $$;
create function public.vote(p_id uuid, p_choices integer[]) returns void
language sql security invoker set search_path = ''
as $$ select private.vote(p_id, p_choices) $$;
create function public.close_poll(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.close_poll(p_id) $$;
create function public.open_saved() returns uuid
language sql security invoker set search_path = ''
as $$ select private.open_saved() $$;
create function public.mark_conversation(p_conversation_id uuid, p_pinned boolean, p_archived boolean)
returns void
language sql security invoker set search_path = ''
as $$ select private.mark_conversation(p_conversation_id, p_pinned, p_archived) $$;
create function public.set_timer(p_conversation_id uuid, p_seconds integer) returns void
language sql security invoker set search_path = ''
as $$ select private.set_timer(p_conversation_id, p_seconds) $$;
create function public.lost_files() returns table (path text)
language sql stable security invoker set search_path = ''
as $$ select * from private.lost_files() $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.edit_message(uuid, text), private.vote(uuid, integer[]), private.close_poll(uuid),
  private.open_saved(), private.mark_conversation(uuid, boolean, boolean),
  private.set_timer(uuid, integer), private.set_expiry(), private.sweep_expired(),
  private.lost_files(), private.line(text, jsonb, jsonb),
  public.edit_message(uuid, text), public.vote(uuid, integer[]), public.close_poll(uuid),
  public.open_saved(), public.mark_conversation(uuid, boolean, boolean),
  public.set_timer(uuid, integer), public.lost_files(),
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb), public.list_conversations()
  from public, anon, authenticated, service_role;
grant execute on function
  private.edit_message(uuid, text), private.vote(uuid, integer[]), private.close_poll(uuid),
  private.open_saved(), private.mark_conversation(uuid, boolean, boolean),
  private.set_timer(uuid, integer), private.lost_files(), private.line(text, jsonb, jsonb),
  public.edit_message(uuid, text), public.vote(uuid, integer[]), public.close_poll(uuid),
  public.open_saved(), public.mark_conversation(uuid, boolean, boolean),
  public.set_timer(uuid, integer), public.lost_files(),
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb), public.list_conversations()
  to authenticated;
