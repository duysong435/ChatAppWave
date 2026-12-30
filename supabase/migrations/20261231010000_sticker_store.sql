-- A store of sticker packs: Wave's, and those that users share. A device
-- fetches the pictures of the packs its user keeps.
--
-- The pictures are at `stickers/<sticker>`, which anybody with the address
-- reads. A message names its sticker, and its words are what apps without the
-- picture show. A pack that leaves the store stays with who keeps it, and
-- messages keep their stickers; the pictures go with the account of who made
-- them.
--
-- A pack that five people reported is hidden until somebody looked at it:
--
--   select * from private.hidden_packs;
--   update private.reports set handled_at = now() where message_id = '<pack>';
--   update private.sticker_packs set hidden_at = null where id = '<pack>';  -- or leave it hidden
--
-- New errors the app explains: CW024 too many packs shared, CW025 too many kept.

create table private.sticker_packs (
  id uuid primary key,
  -- None: Wave's own, in the order of `place`, before all others.
  author_id uuid references public.profiles (id) on delete cascade,
  title text not null check (char_length(title) between 1 and 40 and title ~ '\S'),
  place integer not null default 0,
  created_at timestamptz not null default now(),
  -- Its author took it out of the store.
  removed_at timestamptz,
  hidden_at timestamptz
);
create index sticker_packs_author_idx on private.sticker_packs (author_id, created_at desc);

create table private.pack_stickers (
  -- Also the name of its picture, and what a message calls it.
  id text primary key check (id ~ '^[a-z0-9-]{1,36}$'),
  pack_id uuid not null references private.sticker_packs (id) on delete cascade,
  place integer not null,
  words text not null default 'Sticker',
  unique (pack_id, place)
);

-- The packs people have at hand.
create table private.kept_packs (
  user_id uuid not null references public.profiles (id) on delete cascade,
  pack_id uuid not null references private.sticker_packs (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (user_id, pack_id)
);
create index kept_packs_pack_idx on private.kept_packs (pack_id);

alter table private.sticker_packs enable row level security;
alter table private.pack_stickers enable row level security;
alter table private.kept_packs enable row level security;
revoke all on private.sticker_packs, private.pack_stickers, private.kept_packs
  from public, anon, authenticated, service_role;

create view private.hidden_packs with (security_invoker = true) as
  select k.id, k.title, k.hidden_at, p.username as author, k.author_id,
         (select jsonb_agg(s.id order by s.place) from private.pack_stickers s where s.pack_id = k.id) as pictures
  from private.sticker_packs k left join public.profiles p on p.id = k.author_id
  where k.hidden_at is not null
  order by k.hidden_at desc;
revoke all on private.hidden_packs from public, anon, authenticated, service_role;

-- A message may name a sticker of a user's now.
alter table public.messages drop constraint messages_sticker_check;
alter table public.messages add constraint messages_sticker_check check (sticker ~ '^[a-z0-9-]{1,36}$');

-- Reading --------------------------------------------------------------------

-- Whether the caller finds the pack in the store.
create function private.in_store(p_pack private.sticker_packs, p_me uuid) returns boolean
language sql stable security definer set search_path = ''
as $$
  select p_pack.removed_at is null and p_pack.hidden_at is null
    and (p_pack.author_id is null or not private.blocked_between(p_pack.author_id, p_me))
$$;

-- `p_which`: all of the store; `kept` and `mine` are the caller's, all at once.
create function private.list_packs(p_which text, p_query text, p_offset integer)
returns table (
  id uuid, title text, author_id uuid, author text, stickers jsonb,
  keepers bigint, kept boolean, hidden boolean
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_query text := private.fold(trim(coalesce(p_query, '')));
begin
  return query
    select k.id, k.title, k.author_id, p.display_name,
           (select jsonb_agg(jsonb_build_object('id', s.id, 'words', s.words) order by s.place)
            from private.pack_stickers s where s.pack_id = k.id),
           n.keepers, mine.user_id is not null, k.hidden_at is not null
    from private.sticker_packs k
    left join public.profiles p on p.id = k.author_id
    left join private.kept_packs mine on mine.pack_id = k.id and mine.user_id = v_me
    cross join lateral (select count(*) as keepers from private.kept_packs o where o.pack_id = k.id) n
    where case p_which
        when 'kept' then mine.user_id is not null and k.hidden_at is null
        when 'mine' then k.author_id = v_me and k.removed_at is null
        else private.in_store(k, v_me)
      end
      and (v_query = '' or strpos(private.fold(k.title), v_query) > 0)
    order by
      case when p_which = 'kept' then mine.created_at end,
      case when p_which = 'mine' then k.created_at end desc,
      k.author_id is not null, k.place, n.keepers desc, k.created_at desc, k.id
    limit case when p_which in ('kept', 'mine') then 200 else 20 end
    offset greatest(coalesce(p_offset, 0), 0);
end;
$$;

-- The pack a sticker is in; none when the caller could not find it.
create function private.pack_of(p_sticker text)
returns table (
  id uuid, title text, author_id uuid, author text, stickers jsonb,
  keepers bigint, kept boolean, hidden boolean
)
language plpgsql stable security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  return query
    select k.id, k.title, k.author_id, p.display_name,
           (select jsonb_agg(jsonb_build_object('id', s.id, 'words', s.words) order by s.place)
            from private.pack_stickers s where s.pack_id = k.id),
           (select count(*) from private.kept_packs o where o.pack_id = k.id),
           exists (select 1 from private.kept_packs o where o.pack_id = k.id and o.user_id = v_me),
           k.hidden_at is not null
    from private.pack_stickers i
    join private.sticker_packs k on k.id = i.pack_id
    left join public.profiles p on p.id = k.author_id
    where i.id = p_sticker and private.in_store(k, v_me);
end;
$$;

-- Changing -------------------------------------------------------------------

-- Has a pack at hand, or no more. Again is fine.
create function private.keep_pack(p_id uuid, p_keep boolean) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not p_keep then
    delete from private.kept_packs where user_id = v_me and pack_id = p_id;
    return;
  end if;
  if not exists (select 1 from private.sticker_packs k where k.id = p_id and private.in_store(k, v_me)) then
    raise exception 'no such pack' using errcode = 'CW005';
  end if;
  perform pg_advisory_xact_lock(hashtextextended('packs:' || v_me, 0));
  if (select count(*) from private.kept_packs where user_id = v_me and pack_id <> p_id) >= 100 then
    raise exception 'too many packs' using errcode = 'CW025';
  end if;
  insert into private.kept_packs (user_id, pack_id) values (v_me, p_id) on conflict do nothing;
end;
$$;

-- Shares pictures that the caller uploaded. Again is fine.
create function private.share_pack(p_id uuid, p_title text, p_stickers uuid[]) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_title text := trim(regexp_replace(coalesce(p_title, ''), '\s+', ' ', 'g'));
  v_count integer := coalesce(cardinality(p_stickers), 0);
begin
  if v_count not between 3 and 30
    or (select count(distinct s) from unnest(p_stickers) s) <> v_count then
    raise exception 'a pack has 3 to 30 stickers' using errcode = '22023';
  end if;
  if (select count(*) from storage.objects o
      where o.bucket_id = 'stickers' and o.owner_id = v_me::text
        and o.name in (select s::text from unnest(p_stickers) s)) <> v_count then
    raise exception 'there is no such picture' using errcode = '22023';
  end if;
  -- Two devices at once must not pass the limits.
  perform pg_advisory_xact_lock(hashtextextended('packs:' || v_me, 0));
  if exists (select 1 from private.sticker_packs where id = p_id and author_id = v_me) then
    return;
  end if;
  -- Those taken out again count for a day: their pictures stay.
  if (select count(*) from private.sticker_packs where author_id = v_me and removed_at is null) >= 20
    or (select count(*) from private.sticker_packs
        where author_id = v_me and created_at > now() - interval '1 day') >= 10 then
    raise exception 'too many packs' using errcode = 'CW024';
  end if;
  insert into private.sticker_packs (id, author_id, title) values (p_id, v_me, v_title);
  insert into private.pack_stickers (id, pack_id, place)
    select s::text, p_id, n from unnest(p_stickers) with ordinality as t (s, n);
  -- Not when that is too many: the pack is in the store all the same.
  if (select count(*) from private.kept_packs where user_id = v_me) < 100 then
    insert into private.kept_packs (user_id, pack_id) values (v_me, p_id);
  end if;
end;
$$;

-- Takes the caller's pack out of the store.
create function private.unshare_pack(p_id uuid) returns void
language sql security definer set search_path = ''
as $$
  update private.sticker_packs set removed_at = now()
    where id = p_id and author_id = private.me() and removed_at is null
$$;

create function private.report_pack(p_id uuid, p_reason text) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
  v_pack private.sticker_packs;
begin
  select * into v_pack from private.sticker_packs k where k.id = p_id for update;
  if v_pack.author_id is null or v_pack.author_id = v_me then
    raise exception 'nothing to report' using errcode = 'CW005';
  end if;
  -- One at a time, so that the count holds. The same lock and limit as `private.report`.
  perform pg_advisory_xact_lock(hashtextextended('report:' || v_me::text, 0));
  if (select count(*) from private.reports
      where reporter_id = v_me and created_at > now() - interval '1 day') >= 20 then
    raise exception 'too many reports today' using errcode = 'CW016';
  end if;
  insert into private.reports (reporter_id, reported_id, reported_name, reason, note, message_id, attachment)
    select v_me, p.id, p.display_name, p_reason, 'Bộ sticker: ' || v_pack.title, p_id,
           (select jsonb_agg('stickers/' || s.id order by s.place) from private.pack_stickers s where s.pack_id = p_id)
    from public.profiles p where p.id = v_pack.author_id
    on conflict (reporter_id, message_id) where message_id is not null do nothing;
  -- Those that were looked at do not count again.
  if v_pack.hidden_at is null and (select count(distinct reporter_id) from private.reports
      where message_id = p_id and handled_at is null) >= 5 then
    update private.sticker_packs set hidden_at = now() where id = p_id;
  end if;
end;
$$;

-- Files ----------------------------------------------------------------------

insert into storage.buckets (id, name, public, file_size_limit, allowed_mime_types) values
  ('stickers', 'stickers', true, 1048576, array['image/png', 'image/webp'])
on conflict (id) do nothing;

create policy "users add pictures of their stickers" on storage.objects
  for insert to authenticated
  with check (bucket_id = 'stickers' and name ~ '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$');
alter policy "users see their own files" on storage.objects
  using (bucket_id in ('chat-media', 'avatars', 'stickers') and owner_id = (select auth.uid())::text);
alter policy "users delete their own files" on storage.objects
  using (bucket_id in ('chat-media', 'avatars', 'stickers') and owner_id = (select auth.uid())::text);

-- As before, with the stickers, which older apps must not be told of: they
-- would ask again and again for files they do not delete.
create function public.my_sticker_files() returns table (bucket text, path text)
language sql stable security invoker set search_path = ''
as $$
  select o.bucket_id, o.name from storage.objects o
  where o.owner_id = (select auth.uid())::text and o.bucket_id = 'stickers'
  order by 2 limit 500
$$;

-- The API --------------------------------------------------------------------

create function public.list_packs(p_which text default 'all', p_query text default '', p_offset integer default 0)
returns table (
  id uuid, title text, author_id uuid, author text, stickers jsonb,
  keepers bigint, kept boolean, hidden boolean
)
language sql stable security invoker set search_path = ''
as $$ select * from private.list_packs(p_which, p_query, p_offset) $$;

create function public.pack_of(p_sticker text)
returns table (
  id uuid, title text, author_id uuid, author text, stickers jsonb,
  keepers bigint, kept boolean, hidden boolean
)
language sql stable security invoker set search_path = ''
as $$ select * from private.pack_of(p_sticker) $$;

create function public.keep_pack(p_id uuid, p_keep boolean) returns void
language sql security invoker set search_path = ''
as $$ select private.keep_pack(p_id, p_keep) $$;

create function public.share_pack(p_id uuid, p_title text, p_stickers uuid[]) returns void
language sql security invoker set search_path = ''
as $$ select private.share_pack(p_id, p_title, p_stickers) $$;

create function public.unshare_pack(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.unshare_pack(p_id) $$;

create function public.report_pack(p_id uuid, p_reason text) returns void
language sql security invoker set search_path = ''
as $$ select private.report_pack(p_id, p_reason) $$;

revoke all on function
  private.in_store(private.sticker_packs, uuid),
  private.list_packs(text, text, integer), private.pack_of(text), private.keep_pack(uuid, boolean),
  private.share_pack(uuid, text, uuid[]), private.unshare_pack(uuid), private.report_pack(uuid, text),
  public.list_packs(text, text, integer), public.pack_of(text), public.keep_pack(uuid, boolean),
  public.share_pack(uuid, text, uuid[]), public.unshare_pack(uuid), public.report_pack(uuid, text),
  public.my_sticker_files()
  from public, anon, authenticated, service_role;
grant execute on function
  private.list_packs(text, text, integer), private.pack_of(text), private.keep_pack(uuid, boolean),
  private.share_pack(uuid, text, uuid[]), private.unshare_pack(uuid), private.report_pack(uuid, text),
  public.list_packs(text, text, integer), public.pack_of(text), public.keep_pack(uuid, boolean),
  public.share_pack(uuid, text, uuid[]), public.unshare_pack(uuid), public.report_pack(uuid, text),
  public.my_sticker_files()
  to authenticated;

-- Wave's packs ---------------------------------------------------------------
--
-- `supabase/setup-stickers.mjs` uploads their pictures. A sticker's name is
-- kept in messages: it stays what it is.

insert into private.sticker_packs (id, title, place) values
  ('00000000-0000-4000-8000-00000000000a', 'Cảm xúc', 1),
  ('00000000-0000-4000-8000-00000000000b', 'Động vật', 2),
  ('00000000-0000-4000-8000-00000000000c', 'Ăn uống', 3),
  ('00000000-0000-4000-8000-00000000000d', 'Yêu thương', 4),
  ('00000000-0000-4000-8000-00000000000e', 'Tết và lễ hội', 5),
  ('00000000-0000-4000-8000-00000000000f', 'Cử chỉ', 6),
  ('00000000-0000-4000-8000-000000000010', 'Vui chơi', 7),
  ('00000000-0000-4000-8000-000000000011', 'Học và làm', 8);

insert into private.pack_stickers (id, pack_id, place, words) values
  -- Cảm xúc
  ('wink', '00000000-0000-4000-8000-00000000000a', 1, '😉'),
  ('angel', '00000000-0000-4000-8000-00000000000a', 2, '😇'),
  ('hug', '00000000-0000-4000-8000-00000000000a', 3, '🤗'),
  ('shy', '00000000-0000-4000-8000-00000000000a', 4, '☺️'),
  ('angry', '00000000-0000-4000-8000-00000000000a', 5, '😡'),
  ('cold', '00000000-0000-4000-8000-00000000000a', 6, '🥶'),
  ('hot', '00000000-0000-4000-8000-00000000000a', 7, '🥵'),
  ('dizzy', '00000000-0000-4000-8000-00000000000a', 8, '😵‍💫'),
  ('rich', '00000000-0000-4000-8000-00000000000a', 9, '🤑'),
  ('nerd', '00000000-0000-4000-8000-00000000000a', 10, '🤓'),
  ('clown', '00000000-0000-4000-8000-00000000000a', 11, '🤡'),
  ('yawn', '00000000-0000-4000-8000-00000000000a', 12, '🥱'),
  ('zany', '00000000-0000-4000-8000-00000000000a', 13, '🤪'),
  ('pleading', '00000000-0000-4000-8000-00000000000a', 14, '🥺'),
  ('hush', '00000000-0000-4000-8000-00000000000a', 15, '🤫'),
  ('steam', '00000000-0000-4000-8000-00000000000a', 16, '😤'),
  -- Động vật
  ('fox', '00000000-0000-4000-8000-00000000000b', 1, '🦊'),
  ('bear', '00000000-0000-4000-8000-00000000000b', 2, '🐻'),
  ('koala', '00000000-0000-4000-8000-00000000000b', 3, '🐨'),
  ('tiger', '00000000-0000-4000-8000-00000000000b', 4, '🐯'),
  ('lion', '00000000-0000-4000-8000-00000000000b', 5, '🦁'),
  ('cow', '00000000-0000-4000-8000-00000000000b', 6, '🐮'),
  ('pig', '00000000-0000-4000-8000-00000000000b', 7, '🐷'),
  ('frog', '00000000-0000-4000-8000-00000000000b', 8, '🐸'),
  ('rabbit', '00000000-0000-4000-8000-00000000000b', 9, '🐰'),
  ('hamster', '00000000-0000-4000-8000-00000000000b', 10, '🐹'),
  ('penguin', '00000000-0000-4000-8000-00000000000b', 11, '🐧'),
  ('owl', '00000000-0000-4000-8000-00000000000b', 12, '🦉'),
  ('turtle', '00000000-0000-4000-8000-00000000000b', 13, '🐢'),
  ('octopus', '00000000-0000-4000-8000-00000000000b', 14, '🐙'),
  ('butterfly', '00000000-0000-4000-8000-00000000000b', 15, '🦋'),
  ('dinosaur', '00000000-0000-4000-8000-00000000000b', 16, '🦖'),
  -- Ăn uống
  ('noodles', '00000000-0000-4000-8000-00000000000c', 1, '🍜'),
  ('rice', '00000000-0000-4000-8000-00000000000c', 2, '🍚'),
  ('bread', '00000000-0000-4000-8000-00000000000c', 3, '🥖'),
  ('bubble-tea', '00000000-0000-4000-8000-00000000000c', 4, '🧋'),
  ('coffee', '00000000-0000-4000-8000-00000000000c', 5, '☕'),
  ('beers', '00000000-0000-4000-8000-00000000000c', 6, '🍻'),
  ('pizza', '00000000-0000-4000-8000-00000000000c', 7, '🍕'),
  ('burger', '00000000-0000-4000-8000-00000000000c', 8, '🍔'),
  ('fries', '00000000-0000-4000-8000-00000000000c', 9, '🍟'),
  ('sushi', '00000000-0000-4000-8000-00000000000c', 10, '🍣'),
  ('hotpot', '00000000-0000-4000-8000-00000000000c', 11, '🍲'),
  ('ice-cream', '00000000-0000-4000-8000-00000000000c', 12, '🍦'),
  ('donut', '00000000-0000-4000-8000-00000000000c', 13, '🍩'),
  ('popcorn', '00000000-0000-4000-8000-00000000000c', 14, '🍿'),
  ('watermelon', '00000000-0000-4000-8000-00000000000c', 15, '🍉'),
  ('strawberry', '00000000-0000-4000-8000-00000000000c', 16, '🍓'),
  -- Yêu thương
  ('hearts', '00000000-0000-4000-8000-00000000000d', 1, '💕'),
  ('heart-sparkle', '00000000-0000-4000-8000-00000000000d', 2, '💖'),
  ('heart-arrow', '00000000-0000-4000-8000-00000000000d', 3, '💘'),
  ('heart-gift', '00000000-0000-4000-8000-00000000000d', 4, '💝'),
  ('heart-fire', '00000000-0000-4000-8000-00000000000d', 5, '❤️‍🔥'),
  ('heart-mend', '00000000-0000-4000-8000-00000000000d', 6, '❤️‍🩹'),
  ('love-letter', '00000000-0000-4000-8000-00000000000d', 7, '💌'),
  ('kiss-mark', '00000000-0000-4000-8000-00000000000d', 8, '💋'),
  ('rose', '00000000-0000-4000-8000-00000000000d', 9, '🌹'),
  ('bouquet', '00000000-0000-4000-8000-00000000000d', 10, '💐'),
  ('ring', '00000000-0000-4000-8000-00000000000d', 11, '💍'),
  ('teddy', '00000000-0000-4000-8000-00000000000d', 12, '🧸'),
  ('chocolate', '00000000-0000-4000-8000-00000000000d', 13, '🍫'),
  ('smile-hearts', '00000000-0000-4000-8000-00000000000d', 14, '😍'),
  ('cat-kiss', '00000000-0000-4000-8000-00000000000d', 15, '😽'),
  ('sunflower', '00000000-0000-4000-8000-00000000000d', 16, '🌻'),
  -- Tết và lễ hội
  ('red-envelope', '00000000-0000-4000-8000-00000000000e', 1, '🧧'),
  ('lantern', '00000000-0000-4000-8000-00000000000e', 2, '🏮'),
  ('dragon', '00000000-0000-4000-8000-00000000000e', 3, '🐲'),
  ('firecracker', '00000000-0000-4000-8000-00000000000e', 4, '🧨'),
  ('fireworks', '00000000-0000-4000-8000-00000000000e', 5, '🎆'),
  ('sparkler', '00000000-0000-4000-8000-00000000000e', 6, '🎇'),
  ('blossom', '00000000-0000-4000-8000-00000000000e', 7, '🌸'),
  ('moon-cake', '00000000-0000-4000-8000-00000000000e', 8, '🥮'),
  ('full-moon', '00000000-0000-4000-8000-00000000000e', 9, '🌝'),
  ('balloon', '00000000-0000-4000-8000-00000000000e', 10, '🎈'),
  ('pinata', '00000000-0000-4000-8000-00000000000e', 11, '🪅'),
  ('champagne', '00000000-0000-4000-8000-00000000000e', 12, '🍾'),
  ('christmas-tree', '00000000-0000-4000-8000-00000000000e', 13, '🎄'),
  ('snowman', '00000000-0000-4000-8000-00000000000e', 14, '⛄'),
  ('pumpkin', '00000000-0000-4000-8000-00000000000e', 15, '🎃'),
  ('crown', '00000000-0000-4000-8000-00000000000e', 16, '👑'),
  -- Cử chỉ
  ('like', '00000000-0000-4000-8000-00000000000f', 1, '👍'),
  ('dislike', '00000000-0000-4000-8000-00000000000f', 2, '👎'),
  ('clap', '00000000-0000-4000-8000-00000000000f', 3, '👏'),
  ('ok', '00000000-0000-4000-8000-00000000000f', 4, '👌'),
  ('victory', '00000000-0000-4000-8000-00000000000f', 5, '✌️'),
  ('thanks', '00000000-0000-4000-8000-00000000000f', 6, '🙏'),
  ('strong', '00000000-0000-4000-8000-00000000000f', 7, '💪'),
  ('handshake', '00000000-0000-4000-8000-00000000000f', 8, '🤝'),
  ('hello', '00000000-0000-4000-8000-00000000000f', 9, '👋'),
  ('fist', '00000000-0000-4000-8000-00000000000f', 10, '👊'),
  ('luck', '00000000-0000-4000-8000-00000000000f', 11, '🤞'),
  ('call-me', '00000000-0000-4000-8000-00000000000f', 12, '🤙'),
  ('rock', '00000000-0000-4000-8000-00000000000f', 13, '🤘'),
  ('heart-hands', '00000000-0000-4000-8000-00000000000f', 14, '🫶'),
  ('cheer', '00000000-0000-4000-8000-00000000000f', 15, '🙌'),
  ('point', '00000000-0000-4000-8000-00000000000f', 16, '👉'),
  -- Vui chơi
  ('football', '00000000-0000-4000-8000-000000000010', 1, '⚽'),
  ('basketball', '00000000-0000-4000-8000-000000000010', 2, '🏀'),
  ('badminton', '00000000-0000-4000-8000-000000000010', 3, '🏸'),
  ('bowling', '00000000-0000-4000-8000-000000000010', 4, '🎳'),
  ('game', '00000000-0000-4000-8000-000000000010', 5, '🎮'),
  ('dart', '00000000-0000-4000-8000-000000000010', 6, '🎯'),
  ('guitar', '00000000-0000-4000-8000-000000000010', 7, '🎸'),
  ('microphone', '00000000-0000-4000-8000-000000000010', 8, '🎤'),
  ('headphones', '00000000-0000-4000-8000-000000000010', 9, '🎧'),
  ('film', '00000000-0000-4000-8000-000000000010', 10, '🎬'),
  ('camera', '00000000-0000-4000-8000-000000000010', 11, '📸'),
  ('plane', '00000000-0000-4000-8000-000000000010', 12, '✈️'),
  ('beach', '00000000-0000-4000-8000-000000000010', 13, '🏖️'),
  ('scooter', '00000000-0000-4000-8000-000000000010', 14, '🛵'),
  ('tent', '00000000-0000-4000-8000-000000000010', 15, '⛺'),
  ('sun', '00000000-0000-4000-8000-000000000010', 16, '🌞'),
  -- Học và làm
  ('books', '00000000-0000-4000-8000-000000000011', 1, '📚'),
  ('laptop', '00000000-0000-4000-8000-000000000011', 2, '💻'),
  ('idea', '00000000-0000-4000-8000-000000000011', 3, '💡'),
  ('alarm', '00000000-0000-4000-8000-000000000011', 4, '⏰'),
  ('calendar', '00000000-0000-4000-8000-000000000011', 5, '📅'),
  ('memo', '00000000-0000-4000-8000-000000000011', 6, '📝'),
  ('graduate', '00000000-0000-4000-8000-000000000011', 7, '🎓'),
  ('money', '00000000-0000-4000-8000-000000000011', 8, '💰'),
  ('chart', '00000000-0000-4000-8000-000000000011', 9, '📈'),
  ('hundred', '00000000-0000-4000-8000-000000000011', 10, '💯'),
  ('done', '00000000-0000-4000-8000-000000000011', 11, '✅'),
  ('wrong', '00000000-0000-4000-8000-000000000011', 12, '❌'),
  ('help', '00000000-0000-4000-8000-000000000011', 13, '🆘'),
  ('hourglass', '00000000-0000-4000-8000-000000000011', 14, '⏳'),
  ('megaphone', '00000000-0000-4000-8000-000000000011', 15, '📣'),
  ('search', '00000000-0000-4000-8000-000000000011', 16, '🔎');
