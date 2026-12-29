-- Posts on a person's page: words and pictures for their friends, or for
-- themselves alone, with likes and comments. Who is no longer a friend no
-- longer sees them. The words are sealed as those of messages are.
--
-- The tables are reached through the functions below only. A picture is in the
-- bucket `chat-media` at "<author>/<picture>".

create table private.posts (
  id uuid primary key,
  author_id uuid not null references public.profiles (id) on delete cascade,
  -- Null: pictures only.
  sealed bytea,
  audience text not null default 'friends' check (audience in ('friends', 'me')),
  created_at timestamptz not null default now(),
  edited_at timestamptz
);
create index posts_author_idx on private.posts (author_id, created_at desc, id desc);

create table private.post_pictures (
  id uuid primary key,
  post_id uuid not null references private.posts (id) on delete cascade,
  place smallint not null,
  width integer not null check (width between 1 and 20000),
  height integer not null check (height between 1 and 20000),
  unique (post_id, place)
);

create table private.post_likes (
  post_id uuid not null references private.posts (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (post_id, user_id)
);
create index post_likes_user_idx on private.post_likes (user_id);

create table private.post_comments (
  id uuid primary key,
  post_id uuid not null references private.posts (id) on delete cascade,
  author_id uuid not null references public.profiles (id) on delete cascade,
  sealed bytea not null,
  created_at timestamptz not null default now()
);
create index post_comments_post_idx on private.post_comments (post_id, created_at desc, id desc);
create index post_comments_author_idx on private.post_comments (author_id);

alter table private.posts enable row level security;
alter table private.post_pictures enable row level security;
alter table private.post_likes enable row level security;
alter table private.post_comments enable row level security;
revoke all on private.posts, private.post_pictures, private.post_likes, private.post_comments
  from public, anon, authenticated, service_role;

-- Reading --------------------------------------------------------------------

create function private.can_see_post(p_id uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.posts p
    where p.id = p_id and (
      p.author_id = auth.uid()
      or (p.audience = 'friends' and private.are_friends(auth.uid(), p.author_id))
    )
  );
$$;

-- The posts of one person that the caller may see, the latest first, 20 at a
-- time: those before the last one the caller has.
create function private.list_posts(p_user_id uuid, p_before timestamptz, p_before_id uuid)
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
  return query
    select p.id, p.author_id, private.unseal(p.sealed),
           coalesce((
             select jsonb_agg(jsonb_build_object('id', i.id, 'width', i.width, 'height', i.height) order by i.place)
             from private.post_pictures i where i.post_id = p.id
           ), '[]'),
           p.audience, p.created_at, p.edited_at,
           (select count(*) from private.post_likes l where l.post_id = p.id),
           exists (select 1 from private.post_likes l where l.post_id = p.id and l.user_id = v_me),
           (select count(*) from private.post_comments c
             where c.post_id = p.id and not private.blocked_between(v_me, c.author_id))
    from private.posts p
    where p.author_id = p_user_id
      and (p.author_id = v_me or p.audience = 'friends')
      and (p_before is null or (p.created_at, p.id) < (p_before, p_before_id))
    order by p.created_at desc, p.id desc
    limit 20;
end;
$$;

-- The last 200, the first of them first. Everybody who sees a post sees what
-- others say of it, but for those they blocked or who blocked them.
create function private.post_comments(p_post_id uuid)
returns table (
  id uuid, body text, created_at timestamptz,
  author_id uuid, username text, display_name text, avatar_path text
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_see_post(p_post_id) then
    raise exception 'no such post' using errcode = 'CW005';
  end if;
  return query
    select l.id, private.unseal(l.sealed), l.created_at, p.id, p.username, p.display_name, p.avatar_path
    from (
      select c.* from private.post_comments c
      where c.post_id = p_post_id and not private.blocked_between(v_me, c.author_id)
      order by c.created_at desc, c.id desc limit 200
    ) l
    join public.profiles p on p.id = l.author_id
    order by l.created_at, l.id;
end;
$$;

-- Writing --------------------------------------------------------------------

create function private.post_words(p_body text, p_most integer) returns text
language plpgsql immutable set search_path = ''
as $$
declare
  v_body text := btrim(coalesce(p_body, ''), E' \t\r\n');
begin
  if char_length(v_body) > p_most then
    raise exception 'too long' using errcode = '22001';
  end if;
  return nullif(v_body, '');
end;
$$;

-- `p_pictures`: [{"id", "width", "height"}], uploaded already. The post's id
-- comes from the device, so that a retried one is not there twice.
create function private.create_post(p_id uuid, p_body text, p_pictures jsonb, p_audience text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_body text := private.post_words(p_body, 5000);
  v_pictures jsonb := coalesce(p_pictures, '[]');
begin
  if exists (select 1 from private.posts where id = p_id and author_id = v_me) then
    return;
  end if;
  if jsonb_typeof(v_pictures) <> 'array' or jsonb_array_length(v_pictures) > 10
    or (v_body is null and jsonb_array_length(v_pictures) = 0) then
    raise exception 'not a post' using errcode = '22023';
  end if;
  insert into private.posts (id, author_id, sealed, audience)
    values (p_id, v_me, case when v_body is not null then private.seal(v_body) end, coalesce(p_audience, 'friends'));
  insert into private.post_pictures (id, post_id, place, width, height)
    select (i.value ->> 'id')::uuid, p_id, i.ordinality,
           (i.value ->> 'width')::integer, (i.value ->> 'height')::integer
    from jsonb_array_elements(v_pictures) with ordinality i;
  if exists (
    select 1 from private.post_pictures i
    where i.post_id = p_id and not exists (
      select 1 from storage.objects o
      where o.bucket_id = 'chat-media' and o.name = v_me::text || '/' || i.id::text
    )
  ) then
    raise exception 'a picture is not there' using errcode = 'CW005';
  end if;
end;
$$;

-- The words and who sees them; the pictures stay.
create function private.edit_post(p_id uuid, p_body text, p_audience text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_body text := private.post_words(p_body, 5000);
  v_post private.posts;
begin
  select * into v_post from private.posts where id = p_id and author_id = v_me for update;
  if not found then
    raise exception 'no such post' using errcode = 'CW005';
  end if;
  if v_body is null and not exists (select 1 from private.post_pictures where post_id = p_id) then
    raise exception 'not a post' using errcode = '22023';
  end if;
  update private.posts set
      audience = coalesce(p_audience, audience),
      sealed = case when v_body is not null then private.seal(v_body) end,
      edited_at = case when coalesce(v_body, '') <> private.unseal(v_post.sealed) then now() else edited_at end
    where id = p_id;
end;
$$;

-- Its pictures are deleted by the app, or by `lost_files` later.
create function private.delete_post(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
begin
  delete from private.posts where id = p_id and author_id = private.me();
  if not found then
    raise exception 'no such post' using errcode = 'CW005';
  end if;
end;
$$;

create function private.like_post(p_id uuid, p_liked boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not private.can_see_post(p_id) then
    raise exception 'no such post' using errcode = 'CW005';
  end if;
  if p_liked then
    insert into private.post_likes (post_id, user_id) values (p_id, v_me) on conflict do nothing;
  else
    delete from private.post_likes where post_id = p_id and user_id = v_me;
  end if;
end;
$$;

create function private.comment_post(p_id uuid, p_post_id uuid, p_body text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_body text := private.post_words(p_body, 1000);
begin
  if not private.can_see_post(p_post_id) then
    raise exception 'no such post' using errcode = 'CW005';
  end if;
  if v_body is null then
    raise exception 'nothing said' using errcode = '22023';
  end if;
  insert into private.post_comments (id, post_id, author_id, sealed)
    values (p_id, p_post_id, v_me, private.seal(v_body))
    on conflict (id) do nothing;
end;
$$;

-- By who wrote it, or whose post it is about.
create function private.delete_comment(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  delete from private.post_comments c using private.posts p
    where c.id = p_id and p.id = c.post_id and v_me in (c.author_id, p.author_id);
  if not found then
    raise exception 'no such comment' using errcode = 'CW005';
  end if;
end;
$$;

-- Reporting a post or a comment, as `private.report` does a message: what was
-- said is kept, its id is in `message_id`, and `note` says what it is.
create function private.report_post(p_id uuid, p_reason text) returns void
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

create function private.can_see_picture(p_name text) returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (
    select 1 from private.post_pictures i
    join private.posts p on p.id = i.post_id
    where i.id = private.path_id(p_name, 2) and p.author_id = private.path_id(p_name, 1)
      and private.can_see_post(p.id)
  );
$$;

create policy "users add pictures of their posts" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'chat-media' and private.path_id(name, 1) = (select auth.uid()));
create policy "who sees a post sees its pictures" on storage.objects
  for select to authenticated
  using (bucket_id = 'chat-media' and private.can_see_picture(name));

-- As before, and not the pictures of posts.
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
  limit 100
$$;

-- The API --------------------------------------------------------------------

create function public.list_posts(p_user_id uuid, p_before timestamptz default null, p_before_id uuid default null)
returns table (
  id uuid, author_id uuid, body text, pictures jsonb, audience text,
  created_at timestamptz, edited_at timestamptz, likes bigint, liked boolean, comments bigint
)
language sql stable security invoker set search_path = ''
as $$ select * from private.list_posts(p_user_id, p_before, p_before_id) $$;

create function public.post_comments(p_post_id uuid)
returns table (
  id uuid, body text, created_at timestamptz,
  author_id uuid, username text, display_name text, avatar_path text
)
language sql stable security invoker set search_path = ''
as $$ select * from private.post_comments(p_post_id) $$;

create function public.create_post(
  p_id uuid, p_body text, p_pictures jsonb default '[]', p_audience text default 'friends'
) returns void
language sql security invoker set search_path = ''
as $$ select private.create_post(p_id, p_body, p_pictures, p_audience) $$;

create function public.edit_post(p_id uuid, p_body text, p_audience text) returns void
language sql security invoker set search_path = ''
as $$ select private.edit_post(p_id, p_body, p_audience) $$;

create function public.delete_post(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.delete_post(p_id) $$;

create function public.like_post(p_id uuid, p_liked boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.like_post(p_id, p_liked) $$;

create function public.comment_post(p_id uuid, p_post_id uuid, p_body text) returns void
language sql security invoker set search_path = ''
as $$ select private.comment_post(p_id, p_post_id, p_body) $$;

create function public.delete_comment(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.delete_comment(p_id) $$;

create function public.report_post(p_id uuid, p_reason text) returns void
language sql security invoker set search_path = ''
as $$ select private.report_post(p_id, p_reason) $$;

-- Access ---------------------------------------------------------------------

revoke all on function
  private.can_see_post(uuid), private.can_see_picture(text), private.post_words(text, integer),
  private.list_posts(uuid, timestamptz, uuid), private.post_comments(uuid),
  private.create_post(uuid, text, jsonb, text), private.edit_post(uuid, text, text), private.delete_post(uuid),
  private.like_post(uuid, boolean), private.comment_post(uuid, uuid, text), private.delete_comment(uuid),
  private.report_post(uuid, text),
  public.list_posts(uuid, timestamptz, uuid), public.post_comments(uuid),
  public.create_post(uuid, text, jsonb, text), public.edit_post(uuid, text, text), public.delete_post(uuid),
  public.like_post(uuid, boolean), public.comment_post(uuid, uuid, text), public.delete_comment(uuid),
  public.report_post(uuid, text)
  from public, anon, authenticated, service_role;
grant execute on function
  private.can_see_picture(text),
  private.list_posts(uuid, timestamptz, uuid), private.post_comments(uuid),
  private.create_post(uuid, text, jsonb, text), private.edit_post(uuid, text, text), private.delete_post(uuid),
  private.like_post(uuid, boolean), private.comment_post(uuid, uuid, text), private.delete_comment(uuid),
  private.report_post(uuid, text),
  public.list_posts(uuid, timestamptz, uuid), public.post_comments(uuid),
  public.create_post(uuid, text, jsonb, text), public.edit_post(uuid, text, text), public.delete_post(uuid),
  public.like_post(uuid, boolean), public.comment_post(uuid, uuid, text), public.delete_comment(uuid),
  public.report_post(uuid, text)
  to authenticated;
