-- Accounts made with Google. They come with a name and a confirmed e-mail
-- address, but without a username, which the app asks for afterwards, and
-- without a password.

-- As before; and an account of Google's gets a username of the server's making.
create or replace function private.create_profile() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_google boolean := coalesce(new.raw_app_meta_data ->> 'provider', '') = 'google';
  v_username text := lower(new.raw_user_meta_data ->> 'username');
  v_shown text := coalesce(nullif(trim(new.raw_user_meta_data ->> 'display_name'), ''), v_username);
begin
  if exists (select 1 from public.profiles where id = new.id) then
    return new;
  end if;
  if new.email_confirmed_at is null and new.phone_confirmed_at is null then
    -- Auth confirms it in the same transaction, or not at all.
    if v_google then
      return new;
    end if;
    -- Told now, before a message is paid for.
    if v_username is null or v_username !~ '^[a-z0-9_]{3,20}$' then
      raise exception 'not a username' using errcode = '23514';
    end if;
    if exists (select 1 from public.profiles where username = v_username) then
      raise exception 'the username is taken' using errcode = '23505';
    end if;
    return new;
  end if;
  if v_google then
    v_username := private.made_up_username();
    v_shown := coalesce(
      nullif(trim(left(trim(coalesce(new.raw_user_meta_data ->> 'full_name', new.raw_user_meta_data ->> 'name')), 50)), ''),
      v_username
    );
  -- Taken while the code was on its way: the app asks for another one, by
  -- finish_sign_up. Refusing here would refuse the code.
  elsif tg_op = 'UPDATE' and exists (select 1 from public.profiles where username = v_username) then
    v_username := private.made_up_username();
  end if;
  insert into public.profiles (id, username, display_name) values (new.id, v_username, v_shown);
  insert into public.user_sync (user_id) values (new.id);
  return new;
end;
$$;

-- The app knows it by this shape, and asks for a better one.
create function private.made_up_username() returns text
language sql volatile set search_path = ''
as $$ select 'user_' || substr(replace(gen_random_uuid()::text, '-', ''), 1, 12) $$;

-- As before; and whoever has a made-up username may choose one, whenever.
create or replace function private.finish_sign_up(p_username text, p_display_name text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not exists (
    select 1 from auth.users
    where id = v_me and phone_confirmed_at > now() - interval '1 hour'
      and created_at > now() - interval '30 days'
  ) and not exists (
    select 1 from public.profiles where id = v_me and username ~ '^user_[0-9a-f]{12}$'
  ) then
    raise exception 'only right after signing up' using errcode = 'CW005';
  end if;
  update public.profiles
    set username = lower(trim(p_username)), display_name = trim(p_display_name)
    where id = v_me
      and (username, display_name) is distinct from (lower(trim(p_username)), trim(p_display_name));
exception when unique_violation then
  raise exception 'the username is taken' using errcode = 'CW017';
end;
$$;

-- Google proves whose an address is. A password does not: the server takes an
-- address for confirmed without a message to it. So somebody may have made an
-- account with the address of another person, and wait for them to join it with
-- Google. Whoever comes with Google gets the account alone: the password, a
-- phone number and the sessions of before are gone. Another password can be set.
create function private.google_takes_over() returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  if coalesce(new.encrypted_password, '') = '' and new.phone is null then
    return new;
  end if;
  new.encrypted_password := null;
  new.phone := null;
  new.phone_confirmed_at := null;
  -- A change of address on its way would hand the account over later.
  new.email_change := '';
  new.email_change_token_new := '';
  new.email_change_token_current := '';
  new.recovery_token := '';
  delete from auth.one_time_tokens where user_id = new.id;
  delete from auth.identities where user_id = new.id and provider = 'phone';
  delete from auth.sessions where user_id = new.id;
  return new;
end;
$$;

create trigger google_takes_over before update on auth.users
  for each row
  when (coalesce(new.raw_app_meta_data -> 'providers', '[]') ? 'google'
    and not coalesce(old.raw_app_meta_data -> 'providers', '[]') ? 'google')
  execute function private.google_takes_over();

-- Whether the caller has a password to be asked for.
create function private.has_password() returns boolean
language sql stable security definer set search_path = ''
as $$
  select coalesce(encrypted_password, '') <> '' from auth.users where id = private.me()
$$;
create function public.has_password() returns boolean
language sql stable security invoker set search_path = ''
as $$ select private.has_password() $$;

-- As before; or the session must come from Google in the last ten minutes.
create or replace function private.delete_account() returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not exists (
    select 1 from jsonb_array_elements(coalesce(auth.jwt() -> 'amr', '[]'::jsonb)) a
    where a ->> 'method' in ('password', 'oauth')
      and (a ->> 'timestamp')::bigint > extract(epoch from now()) - 600
  ) then
    raise exception 'enter the password again' using errcode = 'CW007';
  end if;
  delete from auth.users where id = v_me;
end;
$$;

revoke all on function private.create_profile(), private.made_up_username(),
  private.finish_sign_up(text, text), private.google_takes_over(), private.has_password(),
  public.has_password(), private.delete_account() from public, anon, authenticated, service_role;
grant execute on function private.finish_sign_up(text, text), private.has_password(),
  public.has_password(), private.delete_account() to authenticated;
