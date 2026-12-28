-- Replies to a message, and deleting one's own account.
--
-- New error the app explains: CW007 the password was not entered recently.

-- Replies --------------------------------------------------------------------

-- The key has the conversation in it, so that a reply can only quote a message
-- of its own conversation.
alter table public.messages
  add constraint messages_conversation_id_key unique (conversation_id, id),
  add column reply_to uuid,
  add constraint messages_reply_fkey foreign key (conversation_id, reply_to)
    references public.messages (conversation_id, id) on delete set null (reply_to);
create index messages_reply_idx on public.messages (conversation_id, reply_to)
  where reply_to is not null;
grant insert (reply_to) on public.messages to authenticated;

-- As before, with the message replied to. One that is gone, or that the sender
-- cannot read, is left out: the text still arrives.
drop function public.send_message(uuid, uuid, text);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages (id, conversation_id, body, reply_to)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ))
    on conflict (id) do nothing;
  select * into v_message from public.messages
    where id = p_id
      and sender_id = (select auth.uid())
      and conversation_id = p_conversation_id;
  if v_message.id is null then
    raise exception 'message id already used' using errcode = '23505';
  end if;
  return v_message;
end;
$$;

-- Account --------------------------------------------------------------------

-- Deletes the caller's account and, by the foreign keys, all that is theirs.
-- A token alone is not enough: the session must come from a password entered
-- in the last ten minutes.
create function private.delete_account() returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not exists (
    select 1 from jsonb_array_elements(coalesce(auth.jwt() -> 'amr', '[]'::jsonb)) a
    where a ->> 'method' = 'password'
      and (a ->> 'timestamp')::bigint > extract(epoch from now()) - 600
  ) then
    raise exception 'enter the password again' using errcode = 'CW007';
  end if;
  delete from auth.users where id = v_me;
end;
$$;
create function public.delete_account() returns void
language sql security invoker set search_path = ''
as $$ select private.delete_account() $$;

revoke all on function private.delete_account(), public.delete_account(),
  public.send_message(uuid, uuid, text, uuid) from public, anon;
grant execute on function private.delete_account(), public.delete_account(),
  public.send_message(uuid, uuid, text, uuid) to authenticated;
