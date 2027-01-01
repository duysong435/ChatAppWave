-- Snaps: who got one has 24 hours to see it; its author keeps it. All of the last
-- 24 hours are listed at once, so that none that waits is behind the user's own.
-- And the author is notified when somebody gives one a reaction.

-- Whether its author was notified of it: once, however often it changes.
alter table private.snap_people add column told boolean not null default false;

-- Whether who got it can see it, or still has the page open that shows it.
create function private.snap_is_open(p_seen_at timestamptz, p_created_at timestamptz) returns boolean
language sql stable set search_path = ''
as $$
  select case when p_seen_at is null then p_created_at > now() - interval '24 hours'
              else p_seen_at > now() - interval '5 minutes' end
$$;

-- As before, and nobody sees one that they did not see in time: it cannot be
-- opened again by saying that it was seen.
create or replace function private.can_see_snap(p_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.snaps s
    where s.id = p_id and (
      s.author_id = auth.uid()
      or (private.are_friends(auth.uid(), s.author_id)
        and exists (
          select 1 from private.snap_people p
          where p.snap_id = s.id and p.user_id = auth.uid()
            and (p.seen_at is not null or private.snap_is_open(p.seen_at, p.created_at))
        ))
    )
  );
$$;

-- As before, and the first page holds all of the last 24 hours, up to 200: the
-- user's own are 50 at most. Later pages hold thirty.
create or replace function private.list_snaps(p_before timestamptz, p_before_id uuid)
returns table (
  id uuid, author_id uuid, author_name text, author_picture text, body text, width integer, height integer,
  created_at timestamptz, seen boolean, reaction text, people bigint, views bigint, reactions text[]
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_most bigint := 30;
begin
  if p_before is null then
    select greatest(30, least(200,
      (select count(*) from private.snaps s
       where s.author_id = v_me and s.created_at > now() - interval '24 hours')
      + (select count(*) from private.snap_people p
         where p.user_id = v_me and p.created_at > now() - interval '24 hours'
           and private.snap_is_open(p.seen_at, p.created_at)))) into v_most;
  end if;
  return query
    with own as (
      select s.id, s.created_at, true as seen, null::text as reaction
      from private.snaps s
      where s.author_id = v_me
        and (p_before is null or (s.created_at, s.id) < (p_before, p_before_id))
      order by s.created_at desc, s.id desc limit v_most
    ), got as (
      select p.snap_id, p.created_at, p.seen_at is not null, p.reaction
      from private.snap_people p
      join private.snaps s on s.id = p.snap_id
      where p.user_id = v_me and private.are_friends(v_me, s.author_id)
        and private.snap_is_open(p.seen_at, p.created_at)
        and (p_before is null or (p.created_at, p.snap_id) < (p_before, p_before_id))
      order by p.created_at desc, p.snap_id desc limit v_most
    ), page as (
      select * from own union all select * from got
      order by 2 desc, 1 desc limit v_most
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

-- As before, and not to those who did not see it in time.
create or replace function private.can_see_snap_picture(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.snaps s
    where s.id = private.path_id(p_name, 2) and s.author_id = private.path_id(p_name, 1)
      and private.can_see_snap(s.id)
      and (s.author_id = auth.uid() or exists (
        select 1 from private.snap_people p
        where p.snap_id = s.id and p.user_id = auth.uid() and private.snap_is_open(p.seen_at, p.created_at)
      ))
  );
$$;

drop function private.snap_is_open(timestamptz);

-- As before, and the author's devices are told of the first one from each.
create or replace function private.react_to_snap(p_id uuid, p_reaction text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_author uuid;
begin
  if not private.can_see_snap(p_id) then
    raise exception 'no such snap' using errcode = 'CW005';
  end if;
  update private.snap_people set reaction = p_reaction, seen_at = coalesce(seen_at, now())
    where snap_id = p_id and user_id = v_me and reaction is distinct from p_reaction;
  if not found then
    return;
  end if;
  select s.author_id into v_author from private.snaps s where s.id = p_id;
  perform private.tell_of_snaps(array[v_author]);
  if p_reaction is null then
    return;
  end if;
  update private.snap_people set told = true where snap_id = p_id and user_id = v_me and not told;
  if not found then
    return;
  end if;
  -- A reaction must not fail because nobody can be told of it.
  begin
    if exists (select 1 from private.push_devices d where d.user_id = v_author) then
      perform private.push(jsonb_build_object('reacted_snap', p_id, 'user_id', v_me));
    end if;
  exception when others then
    raise warning 'push: %', sqlerrm;
  end;
end;
$$;

-- The devices of the author of a snap that `p_user_id` gave a reaction. None once
-- it was taken back.
create function private.snap_reaction_push_targets(p_snap_id uuid, p_user_id uuid)
returns table (token text, title text, body text)
language sql stable security definer set search_path = ''
as $$
  select d.token,
         case when d.hides then 'Wave' else coalesce(n.name, r.display_name) end,
         case when d.hides then 'Có người thả cảm xúc vào ảnh nhanh của bạn'
              else 'Đã thả ' || p.reaction || ' vào ảnh nhanh của bạn'
                || case when others.count > 0 then ', cùng ' || others.count || ' người khác' else '' end end
  from private.snap_people p
  join private.snaps s on s.id = p.snap_id
  join public.profiles r on r.id = p.user_id
  join private.push_devices d on d.user_id = s.author_id
  left join public.nicknames n on n.user_id = s.author_id and n.other_id = p.user_id
  cross join lateral (
    select count(*) as count from private.snap_people o
    where o.snap_id = s.id and o.user_id <> p.user_id and o.reaction is not null
  ) others
  where p.snap_id = p_snap_id and p.user_id = p_user_id and p.reaction is not null
    and private.are_friends(s.author_id, p.user_id)
    and not private.is_quiet(s.author_id, null);
$$;

create function public.snap_reaction_push_targets(p_snap_id uuid, p_user_id uuid)
returns table (token text, title text, body text)
language sql stable security invoker set search_path = ''
as $$ select * from private.snap_reaction_push_targets(p_snap_id, p_user_id) $$;

revoke all on function
  private.snap_is_open(timestamptz, timestamptz),
  private.snap_reaction_push_targets(uuid, uuid), public.snap_reaction_push_targets(uuid, uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.snap_reaction_push_targets(uuid, uuid), public.snap_reaction_push_targets(uuid, uuid)
  to service_role;
