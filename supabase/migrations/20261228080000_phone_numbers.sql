-- Finding friends by phone number.
--
-- A number is what its user typed: nothing proves it is theirs, so several
-- users may give the same one, and the app says so. It is not in `profiles`,
-- which every user can read: others only learn that a number they already
-- have is somebody's here. Who gives no number is not found by one.

create table private.phones (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  phone text not null check (phone ~ '^\+[1-9][0-9]{7,14}$')
);
create index phones_phone_idx on private.phones (phone);

-- How many numbers each user asked about today: trying out all numbers must
-- not tell who is here. The numbers themselves are not kept.
create table private.phone_lookups (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  day date not null default current_date,
  numbers integer not null
);

alter table private.phones enable row level security;
alter table private.phone_lookups enable row level security;
revoke all on private.phones, private.phone_lookups from public, anon, authenticated, service_role;

create function private.my_phone() returns text
language sql stable security definer set search_path = ''
as $$ select phone from private.phones where user_id = private.me() $$;

-- Null takes the number away.
create function private.set_phone(p_phone text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if p_phone is null then
    delete from private.phones where user_id = v_me;
  else
    insert into private.phones (user_id, phone) values (v_me, p_phone)
      on conflict (user_id) do update set phone = excluded.phone;
  end if;
end;
$$;

-- Who gave one of these numbers, but for the caller and whoever blocked or
-- was blocked by them. At most 500 numbers at once and 5000 a day.
create function private.find_by_phone(p_phones text[])
returns table (phone text, id uuid, username text, display_name text, avatar_path text)
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_count integer := coalesce(cardinality(p_phones), 0);
  v_today integer;
begin
  if v_count = 0 then
    return;
  end if;
  if v_count > 500 then
    raise exception 'too many numbers at once' using errcode = '22023';
  end if;
  insert into private.phone_lookups as l (user_id, numbers) values (v_me, v_count)
    on conflict (user_id) do update set
      numbers = case when l.day = current_date then l.numbers else 0 end + excluded.numbers,
      day = current_date
    returning l.numbers into v_today;
  if v_today > 5000 then
    raise exception 'too many numbers today' using errcode = 'CW010';
  end if;
  return query
    select f.phone, p.id, p.username, p.display_name, p.avatar_path
    from private.phones f
    join public.profiles p on p.id = f.user_id
    where f.phone = any (p_phones) and f.user_id <> v_me
      and not private.blocked_between(v_me, f.user_id)
    order by p.display_name, p.id
    limit 1000;
end;
$$;

create function public.my_phone() returns text
language sql stable security invoker set search_path = ''
as $$ select private.my_phone() $$;
create function public.set_phone(p_phone text) returns void
language sql security invoker set search_path = ''
as $$ select private.set_phone(p_phone) $$;
create function public.find_by_phone(p_phones text[])
returns table (phone text, id uuid, username text, display_name text, avatar_path text)
language sql security invoker set search_path = ''
as $$ select * from private.find_by_phone(p_phones) $$;

revoke all on function
  private.my_phone(), private.set_phone(text), private.find_by_phone(text[]),
  public.my_phone(), public.set_phone(text), public.find_by_phone(text[])
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_phone(), private.set_phone(text), private.find_by_phone(text[]),
  public.my_phone(), public.set_phone(text), public.find_by_phone(text[])
  to authenticated;
