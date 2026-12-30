-- Google joining an account that was there before ended every session of it and
-- dropped its password, as whoever made it with that address may not be its
-- owner. Now the one who comes from Google is asked: with the account's
-- password they are its owner, and all stays; without it, as before.

create table private.google_waits (
  user_id uuid primary key references auth.users (id) on delete cascade,
  -- Wrong passwords so far.
  tries integer not null default 0
);
alter table private.google_waits enable row level security;
revoke all on private.google_waits from public, anon, authenticated, service_role;

create or replace function private.google_takes_over() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if coalesce(new.encrypted_password, '') <> '' or new.phone is not null then
    insert into private.google_waits (user_id) values (new.id) on conflict do nothing;
  end if;
  return new;
end;
$$;

-- Whether the caller came from Google, and not with the password, which may be
-- somebody else's.
create function private.is_from_google() returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.my_session() is not null and exists (
    select 1 from jsonb_array_elements(coalesce(auth.jwt() -> 'amr', '[]'::jsonb)) a
    where a ->> 'method' = 'oauth'
  )
$$;

-- Whether the caller is to be asked.
create function private.google_waits() returns boolean
language sql stable security definer set search_path = ''
as $$
  select private.is_from_google()
    and exists (select 1 from private.google_waits where user_id = private.me())
$$;

-- The answer. True: settled. False: not the password. Null for somebody who
-- does not know it: then it goes, with the phone number to sign in with and
-- every other session.
create function private.settle_google(p_password text) returns boolean
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_tries integer;
begin
  if not private.is_from_google() then
    raise exception 'only from Google' using errcode = 'CW005';
  end if;
  select tries into v_tries from private.google_waits where user_id = v_me for update;
  if not found then
    return true;
  end if;
  if p_password is not null then
    if v_tries >= 10 then
      raise exception 'too many wrong passwords' using errcode = 'CW023';
    end if;
    if not exists (
      select 1 from auth.users
      where id = v_me and encrypted_password <> ''
        and extensions.crypt(p_password, encrypted_password) = encrypted_password
    ) then
      update private.google_waits set tries = tries + 1 where user_id = v_me;
      return false;
    end if;
  else
    update auth.users set
      encrypted_password = null,
      phone = null,
      phone_confirmed_at = null,
      -- A change of address on its way would hand the account over later.
      email_change = '',
      email_change_token_new = '',
      email_change_token_current = '',
      recovery_token = ''
      where id = v_me;
    delete from auth.one_time_tokens where user_id = v_me;
    delete from auth.identities where user_id = v_me and provider = 'phone';
    perform private.end_sessions(null);
  end if;
  delete from private.google_waits where user_id = v_me;
  return true;
end;
$$;

create function public.google_waits() returns boolean
language sql stable security invoker set search_path = ''
as $$ select private.google_waits() $$;
create function public.settle_google(p_password text default null) returns boolean
language sql security invoker set search_path = ''
as $$ select private.settle_google(p_password) $$;

revoke all on function private.google_takes_over(), private.is_from_google(), private.google_waits(),
  private.settle_google(text), public.google_waits(), public.settle_google(text)
  from public, anon, authenticated, service_role;
grant execute on function private.google_waits(), private.settle_google(text),
  public.google_waits(), public.settle_google(text) to authenticated;
