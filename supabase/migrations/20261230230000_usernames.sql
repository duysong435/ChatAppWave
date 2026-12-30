-- Nobody needs a username to sign up any more: the server makes one of the
-- shown name, and its owner may change it, whenever. Older apps still send
-- one, which is taken as before.

-- A free username made of a name: "Nguyễn Văn A" is "nguyenvana", and with
-- digits when somebody has that or too little is left.
create function private.username_for(p_name text) returns text
language plpgsql volatile set search_path = ''
as $$
declare
  v_base text := left(regexp_replace(coalesce(private.fold(p_name), ''), '[^a-z0-9]', '', 'g'), 20);
  v_username text := v_base;
  v_digits int := 4;
begin
  if v_base = '' then
    v_base := 'user';
  end if;
  -- Two people of one name who sign up together do not get the same.
  perform pg_advisory_xact_lock(hashtextextended('username ' || v_base, 0));
  while char_length(v_username) < 3
    or exists (select 1 from public.profiles where username = v_username)
  loop
    v_username := left(v_base, 12) || lpad(floor(random() * 10 ^ v_digits)::bigint::text, v_digits, '0');
    v_digits := least(v_digits + 1, 8);
  end loop;
  return v_username;
end;
$$;

-- As before; and without a username, one is made when the account is confirmed.
create or replace function private.create_profile() returns trigger
language plpgsql security definer set search_path = ''
as $$
declare
  v_google boolean := coalesce(new.raw_app_meta_data ->> 'provider', '') = 'google';
  v_username text := lower(new.raw_user_meta_data ->> 'username');
  v_shown text := nullif(trim(new.raw_user_meta_data ->> 'display_name'), '');
begin
  if exists (select 1 from public.profiles where id = new.id) then
    return new;
  end if;
  if new.email_confirmed_at is null and new.phone_confirmed_at is null then
    -- Auth confirms it in the same transaction, or not at all. Without a
    -- username there is nothing to refuse.
    if v_google or v_username is null then
      return new;
    end if;
    -- Told now, before a message is paid for.
    if v_username !~ '^[a-z0-9_]{3,20}$' then
      raise exception 'not a username' using errcode = '23514';
    end if;
    if exists (select 1 from public.profiles where username = v_username) then
      raise exception 'the username is taken' using errcode = '23505';
    end if;
    return new;
  end if;
  if v_google then
    v_username := private.made_up_username();
    v_shown := nullif(trim(left(trim(coalesce(new.raw_user_meta_data ->> 'full_name', new.raw_user_meta_data ->> 'name')), 50)), '');
  elsif v_username is null then
    v_username := private.username_for(v_shown);
  -- Taken while the code was on its way: the app asks for another one, by
  -- finish_sign_up. Refusing here would refuse the code.
  elsif tg_op = 'UPDATE' and exists (select 1 from public.profiles where username = v_username) then
    v_shown := coalesce(v_shown, v_username);
    v_username := private.made_up_username();
  end if;
  insert into public.profiles (id, username, display_name)
    values (new.id, v_username, coalesce(v_shown, v_username));
  insert into public.user_sync (user_id) values (new.id);
  return new;
end;
$$;

-- As before; and without a username, one is made of the shown name, unless the
-- account has that name already.
create or replace function private.finish_sign_up(p_username text, p_display_name text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_shown text := trim(p_display_name);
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
  if p_username is null then
    update public.profiles set username = private.username_for(v_shown), display_name = v_shown
      where id = v_me and (display_name is distinct from v_shown or username ~ '^user_[0-9a-f]{12}$');
    return;
  end if;
  update public.profiles
    set username = lower(trim(p_username)), display_name = v_shown
    where id = v_me and (username, display_name) is distinct from (lower(trim(p_username)), v_shown);
exception when unique_violation then
  raise exception 'the username is taken' using errcode = 'CW017';
end;
$$;

-- Another username for the caller. The old one is free again.
create function private.set_username(p_username text) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  update public.profiles set username = lower(trim(p_username)) where id = private.me();
exception when unique_violation then
  raise exception 'the username is taken' using errcode = 'CW017';
end;
$$;
create function public.set_username(p_username text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_username(p_username) $$;

-- As before; and friends see a new username.
create or replace trigger profile_changed after update of display_name, avatar_path, username on public.profiles
  for each row when (
    old.display_name is distinct from new.display_name
    or old.avatar_path is distinct from new.avatar_path
    or old.username is distinct from new.username
  ) execute function private.profile_changed();

revoke all on function private.username_for(text), private.create_profile(),
  private.finish_sign_up(text, text), private.set_username(text), public.set_username(text)
  from public, anon, authenticated, service_role;
grant execute on function private.finish_sign_up(text, text), private.set_username(text),
  public.set_username(text) to authenticated;
