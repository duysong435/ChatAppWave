-- Messages the user marks with a star, to find them again. Nobody else learns
-- of it. And everything the user alone sees of their chats in one answer: the
-- app asks for it whenever something changed.
--
-- Error the app explains: CW031 too many stars.

create table private.starred_messages (
  user_id uuid not null references public.profiles (id) on delete cascade,
  message_id uuid not null references public.messages (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (user_id, message_id)
);
create index starred_messages_message_idx on private.starred_messages (message_id);
alter table private.starred_messages enable row level security;
revoke all on private.starred_messages from public, anon, authenticated, service_role;

create function private.star_message(p_id uuid, p_on boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not p_on then
    delete from private.starred_messages where user_id = v_me and message_id = p_id;
  else
    if not exists (
      select 1 from public.messages m
      where m.id = p_id and m.deleted_at is null and not m.is_event
        and private.can_read(m.conversation_id, m.seq)
    ) then
      raise exception 'no such message' using errcode = 'CW005';
    end if;
    -- One at a time, so that the count holds.
    perform 1 from public.profiles where id = v_me for update;
    if (select count(*) from private.starred_messages where user_id = v_me) >= 500 then
      raise exception 'too many stars' using errcode = 'CW031';
    end if;
    insert into private.starred_messages (user_id, message_id)
      values (v_me, p_id) on conflict do nothing;
  end if;
  perform private.bump(array[v_me]);
end;
$$;

-- What the user can still read of them, the last starred first.
create function private.my_starred()
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language sql stable security definer set search_path = ''
as $$
  select m.id, m.seq, m.conversation_id, m.sender_id, p.display_name,
         private.line(private.message_text(m.id), m.attachment, m.poll), m.created_at
  from private.starred_messages s
  join public.messages m on m.id = s.message_id
  join public.profiles p on p.id = m.sender_id
  where s.user_id = auth.uid() and m.deleted_at is null
    and private.can_read(m.conversation_id, m.seq)
  order by s.created_at desc, m.seq desc;
$$;

create function private.my_marks() returns jsonb
language sql stable security definer set search_path = ''
as $$
  select private.my_chat_marks() || jsonb_build_object(
    'hidden', private.my_hidden_chats(),
    'stars', coalesce((
      select jsonb_agg(message_id) from private.starred_messages where user_id = auth.uid()
    ), '[]'::jsonb)
  );
$$;

create function public.star_message(p_id uuid, p_on boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.star_message(p_id, p_on) $$;

create function public.my_starred()
returns table (
  id uuid, seq bigint, conversation_id uuid, sender_id uuid, sender_name text,
  body text, created_at timestamptz
)
language sql stable security invoker set search_path = ''
as $$ select * from private.my_starred() $$;

create function public.my_marks() returns jsonb
language sql stable security invoker set search_path = ''
as $$ select private.my_marks() $$;

revoke all on function
  private.star_message(uuid, boolean), private.my_starred(), private.my_marks(),
  public.star_message(uuid, boolean), public.my_starred(), public.my_marks()
  from public, anon, authenticated, service_role;
grant execute on function
  private.star_message(uuid, boolean), private.my_starred(), private.my_marks(),
  public.star_message(uuid, boolean), public.my_starred(), public.my_marks()
  to authenticated;
