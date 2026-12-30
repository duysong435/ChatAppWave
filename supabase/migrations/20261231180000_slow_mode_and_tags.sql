-- Slow mode: how many seconds an ordinary member of a group waits between two
-- messages. And tags: a word or two about a member, which everybody in the
-- group sees. The owner and the admins set both; they do not wait.

alter table public.conversations
  add column slow_seconds integer not null default 0
    check (slow_seconds in (0, 10, 30, 60, 300, 900, 3600));

alter table public.conversation_members
  add column tag text check (tag is null or (char_length(tag) between 1 and 20 and tag !~ '[[:cntrl:]]'));

-- Locks a group for a change by its owner or an admin.
create function private.led_group(p_conversation_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  perform 1 from public.conversations
    where id = p_conversation_id and is_group and private.is_member(id) for update;
  if not found then
    raise exception 'no such group' using errcode = 'CW005';
  end if;
  if not exists (
    select 1 from public.conversation_members
    where conversation_id = p_conversation_id and user_id = v_me and (is_owner or is_admin)
  ) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
end;
$$;

create function private.set_slow_mode(p_conversation_id uuid, p_seconds integer) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.led_group(p_conversation_id);
  update public.conversations set slow_seconds = coalesce(p_seconds, 0)
    where id = p_conversation_id and slow_seconds <> coalesce(p_seconds, 0);
  if found then
    perform private.log_event(p_conversation_id, case
      when coalesce(p_seconds, 0) = 0 then 'đã tắt chế độ chậm'
      when p_seconds < 60 then 'đã bật chế độ chậm: ' || p_seconds || ' giây một tin'
      when p_seconds < 3600 then 'đã bật chế độ chậm: ' || p_seconds / 60 || ' phút một tin'
      else 'đã bật chế độ chậm: 1 giờ một tin' end);
    perform private.bump_members(p_conversation_id);
  end if;
end;
$$;

-- Null or nothing takes it away.
create function private.set_member_tag(p_conversation_id uuid, p_user_id uuid, p_tag text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform private.led_group(p_conversation_id);
  update public.conversation_members set tag = nullif(btrim(p_tag), '')
    where conversation_id = p_conversation_id and user_id = p_user_id;
  if not found then
    raise exception 'no such member' using errcode = 'CW005';
  end if;
  perform private.bump_members(p_conversation_id);
end;
$$;

-- The pictures of an album are one message to who sends them. A message sent
-- again, and lines about the group, are no new ones.
create function private.slow_down() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_seconds integer;
begin
  if new.is_event then
    return new;
  end if;
  select c.slow_seconds into v_seconds
    from public.conversations c
    join public.conversation_members m on m.conversation_id = c.id and m.user_id = new.sender_id
    where c.id = new.conversation_id and c.slow_seconds > 0 and not m.is_owner and not m.is_admin
    -- One after the other, so that two at once do not both pass.
    for update of m;
  if v_seconds is null or exists (select 1 from public.messages where id = new.id) then
    return new;
  end if;
  if exists (
    select 1 from public.messages m
    where m.conversation_id = new.conversation_id and m.sender_id = new.sender_id and not m.is_event
      and m.created_at > now() - make_interval(secs => v_seconds)
      and (new.album is null or m.album is distinct from new.album)
  ) then
    raise exception 'slow mode' using errcode = 'CW037';
  end if;
  return new;
end;
$$;
create trigger slow_down before insert on public.messages
  for each row execute function private.slow_down();

create function public.set_slow_mode(p_conversation_id uuid, p_seconds integer) returns void
language sql security invoker set search_path = ''
as $$ select private.set_slow_mode(p_conversation_id, p_seconds) $$;

create function public.set_member_tag(p_conversation_id uuid, p_user_id uuid, p_tag text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_member_tag(p_conversation_id, p_user_id, p_tag) $$;

revoke all on function
  private.led_group(uuid), private.slow_down(),
  private.set_slow_mode(uuid, integer), private.set_member_tag(uuid, uuid, text),
  public.set_slow_mode(uuid, integer), public.set_member_tag(uuid, uuid, text)
  from public, anon, authenticated, service_role;
grant execute on function
  private.set_slow_mode(uuid, integer), private.set_member_tag(uuid, uuid, text),
  public.set_slow_mode(uuid, integer), public.set_member_tag(uuid, uuid, text)
  to authenticated;
