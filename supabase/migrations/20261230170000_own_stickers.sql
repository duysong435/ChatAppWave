-- Stickers that users make.
--
-- A user's stickers are pictures at `chat-media/<user>/<sticker>`, which only
-- they can read. Sending one copies it to a message, as a picture with the name
-- 'wave-sticker.png': apps without own stickers show a picture, and a message
-- keeps its sticker when the user removes theirs.

create table private.stickers (
  id uuid primary key,
  user_id uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now()
);
create index stickers_user_id_idx on private.stickers (user_id, created_at desc);

alter table private.stickers enable row level security;
revoke all on private.stickers from public, anon, authenticated, service_role;

-- The newest first.
create function private.my_stickers() returns setof uuid
language sql stable security definer set search_path = ''
as $$
  select id from private.stickers where user_id = private.me() order by created_at desc, id
$$;

-- Adds a picture that the caller uploaded. Again is fine.
create function private.add_sticker(p_id uuid) returns void
language plpgsql security definer set search_path = ''
as $$
declare
  v_me uuid := private.me();
begin
  if not exists (
    select 1 from storage.objects o
    where o.bucket_id = 'chat-media' and o.name = v_me::text || '/' || p_id::text and o.owner_id = v_me::text
  ) then
    raise exception 'there is no such picture' using errcode = '22023';
  end if;
  -- Two devices at once must not pass the limit.
  perform pg_advisory_xact_lock(hashtextextended('stickers:' || v_me, 0));
  if exists (select 1 from private.stickers where id = p_id) then
    return;
  end if;
  if (select count(*) from private.stickers where user_id = v_me) >= 100 then
    raise exception 'too many stickers' using errcode = 'CW019';
  end if;
  insert into private.stickers (id, user_id) values (p_id, v_me);
end;
$$;

-- The app deletes the picture; one it leaves is among the lost files.
create function private.remove_sticker(p_id uuid) returns void
language sql security definer set search_path = ''
as $$
  delete from private.stickers where id = p_id and user_id = private.me()
$$;

-- As before, and not the stickers.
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
  limit 100
$$;

-- As before, with own stickers, in lists and notifications.
create or replace function private.summary(p_body text, p_attachment jsonb) returns text
language sql immutable set search_path = ''
as $$
  select case
    when p_attachment is null then p_body
    else case p_attachment ->> 'kind'
           when 'image' then
             case when p_attachment ->> 'name' = 'wave-sticker.png' then 'Sticker'
                  else '📷 ' || coalesce(nullif(p_body, ''), 'Ảnh') end
           when 'voice' then '🎤 Tin thoại'
           else case when p_attachment ->> 'mime' like 'video/%' and p_attachment ? 'width' then '🎬 Video'
                  else '📎 ' || (p_attachment ->> 'name') end end
    end
$$;

-- As before, and stickers are not among the pictures.
create or replace function public.files_summary(p_conversation_id uuid)
returns table (kind text, files bigint, bytes bigint)
language sql stable security invoker set search_path = ''
as $$
  select m.attachment ->> 'kind', count(*),
         sum((m.attachment ->> 'size')::numeric)::bigint
  from public.messages m
  where m.conversation_id = p_conversation_id and m.attachment is not null
    and m.attachment ->> 'name' <> 'wave-sticker.png'
  group by 1
$$;

-- The API --------------------------------------------------------------------

create function public.my_stickers() returns setof uuid
language sql stable security invoker set search_path = ''
as $$ select private.my_stickers() $$;

create function public.add_sticker(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.add_sticker(p_id) $$;

create function public.remove_sticker(p_id uuid) returns void
language sql security invoker set search_path = ''
as $$ select private.remove_sticker(p_id) $$;

revoke all on function
  private.my_stickers(), private.add_sticker(uuid), private.remove_sticker(uuid),
  public.my_stickers(), public.add_sticker(uuid), public.remove_sticker(uuid)
  from public, anon, authenticated, service_role;
grant execute on function
  private.my_stickers(), private.add_sticker(uuid), private.remove_sticker(uuid),
  public.my_stickers(), public.add_sticker(uuid), public.remove_sticker(uuid)
  to authenticated;
