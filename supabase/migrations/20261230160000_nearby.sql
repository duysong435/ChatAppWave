-- Finding people nearby.
--
-- Who looks around is seen by the others who do, for an hour: nobody watches
-- without being seen. Only the middle of a cell of about 1 km is kept, never
-- the place itself, so that measuring from several sides does not lead to
-- somebody's door. Others learn a rounded distance, never the cell.

create table private.places (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  lat double precision not null check (lat between -90 and 90),
  lon double precision not null check (lon between -180 and 180),
  at timestamptz not null default now()
);
create index places_lat_idx on private.places (lat);
create index places_at_idx on private.places (at);

-- How often each user looked around today: made-up places must not sweep the
-- country. Where they looked from is not kept.
create table private.place_looks (
  user_id uuid primary key references public.profiles (id) on delete cascade,
  day date not null default current_date,
  looks integer not null
);

alter table private.places enable row level security;
alter table private.place_looks enable row level security;
revoke all on private.places, private.place_looks from public, anon, authenticated, service_role;

-- Between two places, over the ground.
create function private.km_between(p_lat1 double precision, p_lon1 double precision, p_lat2 double precision, p_lon2 double precision)
returns double precision
language sql immutable security invoker set search_path = ''
as $$
  select 2 * 6371 * asin(least(1, sqrt(
    sind((p_lat2 - p_lat1) / 2) ^ 2
      + cosd(p_lat1) * cosd(p_lat2) * sind((p_lon2 - p_lon1) / 2) ^ 2
  )))
$$;

-- Seconds until the caller is no longer seen; null while they are not.
create function private.nearby_left() returns integer
language sql stable security definer set search_path = ''
as $$
  select ceil(extract(epoch from at + interval '1 hour' - now()))::integer
  from private.places
  where user_id = private.me() and at > now() - interval '1 hour'
$$;

-- Who else looked around within 20 km in the last hour, but for whoever blocked
-- or was blocked by the caller. Nobody, unless the caller is seen as well. Two
-- cells apart is as close as this can tell, hence no less than 2 km.
create function private.people_nearby()
returns table (id uuid, username text, display_name text, avatar_path text, km integer)
language sql stable security definer set search_path = ''
as $$
  select p.id, p.username, p.display_name, p.avatar_path, greatest(2, round(d.km))::integer
  from private.places me
  join private.places o on o.user_id <> me.user_id and o.lat between me.lat - 0.2 and me.lat + 0.2
  cross join lateral (select private.km_between(me.lat, me.lon, o.lat, o.lon) as km) d
  join public.profiles p on p.id = o.user_id
  where me.user_id = private.me()
    and me.at > now() - interval '1 hour'
    and o.at > now() - interval '1 hour'
    and d.km <= 20
    and not private.blocked_between(me.user_id, o.user_id)
  order by greatest(2, round(d.km)), p.display_name, p.id
  limit 100
$$;

-- Shows the caller around this place for an hour, and tells who is there. At
-- most 40 times a day.
create function private.look_around(p_lat double precision, p_lon double precision)
returns table (id uuid, username text, display_name text, avatar_path text, km integer)
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_today integer;
begin
  -- Also refuses null and NaN.
  if (p_lat between -90 and 90 and p_lon between -180 and 180) is not true then
    raise exception 'no such place' using errcode = '22023';
  end if;
  insert into private.place_looks as l (user_id, looks) values (v_me, 1)
    on conflict (user_id) do update set
      looks = case when l.day = current_date then l.looks else 0 end + 1,
      day = current_date
    returning l.looks into v_today;
  if v_today > 40 then
    raise exception 'looked around too often today' using errcode = 'CW018';
  end if;
  insert into private.places (user_id, lat, lon)
    values (v_me, round(p_lat::numeric, 2)::double precision, round(p_lon::numeric, 2)::double precision)
    on conflict (user_id) do update set lat = excluded.lat, lon = excluded.lon, at = now();
  return query select * from private.people_nearby();
end;
$$;

-- Nobody sees the caller any more, and where they were is forgotten.
create function private.leave_nearby() returns void
language sql security definer set search_path = ''
as $$ delete from private.places where user_id = private.me() $$;

create function public.nearby_left() returns integer
language sql stable security invoker set search_path = ''
as $$ select private.nearby_left() $$;
create function public.people_nearby()
returns table (id uuid, username text, display_name text, avatar_path text, km integer)
language sql stable security invoker set search_path = ''
as $$ select * from private.people_nearby() $$;
create function public.look_around(p_lat double precision, p_lon double precision)
returns table (id uuid, username text, display_name text, avatar_path text, km integer)
language sql security invoker set search_path = ''
as $$ select * from private.look_around(p_lat, p_lon) $$;
create function public.leave_nearby() returns void
language sql security invoker set search_path = ''
as $$ select private.leave_nearby() $$;

revoke all on function
  private.km_between(double precision, double precision, double precision, double precision),
  private.nearby_left(), private.people_nearby(),
  private.look_around(double precision, double precision), private.leave_nearby(),
  public.nearby_left(), public.people_nearby(),
  public.look_around(double precision, double precision), public.leave_nearby()
  from public, anon, authenticated, service_role;
grant execute on function
  private.nearby_left(), private.people_nearby(),
  private.look_around(double precision, double precision), private.leave_nearby(),
  public.nearby_left(), public.people_nearby(),
  public.look_around(double precision, double precision), public.leave_nearby()
  to authenticated;

-- A place nobody sees any more is not kept.
select cron.schedule('forget-old-places', '*/10 * * * *',
  $$delete from private.places where at < now() - interval '1 hour'$$);
