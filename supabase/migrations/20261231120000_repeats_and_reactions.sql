-- Messages for later and reminders that repeat, and more reactions.

-- When it is sent next is counted from the first time, so that the 31st stays
-- the 31st after a shorter month.
alter table private.scheduled_messages
  add column repeats text check (repeats in ('day', 'week', 'month', 'year')),
  add column first_at timestamptz;

-- By the calendar of Vietnam, where the app's users are.
create function private.next_time(p_first timestamptz, p_repeats text) returns timestamptz
language sql stable set search_path = ''
as $$
  select min(at) from (
    select ((p_first at time zone 'Asia/Ho_Chi_Minh') + n * ('1 ' || p_repeats)::interval)
      at time zone 'Asia/Ho_Chi_Minh' as at
    -- Some before and after the number of them that fits until now.
    from (select floor(extract(epoch from now() - p_first) / case p_repeats
      when 'day' then 86400 when 'week' then 604800 when 'month' then 2629746 else 31556952 end
    )::integer as past) x, generate_series(greatest(x.past - 2, 1), greatest(x.past, 0) + 3) n
  ) times where at > now();
$$;

drop function public.schedule_message(uuid, uuid, text, timestamptz, uuid[]);
drop function private.schedule_message(uuid, uuid, text, timestamptz, uuid[]);
drop function public.my_scheduled(uuid);
drop function private.my_scheduled(uuid);

-- As before, with how often.
create function private.schedule_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_send_at timestamptz, p_mentions uuid[], p_repeats text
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
  insert into private.scheduled_messages (id, conversation_id, sender_id, sealed, mentions, send_at, repeats, first_at)
    values (p_id, p_conversation_id, v_me, private.seal(p_body), coalesce(p_mentions, '{}'), p_send_at, p_repeats, p_send_at)
    on conflict (id) do nothing;
end;
$$;
create function public.schedule_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_send_at timestamptz, p_mentions uuid[] default '{}',
  p_repeats text default null
) returns void
language sql security invoker set search_path = ''
as $$ select private.schedule_message(p_id, p_conversation_id, p_body, p_send_at, p_mentions, p_repeats) $$;

create function private.my_scheduled(p_conversation_id uuid)
returns table (id uuid, body text, send_at timestamptz, failed boolean, repeats text)
language sql stable security definer set search_path = ''
as $$
  select s.id, private.unseal(s.sealed), s.send_at, s.failed, s.repeats
  from private.scheduled_messages s
  where s.conversation_id = p_conversation_id and s.sender_id = private.me()
  order by s.send_at, s.id
$$;
create function public.my_scheduled(p_conversation_id uuid)
returns table (id uuid, body text, send_at timestamptz, failed boolean, repeats text)
language sql stable security invoker set search_path = ''
as $$ select * from private.my_scheduled(p_conversation_id) $$;

-- As before; what repeats waits again, under another id: this one is the
-- message's now.
create or replace function private.send_scheduled() returns void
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
      if v.repeats is null then
        delete from private.scheduled_messages where id = v.id;
      else
        update private.scheduled_messages
          set id = gen_random_uuid(), send_at = private.next_time(v.first_at, v.repeats)
          where id = v.id;
        perform private.bump(array[v.sender_id]);
      end if;
    exception when others then
      raise warning 'scheduled message: %', sqlerrm;
      update private.scheduled_messages set failed = true where id = v.id;
      perform private.bump(array[v.sender_id]);
    end;
  end loop;
  perform set_config('request.jwt.claims', '', true);
end;
$$;

-- As before, with more to choose from.
create or replace function private.react(p_id uuid, p_emoji text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me text := private.me()::text;
begin
  if p_emoji not in (
    '👍', '❤️', '😂', '😮', '😢', '😡',
    '😀', '🤣', '😊', '😍', '🥰', '😘', '😎', '🤩', '🥳', '😇', '🤔', '🙄', '😴', '😋', '😜', '😭',
    '😤', '😱', '🥶', '🤒', '🤗', '👎', '👏', '🙏', '💪', '👌', '✌️', '🤝', '💔', '🔥', '🎉', '🎂',
    '🌹', '⭐', '💯', '✅', '❌', '☕', '🍻', '🍜', '⚽', '🚗', '🏖️'
  ) then
    raise exception 'no such reaction' using errcode = '22023';
  end if;
  update public.messages
    set reactions = case when p_emoji is null then reactions - v_me
                         else reactions || jsonb_build_object(v_me, p_emoji) end,
        changed_at = now()
    where id = p_id and deleted_at is null and not is_event
      and private.can_read(conversation_id, seq) and private.can_take_part(conversation_id);
  if not found then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
end;
$$;

revoke all on function
  private.next_time(timestamptz, text),
  private.schedule_message(uuid, uuid, text, timestamptz, uuid[], text), private.my_scheduled(uuid),
  public.schedule_message(uuid, uuid, text, timestamptz, uuid[], text), public.my_scheduled(uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.schedule_message(uuid, uuid, text, timestamptz, uuid[], text), private.my_scheduled(uuid),
  public.schedule_message(uuid, uuid, text, timestamptz, uuid[], text), public.my_scheduled(uuid) to authenticated;
