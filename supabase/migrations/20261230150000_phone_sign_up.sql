-- Accounts with a phone number instead of an e-mail address. The number is
-- confirmed by a code, so an account now exists before anybody proved that it
-- is theirs: it gets its profile only with that proof. Until then nobody finds
-- it, and a number mistyped does not keep the username.

create or replace function private.create_profile() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_username text := lower(new.raw_user_meta_data ->> 'username');
  v_shown text := coalesce(nullif(trim(new.raw_user_meta_data ->> 'display_name'), ''), v_username);
begin
  if exists (select 1 from public.profiles where id = new.id) then
    return new;
  end if;
  if new.email_confirmed_at is null and new.phone_confirmed_at is null then
    -- Told now, before a message is paid for.
    if v_username is null or v_username !~ '^[a-z0-9_]{3,20}$' then
      raise exception 'not a username' using errcode = '23514';
    end if;
    if exists (select 1 from public.profiles where username = v_username) then
      raise exception 'the username is taken' using errcode = '23505';
    end if;
    return new;
  end if;
  -- Taken while the code was on its way: the app asks for another one, by
  -- finish_sign_up. Refusing here would refuse the code.
  if tg_op = 'UPDATE' and exists (select 1 from public.profiles where username = v_username) then
    v_username := 'user_' || substr(replace(gen_random_uuid()::text, '-', ''), 1, 12);
  end if;
  insert into public.profiles (id, username, display_name) values (new.id, v_username, v_shown);
  insert into public.user_sync (user_id) values (new.id);
  return new;
end;
$$;

create trigger create_profile_after_confirmation after update on auth.users
  for each row
  when (old.email_confirmed_at is null and old.phone_confirmed_at is null
    and (new.email_confirmed_at is not null or new.phone_confirmed_at is not null))
  execute function private.create_profile();

-- The names given with the code. Somebody who asked for a code twice, or whose
-- number was tried by another person before, has an account with the names of
-- the first time: Auth does not replace them.
create function private.finish_sign_up(p_username text, p_display_name text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not exists (
    select 1 from auth.users
    where id = v_me and phone_confirmed_at > now() - interval '1 hour'
      and created_at > now() - interval '30 days'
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

create function public.finish_sign_up(p_username text, p_display_name text) returns void
language sql security invoker set search_path = ''
as $$ select private.finish_sign_up(p_username, p_display_name) $$;

revoke all on function private.create_profile(), private.finish_sign_up(text, text),
  public.finish_sign_up(text, text) from public, anon, authenticated, service_role;
grant execute on function private.finish_sign_up(text, text), public.finish_sign_up(text, text) to authenticated;
