-- Several pinned messages in a conversation. conversations.pinned_id stays the
-- one pinned last: apps that know of one only show that.
--
-- New error the app explains: CW033 too many pinned messages.

create table private.pinned_messages (
  message_id uuid primary key references public.messages (id) on delete cascade,
  conversation_id uuid not null references public.conversations (id) on delete cascade,
  pinned_at timestamptz not null default clock_timestamp()
);
create index pinned_messages_conversation_idx
  on private.pinned_messages (conversation_id, pinned_at desc);
alter table private.pinned_messages enable row level security;
revoke all on private.pinned_messages from public, anon, authenticated, service_role;

insert into private.pinned_messages (message_id, conversation_id)
  select pinned_id, id from public.conversations where pinned_id is not null;

-- The one pinned before takes the place of one that goes: unpinned, taken
-- back or deleted.
create function private.unpinned() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  update public.conversations set pinned_id = (
      select p.message_id from private.pinned_messages p
      where p.conversation_id = old.conversation_id order by p.pinned_at desc limit 1
    )
    where id = old.conversation_id and (pinned_id is null or pinned_id = old.message_id);
  return null;
end;
$$;
create trigger unpinned after delete on private.pinned_messages
  for each row execute function private.unpinned();

create function private.unpin_recalled() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.pinned_messages where message_id = new.id;
  return null;
end;
$$;
create trigger unpin_recalled after update of deleted_at on public.messages
  for each row when (old.deleted_at is null and new.deleted_at is not null)
  execute function private.unpin_recalled();

-- As before, but the others stay pinned. One that is pinned again goes on top.
create or replace function private.pin_message(p_id uuid, p_pinned boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_message public.messages;
  v_group boolean;
  v_new boolean;
begin
  perform private.me();
  select * into v_message from public.messages
    where id = p_id and deleted_at is null and not is_event
      and private.can_read(conversation_id, seq) and private.can_take_part(conversation_id);
  if v_message.id is null then
    raise exception 'no such message' using errcode = 'CW005';
  end if;
  -- One at a time, for the count.
  select is_group into v_group from public.conversations where id = v_message.conversation_id for update;
  if v_group and not private.can_edit_group(v_message.conversation_id) then
    raise exception 'not allowed' using errcode = 'CW009';
  end if;
  if p_pinned then
    v_new := not exists (select 1 from private.pinned_messages where message_id = p_id);
    if v_new and (
      select count(*) from private.pinned_messages where conversation_id = v_message.conversation_id
    ) >= 50 then
      raise exception 'too many pinned' using errcode = 'CW033';
    end if;
    insert into private.pinned_messages (message_id, conversation_id) values (p_id, v_message.conversation_id)
      on conflict (message_id) do update set pinned_at = clock_timestamp();
    update public.conversations set pinned_id = p_id
      where id = v_message.conversation_id and pinned_id is distinct from p_id;
  else
    delete from private.pinned_messages where message_id = p_id;
    v_new := found;
  end if;
  if v_new then
    perform private.log_event(v_message.conversation_id,
      case when p_pinned then 'đã ghim một tin nhắn' else 'đã bỏ ghim tin nhắn' end);
  end if;
end;
$$;

-- What the caller can read of them, the last pinned first.
create function private.pinned(p_conversation_id uuid)
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language sql stable security definer set search_path = ''
as $$
  select m.id, m.seq, m.conversation_id, m.sender_id, p.display_name,
         private.line(private.message_text(m.id), m.attachment, m.poll), m.created_at
  from private.pinned_messages x
  join public.messages m on m.id = x.message_id
  join public.profiles p on p.id = m.sender_id
  where x.conversation_id = p_conversation_id and m.deleted_at is null
    and private.can_read(m.conversation_id, m.seq)
  order by x.pinned_at desc;
$$;
create function public.pinned(p_conversation_id uuid)
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language sql stable security invoker set search_path = ''
as $$ select * from private.pinned(p_conversation_id) $$;

revoke all on function
  private.unpinned(), private.unpin_recalled(), private.pinned(uuid), public.pinned(uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.pinned(uuid), public.pinned(uuid) to authenticated;
