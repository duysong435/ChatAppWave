-- Push notifications: the devices to notify, and the call to the Edge Function
-- `push` for each new message.
--
-- The function's address and the secret it checks are in Vault, as
-- `push_hook_url` and `push_hook_secret`. Without them nothing is sent.

create extension if not exists pg_net;

-- One row per app installation; the token is the push service's address of it.
create table private.push_devices (
  token text primary key check (char_length(token) between 1 and 4096),
  user_id uuid not null references public.profiles (id) on delete cascade,
  updated_at timestamptz not null default now()
);
create index push_devices_user_idx on private.push_devices (user_id, updated_at desc);
alter table private.push_devices enable row level security;
revoke all on private.push_devices from public, anon, authenticated, service_role;

-- What the app calls ---------------------------------------------------------

-- The device is now the caller's, whoever used it before. The ten used last
-- are kept.
create function private.register_device(p_token text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  insert into private.push_devices (token, user_id) values (p_token, v_me)
    on conflict (token) do update set user_id = excluded.user_id, updated_at = now();
  delete from private.push_devices where token in (
    select token from private.push_devices
    where user_id = v_me order by updated_at desc, token = p_token desc offset 10
  );
end;
$$;
create function private.unregister_device(p_token text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.push_devices where token = p_token and user_id = private.me();
end;
$$;
create function public.register_device(p_token text) returns void
language sql security invoker set search_path = ''
as $$ select private.register_device(p_token) $$;
create function public.unregister_device(p_token text) returns void
language sql security invoker set search_path = ''
as $$ select private.unregister_device(p_token) $$;

-- What the Edge Function calls -----------------------------------------------

-- Who is told of a message and what: its readers who have not read it, but not
-- those who blocked its sender.
create function private.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token, c.id,
         coalesce(c.title, p.display_name),
         case when c.is_group then p.display_name || ': ' else '' end || left(m.body, 300)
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
    );
$$;
-- Devices the push service no longer knows.
create function private.forget_devices(p_tokens text[]) returns void
language sql security definer set search_path = ''
as $$ delete from private.push_devices where token = any (p_tokens) $$;
create function public.push_targets(p_message_id uuid)
returns table (token text, conversation_id uuid, title text, body text)
language sql stable security invoker set search_path = ''
as $$ select * from private.push_targets(p_message_id) $$;
create function public.forget_devices(p_tokens text[]) returns void
language sql security invoker set search_path = ''
as $$ select private.forget_devices(p_tokens) $$;

-- The call -------------------------------------------------------------------

-- pg_net sends after the commit and nobody waits for it. Whatever goes wrong
-- here, the message is stored.
create function private.message_push() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_url text;
  v_secret text;
begin
  if not exists (
    select 1 from public.conversation_members r
    join private.push_devices d on d.user_id = r.user_id
    where r.conversation_id = new.conversation_id and r.user_id <> new.sender_id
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
create trigger message_push after insert on public.messages
  for each row execute function private.message_push();

-- Access ---------------------------------------------------------------------

revoke all on function
  private.register_device(text), private.unregister_device(text), private.push_targets(uuid),
  private.forget_devices(text[]), private.message_push(),
  public.register_device(text), public.unregister_device(text), public.push_targets(uuid),
  public.forget_devices(text[])
  from public, anon, authenticated, service_role;
grant execute on function
  private.register_device(text), private.unregister_device(text),
  public.register_device(text), public.unregister_device(text)
  to authenticated;
grant usage on schema private to service_role;
grant execute on function
  private.push_targets(uuid), private.forget_devices(text[]),
  public.push_targets(uuid), public.forget_devices(text[])
  to service_role;
