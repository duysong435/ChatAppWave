-- The feed: the posts of the caller and of their friends, the latest first.

-- These posts as `p_me` sees them. Whether they may is for the caller to know.
create function private.shown_posts(p_me uuid, p_ids uuid[])
returns table (
  id uuid, author_id uuid, body text, pictures jsonb, audience text,
  created_at timestamptz, edited_at timestamptz, likes bigint, liked boolean, comments bigint
)
language sql stable security definer set search_path = ''
as $$
  select p.id, p.author_id, private.unseal(p.sealed),
         coalesce((
           select jsonb_agg(jsonb_build_object('id', i.id, 'width', i.width, 'height', i.height) order by i.place)
           from private.post_pictures i where i.post_id = p.id
         ), '[]'),
         p.audience, p.created_at, p.edited_at,
         (select count(*) from private.post_likes l where l.post_id = p.id),
         exists (select 1 from private.post_likes l where l.post_id = p.id and l.user_id = p_me),
         (select count(*) from private.post_comments c
           where c.post_id = p.id and not private.blocked_between(p_me, c.author_id))
  from private.posts p
  where p.id = any (p_ids)
  order by p.created_at desc, p.id desc;
$$;

-- As before.
create or replace function private.list_posts(p_user_id uuid, p_before timestamptz, p_before_id uuid)
returns table (
  id uuid, author_id uuid, body text, pictures jsonb, audience text,
  created_at timestamptz, edited_at timestamptz, likes bigint, liked boolean, comments bigint
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if v_me <> p_user_id and not private.are_friends(v_me, p_user_id) then
    return;
  end if;
  return query select * from private.shown_posts(v_me, array(
    select p.id from private.posts p
    where p.author_id = p_user_id
      and (p.author_id = v_me or p.audience = 'friends')
      and (p_before is null or (p.created_at, p.id) < (p_before, p_before_id))
    order by p.created_at desc, p.id desc
    limit 20
  ));
end;
$$;

-- 20 at a time, as `list_posts`. The latest 20 of each person are looked up
-- by the index, so that somebody's many old posts cost nothing.
create function private.list_feed(p_before timestamptz, p_before_id uuid)
returns table (
  id uuid, author_id uuid, body text, pictures jsonb, audience text,
  created_at timestamptz, edited_at timestamptz, likes bigint, liked boolean, comments bigint
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  return query select * from private.shown_posts(v_me, array(
    select latest.id
    from (
      select v_me as user_id
      union all
      select f.high_id from public.friendships f where f.low_id = v_me and f.accepted
      union all
      select f.low_id from public.friendships f where f.high_id = v_me and f.accepted
    ) author
    cross join lateral (
      select p.id, p.created_at from private.posts p
      where p.author_id = author.user_id
        and (p.author_id = v_me or p.audience = 'friends')
        and (p_before is null or (p.created_at, p.id) < (p_before, p_before_id))
      order by p.created_at desc, p.id desc
      limit 20
    ) latest
    order by latest.created_at desc, latest.id desc
    limit 20
  ));
end;
$$;

create function public.list_feed(p_before timestamptz default null, p_before_id uuid default null)
returns table (
  id uuid, author_id uuid, body text, pictures jsonb, audience text,
  created_at timestamptz, edited_at timestamptz, likes bigint, liked boolean, comments bigint
)
language sql stable security invoker set search_path = ''
as $$ select * from private.list_feed(p_before, p_before_id) $$;

revoke all on function
  private.shown_posts(uuid, uuid[]), private.list_feed(timestamptz, uuid), public.list_feed(timestamptz, uuid)
  from public, anon, authenticated, service_role;
grant execute on function private.list_feed(timestamptz, uuid), public.list_feed(timestamptz, uuid)
  to authenticated;
