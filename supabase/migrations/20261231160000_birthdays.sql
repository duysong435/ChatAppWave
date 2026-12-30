-- Birthdays, a day and a month, which friends see.

create table private.birthdays (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  month smallint not null,
  day smallint not null,
  -- 2000 had a 29 February.
  check (month between 1 and 12 and day between 1 and
    extract(day from make_date(2000, month, 1) + interval '1 month' - interval '1 day'))
);
alter table private.birthdays enable row level security;
revoke all on private.birthdays from public, anon, authenticated, service_role;

-- Nulls: the user has none any more.
create function private.set_birthday(p_month integer, p_day integer) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if p_month is null and p_day is null then
    delete from private.birthdays where user_id = v_me;
  else
    insert into private.birthdays values (v_me, p_month, p_day)
      on conflict (user_id) do update set month = excluded.month, day = excluded.day;
  end if;
end;
$$;

-- The caller's own, and their friends'.
create function private.birthdays() returns table (user_id uuid, month smallint, day smallint)
language sql stable security definer set search_path = ''
as $$
  select b.user_id, b.month, b.day from private.birthdays b
  where b.user_id = auth.uid() or exists (
    select 1 from public.friendships f
    where f.accepted and f.low_id = least(b.user_id, auth.uid()) and f.high_id = greatest(b.user_id, auth.uid())
  );
$$;

create function public.set_birthday(p_month integer, p_day integer) returns void
language sql security invoker set search_path = ''
as $$ select private.set_birthday(p_month, p_day) $$;
create function public.birthdays() returns table (user_id uuid, month smallint, day smallint)
language sql stable security invoker set search_path = ''
as $$ select * from private.birthdays() $$;

revoke all on function
  private.set_birthday(integer, integer), private.birthdays(),
  public.set_birthday(integer, integer), public.birthdays()
  from public, anon, authenticated, service_role;
grant execute on function
  private.set_birthday(integer, integer), private.birthdays(),
  public.set_birthday(integer, integer), public.birthdays() to authenticated;
