-- A snap is seen once by those who got it. For five minutes after that it is
-- still listed, as seen, and its picture can be fetched: the page that shows it
-- is open. Then only its author has it.

create function private.snap_is_open(p_seen_at timestamptz) returns boolean
language sql stable set search_path = ''
as $$ select p_seen_at is null or p_seen_at > now() - interval '5 minutes' $$;

revoke all on function private.snap_is_open(timestamptz) from public, anon, authenticated, service_role;

-- As before, and not those the caller saw.
create or replace function private.list_snaps(p_before timestamptz, p_before_id uuid)
returns table (
  id uuid, author_id uuid, author_name text, author_picture text, body text, width integer, height integer,
  created_at timestamptz, seen boolean, reaction text, people bigint, views bigint, reactions text[]
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  return query
    with own as (
      select s.id, s.created_at, true as seen, null::text as reaction
      from private.snaps s
      where s.author_id = v_me
        and (p_before is null or (s.created_at, s.id) < (p_before, p_before_id))
      order by s.created_at desc, s.id desc limit 30
    ), got as (
      select p.snap_id, p.created_at, p.seen_at is not null, p.reaction
      from private.snap_people p
      join private.snaps s on s.id = p.snap_id
      where p.user_id = v_me and private.are_friends(v_me, s.author_id)
        and private.snap_is_open(p.seen_at)
        and (p_before is null or (p.created_at, p.snap_id) < (p_before, p_before_id))
      order by p.created_at desc, p.snap_id desc limit 30
    ), page as (
      select * from own union all select * from got
      order by 2 desc, 1 desc limit 30
    )
    select s.id, s.author_id, a.display_name, a.avatar_path, coalesce(private.unseal(s.sealed), ''), s.width, s.height,
           s.created_at, page.seen, page.reaction,
           coalesce(told.people, 0), coalesce(told.views, 0), coalesce(told.reactions, '{}')
    from page
    join private.snaps s on s.id = page.id
    join public.profiles a on a.id = s.author_id
    left join lateral (
      select count(*) as people, count(p.seen_at) as views,
             array_agg(p.reaction order by p.seen_at) filter (where p.reaction is not null) as reactions
      from private.snap_people p where p.snap_id = s.id
    ) told on s.author_id = v_me
    order by s.created_at desc, s.id desc;
end;
$$;

-- As before, and not to those who saw it.
create or replace function private.can_see_snap_picture(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.snaps s
    where s.id = private.path_id(p_name, 2) and s.author_id = private.path_id(p_name, 1)
      and private.can_see_snap(s.id)
      and (s.author_id = auth.uid() or exists (
        select 1 from private.snap_people p
        where p.snap_id = s.id and p.user_id = auth.uid() and private.snap_is_open(p.seen_at)
      ))
  );
$$;
