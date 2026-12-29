-- Pictures sent together: each is a message of its own, and they name the same
-- album. Apps that do not know albums show them one by one.

alter table public.messages
  add column album uuid,
  add constraint messages_album_check
    check (album is null or attachment is null or attachment ->> 'kind' = 'image');
grant insert (album) on public.messages to authenticated;

-- As before, with the album.
drop function public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[]);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null,
  p_attachment jsonb default null, p_forwarded boolean default false, p_poll jsonb default null,
  p_mentions uuid[] default '{}', p_album uuid default null
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages
    (id, conversation_id, body, reply_to, attachment, forwarded, poll, mentions, album)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ), p_attachment, coalesce(p_forwarded, false), p_poll, coalesce(p_mentions, '{}'), p_album)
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
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid) to authenticated;
