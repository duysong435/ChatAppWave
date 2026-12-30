-- Moments: a picture or some words that the author's friends see for 24 hours.
-- The author learns who saw them. The words are sealed as those of messages are.
--
-- The tables are reached through the functions below only. A picture is in the
-- bucket `chat-media` at "<author>/<moment>".

create table private.moments (
  id uuid primary key,
  author_id uuid not null references public.profiles (id) on delete cascade,
  -- Null: a picture without words.
  sealed bytea,
  -- Of the picture; null: words only.
  width integer check (width between 1 and 20000),
  height integer check (height between 1 and 20000),
  -- What is behind words without a picture: the app knows the colors.
  color smallint not null default 0 check (color between 0 and 31),
  created_at timestamptz not null default now(),
  check ((width is null) = (height is null)),
  check (sealed is not null or width is not null)
);
create index moments_author_idx on private.moments (author_id, created_at);
create index moments_created_idx on private.moments (created_at);

create table private.moment_views (
  moment_id uuid not null references private.moments (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  seen_at timestamptz not null default now(),
  primary key (moment_id, user_id)
);
create index moment_views_user_idx on private.moment_views (user_id);

alter table private.moments enable row level security;
alter table private.moment_views enable row level security;
revoke all on private.moments, private.moment_views from public, anon, authenticated, service_role;

create function private.can_see_moment(p_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.moments m
    where m.id = p_id and m.created_at > now() - interval '24 hours'
      and (m.author_id = auth.uid() or private.are_friends(auth.uid(), m.author_id))
  );
$$;

-- The caller's and their friends', the first of them first. Only the author
-- learns how many saw one.
create function private.list_moments()
returns table (
  id uuid, author_id uuid, body text, width integer, height integer, color smallint,
  created_at timestamptz, seen boolean, views bigint
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  return query
    select m.id, m.author_id, private.unseal(m.sealed), m.width, m.height, m.color, m.created_at,
           m.author_id = v_me
             or exists (select 1 from private.moment_views v where v.moment_id = m.id and v.user_id = v_me),
           case when m.author_id = v_me
             then (select count(*) from private.moment_views v where v.moment_id = m.id) else 0 end
    from (
      select v_me as user_id
      union all
      select f.high_id from public.friendships f where f.low_id = v_me and f.accepted
      union all
      select f.low_id from public.friendships f where f.high_id = v_me and f.accepted
    ) author
    join private.moments m on m.author_id = author.user_id
    where m.created_at > now() - interval '24 hours'
    order by m.created_at, m.id;
end;
$$;

-- The id comes from the device, so that a retried one is not there twice.
-- With `p_width` and `p_height` it has a picture, uploaded already.
create function private.create_moment(
  p_id uuid, p_body text, p_width integer, p_height integer, p_color integer
) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_body text := private.post_words(p_body, 500);
begin
  -- One at a time, so that the count holds.
  perform pg_advisory_xact_lock(hashtextextended('moment:' || v_me::text, 0));
  if exists (select 1 from private.moments where id = p_id and author_id = v_me) then
    return;
  end if;
  if (select count(*) from private.moments
      where author_id = v_me and created_at > now() - interval '24 hours') >= 30 then
    raise exception 'too many moments' using errcode = 'CW036';
  end if;
  if p_width is not null and not exists (
    select 1 from storage.objects o
    where o.bucket_id = 'chat-media' and o.name = v_me::text || '/' || p_id::text
  ) then
    raise exception 'the picture is not there' using errcode = 'CW005';
  end if;
  insert into private.moments (id, author_id, sealed, width, height, color)
    values (p_id, v_me, case when v_body is not null then private.seal(v_body) end,
            p_width, p_height, coalesce(p_color, 0));
end;
$$;

create function private.see_moment(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_see_moment(p_id) then
    raise exception 'no such moment' using errcode = 'CW005';
  end if;
  insert into private.moment_views (moment_id, user_id)
    select m.id, v_me from private.moments m where m.id = p_id and m.author_id <> v_me
    on conflict do nothing;
end;
$$;

-- For its author; the last who saw it first.
create function private.moment_viewers(p_id uuid)
returns table (user_id uuid, display_name text, seen_at timestamptz)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  return query
    select p.id, p.display_name, v.seen_at
    from private.moments m
    join private.moment_views v on v.moment_id = m.id
    join public.profiles p on p.id = v.user_id
    where m.id = p_id and m.author_id = v_me
    order by v.seen_at desc, p.id;
end;
$$;

-- Its picture is deleted by the app, or by `lost_files` later.
create function private.delete_moment(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.moments where id = p_id and author_id = private.me();
  if not found then
    raise exception 'no such moment' using errcode = 'CW005';
  end if;
end;
$$;

-- As before, and moments.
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

create function private.can_see_moment_picture(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.moments m
    where m.id = private.path_id(p_name, 2) and m.author_id = private.path_id(p_name, 1)
      and private.can_see_moment(m.id)
  );
$$;

create policy "who sees a moment sees its picture" on storage.objects
  for select to authenticated
  using (bucket_id = 'chat-media' and private.can_see_moment_picture(name));

-- As before, and not the pictures of moments that still show.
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
  limit 100
$$;

select cron.schedule('forget-old-moments', '*/10 * * * *',
  $$delete from private.moments where created_at < now() - interval '24 hours'$$);

-- The API --------------------------------------------------------------------

create function public.list_moments()
returns table (
  id uuid, author_id uuid, body text, width integer, height integer, color smallint,
  created_at timestamptz, seen boolean, views bigint
)
language sql stable security invoker set search_path = ''
as $$ select * from private.list_moments() $$;

create function public.create_moment(
  p_id uuid, p_body text default null, p_width integer default null, p_height integer default null,
  p_color integer default 0
) returns void
language sql security invoker set search_path = ''
as $$ select private.create_moment(p_id, p_body, p_width, p_height, p_color) $$;

create function public.see_moment(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.see_moment(p_id) $$;

create function public.moment_viewers(p_id uuid)
returns table (user_id uuid, display_name text, seen_at timestamptz)
language sql stable security invoker set search_path = ''
as $$ select * from private.moment_viewers(p_id) $$;

create function public.delete_moment(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.delete_moment(p_id) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.can_see_moment(uuid), private.can_see_moment_picture(text), private.list_moments(),
  private.create_moment(uuid, text, integer, integer, integer), private.see_moment(uuid),
  private.moment_viewers(uuid), private.delete_moment(uuid),
  public.list_moments(), public.create_moment(uuid, text, integer, integer, integer),
  public.see_moment(uuid), public.moment_viewers(uuid), public.delete_moment(uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.can_see_moment_picture(text), private.list_moments(),
  private.create_moment(uuid, text, integer, integer, integer), private.see_moment(uuid),
  private.moment_viewers(uuid), private.delete_moment(uuid),
  public.list_moments(), public.create_moment(uuid, text, integer, integer, integer),
  public.see_moment(uuid), public.moment_viewers(uuid), public.delete_moment(uuid)
  to authenticated;
