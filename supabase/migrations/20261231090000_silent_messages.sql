-- A message sent silently: those who get it are not notified. It shows in the
-- app as any other.

alter table public.messages add column silent boolean not null default false;
grant insert (silent) on public.messages to authenticated;

-- As before, with whether it is silent.
drop function public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid, text);
create function public.send_message(
  p_id uuid, p_conversation_id uuid, p_body text, p_reply_to uuid default null,
  p_attachment jsonb default null, p_forwarded boolean default false, p_poll jsonb default null,
  p_mentions uuid[] default '{}', p_album uuid default null,
  p_sticker text default null, p_silent boolean default false
) returns public.messages
language plpgsql security invoker set search_path = ''
as $$
declare
  v_message public.messages;
begin
  insert into public.messages
    (id, conversation_id, body, reply_to, attachment, forwarded, poll, mentions, album, sticker, silent)
    values (p_id, p_conversation_id, p_body, (
      select m.id from public.messages m
      where m.id = p_reply_to and m.conversation_id = p_conversation_id
    ), p_attachment, coalesce(p_forwarded, false), p_poll, coalesce(p_mentions, '{}'), p_album, p_sticker,
    coalesce(p_silent, false))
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

-- As before, but nothing for a silent message.
create or replace function private.message_push() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_url text;
  v_secret text;
begin
  if new.silent or not exists (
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

revoke all on function
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid, text, boolean)
  from public, anon, authenticated, service_role;
grant execute on function
  public.send_message(uuid, uuid, text, uuid, jsonb, boolean, jsonb, uuid[], uuid, text, boolean) to authenticated;
