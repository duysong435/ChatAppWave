-- Pictures that are seen once. The file is read only in the minutes after the
-- reader opened it, and goes with its message after two weeks at the latest.
--
-- New error the app explains: CW034 seen already.

alter table public.messages
  add column once boolean not null default false,
  add constraint messages_once_check
    check (not once or deleted_at is not null or coalesce(attachment ->> 'kind' = 'image', false));
grant insert (once) on public.messages to authenticated;

create table private.opened_messages (
  message_id uuid not null references public.messages (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  opened_at timestamptz not null default now(),
  primary key (message_id, user_id)
);
create index opened_messages_user_idx on private.opened_messages (user_id);
alter table private.opened_messages enable row level security;
revoke all on private.opened_messages from public, anon, authenticated, service_role;

create function private.open_once(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  perform 1 from public.messages
    where id = p_id and once and deleted_at is null and sender_id <> v_me
      and (expires_at is null or expires_at > now()) and private.can_read(conversation_id, seq);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
  insert into private.opened_messages (message_id, user_id) values (p_id, v_me) on conflict do nothing;
  if not found then
    raise exception 'seen already' using errcode = 'CW034';
  end if;
  -- Its sender is told.
  update public.messages set changed_at = now() where id = p_id;
end;
$$;
create function public.open_once(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.open_once(p_id) $$;

-- For its sender, whether anybody saw it; for others, whether they did.
create function private.opened(p_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.opened_messages o join public.messages m on m.id = o.message_id
    where o.message_id = p_id and auth.uid() in (o.user_id, m.sender_id)
  );
$$;
-- A column to the API: `select=opened`.
create function public.opened(p_message public.messages) returns boolean
language sql stable security invoker set search_path = ''
as $$ select p_message.once and private.opened(p_message.id) $$;

-- As before; the file of one that is seen once, only just after it is opened.
create or replace function private.can_read_file(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from public.messages m
    where m.id = private.path_id(p_name, 2)
      and m.conversation_id = private.path_id(p_name, 1)
      and m.attachment is not null
      and private.can_read(m.conversation_id, m.seq)
      and (not m.once or exists (
        select 1 from private.opened_messages o
        where o.message_id = m.id and o.user_id = auth.uid() and o.opened_at > now() - interval '5 minutes'
      ))
  );
$$;

-- As before, and nothing that is seen once stays for long.
create or replace function private.set_expiry() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  new.expires_at := case when not new.is_event then (
    select now() + make_interval(secs => c.expire_after)
    from public.conversations c where c.id = new.conversation_id
  ) end;
  if new.once then
    new.expires_at := least(new.expires_at, now() + interval '14 days');
  end if;
  return new;
end;
$$;

-- As before, with whether it is seen once.
drop function public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid, text, boolean);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null,
  p_attachment jsonb default null, p_forwarded boolean default false, p_poll jsonb default null,
  p_mentions uuid[] default '{}', p_album uuid default null,
  p_sticker text default null, p_silent boolean default false, p_once boolean default false
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages
    (id, conversation_id, body, reply_to, attachment, forwarded, poll, mentions, album, sticker, silent, once)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ), p_attachment, coalesce(p_forwarded, false), p_poll, coalesce(p_mentions, '{}'), p_album, p_sticker,
    coalesce(p_silent, false), coalesce(p_once, false))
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

revoke all on function
  private.open_once(uuid), private.opened(uuid), public.open_once(uuid), public.opened(public.messages),
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid, text, boolean, boolean)
  from public, anon, authenticated, service_role;
grant execute on function
  private.open_once(uuid), private.opened(uuid), public.open_once(uuid), public.opened(public.messages),
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid, text, boolean, boolean)
  to authenticated;
