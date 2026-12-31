-- Snaps: pictures taken on the spot and sent to friends, all of them or some.
-- They stay until their author deletes them. Those who got one may give it a
-- reaction; the author learns who saw it. The words are sealed as those of
-- messages are.
--
-- The tables are reached through the functions below only. A picture is in the
-- bucket `chat-media` at "<author>/<snap>".
--
-- Errors the app explains: CW040 nobody to send to, CW041 too many in a day.

create table private.snaps (
  id uuid primary key,
  author_id uuid not null references public.profiles (id) on delete cascade,
  -- Null: a picture without words.
  sealed bytea,
  -- In pixels.
  width integer not null check (width between 1 and 20000),
  height integer not null check (height between 1 and 20000),
  created_at timestamptz not null default now()
);
create index snaps_author_idx on private.snaps (author_id, created_at desc, id desc);

-- Who got one: the friends of that time, whoever is one later.
create table private.snap_people (
  snap_id uuid not null references private.snaps (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  -- As in `private.snaps`, for the order.
  created_at timestamptz not null,
  seen_at timestamptz,
  reaction text check (char_length(reaction) between 1 and 16),
  primary key (snap_id, user_id)
);
create index snap_people_user_idx on private.snap_people (user_id, created_at desc, snap_id desc);

alter table private.snaps enable row level security;
alter table private.snap_people enable row level security;
revoke all on private.snaps, private.snap_people from public, anon, authenticated, service_role;

-- Nobody sees those of somebody who is no friend any more.
create function private.can_see_snap(p_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.snaps s
    where s.id = p_id and (
      s.author_id = auth.uid()
      or (private.are_friends(auth.uid(), s.author_id)
        and exists (select 1 from private.snap_people p where p.snap_id = s.id and p.user_id = auth.uid()))
    )
  );
$$;

-- Tells the apps of these people that are open to look again.
create function private.tell_of_snaps(p_users uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  perform realtime.send('{}'::jsonb, 'snap', 'user:' || u, true) from unnest(p_users) u;
exception when others then
  -- They see it when they come back to the app.
  raise warning 'snaps: %', sqlerrm;
end;
$$;

-- Thirty of the caller's own and of those they got, the latest first: those
-- before `p_before` and `p_before_id`. How many got one and saw it, and what
-- they gave it, only its author learns.
create function private.list_snaps(p_before timestamptz, p_before_id uuid)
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

-- The id comes from the device, so that a retried one is not there twice. The
-- picture is uploaded already. `p_to`: the friends who get it; null: all.
create function private.create_snap(p_id uuid, p_body text, p_width integer, p_height integer, p_to uuid[])
returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_body text := private.post_words(p_body, 100);
  v_now timestamptz := now();
  v_people uuid[];
begin
  -- One at a time, so that the count holds.
  perform pg_advisory_xact_lock(hashtextextended('snap:' || v_me::text, 0));
  if exists (select 1 from private.snaps where id = p_id and author_id = v_me) then
    return;
  end if;
  if (select count(*) from private.snaps
      where author_id = v_me and created_at > v_now - interval '24 hours') >= 50 then
    raise exception 'too many snaps' using errcode = 'CW041';
  end if;
  if not exists (
    select 1 from storage.objects o
    where o.bucket_id = 'chat-media' and o.name = v_me::text || '/' || p_id::text
  ) then
    raise exception 'the picture is not there' using errcode = 'CW005';
  end if;
  select array_agg(friend.id) into v_people
    from (
      select f.high_id as id from public.friendships f where f.low_id = v_me and f.accepted
      union all
      select f.low_id from public.friendships f where f.high_id = v_me and f.accepted
    ) friend
    where p_to is null or friend.id = any (p_to);
  if v_people is null then
    raise exception 'nobody to send to' using errcode = 'CW040';
  end if;
  insert into private.snaps (id, author_id, sealed, width, height, created_at)
    values (p_id, v_me, case when v_body is not null then private.seal(v_body) end, p_width, p_height, v_now);
  insert into private.snap_people (snap_id, user_id, created_at)
    select p_id, u, v_now from unnest(v_people) u;
  perform private.tell_of_snaps(v_people || v_me);
  -- A snap must not fail because nobody can be told of it.
  begin
    if exists (select 1 from private.push_devices d where d.user_id = any (v_people)) then
      perform private.push(jsonb_build_object('snap_id', p_id));
    end if;
  exception when others then
    raise warning 'push: %', sqlerrm;
  end;
end;
$$;

create function private.see_snap(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_see_snap(p_id) then
    raise exception 'no such snap' using errcode = 'CW005';
  end if;
  update private.snap_people set seen_at = now() where snap_id = p_id and user_id = v_me and seen_at is null;
end;
$$;

-- Null takes it back.
create function private.react_to_snap(p_id uuid, p_reaction text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_see_snap(p_id) then
    raise exception 'no such snap' using errcode = 'CW005';
  end if;
  update private.snap_people set reaction = p_reaction, seen_at = coalesce(seen_at, now())
    where snap_id = p_id and user_id = v_me and reaction is distinct from p_reaction;
  if found then
    perform private.tell_of_snaps(array(select s.author_id from private.snaps s where s.id = p_id));
  end if;
end;
$$;

-- For its author: who got it, those who gave it something first, then those who
-- saw it.
create function private.snap_viewers(p_id uuid)
returns table (user_id uuid, display_name text, seen_at timestamptz, reaction text)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  return query
    select p.id, p.display_name, g.seen_at, g.reaction
    from private.snaps s
    join private.snap_people g on g.snap_id = s.id
    join public.profiles p on p.id = g.user_id
    where s.id = p_id and s.author_id = v_me
    order by g.reaction is null, g.seen_at desc nulls last, p.display_name, p.id;
end;
$$;

-- Its picture is deleted by the app, or by `lost_files` later.
create function private.delete_snap(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_people uuid[] := array(
    select p.user_id from private.snap_people p join private.snaps s on s.id = p.snap_id
    where s.id = p_id and s.author_id = v_me
  );
begin
  delete from private.snaps where id = p_id and author_id = v_me;
  if not found then
    raise exception 'no such snap' using errcode = 'CW005';
  end if;
  perform private.tell_of_snaps(v_people || v_me);
end;
$$;

-- The devices of those who got one. `quiet`: only the picture on the home screen
-- changes. One that hides what notifications say gets neither name nor picture.
create function private.snap_push_targets(p_snap_id uuid)
returns table (token text, title text, body text, picture text, at bigint, hides boolean, quiet boolean)
language sql stable security definer set search_path = ''
as $$
  select d.token,
         case when d.hides then 'Wave' else coalesce(n.name, a.display_name) end,
         case when not d.hides then private.unseal(s.sealed) end,
         case when not d.hides then s.author_id::text || '/' || s.id::text end,
         (extract(epoch from s.created_at) * 1000)::bigint,
         d.hides,
         private.is_quiet(p.user_id, null)
  from private.snaps s
  join public.profiles a on a.id = s.author_id
  join private.snap_people p on p.snap_id = s.id and p.seen_at is null
  join private.push_devices d on d.user_id = p.user_id
  left join public.nicknames n on n.user_id = p.user_id and n.other_id = s.author_id
  where s.id = p_snap_id and private.are_friends(p.user_id, s.author_id);
$$;

-- As before, and snaps.
create or replace function private.report_post(p_id uuid, p_reason text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_reported uuid;
  v_sealed bytea;
  v_pictures jsonb;
  v_note text := 'Bài đăng';
begin
  select p.author_id, p.sealed, (
      select jsonb_agg(p.author_id::text || '/' || i.id::text order by i.place)
      from private.post_pictures i where i.post_id = p.id
    ) into v_reported, v_sealed, v_pictures
    from private.posts p where p.id = p_id and private.can_see_post(p.id);
  if not found then
    v_note := 'Bình luận';
    select c.author_id, c.sealed into v_reported, v_sealed
      from private.post_comments c where c.id = p_id and private.can_see_post(c.post_id);
  end if;
  if v_reported is null then
    v_note := 'Khoảnh khắc';
    select m.author_id, m.sealed, case when m.width is not null
        then jsonb_build_array(m.author_id::text || '/' || m.id::text) end
      into v_reported, v_sealed, v_pictures
      from private.moments m where m.id = p_id and private.can_see_moment(m.id);
  end if;
  if v_reported is null then
    v_note := 'Ảnh nhanh';
    select s.author_id, s.sealed, jsonb_build_array(s.author_id::text || '/' || s.id::text)
      into v_reported, v_sealed, v_pictures
      from private.snaps s where s.id = p_id and private.can_see_snap(s.id);
  end if;
  if v_reported is null or v_reported = v_me then
    raise exception 'nothing to report' using errcode = 'CW005';
  end if;
  -- One at a time, so that the count holds. The same lock and limit as `private.report`.
  perform pg_advisory_xact_lock(hashtextextended('report:' || v_me::text, 0));
  if (select count(*) from private.reports
      where reporter_id = v_me and created_at > now() - interval '1 day') >= 20 then
    raise exception 'too many reports today' using errcode = 'CW016';
  end if;
  insert into private.reports (reporter_id, reported_id, reported_name, reason, note, message_id, sealed, attachment)
    select v_me, p.id, p.display_name, p_reason, v_note, p_id, v_sealed, v_pictures
    from public.profiles p where p.id = v_reported
    on conflict (reporter_id, message_id) where message_id is not null do nothing;
end;
$$;

-- Files ----------------------------------------------------------------------

create function private.can_see_snap_picture(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.snaps s
    where s.id = private.path_id(p_name, 2) and s.author_id = private.path_id(p_name, 1)
      and private.can_see_snap(s.id)
  );
$$;

create policy "who sees a snap sees its picture" on storage.objects
  for select to authenticated
  using (bucket_id = 'chat-media' and private.can_see_snap_picture(name));

-- As before, and not those of snaps.
create or replace function private.lost_files() returns table (path text)
language sql stable security definer set search_path = ''
as $$
  select o.name from storage.objects o
  where o.bucket_id = 'chat-media' and o.owner_id = private.me()::text
    and o.created_at < now() - interval '1 day'
    and private.path_id(o.name, 2) is not null
    and not exists (
      select 1 from public.messages m
      where m.id = private.path_id(o.name, 2) and m.attachment is not null
    )
    and not exists (select 1 from private.post_pictures i where i.id = private.path_id(o.name, 2))
    and not exists (select 1 from private.stickers s where s.id = private.path_id(o.name, 2))
    and not exists (select 1 from private.moments m where m.id = private.path_id(o.name, 2))
    and not exists (select 1 from private.snaps s where s.id = private.path_id(o.name, 2))
  limit 100
$$;

-- The API --------------------------------------------------------------------

create function public.list_snaps(p_before timestamptz default null, p_before_id uuid default null)
returns table (
  id uuid, author_id uuid, author_name text, author_picture text, body text, width integer, height integer,
  created_at timestamptz, seen boolean, reaction text, people bigint, views bigint, reactions text[]
)
language sql stable security invoker set search_path = ''
as $$ select * from private.list_snaps(p_before, p_before_id) $$;

create function public.create_snap(
  p_id uuid, p_width integer, p_height integer, p_body text default null, p_to uuid[] default null
) returns void
language sql security invoker set search_path = ''
as $$ select private.create_snap(p_id, p_body, p_width, p_height, p_to) $$;

create function public.see_snap(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.see_snap(p_id) $$;

create function public.react_to_snap(p_id uuid, p_reaction text default null) returns void
language sql security invoker set search_path = ''
as $$ select private.react_to_snap(p_id, p_reaction) $$;

create function public.snap_viewers(p_id uuid)
returns table (user_id uuid, display_name text, seen_at timestamptz, reaction text)
language sql stable security invoker set search_path = ''
as $$ select * from private.snap_viewers(p_id) $$;

create function public.delete_snap(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.delete_snap(p_id) $$;

create function public.snap_push_targets(p_snap_id uuid)
returns table (token text, title text, body text, picture text, at bigint, hides boolean, quiet boolean)
language sql stable security invoker set search_path = ''
as $$ select * from private.snap_push_targets(p_snap_id) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.can_see_snap(uuid), private.can_see_snap_picture(text), private.tell_of_snaps(uuid[]),
  private.list_snaps(timestamptz, uuid), private.create_snap(uuid, text, integer, integer, uuid[]),
  private.see_snap(uuid), private.react_to_snap(uuid, text), private.snap_viewers(uuid),
  private.delete_snap(uuid), private.snap_push_targets(uuid),
  public.list_snaps(timestamptz, uuid), public.create_snap(uuid, integer, integer, text, uuid[]),
  public.see_snap(uuid), public.react_to_snap(uuid, text), public.snap_viewers(uuid),
  public.delete_snap(uuid), public.snap_push_targets(uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.can_see_snap_picture(text),
  private.list_snaps(timestamptz, uuid), private.create_snap(uuid, text, integer, integer, uuid[]),
  private.see_snap(uuid), private.react_to_snap(uuid, text), private.snap_viewers(uuid), private.delete_snap(uuid),
  public.list_snaps(timestamptz, uuid), public.create_snap(uuid, integer, integer, text, uuid[]),
  public.see_snap(uuid), public.react_to_snap(uuid, text), public.snap_viewers(uuid), public.delete_snap(uuid)
  to authenticated;
grant execute on function private.snap_push_targets(uuid), public.snap_push_targets(uuid) to service_role;
